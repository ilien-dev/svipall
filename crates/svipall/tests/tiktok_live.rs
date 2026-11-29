//! TikTok read for real: every kind of page, against the live site, with a browser.
//!
//! Run by hand: `cargo test -p svipall --test tiktok_live -- --ignored --test-threads=1`.
//! It needs a browser and a network, and it spends this address's standing with the site, so
//! it is nobody's default. What TikTok sends a visitor who is not signed in changes by hashtag
//! and by day; a list that arrives empty is reported by the reader, not failed here.
use svipall::{server::SvipallServer, tools::WebFetchParams};

async fn read(server: &SvipallServer, url: &str) -> serde_json::Value {
    let v = server
        .fetch_json(WebFetchParams {
            url: url.into(),
            cache: Some("bypass".into()),
            wait: Some(120),
            ..Default::default()
        })
        .await
        .value;
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    v
}

fn content(v: &serde_json::Value) -> &str {
    v["content"].as_str().unwrap_or_default()
}

#[tokio::test]
#[ignore = "reads tiktok.com with a real browser"]
async fn every_kind_of_page_is_read() {
    let server = SvipallServer::new(None, svipall_core::config::load(), None);

    let tag = read(&server, "https://www.tiktok.com/tag/cooking").await;
    assert!(content(&tag).contains(" views"), "{tag}");
    assert!(content(&tag).matches(" plays").count() >= 10, "{tag}");

    let searched = read(&server, "https://www.tiktok.com/search?q=cooking%20recipes").await;
    assert!(
        content(&searched).matches(" plays").count() >= 5,
        "{searched}"
    );

    let explore = read(&server, "https://www.tiktok.com/explore").await;
    assert!(
        content(&explore).matches(" plays").count() >= 5,
        "{explore}"
    );

    let profile = read(&server, "https://www.tiktok.com/@nasa").await;
    assert!(content(&profile).contains(" followers"), "{profile}");

    // The first video of the hashtag, with what was said under it.
    let link = content(&tag)
        .split("](")
        .filter_map(|rest| rest.split(')').next())
        .find(|u| u.contains("/video/"))
        .map(|u| {
            if u.starts_with('/') {
                format!("https://www.tiktok.com{u}")
            } else {
                u.to_string()
            }
        })
        .expect("a video in the hashtag");
    let video = read(&server, &link).await;
    assert!(content(&video).contains(" plays"), "{video}");
    assert!(content(&video).contains("## Comments ("), "{video}");
}
