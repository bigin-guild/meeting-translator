//! The live transcript window's backend (`mt_desktop::lines`): sentences of both directions become rows, the line
//! being said, the 500 newest, a line read into the meeting, the AI's line translation (on a fake server), the replay
//! engine's answers and the mishear repair's switch. No window, no device, no real API.

#[path = "../../../../crates/mt-engine/tests/llm_fake/mod.rs"]
mod llm_fake;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mt_core::echoguard::{EchoGuard, Params};
use mt_core::events::{Config, Direction, Event, Pitch, ReplayToken, Replayed};
use mt_core::settings::Settings;
use mt_desktop::lines::{Ai, Lines, MAX_ENTRIES, NOTE_BASE, Update, ai_for};
use mt_desktop::live::{Deps, Live};
use mt_desktop::options::{Mode, Options};
use mt_desktop::runner::{ReplayRunner, Runner};
use mt_engine::proxy::Proxies;
use mt_engine::session::{OnEvent, Plan};
use mt_platform::Devices;
use mt_platform::fake::FakeAudio;
use serde_json::{Value, json};

use llm_fake::{Fake, FixedClock, UsageFile};

const LISTEN: Direction = Direction::Listen;
const SPEAK: Direction = Direction::Speak;
const NOT_ON: &str = "Bật đường Nói để phát vào cuộc họp";

type Replay = (Direction, String, String, ReplayToken);

/// A runner that records and lets the test send the run's events.
#[derive(Clone, Default)]
struct Runs {
    on_event: Arc<Mutex<Option<OnEvent>>>,
    running: Arc<Mutex<[bool; 2]>>,
    replays: Arc<Mutex<Vec<Replay>>>,
    /// (direction, the plan has a repair)
    plans: Arc<Mutex<Vec<(Direction, bool)>>>,
    guard: Arc<Mutex<Option<Arc<EchoGuard>>>>,
}

impl Runs {
    fn send(&self, dir: Direction, event: Event) {
        let f = self.on_event.lock().unwrap().clone().expect("a run");
        f(dir, event);
    }
    fn replays(&self) -> Vec<Replay> {
        self.replays.lock().unwrap().clone()
    }
}

fn slot(dir: Direction) -> usize {
    match dir {
        Direction::Listen => 0,
        Direction::Speak => 1,
    }
}

struct FakeRunner(Runs);

impl Runner for FakeRunner {
    fn open(&mut self, _key: Option<String>, on_event: OnEvent) -> Result<(), String> {
        *self.0.on_event.lock().unwrap() = Some(on_event);
        Ok(())
    }
    fn start(&mut self, dir: Direction, plan: Plan) -> Result<(), String> {
        self.0.running.lock().unwrap()[slot(dir)] = true;
        self.0
            .plans
            .lock()
            .unwrap()
            .push((dir, plan.repair.is_some()));
        Ok(())
    }
    fn stop(&mut self, dir: Direction) {
        self.0.running.lock().unwrap()[slot(dir)] = false;
    }
    fn running(&self, dir: Direction) -> bool {
        self.0.running.lock().unwrap()[slot(dir)]
    }
    fn ended(&self) -> bool {
        false
    }
    fn speaking(&self, _dir: Direction) -> bool {
        false
    }
    fn close(&mut self) {
        *self.0.running.lock().unwrap() = [false; 2];
    }
    fn replay(
        &mut self,
        dir: Direction,
        text: &str,
        lang: &str,
        token: ReplayToken,
    ) -> Result<(), String> {
        self.0
            .replays
            .lock()
            .unwrap()
            .push((dir, text.into(), lang.into(), token));
        Ok(())
    }
    fn echo_guard(&self) -> Option<Arc<EchoGuard>> {
        self.0.guard.lock().unwrap().clone()
    }
}

struct Rig {
    live: Live,
    lines: Lines,
    runs: Runs,
    updates: Arc<Mutex<Vec<Update>>>,
    now: Arc<Mutex<f64>>,
}

