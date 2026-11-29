//! The journal as its two users see it: the server appends a call, the desktop app finds it again.

use serde_json::json;
use svipall_journal::{Attempt, Call, Entry, Filter, Journal, Retention};

fn call(at_ms: i64, url: &str, ok: bool) -> Call {
    Call {
        at_ms,
        entry: Entry::Mcp,
        client: Some("claude-code".into()),
        client_version: Some("2.1.0".into()),
        model: None,
        session: Some("pid 18244".into()),
        tool: "web_fetch".into(),
        target: url.into(),
        ok,
        blocked_reason: (!ok).then(|| "login".to_string()),
        tier_used: Some(if ok { "stealth" } else { "http" }.into()),
        exit: Some("home".into()),
        status: Some(if ok { 200 } else { 403 }),
        duration_ms: 6800,
        attempts: vec![
            Attempt::parse("http: 403 (380ms) -> cloudflare challenge"),
            Attempt::parse("stealth: 200 (4300ms) OK"),
        ],
        content: Some("# Title\n\nBody of the page.".into()),
        ..Call::default()
    }
}

fn open() -> (tempfile::TempDir, Journal) {
    let dir = tempfile::tempdir().unwrap();
    let j = Journal::open(&dir.path().join("journal.db")).unwrap();
    (dir, j)
}

#[test]
fn a_call_comes_back_whole() {
    let (_d, j) = open();
    let id = j
        .append(&call(1_000, "https://example.com/a", true))
        .unwrap();
    let back = j.get(id).unwrap().expect("the call is there");
    assert_eq!(back.target, "https://example.com/a");
    assert_eq!(back.domain.as_deref(), Some("example.com"));
    assert_eq!(back.entry, Entry::Mcp);
    assert_eq!(back.client.as_deref(), Some("claude-code"));
    assert_eq!(back.attempts.len(), 2);
    assert_eq!(
        back.content.as_deref(),
        Some("# Title\n\nBody of the page.")
    );
}

#[test]
fn an_attempt_line_is_read_for_its_parts_and_kept_verbatim() {
    let a = Attempt::parse("http: 403 (380ms) -> cloudflare challenge");
    assert_eq!(a.tier, "http");
    assert_eq!(a.status, Some(403));
    assert_eq!(a.ms, Some(380));
    assert!(!a.ok);
    assert_eq!(a.reason.as_deref(), Some("cloudflare challenge"));
    assert_eq!(a.text, "http: 403 (380ms) -> cloudflare challenge");

    let ok = Attempt::parse("native:real: 200 (9400ms) OK");
    assert_eq!(ok.tier, "native:real");
    assert!(ok.ok);
    assert_eq!(ok.status, Some(200));

    // A line that is a note, not an attempt, is still kept, with nothing invented about it.
    let note = Attempt::parse("stealth: retrying on a fresh profile");
    assert_eq!(note.status, None);
    assert_eq!(note.text, "stealth: retrying on a fresh profile");
}

