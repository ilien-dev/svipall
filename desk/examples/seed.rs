//! Fills a scratch journal with varied calls, to try the app without a server writing one.
//!
//! ```sh
//! SVIPALL_HOME=C:/t/desk-home cargo run --manifest-path desk/Cargo.toml --example seed
//! SVIPALL_HOME=C:/t/desk-home cargo run --manifest-path desk/Cargo.toml
//! ```
//!
//! It refuses to run without `SVIPALL_HOME`, so it never writes into the real `~/.svipall`.

use std::path::PathBuf;

use serde_json::json;
use svipall_journal::{Attempt, Call, Entry, Event, Journal};

struct Shape {
    entry: Entry,
    client: Option<&'static str>,
    model: Option<&'static str>,
    tool: &'static str,
    target: &'static str,
    attempts: &'static [&'static str],
    blocked: Option<&'static str>,
    exit: Option<&'static str>,
    protocol: &'static str,
    content: Option<&'static str>,
}

const SHAPES: &[Shape] = &[
    Shape {
        entry: Entry::Mcp,
        client: Some("Claude Code"),
        model: Some("claude-opus-5-5"),
        tool: "web_fetch",
        target: "https://es.wikipedia.org/wiki/Od%C3%ADn",
        attempts: &["http: 200 (412ms) OK"],
        blocked: None,
        exit: None,
        protocol: "h2",
        content: Some(
            "# Odín\n\nOdín es el dios principal de la mitología nórdica.\nEn la Edda recibe muchos nombres; uno de ellos es Svipall, «el cambiante».",
        ),
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("Claude Code"),
        model: Some("claude-opus-5-5"),
        tool: "web_fetch",
        target: "https://www.idealista.com/alquiler-viviendas/madrid/",
        attempts: &[
            "http: 403 (380ms) -> js_challenge",
            "browser: 200 (2100ms) -> fingerprint_wall",
            "retrying on a fresh profile",
            "stealth: 200 (4300ms) OK",
        ],
        blocked: None,
        exit: None,
        protocol: "h2",
        content: Some(
            "# Alquiler de viviendas en Madrid\n\n| Zona | Precio | m² |\n|---|---|---|\n| Chamberí | 1.450 € | 62 |\n| Lavapiés | 1.100 € | 48 |",
        ),
    },
    Shape {
        entry: Entry::Cli,
        client: Some("Codex"),
        model: None,
        tool: "web_search",
        target: "tren nocturno lisboa madrid",
        attempts: &[],
        blocked: None,
        exit: None,
        protocol: "h2",
        content: Some(
            "1. Lusitania Trenhotel: horarios\n2. Tren nocturno Madrid–Lisboa\n3. Viajar en tren a Portugal",
        ),
    },
    Shape {
        entry: Entry::Rest,
        client: Some("local script"),
        model: None,
        tool: "web_crawl",
        target: "https://docs.rs/tokio/latest/tokio/",
        attempts: &["http: 200 (38000ms) OK"],
        blocked: None,
        exit: None,
        protocol: "h2",
        content: Some(
            "docs.rs/tokio/latest/tokio/\ndocs.rs/tokio/latest/tokio/runtime/\ndocs.rs/tokio/latest/tokio/sync/",
        ),
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("Cursor"),
        model: None,
        tool: "web_fetch",
        target: "https://www.ft.com/content/0000",
        attempts: &[
            "http: 200 (290ms) -> paywall",
            "browser: 200 (2700ms) -> paywall",
        ],
        blocked: Some("paywall"),
        exit: None,
        protocol: "h2",
        content: Some("Headline and standfirst only."),
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("Claude Code"),
        model: Some("claude-sonnet-5-5"),
        tool: "web_fetch",
        target: "https://www.linkedin.com/in/someone",
        attempts: &["http: 302 (520ms) -> login"],
        blocked: Some("login"),
        exit: None,
        protocol: "h2",
        content: None,
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("Claude Code"),
        model: Some("claude-opus-5-5"),
        tool: "web_fetch",
        target: "https://www.tiktok.com/@someone/video/1",
        attempts: &[
            "http: 200 (610ms) -> empty",
            "browser: 403 (3400ms) -> fingerprint_wall",
            "stealth: 202 (8200ms) -> hold",
            "real: 200 (9400ms) OK",
        ],
        blocked: None,
        exit: Some("res-2"),
        protocol: "h2",
        content: Some("# @someone · video\n\nDescription and comments loaded."),
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("Claude Code"),
        model: Some("claude-opus-5-5"),
        tool: "web_fetch",
        target: "https://www.zara.com/es/es/",
        attempts: &[
            "http: 403 (410ms) -> js_challenge",
            "browser: 403 (2900ms) -> fingerprint_wall",
            "native:stealth: 403 (5100ms) -> challenge",
            "real: 403 (7700ms) -> origin",
            "warm: 403 (32000ms) -> origin",
        ],
        blocked: Some("origin"),
        exit: Some("res-1"),
        protocol: "h2",
        content: None,
    },
    Shape {
        entry: Entry::Mcp,
        client: Some("opencode"),
        model: None,
        tool: "web_video",
        target: "https://www.youtube.com/watch?v=abc",
        attempts: &["http: 200 (9400ms) OK"],
        blocked: None,
        exit: None,
        protocol: "h3",
        content: Some("[00:00] Today we look at how…\n[00:42] …"),
    },
    Shape {
        entry: Entry::Cli,
        client: Some("terminal"),
        model: None,
        tool: "web_fetch",
        target: "https://api.github.com/repos/illien-dev/svipall/releases/latest",
        attempts: &["http: 200 (188ms) OK"],
        blocked: None,
        exit: None,
        protocol: "h2",
        content: Some("{\n  \"tag_name\": \"v2.6.0\"\n}"),
    },
];

