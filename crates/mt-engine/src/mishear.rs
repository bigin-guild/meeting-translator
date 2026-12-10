//! Speech misheard as the target language, translated again by the AI (`mt/mishear.py`), with the app's glue around
//! it: the repair `soniox::Repair` calls (`app._mishear_fix`) and the record kept on disk when asked
//! (`app._mishear_save`).
//!
//! The provider is the fastest one with an API key (`FAST_ORDER`); `soniox::Repair` stops waiting after
//! `soniox::MISHEAR_TIMEOUT_S` and keeps Soniox's own translation.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mt_core::events::{Direction, Mishear};
use mt_core::pricing::LocalTime;
use mt_core::text::{is_space, strip};
use mt_core::usage::{self, Clock};

use crate::llm::{self, Ctx, Error};
use crate::proxy::Proxies;
use crate::session::record::write_wav;
use crate::soniox::{RepairError, RepairFn, RepairRequest};

/// The HTTP request's limit: the repair stops waiting at 2 s, this ends the call soon after.
pub const TIMEOUT: Duration = Duration::from_millis(2500);

/// (provider, model): the first with a key is used.
pub static FAST_ORDER: [(&str, &str); 5] = [
    ("openai", "gpt-5.6-luna"),
    ("openrouter", "openai/gpt-5.6-luna"),
    ("gemini", "gemini-3.5-flash-lite"),
    ("anthropic", "claude-haiku-5-5"),
    ("deepseek", "deepseek-flash"),
];

