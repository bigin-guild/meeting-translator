//! `mt/audio.py`'s `Resampler`: int16 at any rate and channel count to mono int16 at another rate, through libsoxr
//! as Python's `soxr.ResampleStream(in, out, 1, dtype="int16")` drives it.

use soxr_sys as sys;
use std::ffi::CStr;
use std::fmt;
use std::ptr;
use std::sync::{PoisonError, RwLock, RwLockReadGuard};

/// A rate libsoxr cannot convert, or an error libsoxr reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResampleError(String);

impl fmt::Display for ResampleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ResampleError {}

/// Streaming int16 converter: any rate and channel count to mono at the output rate.
pub struct Resampler {
    channels: usize,
    soxr: Option<Soxr>,
}

impl Resampler {
    pub fn new(in_rate: u32, in_channels: u16, out_rate: u32) -> Result<Self, ResampleError> {
        let soxr = if in_rate == out_rate {
            None
        } else {
            Some(Soxr::new(in_rate, out_rate, false)?)
        };
        Ok(Resampler {
            channels: usize::from(in_channels),
            soxr,
        })
    }

    /// Converts one chunk of interleaved samples; a trailing partial frame is dropped, as in Python.
    pub fn process(&mut self, pcm: &[i16]) -> Result<Vec<i16>, ResampleError> {
        let mono = if self.channels > 1 {
            // numpy: x.astype(int32).mean(axis=1).astype(int16), a float64 mean cut toward zero
            pcm.chunks_exact(self.channels)
                .map(|f| {
                    (f.iter().fold(0.0, |s, &v| s + f64::from(v)) / self.channels as f64) as i16
                })
                .collect()
        } else {
            pcm.to_vec()
        };
        match self.soxr.as_mut() {
            Some(s) => s.process_int16(Some(&mono)),
            None => Ok(mono),
        }
    }

    /// What the resampler still holds (a few ms), once, at the end of the stream.
    pub fn flush(mut self) -> Result<Vec<i16>, ResampleError> {
        match self.soxr.as_mut() {
            Some(s) => s.process_int16(None),
            None => Ok(Vec::new()),
        }
    }
}

/// Python's `soxr.ResampleStream(in_rate, out_rate, 1, dtype="float32")`: mono float32 in and out, never rounded.
pub struct FloatStream(Soxr);

impl FloatStream {
    pub fn new(in_rate: u32, out_rate: u32) -> Result<Self, ResampleError> {
        Soxr::new(in_rate, out_rate, true).map(FloatStream)
    }

    /// `resample_chunk(x)`, not the last one: an empty chunk gives nothing.
    pub fn process(&mut self, x: &[f32]) -> Result<Vec<f32>, ResampleError> {
        Ok(self.0.process(Some(x))?.concat())
    }
}

// libsoxr resampling one channel, high quality. For int16, its float output is rounded here to int16 as the libsoxr
// fork in Python's soxr wheel does: soxr-sys builds upstream libsoxr, whose int16 dither is seeded from the clock.
struct Soxr {
    handle: sys::soxr_t,
    io_ratio: f64,
    out_buf: usize,
    seed: u64,
    in_size: usize, // bytes of one input sample, as the handle was created for
}

// SAFETY: the handle is owned by this value alone and libsoxr keeps no thread-local state for it.
unsafe impl Send for Soxr {}

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

// libsoxr shares one FFT table across the process and grows it, without a lock (its lock needs OpenMP, which soxr-sys
// doesn't build with), when soxr_create meets a longer FFT than any before; soxr_process only reads it. Creating
// therefore excludes processing; processing runs in parallel. soxr_delay and soxr_delete never touch the table.
static FFT_TABLE: RwLock<()> = RwLock::new(());

fn reading() -> RwLockReadGuard<'static, ()> {
    FFT_TABLE.read().unwrap_or_else(PoisonError::into_inner)
}

fn error(e: sys::soxr_error_t) -> ResampleError {
    // SAFETY: libsoxr's errors are static NUL-terminated strings.
    ResampleError(unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned())
}

impl Soxr {
    fn new(in_rate: u32, out_rate: u32, float_in: bool) -> Result<Self, ResampleError> {
        let (a, b) = (f64::from(in_rate), f64::from(out_rate));
        // python-soxr's check_io_ratio: libsoxr hangs or crashes outside this range
        if !(a > 0.0 && b > 0.0) {
            return Err(ResampleError("Sample rate should be over 0".into()));
        }
        let io_ratio = a / b;
        if !(4e-6 < io_ratio && io_ratio < 1e9) {
            return Err(ResampleError("I/O ratio out of range".into()));
        }
        let io = if float_in {
            sys::soxr_io_spec {
                itype: sys::soxr_datatype_t_SOXR_FLOAT32_I,
                otype: sys::soxr_datatype_t_SOXR_FLOAT32_I,
                scale: 1.0,
                e: ptr::null_mut(),
                flags: 0,
            }
        } else {
            // int16 in, float32 out at int16 scale: libsoxr scales by full_scale(out) / full_scale(in) = 1 / 32768
            sys::soxr_io_spec {
                itype: sys::soxr_datatype_t_SOXR_INT16_I,
                otype: sys::soxr_datatype_t_SOXR_FLOAT32_I,
                scale: 32768.0,
                e: ptr::null_mut(),
                flags: 8, // SOXR_NO_DITHER: the dither is applied in `round`
            }
        };
        let mut err: sys::soxr_error_t = ptr::null();
        // SAFETY: the specs outlive the call; soxr_create copies them. A null runtime spec is its default, as Python's.
        let handle = unsafe {
            let _table = FFT_TABLE.write().unwrap_or_else(PoisonError::into_inner);
            let q = sys::soxr_quality_spec(4 /* SOXR_HQ */, 0);
            sys::soxr_create(a, b, 1, &mut err, &io, &q, ptr::null())
        };
        if !err.is_null() {
            return Err(error(err));
        }
        // the fork's soxr_create: a seed from the channel count and the rates
        let mut seed = 1 ^ a.to_bits() ^ io_ratio.to_bits().wrapping_mul(GOLDEN);
        seed = (seed ^ (seed >> 32)).wrapping_mul(GOLDEN) >> 32;
        Ok(Soxr {
            handle,
            io_ratio,
            out_buf: 0,
            seed,
            in_size: if float_in { 4 } else { 2 },
        })
    }