fn main() {
    let Some(home) = std::env::var_os("SVIPALL_HOME").filter(|h| !h.is_empty()) else {
        eprintln!(
            "set SVIPALL_HOME to a scratch directory: this example never writes into ~/.svipall"
        );
        std::process::exit(2);
    };
    let path = PathBuf::from(home).join(svipall_journal::FILE_NAME);
    let journal = Journal::open(&path).expect("journal opens");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let count = 120;
    for i in 0..count {
        let shape = &SHAPES[i % SHAPES.len()];
        let attempts: Vec<Attempt> = shape.attempts.iter().map(|l| Attempt::parse(l)).collect();
        let duration: u64 = attempts.iter().filter_map(|a| a.ms).sum::<u64>().max(150);
        let mut events = vec![
            Event {
                at_ms: 0,
                kind: "entry".into(),
                msg: format!("tools/call {}", shape.tool),
                level: 0,
            },
            Event {
                at_ms: 1,
                kind: "policy".into(),
                msg: "robots.txt allows".into(),
                level: 1,
            },
            Event {
                at_ms: 2,
                kind: "cache".into(),
                msg: "miss".into(),
                level: 1,
            },
        ];
        if shape.blocked.is_none() {
            events.push(Event {
                at_ms: duration,
                kind: "extract".into(),
                msg: "markdown".into(),
                level: 0,
            });
        }
        let ok = shape.blocked.is_none();
        let call = Call {
            // Spread over the last six days, a few minutes apart, densest recently.
            at_ms: now - (i as i64 * i as i64 * 31_000) - 4_000,
            entry: shape.entry,
            client: shape.client.map(String::from),
            client_version: shape.client.map(|_| "1.0".into()),
            model: shape.model.map(String::from),
            session: Some(format!("pid {}", 18_000 + (i % 3))),
            tool: shape.tool.into(),
            target: shape.target.into(),
            ok,
            blocked_reason: shape.blocked.map(String::from),
            note: shape
                .blocked
                .map(|r| format!("blocked by {r}; a person can sign in with web_setup do=login")),
            tier_used: attempts
                .iter()
                .rev()
                .find(|a| a.ms.is_some())
                .map(|a| a.tier.clone()),
            exit: shape.exit.map(String::from),
            protocol: Some(shape.protocol.into()),
            status: attempts.iter().rev().find_map(|a| a.status),
            quality: Some(if ok { "full".into() } else { "wall".into() }),
            duration_ms: duration,
            delivered_chars: shape.content.map(|c| c.chars().count() as u64),
            args: Some(
                json!({ "url": shape.target, "headers": { "Authorization": "Bearer secret" } }),
            ),
            attempts,
            events,
            content: shape.content.map(String::from),
            ..Call::default()
        };
        journal.append(&call).expect("call appended");
    }
    println!("{count} calls written to {}", path.display());
}
