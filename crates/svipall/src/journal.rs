//! Every call the server answers goes into the journal (`~/.svipall/journal.db`), whichever door
//! it came in by: MCP (`call_tool`), REST (the `/v1` router) or the CLI (`run`).
//!
//! The record is built from what the caller actually received, after the MCP surface slimmed it
//! and the token budget cut it, so the journal never claims a caller saw more than it did. The
//! write happens on a thread of its own, off the request: a slow disk costs the journal a row late,
//! never the caller a reply late. The one-shot CLI writes before it exits instead, because its
//! process would end before a thread got to it.

use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use svipall_core::config::Config;
use svipall_journal::{Attempt, Call, Entry, Journal, Retention};

/// Who made a call, as far as the server can tell.
#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub entry: Entry,
    pub client: Option<String>,
    pub client_version: Option<String>,
    pub model: Option<String>,
}

/// A response bigger than this is kept as content, compressed, rather than as the row's JSON.
const RESULT_INLINE_MAX: usize = 64 * 1024;

/// Builds the record of one call. Pure, so what is recorded is tested without a database.
pub fn build_call(
    origin: &Origin,
    tool: &str,
    args: &Value,
    outcome: Result<&Value, &str>,
    duration_ms: u64,
    at_ms: i64,
) -> Call {
    let mut call = Call {
        at_ms,
        entry: origin.entry,
        client: origin.client.clone(),
        client_version: origin.client_version.clone(),
        model: origin.model.clone(),
        session: Some(format!("pid {}", std::process::id())),
        tool: tool.to_string(),
        target: target_of(args),
        duration_ms,
        args: Some(args.clone()),
        ..Call::default()
    };
    let value = match outcome {
        Ok(v) => v,
        Err(e) => {
            call.error = Some(e.to_string());
            return call;
        }
    };
    let s = |k: &str| value.get(k).and_then(Value::as_str).map(str::to_string);
    call.blocked_reason = s("blocked_reason");
    call.error = s("error");
    call.ok = call.blocked_reason.is_none() && call.error.is_none();
    call.note = s("note");
    call.tier_used = s("tier_used");
    call.exit = s("exit");
    call.status = value
        .get("status")
        .and_then(Value::as_u64)
        .map(|n| n as u16);
    call.quality = match value.get("quality") {
        Some(Value::String(q)) => Some(q.clone()),
        Some(Value::Object(o)) => o.get("verdict").and_then(Value::as_str).map(str::to_string),
        _ => None,
    };
    call.from_cache = value
        .get("from_cache")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    call.truncated = value.get("cursor").is_some_and(|c| !c.is_null())
        || value
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    call.out_file = s("out_file");
    if let Some(url) = s("final_url").or_else(|| s("url")) {
        if call.target.is_empty() || !call.target.contains("://") {
            call.target = url;
        }
    }
    call.attempts = value
        .get("attempts")
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(Value::as_str)
                .map(Attempt::parse)
                .collect()
        })
        .unwrap_or_default();
    let mut rest = value.clone();
    if let Some(Value::String(text)) = rest.as_object_mut().and_then(|o| o.remove("content")) {
        call.delivered_chars = Some(text.chars().count() as u64);
        call.content = Some(text);
    }
    let rest_text = rest.to_string();
    if rest_text.len() > RESULT_INLINE_MAX && call.content.is_none() {
        call.content = Some(rest_text);
        call.result = None;
    } else {
        call.result = Some(rest);
    }
    call
}

/// The one line a call was about: its URL, its query, or its first URL and how many more.
fn target_of(args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    if let Some(url) = s("url") {
        return url;
    }
    if let Some(urls) = args.get("urls").and_then(Value::as_array) {
        let first = urls.first().and_then(Value::as_str).unwrap_or_default();
        return match urls.len() {
            0 | 1 => first.to_string(),
            n => format!("{first} (+{} more)", n - 1),
        };
    }
    s("query")
        .or_else(|| s("q"))
        .or_else(|| s("session_id"))
        .unwrap_or_default()
}