    fn process_int16(&mut self, chunk: Option<&[i16]>) -> Result<Vec<i16>, ResampleError> {
        let mut out = Vec::new();
        for block in self.process(chunk)? {
            self.round(&block, &mut out);
        }
        Ok(out)
    }

    // python-soxr's CSoxr::process for one mono chunk (`None`: the last call, which flushes): libsoxr's output of each
    // call, in order.
    fn process<T>(&mut self, chunk: Option<&[T]>) -> Result<Vec<Vec<f32>>, ResampleError> {
        // libsoxr reads `ilen` samples of the type the handle was created for
        assert_eq!(
            size_of::<T>(),
            self.in_size,
            "input samples of the wrong type"
        );
        let ilen = chunk.map_or(0, <[T]>::len);
        // SAFETY: the handle is valid until drop.
        let mut req_len =
            unsafe { sys::soxr_delay(self.handle) } + ilen as f64 / self.io_ratio + 2.0;
        let (mut blocks, mut total) = (Vec::new(), 0usize);
        let mut input = chunk.filter(|c| !c.is_empty());
        if input.is_some() {
            loop {
                let olen = self.grow(req_len);
                let y = self.call(input, olen - total)?;
                total += y.len();
                blocks.push(y);
                // soxr took the whole input; later calls pass none, through a live pointer as Python does
                input = input.map(|c| &c[..0]);
                if total < olen {
                    break;
                }
                req_len = olen as f64 * 2.0;
            }
        }
        if chunk.is_none() {
            loop {
                let olen = self.grow(req_len);
                let y = self.call(None::<&[T]>, olen - total)?;
                total += y.len();
                blocks.push(y);
                if total < olen {
                    break;
                }
                req_len = olen as f64 * 2.0;
            }
        }
        Ok(blocks)
    }

    // python-soxr keeps one output buffer that only grows; its size bounds every call's output.
    fn grow(&mut self, req_len: f64) -> usize {
        self.out_buf = self.out_buf.max(req_len as usize);
        self.out_buf
    }

    fn call<T>(&mut self, input: Option<&[T]>, room: usize) -> Result<Vec<f32>, ResampleError> {
        let mut y = vec![0f32; room];
        let mut done = 0usize;
        let (ip, il) = input.map_or((ptr::null(), 0), |x| (x.as_ptr().cast(), x.len()));
        let _table = reading();
        // SAFETY: `ip` is null or points at `il` samples of the type the handle was created for; `y` has room for
        // `room` floats.
        let e = unsafe {
            sys::soxr_process(
                self.handle,
                ip,
                il,
                ptr::null_mut(),
                y.as_mut_ptr().cast(),
                room,
                &mut done,
            )
        };
        if !e.is_null() {
            return Err(error(e));
        }
        y.truncate(done);
        Ok(y)
    }

    // The fork's lsx_rint16_clip_dither_f with libsoxr's x64 MSVC rint16D: TPDF dither of up to ±31/32, two random
    // words per 16 samples (and one more pair for the rest, even when there is none), each sample taking the next
    // 3 bits of both.
    fn round(&mut self, src: &[f32], out: &mut Vec<i16>) {
        let n = src.len();
        // The call's salt is the middle sample's bits. The plain engine gives -0.0 on silence where the wheel's SIMD
        // one gives +0.0 (measured: silent cases match only with this), so a zero is salted as +0.0.
        let mid = if n > 0 {
            (f64::from(src[n / 2]) + 0.0).to_bits()
        } else {
            0
        };
        let mut seed = self.seed ^ n as u64 ^ mid ^ (mid >> 32);
        let mut rand = || {
            seed = seed
                .wrapping_mul(0xd134_2543_de82_ef95)
                .wrapping_add(0x6a09_e667_f3bc_c909);
            seed >> 11
        };
        let (blocks, rest) = src.as_chunks::<16>();
        for part in blocks.iter().map(|b| &b[..]).chain([rest]) {
            let (mut r1, mut r2) = (rand(), rand());
            for &s in part {
                r1 >>= 3;
                r2 >>= 3;
                let d =
                    f64::from(s) + (1.0 / 32.0) * f64::from((r1 & 31) as i32 - (r2 & 31) as i32);
                let v = (d * 65536.0 + 32738.0).round_ties_even();
                out.push(if (-2_147_483_648.0..2_147_483_648.0).contains(&v) {
                    ((v as i32) >> 16) as i16
                } else if d > 0.0 {
                    i16::MAX
                } else {
                    i16::MIN
                });
            }
        }
        self.seed = seed;
    }
}

impl Drop for Soxr {
    fn drop(&mut self) {
        // SAFETY: created by soxr_create and dropped once.
        unsafe { sys::soxr_delete(self.handle) }
    }
}
