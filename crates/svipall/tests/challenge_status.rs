//! A challenge is a challenge whatever status it is served with.
//!
//! One vendor delivers its script with a 429, another its captcha frame with a 401. Read by the
//! status alone, the first was a site asking for a pause and the second a site asking for
//! credentials: the read stopped at the first tier, the host went on hold, and the browser that
//! passes such a challenge was never started. Measured on seven well-known sites.
//!
//! Hosts are public-looking names routed through a loopback fixture, one set per test.
mod support;
use support::{Reply, Site};
use svipall::{server::SvipallServer, tools::WebFetchParams};

fn cfg() -> svipall_core::Config {
    let home = support::isolate();
    let not_a_browser = home.join("not-a-browser.txt");
    std::fs::write(&not_a_browser, "this is not a browser").unwrap();
    svipall_core::Config {
        request_min_interval_ms: 1,
        http_engine: "reqwest".into(),
        max_tier: "warm".into(),
        auto_native_fallback: false,
        browser_path: not_a_browser.to_string_lossy().to_string(),
        ..Default::default()
    }
}

fn params(site: &Site, url: &str) -> WebFetchParams {
    WebFetchParams {
        url: url.into(),
        proxy: Some(site.url("")),
        cache: Some("bypass".into()),
        robots: Some("ignore".into()),
        wait: Some(0),
        ..Default::default()
    }
}

/// The attempts after the first: a browser tier was asked, whatever it then said.
fn climbed(v: &serde_json::Value) -> bool {
    v["attempts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .any(|x| !x.starts_with("http:") && !x.starts_with("cooldown"))
        })
        .unwrap_or(false)
}

fn on_hold(v: &serde_json::Value) -> bool {
    v["attempts"]
        .to_string()
        .contains("server requested backoff")
}

const SCRIPT_CHALLENGE: &str = "<!DOCTYPE html><html><head></head><body><script>window.KPSDK={};\
    KPSDK.now=Date.now.bind(Date);</script><script src=\"/149e9513/ips.js\"></script></body></html>";

const FRAME_CHALLENGE: &str = "<html lang=\"en\"><head><title>press.test</title></head><body>\
    <p id=\"cmsg\">Please enable JS and disable any ad blocker</p>\
    <script src=\"https://ct.captcha-delivery.com/c.js\"></script></body></html>";

#[tokio::test]
async fn a_challenge_served_as_429_is_climbed_not_waited_out() {
    let url = "http://script-wall.test/hotel/1";
    let site = Site::start(vec![(url, Reply::html(SCRIPT_CHALLENGE).with_status(429))]).await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(climbed(&v), "no browser tier was asked: {v}");
    assert!(
        !on_hold(&v),
        "the host was put on hold for a challenge: {v}"
    );
}

#[tokio::test]
async fn a_challenge_served_as_401_is_climbed() {
    let url = "http://frame-wall.test/world/";
    let site = Site::start(vec![(url, Reply::html(FRAME_CHALLENGE).with_status(401))]).await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(climbed(&v), "no browser tier was asked: {v}");
}

#[tokio::test]
async fn a_plain_429_is_still_a_request_for_a_pause() {
    let url = "http://busy-site.test/page";
    let site = Site::start(vec![(
        url,
        Reply::html("<html><body><h1>Too many requests</h1><p>Slow down.</p></body></html>")
            .with_status(429)
            // The vendor's cookie alone does not make a limit a challenge.
            .header("set-cookie", "datadome=abc; Path=/"),
    )])
    .await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(on_hold(&v), "{v}");
    assert!(!climbed(&v), "a rate limit was climbed past: {v}");
    assert_eq!(site.hits(url), 1);
}

#[tokio::test]
async fn a_401_that_asks_for_credentials_still_stops_the_ladder() {
    let url = "http://members-only.test/account";
    let site = Site::start(vec![(
        url,
        Reply::html("<html><body><h1>Unauthorized</h1></body></html>")
            .with_status(401)
            .header("www-authenticate", "Basic realm=\"members\""),
    )])
    .await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(!climbed(&v), "{v}");
}

/// Measured on a property portal: 401 to the first tier, no challenge named, no credentials
/// asked for, and the page itself to a browser.
#[tokio::test]
async fn a_401_that_asks_for_nothing_is_climbed_like_a_403() {
    let url = "http://strangers-refused.test/search";
    let site = Site::start(vec![(
        url,
        Reply::html("<html><body><h1>Unauthorized</h1></body></html>").with_status(401),
    )])
    .await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(climbed(&v), "{v}");
}

#[tokio::test]
async fn an_api_that_answers_401_is_not_asked_again_by_a_browser() {
    let url = "http://api-keys.test/v1/items";
    let site = Site::start(vec![(
        url,
        Reply::bytes(br#"{"message":"Bad credentials"}"#, "application/json").with_status(401),
    )])
    .await;
    let server = SvipallServer::new(None, cfg(), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert!(!climbed(&v), "{v}");
}

/// What a browser is answered after the vendor's script has run: nothing in the body names the
/// challenge any more, and the vendor's header still does.
#[test]
fn a_rendered_refusal_from_a_vendor_is_a_challenge() {
    use svipall_core::classify::{refusal_is_a_challenge, PageView};
    let html = "<html><head></head><body></body></html>";
    let headers = vec![("x-kpsdk-ct".to_string(), "token".to_string())];
    let view = PageView::new(html, "").on_the_wire(&headers, &[]);
    assert!(refusal_is_a_challenge(429, html, &view, true));
    assert!(!refusal_is_a_challenge(429, html, &view, false));
    assert!(refusal_is_a_challenge(401, html, &view, false));
    let bare = PageView::new(html, "");
    assert!(!refusal_is_a_challenge(429, html, &bare, true));
    assert!(!refusal_is_a_challenge(200, html, &view, true));
}
