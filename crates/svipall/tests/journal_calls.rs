//! A call through REST lands in the journal as the client received it, and `log=calls` finds it.
mod support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use support::{Reply, Site};
use svipall::server::SvipallServer;
use tower::ServiceExt;

const KEY: &str = "a-key-that-is-long-enough";

fn server() -> SvipallServer {
    support::isolate();
    SvipallServer::new(
        None,
        svipall_core::Config {
            request_min_interval_ms: 1,
            max_tier: "http".into(),
            ..Default::default()
        },
        None,
    )
}

async fn post(app: axum::Router, path: &str, body: Value) -> Value {
    let req = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "127.0.0.1:8788")
        .header("authorization", format!("Bearer {KEY}"))
        .header("user-agent", "journal-test/1.0")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 24)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn a_rest_fetch_is_journaled_and_found_again() {
    let site = Site::start(vec![("/page", Reply::page("Journal page", &[]))]).await;
    let s = server();
    let app = svipall::rest::router(
        s.clone(),
        svipall::jobs::JobRunner::new(s.clone(), 1),
        KEY,
        "127.0.0.1",
    );
    let url = site.url("/page");
    let out = post(app.clone(), "/v1/fetch", json!({"url": url})).await;
    assert_eq!(out["status"], 200, "{out}");

    // The write is on the journal's own thread: give it a moment.
    let mut found = None;
    for _ in 0..50 {
        let listed = s
            .log_json(svipall::tools::WebLogParams {
                view: Some("calls".into()),
                text: Some("/page".into()),
                ..Default::default()
            })
            .unwrap();
        if listed["count"].as_u64().unwrap_or(0) > 0 {
            found = Some(listed);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let listed = found.unwrap_or_else(|| {
        panic!(
            "the call reached the journal: {}",
            s.log_json(svipall::tools::WebLogParams {
                view: Some("calls".into()),
                ..Default::default()
            })
            .map(|v| v.to_string())
            .unwrap_or_else(|e| e.to_string())
        )
    });
    let row = &listed["calls"][0];
    assert_eq!(row["entry"], "rest", "{row}");
    assert_eq!(row["tool"], "web_fetch", "{row}");
    assert_eq!(row["client"], "journal-test/1.0", "{row}");
    assert_eq!(row["ok"], true, "{row}");

    let one = s
        .log_json(svipall::tools::WebLogParams {
            view: Some("calls".into()),
            id: row["id"].as_i64(),
            ..Default::default()
        })
        .unwrap();
    let content = one["call"]["content"].as_str().unwrap_or_default();
    assert!(
        content.contains("This is the body of Journal page"),
        "{one}"
    );
}

/// What the journal costs a caller, measured: the same local fetch through REST, journal off
/// (what `main` does) and on, interleaved. Run by hand:
/// `cargo test -p svipall --release --test journal_calls -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn measure_what_the_journal_costs_a_call() {
    let site = Site::start(vec![("/page", Reply::page("Measured page", &[]))]).await;
    let url = site.url("/page");
    let make = |journal: bool| {
        support::isolate();
        let s = SvipallServer::new(
            None,
            svipall_core::Config {
                request_min_interval_ms: 0,
                max_tier: "http".into(),
                journal,
                ..Default::default()
            },
            None,
        );
        svipall::rest::router(
            s.clone(),
            svipall::jobs::JobRunner::new(s, 1),
            KEY,
            "127.0.0.1",
        )
    };
    let (off, on) = (make(false), make(true));
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..400 {
        // `cache: bypass` so every round is a real fetch, not a cache hit.
        let body = json!({"url": url, "cache": "bypass"});
        let t = std::time::Instant::now();
        if i % 2 == 0 {
            post(off.clone(), "/v1/fetch", body).await;
            a.push(t.elapsed());
        } else {
            post(on.clone(), "/v1/fetch", body).await;
            b.push(t.elapsed());
        }
    }
    let median = |v: &mut Vec<std::time::Duration>| {
        v.sort();
        v[v.len() / 2].as_secs_f64() * 1000.0
    };
    let p90 = |v: &Vec<std::time::Duration>| v[v.len() * 9 / 10].as_secs_f64() * 1000.0;
    let (ma, mb) = (median(&mut a), median(&mut b));
    println!(
        "journal off: median {ma:.2} ms, p90 {:.2} ms (n={})",
        p90(&a),
        a.len()
    );
    println!(
        "journal on:  median {mb:.2} ms, p90 {:.2} ms (n={})",
        p90(&b),
        b.len()
    );
}