/// How much the journal keeps, from the configuration.
pub fn retention(cfg: &Config, now_ms: i64) -> Retention {
    Retention {
        max_age_ms: Some(i64::from(cfg.journal_days.max(1)) * 86_400_000),
        max_content_bytes: Some(cfg.journal_content_mb.saturating_mul(1024 * 1024)),
        now_ms,
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

pub fn open() -> Option<Journal> {
    Journal::open(&svipall_core::config::home_dir().join(svipall_journal::FILE_NAME)).ok()
}

static WRITER: OnceLock<Option<mpsc::Sender<Call>>> = OnceLock::new();

/// Appends a call from a long-lived server, on the journal's own thread.
pub fn record(cfg: &Config, call: Call) {
    if !cfg.journal {
        return;
    }
    let keep = (cfg.journal_days, cfg.journal_content_mb);
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Call>();
        std::thread::Builder::new()
            .name("svipall-journal".into())
            .spawn(move || {
                let Some(journal) = open() else { return };
                let mut cfg = Config::default();
                (cfg.journal_days, cfg.journal_content_mb) = keep;
                let mut last_prune = Instant::now() - Duration::from_secs(3600);
                for call in rx {
                    let _ = journal.append(&call);
                    if last_prune.elapsed() >= Duration::from_secs(3600) {
                        let _ = journal.prune(&retention(&cfg, now_ms()));
                        last_prune = Instant::now();
                    }
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = writer {
        let _ = tx.send(call);
    }
}

/// Appends a call before returning, for the CLI, whose process ends right after.
pub fn record_now(cfg: &Config, call: &Call) {
    if !cfg.journal {
        return;
    }
    if let Some(journal) = open() {
        let _ = journal.append(call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mcp() -> Origin {
        Origin {
            entry: Entry::Mcp,
            client: Some("claude-code".into()),
            client_version: Some("2.1.0".into()),
            model: None,
        }
    }

    #[test]
    fn a_fetch_is_recorded_as_the_caller_received_it() {
        let value = json!({
            "url": "https://example.com/a", "final_url": "https://example.com/a", "status": 200,
            "tier_used": "stealth", "quality": "full", "exit": "home",
            "attempts": ["http: 403 (380ms) -> cloudflare challenge", "stealth: 200 (4300ms) OK"],
            "content": "# Page\n\nText", "cursor": "c2",
        });
        let call = build_call(
            &mcp(),
            "web_fetch",
            &json!({"url": "https://example.com/a"}),
            Ok(&value),
            4700,
            1,
        );
        assert!(call.ok);
        assert_eq!(call.tier_used.as_deref(), Some("stealth"));
        assert_eq!(call.exit.as_deref(), Some("home"));
        assert_eq!(call.attempts.len(), 2);
        assert!(!call.attempts[0].ok && call.attempts[1].ok);
        assert_eq!(call.content.as_deref(), Some("# Page\n\nText"));
        assert_eq!(call.delivered_chars, Some(12));
        assert!(call.truncated, "a cursor means the caller got part of it");
        assert!(
            call.result.as_ref().unwrap().get("content").is_none(),
            "content is kept apart"
        );
        assert_eq!(call.client_version.as_deref(), Some("2.1.0"));
    }

    #[test]
    fn a_wall_is_recorded_as_a_refusal_with_its_reason() {
        let value = json!({"url": "https://x.example", "status": 403, "blocked_reason": "login",
            "note": "a person can sign in", "attempts": ["http: 302 (520ms) -> login"]});
        let call = build_call(
            &mcp(),
            "web_fetch",
            &json!({"url": "https://x.example"}),
            Ok(&value),
            520,
            1,
        );
        assert!(!call.ok);
        assert_eq!(call.blocked_reason.as_deref(), Some("login"));
        assert_eq!(call.note.as_deref(), Some("a person can sign in"));
    }

    #[test]
    fn a_call_that_failed_before_answering_keeps_its_error() {
        let call = build_call(
            &mcp(),
            "web_fetch",
            &json!({"url": "https://x.example"}),
            Err("refused by policy"),
            3,
            1,
        );
        assert!(!call.ok);
        assert_eq!(call.error.as_deref(), Some("refused by policy"));
        assert_eq!(call.target, "https://x.example");
    }

    #[test]
    fn a_search_is_about_its_query_and_a_batch_about_its_first_url() {
        let call = build_call(
            &mcp(),
            "web_search",
            &json!({"query": "night trains"}),
            Ok(&json!({"results": []})),
            1,
            1,
        );
        assert_eq!(call.target, "night trains");
        let call = build_call(
            &mcp(),
            "web_fetch",
            &json!({"urls": ["https://a.example", "https://b.example"]}),
            Ok(&json!({"count": 2})),
            1,
            1,
        );
        assert_eq!(call.target, "https://a.example (+1 more)");
    }

    #[test]
    fn a_cache_hit_says_so() {
        let value =
            json!({"url": "https://a.example", "status": 200, "from_cache": true, "content": "x"});
        let call = build_call(
            &mcp(),
            "web_fetch",
            &json!({"url": "https://a.example"}),
            Ok(&value),
            1,
            1,
        );
        assert!(call.from_cache);
    }
}
