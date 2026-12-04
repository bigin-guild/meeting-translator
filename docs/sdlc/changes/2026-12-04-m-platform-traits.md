# C23 · Platform traits, the "unsupported" error and in-memory fakes in `mt-platform`

## Why

**Request (verbatim):** Định nghĩa trong crates/mt-platform các trait nền tảng, kiểu lỗi "không hỗ trợ" và bản giả trong bộ nhớ để test lõi. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C23 và mục "Quy tắc chung"; architecture/kien-truc-dich.md mục "Trait nền tảng".
Phạm vi: `AudioCapture` (mic; toàn hệ thống trừ mình; một app; một thiết bị), `AudioOutput`, `AppRouter`, `AppVolume`, `VirtualMic`, `KeyStore`, `Hotkeys`. Chữ ký lấy từ cách mt/session.py và main.py đang gọi các module nền tảng tại tag, không thiết kế rộng hơn. Bản giả đủ để các change sau test mà không cần phần cứng.
Lưu ý: constitution mục V đòi lý do bằng văn bản cho trừu tượng mới có một bản cài đặt; lý do ở đây là bản macOS (giai đoạn 3) và bản giả cho test. Ghi vào Decisions.
Bằng chứng: test cho bản giả; mỗi trait có ca "không hỗ trợ".
Ngoài phạm vi: mọi lời gọi API Windows.

