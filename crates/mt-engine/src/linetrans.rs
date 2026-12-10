//! One transcript line translated into one of the Speak direction's languages, to be read into the meeting again
//! (`mt/linetrans.py`).
//!
//! A line that already holds the wanted language is used as it is. Otherwise the AI translates the original, with the
//! line's own translation as a reference only; only the translation terms the line holds are sent.

use std::time::Duration;

use mt_core::settings::Env;
use mt_core::text::{casefold, strip};
use mt_core::transcript::Entry;

use crate::llm::{self, Ctx, Error, Term};
use crate::mishear::{self, FAST_ORDER, clean, fill, first_with_key, lang_en};

pub const TIMEOUT: Duration = Duration::from_secs(8);

/// (provider, model): Claude Haiku first, then the misheard-sentence repair's order.
pub static REPLAY_ORDER: [(&str, &str); 7] = [
    ("anthropic", "claude-haiku-5-5"),
    ("openrouter", "anthropic/claude-haiku-5.5"),
    FAST_ORDER[0],
    FAST_ORDER[1],
    FAST_ORDER[2],
    FAST_ORDER[3],
    FAST_ORDER[4],
];

pub const SYSTEM: &str = "You translate what one speaker said in a live meeting (a sentence or a paragraph) into {dst}. It was \
    written down by speech recognition, so it may lack punctuation or have a misheard word: translate what \
    the speaker most likely meant. Translate the ORIGINAL. A REFERENCE translation into another language \
    may follow, made from the same speech: where the ORIGINAL makes no sense (words written in the wrong \
    language, e.g. Vietnamese-looking syllables in a Korean sentence, because speech recognition took them \
    for another language), follow the REFERENCE's meaning for that part; elsewhere the ORIGINAL decides. \
    Reply with the {dst} translation only, on one line: never explain, no notes, no quotes, no original text.";

/// The line's text already in `lang` (its translation, or an original said in it).
pub fn ready_text<'a>(entry: &'a Entry, lang: &str) -> Option<&'a str> {
    if !entry.dst.is_empty() && entry.dst_lang == lang {
        return Some(&entry.dst);
    }
    if !entry.src.is_empty() && entry.src_lang == lang {
        return Some(&entry.src);
    }
    None
}

/// What to translate: the original, else the translation; for a line whose start was misheard, its translation.
pub fn source_text(entry: &Entry) -> &str {
    let (src, dst) = (strip(&entry.src), strip(&entry.dst));
    if entry.repaired && !dst.is_empty() {
        return dst;
    }
    if src.is_empty() { dst } else { src }
}

/// The line's own translation (language code, text), when the original is what gets translated.
pub fn reference(entry: &Entry) -> Option<(&str, &str)> {
    let (src, dst) = (strip(&entry.src), strip(&entry.dst));
    let lang = entry.dst_lang.as_str();
    (!src.is_empty()
        && !dst.is_empty()
        && dst != src
        && !matches!(lang, "" | "orig")
        && !entry.repaired)
        .then_some((lang, dst))
}

/// The translation terms whose source occurs in the text, case ignored as `str.casefold` ignores it.
pub fn terms_in(text: &str, terms: Option<&[Term]>) -> Vec<Term> {
    let low = casefold(text);
    terms
        .unwrap_or_default()
        .iter()
        .filter(|t| {
            let source = strip(&t.source);
            !source.is_empty() && low.contains(&casefold(source))
        })
        .cloned()
        .collect()
}

/// (provider, model): the first in `order` with an API key.
pub fn pick(
    order: &[(&'static str, &'static str)],
    env: Env,
) -> Option<(&'static str, &'static str)> {
    first_with_key(order, env)
}

/// `text` (the original) translated into `dst`, a language code; `reference` is the line's own translation (language,
/// text). Counted as `line_replay` in the usage log.
pub async fn translate_line(
    ctx: &Ctx<'_>,
    text: &str,
    dst: &str,
    terms: Option<&[Term]>,
    chosen: Option<(&str, &str)>,
    timeout: Duration,
    reference: Option<(&str, &str)>,
) -> Result<String, Error> {
    let Some((provider, model)) = chosen.or_else(|| pick(&REPLAY_ORDER, ctx.env)) else {
        return Err(Error::User(
            "Chưa có khoá AI nào (OpenAI, OpenRouter, Gemini, Anthropic hoặc DeepSeek) để dịch lại câu: nhập ở tab \
             Cài đặt."
                .into(),
        ));
    };
    let found = terms_in(text, terms);
    let system = fill(SYSTEM, &[("dst", lang_en(dst))]) + &llm::glossary(Some(&found));
    let mut user = format!("ORIGINAL: {}", strip(text));
    if let Some((lang, said)) = reference
        && !strip(said).is_empty()
        && lang != dst
    {
        user += &format!("\nREFERENCE ({}): {}", lang_en(lang), strip(said));
    }
    let out = mishear::call(ctx, "line_replay", provider, model, &system, &user, timeout).await?;
    let out = clean(&out);
    if out.is_empty() {
        return Err(Error::User("AI không trả về bản dịch.".into()));
    }
    Ok(out)
}

/// [`translate_line`] waited for on this thread (`app._line_translation`'s worker): the error as the user reads it.
pub fn translate_now(
    env: mishear::SharedEnv,
    clock: std::sync::Arc<dyn mt_core::usage::Clock + Send + Sync>,
    proxies: &crate::proxy::Proxies,
    text: &str,
    dst: &str,
    terms: Option<&[Term]>,
    reference: Option<(&str, &str)>,
) -> Result<String, String> {
    let env = |name: &str| env(name);
    let ctx = Ctx {
        env: &env,
        clock: &*clock,
        proxies,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime
        .block_on(translate_line(
            &ctx, text, dst, terms, None, TIMEOUT, reference,
        ))
        .map_err(|e| match e.message() {
            m if m.is_empty() => e.kind().to_string(),
            m => m,
        })
}