impl Rig {
    fn advance(&self, s: f64) {
        *self.now.lock().unwrap() += s;
        self.lines.tick();
    }

    /// One whole sentence: its original, its translation, the end of the speaker's turn.
    fn say(&self, dir: Direction, src: &str, dst: &str) {
        self.runs.send(dir, Event::Src(src.into()));
        self.runs.send(dir, Event::Dst(dst.into()));
        self.runs.send(dir, Event::Endpoint);
    }

    fn config(&self, dir: Direction, src: &str, dst: &str) {
        self.runs.send(
            dir,
            Event::Config(Box::new(Config {
                src: src.into(),
                dst: dst.into(),
                translate: true,
                capture: "system".into(),
                device: None,
                finalize_pause: 0.0,
                ptt: false,
                terms: None,
                translation_terms: None,
            })),
        );
    }

    fn started(&self, dir: Direction) {
        self.runs.send(dir, Event::Started(String::new()));
    }

    /// The last row's id.
    fn last_id(&self) -> u64 {
        self.lines.view().rows.last().expect("a row").id
    }
}

fn settings() -> Settings {
    let mut cfg = Settings::default();
    cfg.listen.src = "en".into();
    cfg.listen.dst = "vi".into();
    cfg.speak.enabled = true;
    cfg.speak.mode = "always".into();
    cfg.speak.voice_out = "CABLE Input".into();
    cfg.speak.src = "vi".into();
    cfg.speak.dst = "en".into();
    cfg
}

fn no_ai() -> Ai {
    Ai {
        env: Arc::new(|_| None),
        clock: Arc::new(FixedClock),
        proxies: Proxies::default(),
    }
}

/// The providers all at the fake, OpenRouter's key set, usage written beside the test.
fn fake_ai(fake: &Fake, usage: &UsageFile) -> Ai {
    let mut vars: HashMap<String, OsString> = HashMap::new();
    vars.insert("OPENROUTER_API_KEY".into(), "fictional".into());
    vars.insert("MT_USAGE_PATH".into(), usage.path().into());
    for b in [
        "ANTHROPIC_BASE_URL",
        "OPENAI_BASE_URL",
        "GEMINI_BASE_URL",
        "DEEPSEEK_BASE_URL",
        "OPENROUTER_BASE_URL",
    ] {
        vars.insert(b.into(), fake.url.clone().into());
    }
    Ai {
        env: Arc::new(move |name: &str| vars.get(name).cloned()),
        clock: Arc::new(FixedClock),
        proxies: Proxies::default(),
    }
}

fn rig_with(cfg: Settings, ai: Ai) -> Rig {
    let runs = Runs::default();
    let now = Arc::new(Mutex::new(0.0_f64));
    let at = now.clone();
    let cell: Arc<OnceLock<Lines>> = Arc::default();
    let fed = cell.clone();
    let live = Live::new(
        Deps {
            mode: "replay",
            audio: Arc::new(FakeAudio::new(Devices {
                mic: vec!["Micro (Fictional Audio)".into()],
                loopback: vec!["Loa (Fictional Audio) [Loopback]".into()],
                out: vec![
                    "Loa (Fictional Audio)".into(),
                    "CABLE Input (VB-Audio Virtual Cable)".into(),
                ],
            })),
            runner: Box::new(FakeRunner(runs.clone())),
            ops: None,
            own: Arc::default(),
            key: Arc::new(|| Some("fictional-key".into())),
            key_down: Arc::new(|_| false),
            clock: Arc::new(move || *at.lock().unwrap()),
            settings: cfg,
        },
        Arc::new(move |dir, event| {
            if let Some(lines) = fed.get() {
                lines.feed(dir, &event);
            }
        }),
        Arc::new(|_| {}),
    );
    live.set_ai(ai.clone());
    let updates: Arc<Mutex<Vec<Update>>> = Arc::default();
    let seen = updates.clone();
    let at = now.clone();
    let lines = Lines::new(
        live.clone(),
        Arc::new(move || *at.lock().unwrap()),
        ai,
        Arc::new(move |u| seen.lock().unwrap().push(u)),
    );
    cell.get_or_init(|| lines.clone());
    Rig {
        live,
        lines,
        runs,
        updates,
        now,
    }
}

