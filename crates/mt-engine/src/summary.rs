//! Meeting minutes from a transcript, written by Claude or another provider (`mt/summary.py`). Claude's call is
//! streamed with the server-side fallback to another model.

use mt_core::text::strip;

use crate::ApiKey;
use crate::llm::{self, ApiError, Ctx, Error, Kind};

/// Claude's model when none is chosen.
pub const MODEL: &str = "claude-opus-5-5";

pub const SYSTEM: &str = "You write meeting minutes from a machine-translated meeting transcript.\nEach entry has the original \
    speech and its translation; \"Tôi\" is the user. The other participants are \"Người 1\", \"Người 2\"... \
    (told apart by voice, which can be wrong; the numbers may start over when the transcript was restarted) \
    or \"Người khác\" when unknown. Once their voice is measured a participant is labelled \"Nam N\" (a man) \
    or \"Nữ N\" (a woman) instead: \"Người 2\", \"Nam 2\" and \"Nữ 2\" with the same number are ONE person \
    (the label can change mid-meeting), so never count or list them as different people. When the transcript \
    names a participant (a greeting, \"Tung, do you have...\"), you may use that name for the matching speaker \
    number, but say when it is a guess.\nMachine translation and speech recognition make mistakes: when an \
    entry looks garbled, rely on the original-language line, and never invent facts, names, numbers or dates \
    that are not in the transcript.\n\nWrite the minutes in Vietnamese, in Markdown, with these sections:\n## \
    Tóm tắt (3–6 bullet points)\n## Quyết định (only decisions that were clearly made; write \"Không có\" \
    if none)\n## Việc cần làm (a table: Việc | Người phụ trách | Hạn; use \"?\" when the transcript does \
    not say)\n## Câu hỏi còn mở\n## Điểm cần kiểm tra lại (places where the translation may be wrong and \
    the meaning matters)\nKeep it short and factual.";

/// The minutes as Markdown. Without a key, the provider's key variable; without a model, its summary model. The
/// usage feature is the caller's to set.
pub async fn summarize(
    ctx: &Ctx<'_>,
    transcript: &str,
    api_key: Option<&ApiKey>,
    provider: &str,
    model: &str,
) -> Result<String, Error> {
    if strip(transcript).is_empty() {
        return Err(Error::User(
            "Biên bản trống: chưa có câu nào được dịch.".into(),
        ));
    }
    let p = llm::get(provider)?;
    let user = format!("<transcript>\n{transcript}\n</transcript>");
    let api_key = api_key.filter(|k| !k.expose().is_empty());
    let model = if model.is_empty() {
        p.summary_model
    } else {
        model
    };
    if p.kind != Kind::Anthropic {
        let key = match api_key {
            Some(k) => k.clone(),
            None => llm::api_key(provider, ctx.env)?,
        };
        return llm::chat(
            ctx,
            provider,
            SYSTEM,
            &user,
            &key,
            model,
            llm::CHAT_TIMEOUT,
            false,
        )
        .await;
    }
    let msg = llm::anthropic_stream(ctx, SYSTEM, &user, api_key, model)
        .await
        .map_err(|e| match e {
            Error::Anthropic(e) => Error::User(worded(&e)),
            other => other,
        })?;
    if msg.stop_reason.as_deref() == Some("refusal") {
        return Err(Error::User("Claude từ chối tóm tắt nội dung này.".into()));
    }
    let mut text = strip(&msg.text).to_string();
    if text.is_empty() {
        return Err(Error::User("Claude không trả về nội dung.".into()));
    }
    if msg.stop_reason.as_deref() == Some("max_tokens") {
        text += "\n\n_(Bản tóm tắt bị cắt vì quá dài.)_";
    }
    Ok(text)
}

/// [`summarize`] from a thread that is not in an async runtime, counted as `summary` in the usage log; the error as
/// the user reads it.
pub fn summarize_now(
    env: crate::mishear::SharedEnv,
    clock: std::sync::Arc<dyn mt_core::usage::Clock + Send + Sync>,
    proxies: &crate::proxy::Proxies,
    transcript: &str,
    provider: &str,
    model: &str,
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
    let mut call = std::pin::pin!(summarize(&ctx, transcript, None, provider, model));
    // Python's feature is a ContextVar: set only while this call is polled, never held across an await
    runtime
        .block_on(std::future::poll_fn(|cx| {
            let _feature = mt_core::usage::feature("summary");
            call.as_mut().poll(cx)
        }))
        .map_err(|e| match e.message() {
            m if m.is_empty() => e.kind().to_string(),
            m => m,
        })
}

// `summary._anthropic`'s words: a timeout is a connection error to it, unlike `llm.anthropic_error`.
fn worded(e: &ApiError) -> String {
    match e {
        ApiError::Status { code: 401, .. } => {
            "Khoá Anthropic API không hợp lệ (tab Cài đặt).".into()
        }
        ApiError::Status { code: 429, .. } => {
            "Anthropic API đang giới hạn tần suất, thử lại sau ít phút.".into()
        }
        ApiError::Status { code, message } => format!("Anthropic API lỗi {code}: {message}"),
        ApiError::Timeout | ApiError::Connection => {
            "Không kết nối được Anthropic API (kiểm tra mạng).".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_model_is_the_providers() {
        assert_eq!(MODEL, llm::get("anthropic").unwrap().summary_model);
    }

    #[test]
    fn a_timeout_is_worded_as_a_lost_connection() {
        assert_eq!(
            worded(&ApiError::Timeout),
            "Không kết nối được Anthropic API (kiểm tra mạng)."
        );
    }
}