The Rust core reaches the operating system only through `mt-platform` (`meeting-translator-spec@5e57783:architecture/kien-truc-dich.md` "Trait nền tảng": a capability a platform lacks returns "unsupported" and the UI hides or explains it, never emulates it). This change fixes the seven traits' signatures from how the Python code at tag `python-baseline-2026-12-03` calls `mt/audio.py`, `mt/proc_capture.py`, `mt/approute.py`, `mt/volume.py`, `mt/keystore.py` and `mt/winutil.py`, adds the error kind, a `NotSupported` implementation of every trait, and in-memory fakes, so the session and CLI changes of wave A (C33–C39) test without hardware while the Windows implementations (C24–C30) fill the traits in. Rules: `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Traits for abstractions that have one real implementation today (Windows, C24–C30) | Concrete Windows types called directly by the session | Constitution V asks for a written reason: the macOS implementation of phase 3 (`architecture/lo-trinh.md`) is a second one, and the in-memory fakes are a third that wave A's session and CLI changes (C33–C39) need to test without devices, cables or other apps running |
| Signatures follow the call sites at the tag: `mt/session.py` and `main.py` for capture, output and the mixer queries (`audio.capture`, `proc_capture.capture`, `audio.device_name`, `audio.Player`'s device, `volume.peaks`, `volume.app_pids`, `volume.app_levels`), and `app.py`, the only caller of the rest (`AppRouter.route/restore/pending/recover`, `OriginalVolume.apply/restore/pending/recover/level`, `keystore.get/put`, `winutil.Hotkeys` and `.failed/.stop`, `winutil.key_down`, `audio.devices`, `proc_capture.running_apps/supported`, `approute.supported`, `approute.cable_mic`, `audio.cable_key/cable_input`, `is_virtual_mic`) | Signatures designed ahead of need; only session/main (would leave `AppRouter`, `KeyStore`, `Hotkeys` without a caller) | The request: no wider than the calls. `app.py` is read only as a reference (rule 1) |
| Pure helpers stay out of the traits: `best_match`, `find_device`'s rules (C24), `parse_hotkey`, `hotkey_spec`, `hotkey_problem` (C29, `mt-core`), `MEETING_APPS`, `load_into_env`'s key list, `AppRouter`'s and `OriginalVolume`'s backup bookkeeping (C27, C28) | Moving them here now | Each belongs to the change that ports its module; the traits only take what differs per operating system |
| The cable naming rules (`cable_key`, `cable_input`, `cable_mic`, `is_virtual_mic`) are `VirtualMic`'s, not free functions | Pure functions in `mt-core` | They are VB-Cable's naming ("… Input" / "… Output"); a macOS virtual device names its ends differently, so the rule is per driver. The install guidance text is UI (the Python app's text), not a call, and stays out |
| `AppVolume::app_levels` takes the output device's name, not a Windows endpoint id | `approute.endpoint_id` in a trait | The endpoint id is a Windows notion; the only caller (`cable_level_notes`) resolves a name and swallows any failure |
| Blocking, synchronous traits: `Capture::read` returns the next piece of PCM16 mono at the asked rate (about 100 ms; silence while nothing plays, as Python's 250 ms fill), `OutputStream::write` takes interleaved int16 frames; dropping a stream closes it | Async streams in `mt-platform` | No new dependency (Q5 lists `tokio` and `futures-util`, but nothing here needs them); the engine wraps a blocking read in its own task (C33, C35), as Python runs PyAudio and process loopback on threads |
| `PlatformError { Unsupported(&'static str), Failed(String) }`, `Display` of `Unsupported` is "`<trait>`: không hỗ trợ trên hệ điều hành này"; queries that only ask (`supports`, `supported`, `is_virtual`, `pending`, `level`) answer `false` / `1.0` on `NotSupported` | A boolean "supported" per method | The architecture's rule: the UI asks first and hides; a call made anyway is refused with the kind it can match |
| Fakes are `Clone` handles over shared state (`mt_platform::fake`), always compiled, deterministic (sorted maps, no clock, no threads); a hotkey callback runs on the caller's thread when the test presses it | Fakes behind a cargo feature or `cfg(test)` | Other crates' tests use them; a feature would be new configuration |
| Risk low | High (secrets) | `KeyStore` here is a signature and an in-memory map; where keys are read and stored (Credential Manager, `.env`) stays C26's, wave B. The fake never prints a value (`Debug` lists names only) |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `NotSupported` implements each of the seven traits; every call that does something (`devices`, `device_name`, `running_apps`, `capture` of each source, `output`, `route`, `restore`, `recover`, `apply`, `peaks`, `app_pids`, `app_levels`, `get`, `put`, `register`, `key_down`, `cable_key`, `cable_input`, `cable_mic`) returns `PlatformError::Unsupported` naming its trait, and the queries answer `supports`/`supported`/`is_virtual`/`pending` false and `level` 1.0. Every trait and stream type is usable as a `dyn` object and is `Send` (the stateless services also `Sync`).
- **AC-002** `PlatformError::is_unsupported` tells the two kinds apart; `Unsupported` displays as "`<trait>`: không hỗ trợ trên hệ điều hành này", `Failed` as its message; it is a `std::error::Error` that boxes into `Box<dyn Error + Send + Sync>` (the engine's `AudioError`).
- **AC-003** `FakeAudio` lists the devices it was given by kind, default first; `device_name` resolves no spec to the default, a spec to the device with that exact name, else the first containing it (ignoring case), and an unknown spec or an empty kind to `Failed`.
- **AC-004** `FakeAudio` captures from each source (mic and loopback on a device, all audio but ours, one running app), records each one with its rate, and its reads return the chunks fed for that kind in order, then `Failed`; a kind marked unsupported answers `supports` false and `capture` `Unsupported`; a refused device, an unknown device and an app not running give `Failed`; `running_apps` gives what was set.
- **AC-005** `FakeAudio::output` resolves the device like `device_name` (no spec: the default), reports its name, rate and channels (48 kHz, 2 unless set), and keeps every frame written per device; a refused device gives `Failed`.
- **AC-006** `FakeRouter::route` sends every playing app and every running app of `also` to the device (named exactly or by a part), except our own exe and apps outside `only`, keeps where each was, returns the exes sent this time, and reports `pending`; routing to another device moves the apps already sent; `restore` puts back the running ones and keeps a not-running one pending until it runs; `recover` puts back what a crashed run left; an unknown device gives `Failed`.
- **AC-007** `FakeVolume::apply` sets the matching sessions, not ours, to the level times their program's original volume and puts back those that no longer match; `restore` puts every one back, `pending` and `level` follow; `recover` puts back what a crashed run left; `peaks`, `app_pids` and `app_levels` (lowest level of each listed exe on one device) answer from the sessions given.
- **AC-008** `FakeKeyStore::get` returns what `put` stored, `None` for a name never stored, and `put` with an empty value deletes it; `Debug` shows the names, never a value.
- **AC-009** `FakeHotkeys::register` binds each spec, and pressing it runs its callback; a spec another app holds, a spec already bound by a live registration and a repeated spec are listed in `failed` and do nothing; after `stop` or drop, presses do nothing and the specs can be bound again; `key_down` follows what the test holds.
- **AC-010** `FakeVirtualMic` with given cables: `is_virtual` is true for either end (a spec that is part of the name included) and false for real devices, both ends share a `cable_key`, `cable_input` gives the playback end of a recording end (a non-cable name unchanged), `cable_mic` the recording end of a playback end, and an unknown cable gives `Failed` with Python's message.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/unsupported.rs › every_trait_reports_unsupported | `cargo test -p mt-platform --test unsupported every_trait_reports_unsupported` |
| AC-002 | crates/mt-platform/tests/unsupported.rs › error_kinds_and_messages | `cargo test -p mt-platform --test unsupported error_kinds_and_messages` |
| AC-003 | crates/mt-platform/tests/fakes.rs › audio_devices_and_names_resolve | `cargo test -p mt-platform --test fakes audio_devices_and_names_resolve` |
| AC-004 | crates/mt-platform/tests/fakes.rs › audio_capture_reads_the_script | `cargo test -p mt-platform --test fakes audio_capture_reads_the_script` |
| AC-005 | crates/mt-platform/tests/fakes.rs › audio_output_keeps_what_is_played | `cargo test -p mt-platform --test fakes audio_output_keeps_what_is_played` |
| AC-006 | crates/mt-platform/tests/fakes.rs › router_routes_restores_and_recovers | `cargo test -p mt-platform --test fakes router_routes_restores_and_recovers` |
| AC-007 | crates/mt-platform/tests/fakes.rs › volume_applies_restores_and_answers | `cargo test -p mt-platform --test fakes volume_applies_restores_and_answers` |
| AC-008 | crates/mt-platform/tests/fakes.rs › key_store_keeps_and_hides_values | `cargo test -p mt-platform --test fakes key_store_keeps_and_hides_values` |
| AC-009 | crates/mt-platform/tests/fakes.rs › hotkeys_press_conflicts_and_stop | `cargo test -p mt-platform --test fakes hotkeys_press_conflicts_and_stop` |
| AC-010 | crates/mt-platform/tests/fakes.rs › virtual_mic_cable_ends | `cargo test -p mt-platform --test fakes virtual_mic_cable_ends` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are (rule 1); no event, setting or constant changes.
- `mt-platform` makes no operating-system call and gains no dependency; no other crate's code or golden file changes.
- No real API key, device name of a real person or meeting content in the tests (rule 3); the fake key store never prints a value.

## Failure modes

- Concurrent use: the fakes are shared handles; a test may press a hotkey whose callback stops or re-registers hotkeys, so a callback runs with no lock held.

## Out of scope

- Every Windows implementation (C24–C30) and every Windows API call; macOS (phase 3).
- A real `mt_core::transcript::Clock` (noted by C08); it is not one of the seven traits.
- Wiring the traits into the session or the CLI (C33–C39).

## Review

- **What fired and ran:** code review (Public Surface exports `mt_platform` and `mt_platform::fake`), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database; `KeyStore` is a signature and an in-memory map).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-platform-traits/code-reviewer-r1.md`), nine findings, all in the fakes; each bug fixed test first in `crates/mt-platform/tests/fakes_review.rs`:
  - F3 (high, raised: it broke the failure mode "a callback runs with no lock held"): `FakeVolume::apply` ran the caller's `matches` under the state lock, so a `matches` asking the same fake deadlocked. Fixed: `matches` is evaluated unlocked.
  - F4 (medium, same class): `FakeHotkeys` dropped callbacks under the lock in `stop` and `register`; a callback owning a registration deadlocked on drop. Fixed: dropped after unlocking. No other fake runs or drops a caller's closure under its lock.
  - F1: `FakeAudio::device_name` failed for a refused device; only `capture` and `output` now check `refuse`.
  - F2: device specs skipped `best_match`'s "starts with" tier ("CABLE Input" took "Hi-Fi Cable Input …" listed first); every fake now resolves exact, starts with, contains (refines AC-003's "exact, else containing"; deviation recorded).
  - F7: `FakeVolume::app_levels` matched the device exactly and exes by case; now resolved and lowercased. F9: `FakeVolume::recover` replaced what this run lowered; now merges, as `OriginalVolume.recover` (`FakeRouter::recover` keeps Python's replace).
  - Tickets: F5 an all-digit device spec is not an index in the fake, and Python's `device_name` maps "speakers" to the default (callers do it); F6 the fake puts back a volume the user changed since (Python's `_ours` rule, C27's port); F8 `app_pids` cannot model child processes of an app tree (for C35).
- **Round 2: PASS** (`code-reviewer-r2.md`): every round-1 fix gone in every instance. Fixed now, test first: R2-1 `app_levels` resolved only among devices with a session (added by the F7 fix; `FakeVolume::add_device`, devices kept in listed order, also R2-4); R2-5 refusing an app capture ignored case only half the way. Tickets: R2-2 (= F5); R2-3 `FakeVirtualMic` takes any part of a cable end's name as that cable (the real word rules are C24's); R2-6 `FakeRouter::recover` does not restore the backup's target (C28).
- **Other tickets:** `mt_core::transcript::Clock` still has no real implementation (C08's note; not one of the seven traits). The handoff names only `mt/session.py` and `main.py` as the source of signatures; `AppRouter`, `KeyStore`, `Hotkeys` and the volume/device lists are called from `app.py` only, so their signatures come from there (Decisions).
- **Verify:** passing after the round-2 fixes (full `test` and `lint`).
- **Drift:** deviations in the state file (a locked test reordered so the "app not running" check comes before the kind is marked unsupported, with a fresh red at Base; `cargo fmt` layout; `smoke.rs` removed under rule 12; `fakes_review.rs` added).
- **Manual checks:** none (no hardware, no window).
- **Golden:** no golden file changed; no new dependency.
- **Lessons filed:** None.