fn rig() -> Rig {
    rig_with(settings(), no_ai())
}

/// A run with both directions started and their languages told.
fn running(r: &Rig, listen: (&str, &str)) {
    r.live.start().unwrap();
    r.started(LISTEN);
    r.started(SPEAK);
    r.config(LISTEN, listen.0, listen.1);
    r.config(SPEAK, "vi", "en");
}

// ---- AC-001, AC-002, AC-003: rows

#[test]
fn sentences_of_both_directions_become_rows() {
    let r = rig();
    running(&r, ("en", "vi"));
    r.runs.send(LISTEN, Event::Speaker("2".into()));
    r.say(LISTEN, "We ship on Friday.", "Thứ Sáu mình phát hành.");
    r.say(SPEAK, "Tôi đồng ý.", "I agree.");
    // your own sentences wait for the echo check
    r.advance(3.0);
    let view = r.lines.view();
    assert_eq!(view.rows.len(), 2, "{:?}", view.rows);
    let (a, b) = (&view.rows[0], &view.rows[1]);
    assert_eq!(a.direction, LISTEN);
    assert_eq!(a.speaker.as_deref(), Some("2"));
    assert_eq!(
        (a.src.as_str(), a.dst.as_str()),
        ("We ship on Friday.", "Thứ Sáu mình phát hành.")
    );
    assert_eq!((a.src_lang.as_str(), a.dst_lang.as_str()), ("en", "vi"));
    assert_eq!(b.direction, SPEAK);
    assert_eq!(
        (b.src.as_str(), b.dst.as_str()),
        ("Tôi đồng ý.", "I agree.")
    );
    assert!(b.id > a.id);
    let rows: Vec<(u64, u64)> = r
        .updates
        .lock()
        .unwrap()
        .iter()
        .filter_map(|u| match u {
            Update::Row { seq, row } => Some((*seq, row.id)),
            Update::Live { .. } => None,
        })
        .collect();
    assert_eq!(rows.iter().map(|x| x.1).collect::<Vec<_>>(), [a.id, b.id]);
    let seqs: Vec<u64> = r.updates.lock().unwrap().iter().map(Update::seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert_eq!(view.seq, *seqs.last().unwrap());
    r.live.shutdown();
}

#[test]
fn an_echo_of_the_meeting_is_not_a_row() {
    let r = rig();
    let guard = Arc::new(EchoGuard::new(Params::default()));
    *r.runs.guard.lock().unwrap() = Some(guard.clone());
    running(&r, ("en", "vi"));
    guard.heard("We ship the new build on Friday morning.", 0.0, None);
    r.say(
        SPEAK,
        "We ship the new build on Friday morning.",
        "We ship the new build on Friday morning.",
    );
    r.advance(3.0);
    assert!(r.lines.view().rows.is_empty(), "{:?}", r.lines.view().rows);
    r.live.shutdown();
}

#[test]
fn the_line_being_said_is_sent_then_cleared() {
    let r = rig();
    running(&r, ("en", "vi"));
    r.runs.send(LISTEN, Event::SrcPartial("We ship".into()));
    let view = r.lines.view();
    assert_eq!(view.live.len(), 1, "{:?}", view.live);
    assert_eq!(view.live[0].src, "We ship");
    // Soniox's words turn final: the unstable tail is empty again
    r.runs.send(LISTEN, Event::SrcPartial(String::new()));
    r.say(LISTEN, "We ship on Friday.", "Thứ Sáu mình phát hành.");
    assert!(r.lines.view().live.is_empty());
    let last_live = r
        .updates
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|u| match u {
            Update::Live { line, .. } => Some(line.clone()),
            Update::Row { .. } => None,
        })
        .expect("a live update");
    assert!(
        last_live.src.is_empty() && last_live.dst.is_empty(),
        "{last_live:?}"
    );
    r.live.shutdown();
}

