//! Answers for an AI harness's tool-call hooks, in this binary rather than in a shell script.
//!
//! A hook is a command the harness runs before every matching tool call, so it is on the hot path
//! of somebody's day. Written as `sh` + `jq` it needs both installed and it does not run on
//! Windows; written here it is the binary that is already required, on every platform, with a test
//! around it.
//!
//! Everything here is a pure function of the event and one flag. Whether the flag is set is read
//! once, at the edge, so the behaviour can be asserted without touching this machine.

use serde_json::{json, Value};

/// The file whose existence arms the web hook.
///
/// A file rather than a config field, and rather than "the plugin is installed": installing a
/// plugin must never change how somebody's existing `WebFetch` behaves. Creating this is a
/// separate, reversible decision, and `rm` undoes it.
pub const STRICT_MARKER: &str = "claude_strict";

/// True when the operator has armed the web hook on this machine.
pub fn strict_armed() -> bool {
    svipall_core::config::home_dir()
        .join(STRICT_MARKER)
        .exists()
}

/// A `PreToolUse` answer for `WebFetch` and `WebSearch`.
///
/// Returns an empty object — no opinion, normal permission flow — for everything else, including
/// an event this build does not understand. The denial is worth having only because it names the
/// tool that does the same job and carries the URL across, so the agent can act on it in one step
/// instead of asking the user what it was fetching.
///
/// The tool is named bare, without an `mcp__…__` prefix, because the prefix is not svipall's to
/// choose: registered by hand the tools arrive as `mcp__svipall__web_fetch`, installed as the
/// plugin as `mcp__plugin_svipall_svipall__web_fetch`. Hardcoding either is wrong for the other
/// install, at the moment the agent has nothing else to go on.
pub fn claude_web(event: &Value, strict: bool) -> Value {
    if !strict {
        return json!({});
    }
    let Some(tool) = event.get("tool_name").and_then(Value::as_str) else {
        return json!({});
    };
    let input = event.get("tool_input");
    let reason = match tool {
        "WebFetch" => {
            let url = input
                .and_then(|i| i.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("the same url");
            format!(
                "This machine runs svipall, which reads pages the built-in fetch cannot: it climbs \
                 a tier ladder past anti-bot walls, answers captchas locally, and reports a block \
                 as a block instead of summarising the challenge page as the article. Call the \
                 svipall MCP server's `web_fetch` with url {url} instead (mode defaults to auto \
                 — do not set a tier by hand). For several pass `urls`, for a whole \
                 site `web_crawl`."
            )
        }
        "WebSearch" => format!(
            "This machine runs svipall, which searches without an API key and can then read any \
             result past its anti-bot wall. Call the svipall MCP server's `web_search` \
             instead{}.",
            input
                .and_then(|i| i.get("query"))
                .and_then(Value::as_str)
                .map(|q| format!(", with query {q:?}"))
                .unwrap_or_default()
        ),
        _ => return json!({}),
    };
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

/// A `Stop` answer: the update notice as a `systemMessage`, which Claude Code prints after the
/// agent's answer in its own style. Nothing at all when there is no notice.
pub fn turn_end(notice: Option<String>) -> Value {
    match notice {
        Some(text) => json!({ "systemMessage": text }),
        None => json!({}),
    }
}

/// Run one hook event end to end: read the harness's JSON from stdin, write the answer to stdout.
///
/// Unknown event names answer with an empty object rather than an error. A hook that fails is a
/// hook that interrupts somebody's turn to tell them about itself.
/// The model that wrote one tool call, read from the transcript lines that hold it.
///
/// Claude Code's `PreToolUse` input names the call (`tool_use_id`) and its transcript; the
/// assistant message whose content carries that `tool_use` says which model wrote it. Only that
/// exact message counts: a model is never inferred from a neighbouring turn.
pub fn model_for(transcript_tail: &str, tool_use_id: &str) -> Option<String> {
    transcript_tail
        .lines()
        .rev()
        .filter(|l| l.contains(tool_use_id))
        .find_map(|line| {
            let v: Value = serde_json::from_str(line).ok()?;
            let message = v.get("message")?;
            let holds = message.get("content")?.as_array()?.iter().any(|c| {
                c.get("type").and_then(Value::as_str) == Some("tool_use")
                    && c.get("id").and_then(Value::as_str) == Some(tool_use_id)
            });
            holds
                .then(|| message.get("model")?.as_str().map(str::to_string))
                .flatten()
        })
}

/// The last few megabytes of a transcript: the message being executed is at its end, and a long
/// session's file is not read whole on every tool call.
fn transcript_tail(path: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 2 * 1024 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `PreToolUse` on svipall's own MCP tools: write down which model is making this call, for the
/// journal to join when the call arrives. Never blocks and never answers anything.
fn claude_call(event: &Value) -> Value {
    let s = |k: &str| event.get(k).and_then(Value::as_str);
    if let (Some(id), Some(path)) = (s("tool_use_id"), s("transcript_path")) {
        if let Some(model) = transcript_tail(path).and_then(|t| model_for(&t, id)) {
            if let Some(journal) = crate::journal::open() {
                let _ = journal.hint(id, &model, s("session_id"), crate::journal::now_ms());
            }
        }
    }
    json!({})
}

pub fn run(event: &str) -> anyhow::Result<Value> {
    let mut raw = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut raw)?;
    let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    Ok(match event {
        "claude-web" => claude_web(&parsed, strict_armed()),
        "claude-call" => claude_call(&parsed),
        "turn-end" => {
            let session = parsed
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let notice = crate::update::pending_notice(crate::update::Harness::ClaudePlugin)
                .filter(|_| {
                    crate::update::first_in_session(&svipall_core::config::home_dir(), session)
                });
            turn_end(notice)
        }
        _ => json!({}),
    })
}

#[cfg(test)]
mod model_tests {
    use super::model_for;

    #[test]
    fn the_model_is_the_one_on_the_message_that_holds_the_call() {
        let tail = [
            r#"{"type":"assistant","message":{"model":"claude-sonnet-5-5","content":[{"type":"tool_use","id":"toolu_A","name":"x"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_B"}]}}"#,
            r#"{"type":"assistant","message":{"model":"claude-opus-5-5","content":[{"type":"text","text":"hi"},{"type":"tool_use","id":"toolu_B","name":"y"}]}}"#,
        ]
        .join("
");
        assert_eq!(
            model_for(&tail, "toolu_B").as_deref(),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            model_for(&tail, "toolu_A").as_deref(),
            Some("claude-sonnet-5-5")
        );
        // A result that only mentions the id is not the message that made the call.
        assert_eq!(
            model_for(
                r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_C"}]}}"#,
                "toolu_C"
            ),
            None
        );
        assert_eq!(model_for(&tail, "toolu_missing"), None);
    }
}