#[test]
fn the_newest_call_comes_first_and_filters_narrow_it() {
    let (_d, j) = open();
    j.append(&call(1_000, "https://a.example/1", true)).unwrap();
    j.append(&call(2_000, "https://b.example/2", false))
        .unwrap();
    let mut cli = call(3_000, "https://a.example/3", true);
    cli.entry = Entry::Cli;
    cli.client = None;
    j.append(&cli).unwrap();

    let all = j.list(&Filter::default()).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].at_ms, 3_000);

    let refused = j
        .list(&Filter {
            ok: Some(false),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].blocked_reason.as_deref(), Some("login"));

    let domain = j
        .list(&Filter {
            domain: Some("a.example".into()),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(domain.len(), 2);

    let cli_only = j
        .list(&Filter {
            entry: Some(Entry::Cli),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(cli_only.len(), 1);

    let window = j
        .list(&Filter {
            since_ms: Some(1_500),
            until_ms: Some(2_500),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(window.len(), 1);

    let text = j
        .list(&Filter {
            text: Some("b.example".into()),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(text.len(), 1);

    let page = j
        .list(&Filter {
            limit: Some(1),
            offset: Some(1),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].at_ms, 2_000);
}

#[test]
fn a_listing_leaves_the_content_out_and_counts_facets() {
    let (_d, j) = open();
    j.append(&call(1_000, "https://a.example/1", true)).unwrap();
    j.append(&call(2_000, "https://b.example/2", false))
        .unwrap();
    let rows = j.list(&Filter::default()).unwrap();
    assert!(
        rows.iter().all(|c| c.content.is_none()),
        "a listing never carries the pages"
    );
    let facets = j.facets(&Filter::default()).unwrap();
    assert_eq!(facets.total, 2);
    assert_eq!(facets.ok, 1);
    assert_eq!(facets.refused, 1);
    assert!(facets
        .blocked_reason
        .iter()
        .any(|(k, n)| k == "login" && *n == 1));
    assert!(facets
        .client
        .iter()
        .any(|(k, n)| k == "claude-code" && *n == 2));
}

#[test]
fn retention_drops_old_calls_and_trims_content_to_the_cap() {
    let (_d, j) = open();
    let big = "x".repeat(200_000);
    for i in 0..5 {
        let mut c = call(1_000 + i, &format!("https://e.example/{i}"), true);
        // Incompressible enough that the cap bites.
        c.content = Some(format!(
            "{big}{}",
            (0..20_000)
                .map(|n| ((n * 7919 + i) % 251) as u8 as char)
                .collect::<String>()
        ));
        j.append(&c).unwrap();
    }
    let report = j
        .prune(&Retention {
            max_age_ms: Some(10_000),
            max_content_bytes: Some(1),
            now_ms: 1_003 + 5_000,
        })
        .unwrap();
    // Nothing is old enough to go, but the cap takes the pages of the oldest first, and keeps
    // every call's record: the journal says what happened even when it no longer says what came back.
    assert_eq!(report.calls_removed, 0);
    assert!(report.contents_removed >= 4);
    assert_eq!(j.list(&Filter::default()).unwrap().len(), 5);

    let report = j
        .prune(&Retention {
            max_age_ms: Some(10),
            max_content_bytes: None,
            now_ms: 1_003 + 5_000,
        })
        .unwrap();
    assert_eq!(report.calls_removed, 5);
}

#[test]
fn secrets_never_reach_the_journal() {
    let args = json!({
        "url": "https://example.com",
        "headers": {"Authorization": "Bearer abc123", "X-Api": "${API_TOKEN}", "Accept": "text/html"},
        "proxy": "http://user:hunter2@proxy.example:8080",
        "body": "password=hunter2",
        "profile": "work",
    });
    let clean = svipall_journal::redact(&args);
    let text = clean.to_string();
    assert!(!text.contains("abc123"), "{text}");
    assert!(!text.contains("hunter2"), "{text}");
    // A name of a secret is what the caller wrote and says nothing; it stays.
    assert!(text.contains("${API_TOKEN}"), "{text}");
    assert!(text.contains("text/html"), "{text}");
    assert!(text.contains("proxy.example:8080"), "{text}");
}

#[test]
fn two_writers_on_one_file_both_land() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let handles: Vec<_> = (0..4)
        .map(|w| {
            let path = path.clone();
            std::thread::spawn(move || {
                let j = Journal::open(&path).unwrap();
                for i in 0..25 {
                    j.append(&call(
                        w * 1_000 + i,
                        &format!("https://w{w}.example/{i}"),
                        true,
                    ))
                    .unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let j = Journal::open(&path).unwrap();
    assert_eq!(j.facets(&Filter::default()).unwrap().total, 100);
}

#[test]
fn a_model_reported_by_a_hook_joins_its_call_by_the_exact_tool_use_id() {
    let (_d, j) = open();
    j.hint("toolu_1", "claude-opus-5-5", Some("session-a"), 900)
        .unwrap();
    let mut c = call(1_000, "https://a.example/", true);
    c.tool_use_id = Some("toolu_1".into());
    let id = j.append(&c).unwrap();
    assert_eq!(
        j.get(id).unwrap().unwrap().model.as_deref(),
        Some("claude-opus-5-5")
    );

    // Another call, another id: nothing is borrowed from a neighbour.
    let mut other = call(1_001, "https://b.example/", true);
    other.tool_use_id = Some("toolu_2".into());
    let id = j.append(&other).unwrap();
    assert_eq!(j.get(id).unwrap().unwrap().model, None);
}

#[test]
fn a_query_line_is_read_into_a_filter() {
    let f = Filter::from_query(
        r#"reason:login client:"claude-code" tool:web_fetch ok:false entry:mcp tier:stealth exit:home domain:example.com attempts>=3 idealista madrid"#,
    );
    assert_eq!(f.blocked_reason.as_deref(), Some("login"));
    assert_eq!(f.client.as_deref(), Some("claude-code"));
    assert_eq!(f.tool.as_deref(), Some("web_fetch"));
    assert_eq!(f.ok, Some(false));
    assert_eq!(f.entry, Some(Entry::Mcp));
    assert_eq!(f.tier.as_deref(), Some("stealth"));
    assert_eq!(f.exit.as_deref(), Some("home"));
    assert_eq!(f.domain.as_deref(), Some("example.com"));
    assert_eq!(f.min_attempts, Some(3));
    assert_eq!(f.text.as_deref(), Some("idealista madrid"));
    // A word with a colon that names no field is just a word: a URL stays searchable.
    let f = Filter::from_query("https://example.com/a");
    assert_eq!(f.text.as_deref(), Some("https://example.com/a"));
    assert_eq!(Filter::from_query("  "), Filter::default());
}