#[test]
fn only_the_500_newest_are_kept() {
    let r = rig();
    running(&r, ("en", "vi"));
    for i in 1..=MAX_ENTRIES + 5 {
        r.say(LISTEN, &format!("Line {i}."), &format!("Dòng {i}."));
    }
    let rows = r.lines.view().rows;
    assert_eq!(MAX_ENTRIES, 500);
    assert_eq!(rows.len(), 500);
    assert_eq!(rows[0].src, "Line 6.");
    assert_eq!(rows[499].src, "Line 505.");
    r.live.shutdown();
}

#[test]
fn a_rows_languages_come_from_its_directions_start() {
    // the real engine sends no `config`: the languages are the direction's as it starts (`app.py` `_start_dir`)
    let mut cfg = settings();
    cfg.listen.translate = false;
    let r = rig_with(cfg, no_ai());
    r.live.start().unwrap();
    r.started(LISTEN);
    r.started(SPEAK);
    r.say(LISTEN, "We ship on Friday.", "");
    r.say(SPEAK, "Mình giao thứ Sáu.", "We ship on Friday.");
    r.advance(3.0);
    let rows = r.lines.view().rows;
    let langs: Vec<(&str, &str)> = rows
        .iter()
        .map(|e| (e.src_lang.as_str(), e.dst_lang.as_str()))
        .collect();
    assert_eq!(langs, [("en", "orig"), ("vi", "en")]);
    r.live.shutdown();
}

#[test]
fn a_language_switch_keeps_an_untranslated_direction_untranslated() {
    let mut cfg = settings();
    cfg.listen.translate = false;
    let r = rig_with(cfg, no_ai());
    r.live.start().unwrap();
    r.started(LISTEN);
    r.runs.send(LISTEN, Event::Target("ja".into(), "en".into()));
    r.say(LISTEN, "金曜日に出荷します。", "");
    let row = &r.lines.view().rows[0];
    assert_eq!(
        (row.src_lang.as_str(), row.dst_lang.as_str()),
        ("ja", "orig")
    );
    r.live.shutdown();
}

#[test]
fn a_speakers_measured_voice_names_the_rows() {
    let r = rig();
    running(&r, ("en", "vi"));
    r.runs.send(LISTEN, Event::Speaker("2".into()));
    r.runs.send(
        LISTEN,
        Event::Pitch(Pitch {
            speaker: "2".into(),
            hz: Some(210),
            frames: 64,
            gender: Some("f".into()),
            voice: None,
        }),
    );
    r.say(LISTEN, "We ship on Friday.", "Thứ Sáu mình phát hành.");
    assert_eq!(r.lines.view().rows[0].who, "Nữ 2");
    r.live.shutdown();
}

// ---- AC-004: reading a line into the meeting

#[test]
fn a_line_already_in_the_language_is_read_without_ai() {
    let r = rig();
    running(&r, ("en", "vi"));
    r.say(LISTEN, "We ship on Friday.", "Thứ Sáu mình phát hành.");
    let id = r.last_id();
    assert_eq!(r.live.status().replay_off, None);
    assert_eq!(r.live.status().replay_lang, "en");
    let sent = r.lines.replay(id).unwrap();
    assert_eq!(sent.text, "We ship on Friday.");
    assert_eq!(
        r.runs.replays(),
        [(
            SPEAK,
            "We ship on Friday.".into(),
            "en".into(),
            ReplayToken(1, id, "en".into())
        )]
    );
    assert_eq!(sent.token, ReplayToken(1, id, "en".into()));
    let again = r.lines.replay(id).unwrap();
    assert_eq!(again.token.0, 2, "each request has its own number");
    r.live.shutdown();
}

