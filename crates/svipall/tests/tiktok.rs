//! TikTok is read by a headful tier and from what its application is answered.
//!
//! What the documents hold is tested where they are made (`svipall_core::tiktok`), against
//! fixtures. What is tested here is the part the server adds without a browser: which tiers
//! are asked, and that a caption file is read as text whatever type it is sent as. The reads
//! themselves need TikTok and a browser: `tiktok_live.rs`, run by hand.
//!
//! Hosts are routed through a loopback fixture.
mod support;
use support::{Reply, Site};
use svipall::{server::SvipallServer, tools::WebFetchParams};

fn cfg(max_tier: &str) -> svipall_core::Config {
    let home = support::isolate();
    let not_a_browser = home.join("not-a-browser.txt");
    std::fs::write(&not_a_browser, "this is not a browser").unwrap();
    svipall_core::Config {
        request_min_interval_ms: 1,
        http_engine: "reqwest".into(),
        max_tier: max_tier.into(),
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

fn attempts(v: &serde_json::Value) -> Vec<String> {
    v["attempts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

const SHELL: &str = "<!DOCTYPE html><html><head><title>TikTok - Make Your Day</title></head>\
    <body><div id=\"app\"></div><p>Please wait...</p></body></html>";

#[tokio::test]
async fn a_tiktok_page_is_not_asked_of_the_tiers_that_cannot_read_it() {
    let url = "http://www.tiktok.com/tag/cooking";
    let site = Site::start(vec![(url, Reply::html(SHELL))]).await;
    let server = SvipallServer::new(None, cfg("warm"), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    let asked = attempts(&v);
    assert!(
        asked.iter().any(|a| a.starts_with("real:")),
        "the headful tier was not asked: {v}"
    );
    for tier in ["http:", "browser:", "stealth:"] {
        assert!(
            !asked.iter().any(|a| a.starts_with(tier)),
            "{tier} was asked for a page it cannot read: {v}"
        );
    }
    assert_eq!(site.hits(url), 0, "the first tier asked anyway");
}

#[tokio::test]
async fn a_ceiling_below_the_headful_tier_is_still_the_ceiling() {
    let url = "http://www.tiktok.com/tag/baking";
    let site = Site::start(vec![(url, Reply::html(SHELL))]).await;
    let server = SvipallServer::new(None, cfg("http"), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert_eq!(site.hits(url), 1, "{v}");
}

#[tokio::test]
async fn an_address_tiktok_does_not_read_this_way_climbs_as_any_page_does() {
    let url = "http://www.tiktok.com/legal/terms";
    let site = Site::start(vec![(url, Reply::page("Terms of service", &[]))]).await;
    let server = SvipallServer::new(None, cfg("warm"), None);
    let v = server.fetch_json(params(&site, url)).await.value;
    assert_eq!(v["tier_used"], "http", "{v}");
    assert_eq!(site.hits(url), 1);
}

/// Measured: the captions of a video, sent as `video/mp4`, came back as "a binary file".
#[tokio::test]
async fn a_caption_file_sent_as_video_is_read_as_the_text_it_is() {
    let url = "http://captions-host.test/subtitle/1/eng.vtt";
    let vtt = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nTen cloves, one pan.\n\n\
               00:00:02.000 --> 00:00:04.000\nZero regrets.\n";
    let site = Site::start(vec![(url, Reply::bytes(vtt.as_bytes(), "video/mp4"))]).await;
    let server = SvipallServer::new(None, cfg("http"), None);
    let out = server
        .fetch_json(WebFetchParams {
            extraction: Some("html".into()),
            ..params(&site, url)
        })
        .await;
    let body = out
        .blocked_body
        .clone()
        .or_else(|| out.value["content"].as_str().map(str::to_string))
        .unwrap_or_default();
    assert!(body.contains("Ten cloves, one pan."), "{}", out.value);
    assert!(out.value["file"].is_null(), "{}", out.value);
}