/// Language codes and the names the prompts use.
pub static LANG_EN: [(&str, &str); 10] = [
    ("vi", "Vietnamese"),
    ("en", "English"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("fr", "French"),
    ("de", "German"),
    ("es", "Spanish"),
    ("th", "Thai"),
    ("id", "Indonesian"),
];

pub const SYSTEM: &str = "You translate live meeting speech. Speech recognition wrote down one utterance in two parts. The START \
    was taken for {dst} by mistake: it was really said in {langs}, so it is written in {dst} spelling that \
    only sounds like what was said (e.g. Korean 아침에 메일 written as \"À, chị mê mấy\"). The REST was recognized \
    correctly, and so was the BEFORE that comes first, when there is one.\n\nRebuild what the speaker most \
    likely said from how the START sounds and what the REST says, then translate the whole utterance into \
    {dst}. If the START really is {dst} words that make sense before the REST, keep their meaning. Reply \
    with the {dst} translation only, on one line: never explain, no notes, no quotes, no original text.";

/// An environment the repair can keep: it runs on threads of its own.
pub type SharedEnv = Arc<dyn Fn(&str) -> Option<OsString> + Send + Sync>;

// The language's English name, or the code itself.
pub(crate) fn lang_en(code: &str) -> &str {
    LANG_EN
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(code, |(_, name)| name)
}

// `template.format(**values)` for the `{name}` fields these prompts hold, in one pass.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match values
            .iter()
            .find(|(name, _)| after.starts_with(name) && after[name.len()..].starts_with('}'))
        {
            Some((name, value)) => {
                out.push_str(value);
                rest = &after[name.len() + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// The reply as the translation: its lines and runs of whitespace joined by one space, quotes at its ends dropped.
pub(crate) fn clean(out: &str) -> String {
    out.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(['"', '“', '”'])
        .to_string()
}

// The key is read as `call` reads it, so the provider picked is one `call` can use.
pub(crate) fn first_with_key(
    order: &[(&'static str, &'static str)],
    env: mt_core::settings::Env,
) -> Option<(&'static str, &'static str)> {
    order
        .iter()
        .copied()
        .find(|(provider, _)| llm::api_key(provider, env).is_ok_and(|k| !k.expose().is_empty()))
}

/// (provider, model) of the fastest provider with an API key.
pub fn pick(env: mt_core::settings::Env) -> Option<(&'static str, &'static str)> {
    first_with_key(&FAST_ORDER, env)
}

/// The system and user prompts asking for the whole utterance in `dst`.
pub fn prompt(
    before: &str,
    head: &str,
    rest: &str,
    langs: &[String],
    dst: &str,
) -> (String, String) {
    let mut names: Vec<&str> = Vec::new();
    for code in langs {
        if !code.is_empty() && code != dst {
            let name = lang_en(code);
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if names.is_empty() {
        names.push("another language");
    }
    let system = fill(
        SYSTEM,
        &[("dst", lang_en(dst)), ("langs", &names.join(" or "))],
    );
    let user = format!("START: {}\nREST: {}", strip(head), strip(rest));
    let before = strip(before);
    if before.is_empty() {
        (system, user)
    } else {
        (system, format!("BEFORE: {before}\n{user}"))
    }
}

// `linetrans._call` under `usage.feature(feature)`.
pub(crate) async fn call(
    ctx: &Ctx<'_>,
    feature: &str,
    provider: &str,
    model: &str,
    system: &str,
    user: &str,
    timeout: Duration,
) -> Result<String, Error> {
    let p = llm::get(provider)?;
    let key = llm::api_key(provider, ctx.env)?;
    if key.expose().is_empty() {
        return Err(Error::User(format!("Chưa có khoá {}.", p.name)));
    }
    if p.kind == llm::Kind::Anthropic {
        counted(
            feature,
            llm::anthropic_chat(ctx, system, user, Some(&key), model, timeout),
        )
        .await
    } else {
        counted(
            feature,
            llm::chat(ctx, provider, system, user, &key, model, timeout, true),
        )
        .await
    }
}

// Python's feature is a ContextVar, one per asyncio task; the guard is per thread, so it is set only while this
// call is polled and calls awaited together on one thread keep their own.
async fn counted<T>(feature: &str, call: impl Future<Output = T>) -> T {
    let mut call = std::pin::pin!(call);
    std::future::poll_fn(|cx| {
        let _feature = usage::feature(feature);
        call.as_mut().poll(cx)
    })
    .await
}

/// The translation of the whole utterance by this provider, counted as `mishear` in the usage log.
#[allow(clippy::too_many_arguments)]
pub async fn fix(
    ctx: &Ctx<'_>,
    before: &str,
    head: &str,
    rest: &str,
    langs: &[String],
    dst: &str,
    provider: &str,
    model: &str,
    timeout: Duration,
) -> Result<String, Error> {
    let (system, user) = prompt(before, head, rest, langs, dst);
    let out = call(ctx, "mishear", provider, model, &system, &user, timeout).await?;
    let out = clean(&out);
    if out.is_empty() {
        return Err(Error::User("AI không trả về bản dịch.".into()));
    }
    Ok(out)
}

/// The repair `soniox::Repair` runs (`app._mishear_fix`): the fastest provider with a key translates the sentence.
pub fn repair(
    env: SharedEnv,
    clock: Arc<dyn Clock + Send + Sync>,
    proxies: Proxies,
) -> Arc<RepairFn> {
    Arc::new(move |req: &RepairRequest| {
        let env = |name: &str| env(name);
        let ctx = Ctx {
            env: &env,
            clock: &*clock,
            proxies: &proxies,
        };
        let Some((provider, model)) = pick(ctx.env) else {
            return Err(RepairError::Failed(
                "chưa có khoá AI nào (tab Cài đặt)".into(),
            ));
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| RepairError::Failed(e.to_string()))?;
        runtime
            .block_on(fix(
                &ctx,
                &req.before,
                &req.head,
                &req.rest,
                &req.langs,
                &req.dst,
                provider,
                model,
                TIMEOUT,
            ))
            .map_err(|e| {
                RepairError::Failed(match e.message() {
                    m if m.is_empty() => e.kind().to_string(),
                    m => m,
                })
            })
    })
}

/// A sentence translated again, kept to check by ear (`app._mishear_save`): its audio to
/// `mishear-<direction>-<time>-<ms>.wav` with `save_audio`, a line in `mishear.log` with that or `debug_log`, in
/// `folder`; nothing on disk otherwise. Returns the payload without its audio, naming the file if any, and the note
/// to show when the disk refused.
pub fn save(
    folder: &Path,
    direction: Direction,
    m: &Mishear,
    save_audio: bool,
    debug_log: bool,
    now: &LocalTime,
    millis: u32,
) -> (Mishear, Option<String>) {
    let mut p = m.clone();
    let pcm = p.pcm.take().filter(|_| save_audio).unwrap_or_default();
    if !(save_audio || debug_log) {
        return (p, None);
    }
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let (name, shown) = match direction {
        Direction::Listen => ("listen", "Nghe"),
        Direction::Speak => ("speak", "Nói"),
    };
    let written = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        if !pcm.is_empty() {
            let file = format!("mishear-{name}-{stamp}-{:03}.wav", millis % 1000);
            write_wav(&folder.join(&file), &pcm)?;
            p.audio = Some(file);
        }
        let result = match p.translation.as_deref().filter(|t| !t.is_empty()) {
            Some(t) => t.to_string(),
            None => format!(
                "(giữ bản dịch của Soniox: {})",
                p.error
                    .as_deref()
                    .filter(|e| !e.is_empty())
                    .unwrap_or("AI không trả lời")
            ),
        };
        // a text-mode file: Python writes each newline as the platform's
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        let line = format!(
            "{stamp}  {shown}  Người {}  [{}]  đầu câu “{}” + “{}”  →  {result}  (Soniox: “{}”)  ({} ms)  {}{eol}",
            p.speaker
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("?"),
            p.langs.join(","),
            strip(&p.head),
            strip(&p.rest),
            strip(&p.soniox),
            p.ms,
            p.audio.as_deref().unwrap_or(""),
        );
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join("mishear.log"))?
            .write_all(line.as_bytes())
    })();
    let note = written
        .err()
        .map(|e| format!("Không lưu được câu bị nghe nhầm: {e}"));
    (p, note)
}