#[test]
fn reading_is_refused_with_pythons_reasons() {
    let r = rig();
    r.live.start().unwrap();
    r.started(LISTEN);
    r.config(LISTEN, "en", "vi");
    r.say(LISTEN, "We ship on Friday.", "Thứ Sáu mình phát hành.");
    let id = r.last_id();
    assert_eq!(r.live.status().replay_off.as_deref(), Some(NOT_ON));
    assert_eq!(r.lines.replay(id).unwrap_err(), NOT_ON);

    r.started(SPEAK);
    r.live
        .update(|c| c.speak.mode = "real".into(), false, false);
    let real = "Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch rồi phát vào cuộc họp";
    assert_eq!(r.live.status().replay_off.as_deref(), Some(real));
    assert_eq!(r.lines.replay(id).unwrap_err(), real);

    r.live.update(
        |c| {
            c.speak.mode = "always".into();
            c.speak.voice_out = "none".into();
        },
        false,
        false,
    );
    let nowhere = "Chưa chọn nơi phát giọng dịch (tab Thiết bị), nên chưa phát được vào cuộc họp";
    assert_eq!(r.live.status().replay_off.as_deref(), Some(nowhere));
    assert_eq!(r.lines.replay(id).unwrap_err(), nowhere);

    r.live
        .update(|c| c.speak.voice_out = "CABLE Input".into(), false, false);
    assert_eq!(r.live.status().replay_off, None);
    r.live.stop();
    assert_eq!(r.live.status().replay_off.as_deref(), Some(NOT_ON));
    assert!(r.runs.replays().is_empty());
    r.live.shutdown();
}

// ---- AC-005, AC-007: the AI's translation of a line

fn openai(text: &str) -> Value {
    json!({"status": 200, "json": {"choices": [{"message": {"content": text}}]}})
}

/// A Japanese line (neither its original nor its translation is in English, Speak's language).
fn japanese_line(r: &Rig) -> u64 {
    running(r, ("ja", "vi"));
    r.say(LISTEN, "金曜日に出荷します。", "Thứ Sáu mình giao hàng.");
    r.last_id()
}

fn user_text(request: &Value) -> String {
    request[4]["messages"][1]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn a_line_is_translated_then_read() {
    let fake = Fake::start(vec![openai("We ship on Friday.")]).await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    let id = japanese_line(&r);
    let lines = r.lines.clone();
    let sent = blocking(move || lines.replay(id)).await.unwrap();
    assert_eq!(sent.text, "We ship on Friday.");
    let requests = fake.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        user_text(&requests[0]),
        "ORIGINAL: 金曜日に出荷します。\nREFERENCE (Vietnamese): Thứ Sáu mình giao hàng."
    );
    assert_eq!(
        r.runs.replays(),
        [(
            SPEAK,
            "We ship on Friday.".into(),
            "en".into(),
            ReplayToken(1, id, "en".into())
        )]
    );
    let features: Vec<String> = usage
        .lines()
        .iter()
        .map(|l| l["feature"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(features, ["line_replay"]);
    r.live.shutdown();
}

#[tokio::test(flavor = "current_thread")]
async fn hovering_first_translates_once() {
    let fake = Fake::start(vec![openai("We ship on Friday."), openai("twice")]).await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    let id = japanese_line(&r);
    r.lines.prefetch(id);
    let lines = r.lines.clone();
    let sent = blocking(move || lines.replay(id)).await.unwrap();
    assert_eq!(sent.text, "We ship on Friday.");
    let lines = r.lines.clone();
    blocking(move || lines.replay(id)).await.unwrap();
    assert_eq!(
        fake.requests().len(),
        1,
        "the hover's translation is the click's"
    );
    r.live.shutdown();
}

#[tokio::test(flavor = "current_thread")]
async fn an_ai_error_reads_nothing() {
    let r = rig();
    let id = japanese_line(&r);
    let err = r.lines.replay(id).unwrap_err();
    assert!(err.starts_with("Chưa có khoá AI nào"), "{err}");
    r.live.shutdown();

    let fake = Fake::start(vec![
        json!({"status": 500, "json": {"error": {"message": "fictional outage"}}}),
        openai("We ship on Friday."),
    ])
    .await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    let id = japanese_line(&r);
    let lines = r.lines.clone();
    let err = blocking(move || lines.replay(id)).await.unwrap_err();
    assert!(!err.is_empty());
    assert!(r.runs.replays().is_empty(), "nothing read");
    // a failed translation is not kept: the next click asks again
    let lines = r.lines.clone();
    assert_eq!(
        blocking(move || lines.replay(id)).await.unwrap().text,
        "We ship on Friday."
    );
    r.live.shutdown();
}

#[test]
fn the_replay_never_calls_the_ai() {
    assert!(std::env::var_os("PATH").is_some());
    let ai = ai_for(Mode::Replay);
    for name in [
        "PATH",
        "OPENROUTER_API_KEY",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
    ] {
        assert_eq!(
            (ai.env)(name),
            None,
            "{name}: the replay reads no environment"
        );
    }
    assert_eq!((ai_for(Mode::Real).env)("PATH"), std::env::var_os("PATH"));
}

#[tokio::test(flavor = "current_thread")]
async fn translate_again_shows_the_ai_text() {
    let fake = Fake::start(vec![openai("Thứ Sáu chúng ta giao hàng.")]).await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    let id = japanese_line(&r);
    let lines = r.lines.clone();
    let text = blocking(move || lines.again(id)).await.unwrap();
    assert_eq!(text, "Thứ Sáu chúng ta giao hàng.");
    let requests = fake.requests();
    assert_eq!(user_text(&requests[0]), "ORIGINAL: 金曜日に出荷します。");
    let system = requests[0][4]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Vietnamese"), "{system}");
    assert!(
        r.runs.replays().is_empty(),
        "translating again reads nothing"
    );
    assert!(r.lines.again(999_999).is_err(), "a line no longer kept");
    r.live.shutdown();
}

#[tokio::test(flavor = "current_thread")]
async fn translating_again_asks_the_ai_each_time() {
    let fake = Fake::start(vec![openai("Lần một."), openai("Lần hai.")]).await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    let id = japanese_line(&r);
    let lines = r.lines.clone();
    assert_eq!(blocking(move || lines.again(id)).await.unwrap(), "Lần một.");
    let lines = r.lines.clone();
    assert_eq!(blocking(move || lines.again(id)).await.unwrap(), "Lần hai.");
    assert_eq!(fake.requests().len(), 2);
    r.live.shutdown();
}

// ---- AC-006: the replay engine answers every request

type Heard = Arc<Mutex<Vec<(Direction, Event)>>>;

fn replay_events(speed: f64) -> (ReplayRunner, Heard) {
    let mut runner = ReplayRunner::new(Options {
        mode: Mode::Replay,
        speed,
        listen: None,
        speak: None,
        log_dir: None,
        first_run: false,
    });
    let seen: Arc<Mutex<Vec<(Direction, Event)>>> = Arc::default();
    let into = seen.clone();
    runner
        .open(
            None,
            Arc::new(move |d, e| into.lock().unwrap().push((d, e))),
        )
        .unwrap();
    (runner, seen)
}

fn answers(seen: &Mutex<Vec<(Direction, Event)>>) -> Vec<Replayed> {
    seen.lock()
        .unwrap()
        .iter()
        .filter_map(|(_, e)| match e {
            Event::Replayed(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn wait_answers(seen: &Mutex<Vec<(Direction, Event)>>, n: usize) -> Vec<Replayed> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let got = answers(seen);
        if got.len() >= n || Instant::now() > until {
            return got;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_replay_engine_answers_every_request() {
    // read while Speak runs
    let (mut runner, seen) = replay_events(20.0);
    runner
        .start(SPEAK, Plan::new("vi", "en", "mic", None, "CABLE Input"))
        .unwrap();
    let token = ReplayToken(1, 7, "en".into());
    runner
        .replay(SPEAK, "We ship on Friday.", "en", token.clone())
        .unwrap();
    let got = wait_answers(&seen, 1);
    assert_eq!(
        got,
        [Replayed::Read {
            token,
            text: "We ship on Friday.".into(),
            lang: "en".into()
        }]
    );

    // stopped while reading: still answered, once
    let token = ReplayToken(2, 8, "en".into());
    runner
        .replay(
            SPEAK,
            "A longer sentence read into the meeting.",
            "en",
            token.clone(),
        )
        .unwrap();
    runner.stop(SPEAK);
    runner.close();
    let got = wait_answers(&seen, 2);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(
        matches!(&got[1], Replayed::Read { token: t, .. } if *t == token),
        "{got:?}"
    );

    // asked while Speak does not run: answered with why
    let (mut runner, seen) = replay_events(20.0);
    let token = ReplayToken(3, 9, "en".into());
    runner.replay(SPEAK, "Hi.", "en", token.clone()).unwrap();
    let got = wait_answers(&seen, 1);
    assert!(
        matches!(&got[..], [Replayed::Failed { token: t, .. }] if *t == token),
        "{got:?}"
    );
    runner.close();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(answers(&seen).len(), 1, "answered exactly once");
}

// ---- AC-008: the mishear repair follows its switch

#[test]
fn mishear_repair_follows_the_switch() {
    let mut cfg = settings();
    cfg.mishear_ai = true;
    let r = rig_with(cfg, no_ai());
    r.live.start().unwrap();
    assert_eq!(
        *r.runs.plans.lock().unwrap(),
        [(LISTEN, true), (SPEAK, true)]
    );
    r.live.stop();
    r.runs.plans.lock().unwrap().clear();
    r.live.update(|c| c.mishear_ai = false, false, false);
    r.live.start().unwrap();
    assert_eq!(
        *r.runs.plans.lock().unwrap(),
        [(LISTEN, false), (SPEAK, false)]
    );
    r.live.shutdown();
}

// ---- AC-009: the window, its capability and its commands

fn here(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn json_file(rel: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(here(rel)).unwrap()).unwrap()
}

#[test]
fn the_window_its_capability_and_commands() {
    let conf = json_file("tauri.conf.json");
    let window = conf["app"]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["label"] == "transcript")
        .expect("a transcript window");
    assert_eq!(window["create"], false);
    assert_eq!(window["url"], "index.html?window=transcript");
    assert_eq!(
        (window["width"].as_f64(), window["height"].as_f64()),
        (Some(960.0), Some(640.0))
    );
    assert_eq!(
        (window["minWidth"].as_f64(), window["minHeight"].as_f64()),
        (Some(560.0), Some(400.0))
    );
    assert_eq!(window["alwaysOnTop"], true);
    assert_eq!(window["title"], "Bản ghi trực tiếp");

    let cap = json_file("capabilities/transcript.json");
    assert_eq!(cap["windows"], json!(["transcript"]));
    let mut perms: Vec<&str> = cap["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    perms.sort_unstable();
    assert_eq!(
        perms,
        [
            "allow-session-config",
            "allow-session-start",
            "allow-session-status",
            "allow-transcript-again",
            "allow-transcript-pin",
            "allow-transcript-prefetch",
            "allow-transcript-replay",
            "allow-transcript-view",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
        ]
    );
    for opener in ["capabilities/default.json", "capabilities/compact.json"] {
        let cap = json_file(opener);
        assert!(
            cap["permissions"]
                .as_array()
                .unwrap()
                .contains(&json!("allow-transcript-open")),
            "{opener} opens the window"
        );
    }
    let build = std::fs::read_to_string(here("build.rs")).unwrap();
    for cmd in [
        "transcript_open",
        "transcript_view",
        "transcript_replay",
        "transcript_prefetch",
        "transcript_again",
        "transcript_pin",
    ] {
        assert!(
            build.contains(&format!("\"{cmd}\"")),
            "{cmd} not declared in build.rs"
        );
    }
}

// ---- U7 AC-005: a line of the notes read into the meeting

fn speak_running(r: &Rig) {
    r.live.start().unwrap();
    r.started(LISTEN);
    r.started(SPEAK);
}

#[tokio::test(flavor = "current_thread")]
async fn a_note_line_is_translated_then_read() {
    let fake = Fake::start(vec![
        openai("Ask Morgan about the sprint."),
        openai("Set the release date."),
    ])
    .await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    speak_running(&r);
    let lines = r.lines.clone();
    let sent = blocking(move || lines.replay_note("  - Hỏi Morgan về sprint  "))
        .await
        .unwrap();
    assert_eq!(sent.text, "Ask Morgan about the sprint.");
    let ReplayToken(n, id, lang) = sent.token.clone();
    assert_eq!((n, lang.as_str()), (1, "en"));
    assert!(id >= NOTE_BASE, "a note's id: {id}");
    let requests = fake.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        user_text(&requests[0]),
        "ORIGINAL: Hỏi Morgan về sprint",
        "no list marker, no reference"
    );
    assert_eq!(
        r.runs.replays(),
        [(
            SPEAK,
            "Ask Morgan about the sprint.".into(),
            "en".into(),
            sent.token
        )]
    );
    // the same line again: the same id, its translation kept
    let lines = r.lines.clone();
    let again = blocking(move || lines.replay_note("- Hỏi Morgan về sprint"))
        .await
        .unwrap();
    assert_eq!(again.token, ReplayToken(2, id, "en".into()));
    assert_eq!(fake.requests().len(), 1);
    // another line, another id; a number list marker goes too
    let lines = r.lines.clone();
    let other = blocking(move || lines.replay_note("2) Chốt ngày phát hành"))
        .await
        .unwrap();
    assert_eq!(other.token.0, 3);
    assert!(other.token.1 >= NOTE_BASE && other.token.1 != id);
    assert_eq!(
        user_text(&fake.requests()[1]),
        "ORIGINAL: Chốt ngày phát hành"
    );
    r.live.shutdown();
}

#[tokio::test(flavor = "current_thread")]
async fn hovering_a_note_line_first_translates_once() {
    let fake = Fake::start(vec![openai("Ask Morgan."), openai("twice")]).await;
    let usage = UsageFile::new();
    let r = rig_with(settings(), fake_ai(&fake, &usage));
    speak_running(&r);
    r.lines.prefetch_note("- Hỏi Morgan");
    let lines = r.lines.clone();
    let sent = blocking(move || lines.replay_note("- Hỏi Morgan"))
        .await
        .unwrap();
    assert_eq!(sent.text, "Ask Morgan.");
    assert_eq!(fake.requests().len(), 1);
    r.live.shutdown();
}

#[test]
fn a_note_line_is_refused_with_pythons_reasons() {
    let r = rig();
    r.live.start().unwrap();
    r.started(LISTEN);
    assert_eq!(r.lines.replay_note("- Hỏi Morgan").unwrap_err(), NOT_ON);
    r.lines.prefetch_note("- Hỏi Morgan");
    r.started(SPEAK);
    // the AI fails (no key): nothing read
    let err = r.lines.replay_note("- Hỏi Morgan").unwrap_err();
    assert!(err.starts_with("Chưa có khoá AI nào"), "{err}");
    assert!(r.lines.replay_note("   ").is_err(), "an empty line");
    assert!(r.runs.replays().is_empty());
    r.live.shutdown();
}
