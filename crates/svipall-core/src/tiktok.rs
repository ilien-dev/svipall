//! TikTok, read from what its own web app is answered.
//!
//! A TikTok page is an application: the document a browser receives holds a sidebar and a
//! log-in button, and the videos, the counts and the comments arrive afterwards as JSON the
//! page asks its own site for. Read as a page it is twenty-nine characters. Nothing here asks
//! for anything the page did not ask for itself and nothing is signed or forged: a headful
//! tier opens the address a visitor would, and what the app was answered is turned into a
//! document the ordinary extractor reads.
//!
//! What a visitor without an account is answered, measured:
//!
//! - a **video**: caption, counts, sound, hashtags, author, and the comments once their panel
//!   is opened;
//! - a **hashtag** (`/tag/<name>`): its totals and its videos;
//! - a **topic** (`/discover/<words>`): the videos TikTok files under those words. A search
//!   (`/search?q=`) is answered with nothing to an anonymous visitor, so it is read from the
//!   topic page of the same words, and says so;
//! - **explore** (`/explore`): the videos trending where the visitor is;
//! - a **profile** (`/@name`): the bio and the totals. Its video list is not sent to a visitor
//!   who is not signed in;
//! - **trending hashtags** (the creative centre's hashtag page): the first three of the ranking,
//!   which is all an anonymous visitor is shown.
//!
//! Everything here is pure: addresses in, documents out, tested against fixtures with the
//! shapes of the real answers and invented contents. The browser work lives in the server.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

/// Videos and comments written into one document.
const MAX_ENTRIES: usize = 200;

static STATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<script[^>]*\bid\s*=\s*["']__UNIVERSAL_DATA_FOR_REHYDRATION__["'][^>]*>(.*?)</script>"#,
    )
    .unwrap()
});

/// What kind of TikTok address this is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Video {
        user: String,
        id: String,
    },
    Tag(String),
    /// The words, as typed: spaces, not hyphens.
    Topic {
        words: String,
        searched: bool,
    },
    Profile(String),
    Explore,
    Trends,
}

fn is_tiktok(host: &str) -> bool {
    host == "tiktok.com" || host.ends_with(".tiktok.com")
}

/// The kind of page an address is, or `None` when it is not one read here.
pub fn page(url: &str) -> Option<Page> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    if !is_tiktok(&host) {
        return None;
    }
    let segments: Vec<String> = u
        .path_segments()?
        .filter(|s| !s.is_empty())
        .map(percent_decode)
        .collect();
    let first = segments.first().map(String::as_str).unwrap_or("");
    if host.starts_with("ads.") {
        let path = u.path().to_ascii_lowercase();
        return (path.contains("creativecenter") && path.contains("hashtag"))
            .then_some(Page::Trends);
    }
    match first {
        "tag" => segments.get(1).map(|t| Page::Tag(t.to_string())),
        "discover" => segments.get(1).map(|t| Page::Topic {
            words: t.replace('-', " "),
            searched: false,
        }),
        "search" => {
            let q = u
                .query_pairs()
                .find(|(k, _)| k == "q")
                .map(|(_, v)| v.trim().to_string())
                .filter(|v| !v.is_empty())?;
            Some(Page::Topic {
                words: q,
                searched: true,
            })
        }
        "explore" => Some(Page::Explore),
        name if name.starts_with('@') && name.len() > 1 => {
            let user = name[1..].to_string();
            match (segments.get(1).map(String::as_str), segments.get(2)) {
                (Some("video" | "photo"), Some(id)) if id.chars().all(|c| c.is_ascii_digit()) => {
                    Some(Page::Video {
                        user,
                        id: id.to_string(),
                    })
                }
                (None, _) => Some(Page::Profile(user)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_string())
}

/// The address a browser is sent to for this page, when it is not the one asked for.
///
/// A search is opened as the topic page of its words: the search page answers an anonymous
/// visitor with an empty list.
pub fn address(page: &Page) -> Option<String> {
    match page {
        Page::Topic {
            words,
            searched: true,
        } => {
            let slug: String = words
                .split_whitespace()
                .map(|w| {
                    url::form_urlencoded::byte_serialize(w.to_lowercase().as_bytes())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("-");
            Some(format!("https://www.tiktok.com/discover/{slug}"))
        }
        _ => None,
    }
}

/// Parts of the addresses whose answers make up this page.
pub fn collects(page: &Page) -> &'static [&'static str] {
    match page {
        Page::Video { .. } => &["/api/comment/list/"],
        // A hashtag and a topic stand in for each other (`elsewhere`), so each listens for
        // the other's answers too.
        Page::Tag(_) | Page::Topic { .. } => &[
            "/api/challenge/detail/",
            "/api/challenge/item_list/",
            "/api/seo/kap/video_list/",
            "/api/seo/augmented_tdk/",
            "/api/search/general/preview/",
        ],
        Page::Explore => &["/api/explore/item_list/"],
        Page::Profile(_) => &["/api/post/item_list/"],
        Page::Trends => &["/KnowledgeAPI/GetHashtagList"],
    }
}

/// What a visitor presses to be shown the rest of this page: the comments of a video.
pub fn opens(page: &Page) -> Option<&'static str> {
    matches!(page, Page::Video { .. }).then_some(r#"[data-e2e="comment-icon"]"#)
}

/// The answer this page is not the page without: its list. A video and a profile carry
/// theirs in the markup.
pub fn awaits(page: &Page) -> Option<&'static str> {
    match page {
        Page::Tag(_) => Some("/api/challenge/item_list/"),
        Page::Topic { .. } => Some("/api/seo/kap/video_list/"),
        Page::Explore => Some("/api/explore/item_list/"),
        Page::Trends => Some("/KnowledgeAPI/GetHashtagList"),
        Page::Video { .. } | Page::Profile(_) => None,
    }
}

const TAG_LIST: &str = "/api/challenge/item_list/";
const TOPIC_LIST: &str = "/api/seo/kap/video_list/";

/// Where the same subject may be listed when this page's own list came back empty, and the
/// answer that would hold it there.
///
/// TikTok sends the videos of some hashtags and of some topics to a visitor who is not signed
/// in, and for others an empty list and a log-in button. Which is which follows no rule seen
/// from outside: measured in one hour, `#cooking` and `#dogs` were sent and `#travel` and
/// `#recipe` were not, while the topics "travel" and "recipe" were. So a hashtag that arrives
/// empty is looked for as a topic, and a topic or a search as the hashtag its words make.
pub fn elsewhere(page: &Page) -> Option<(String, &'static str)> {
    let slug = |words: &str, joiner: &str| {
        words
            .split_whitespace()
            .map(|w| {
                url::form_urlencoded::byte_serialize(w.to_lowercase().as_bytes())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(joiner)
    };
    match page {
        Page::Tag(name) => Some((
            format!("https://www.tiktok.com/discover/{}", slug(name, "-")),
            TOPIC_LIST,
        )),
        Page::Topic { words, .. } => Some((
            format!("https://www.tiktok.com/tag/{}", slug(words, "")),
            TAG_LIST,
        )),
        _ => None,
    }
}

/// Did the page's own list arrive with anything in it?
pub fn has_its_list(page: &Page, answers: &[Answer<'_>]) -> bool {
    match page {
        Page::Tag(_) => !videos(answers, TAG_LIST, "itemList").is_empty(),
        Page::Topic { .. } => !videos(answers, TOPIC_LIST, "videoList").is_empty(),
        _ => true,
    }
}

/// Where the pointer rests while more of an opened panel is scrolled into it: a comment.
pub fn scrolls(page: &Page) -> Option<&'static str> {
    matches!(page, Page::Video { .. }).then_some(r#"[data-e2e="comment-level-1"]"#)
}

/// One answer the app was given: the address it asked and the body it got.
pub struct Answer<'a> {
    pub url: &'a str,
    pub body: &'a str,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn count(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// A day, from seconds since 1970, in UTC.
fn day(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn state(html: &str) -> Option<Value> {
    let raw = STATE.captures(html)?.get(1)?.as_str();
    serde_json::from_str::<Value>(raw).ok()
}

fn scope<'a>(state: &'a Value, name: &str) -> Option<&'a Value> {
    state.get("__DEFAULT_SCOPE__")?.get(name)
}

fn answers_for<'a>(answers: &'a [Answer<'a>], part: &str) -> impl Iterator<Item = Value> + 'a {
    let part = part.to_string();
    answers
        .iter()
        .filter(move |a| a.url.contains(&part))
        .filter_map(|a| serde_json::from_str::<Value>(a.body).ok())
}

/// The video's own address, from what an entry says of itself.
fn video_url(item: &Value) -> Option<String> {
    let id = text(item, "id");
    let user = text(item.get("author")?, "uniqueId");
    (!id.is_empty() && !user.is_empty())
        .then(|| format!("https://www.tiktok.com/@{user}/video/{id}"))
}

fn hashtags(item: &Value) -> Vec<String> {
    item.get("challenges")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .map(|t| text(t, "title").to_string())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The facts of a video: counts, day, length, sound and, where the caption does not already
/// carry them, hashtags.
fn facts(item: &Value, with_tags: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(stats) = item.get("stats") {
        for (key, word) in [
            ("playCount", "plays"),
            ("diggCount", "likes"),
            ("commentCount", "comments"),
            ("shareCount", "shares"),
            ("collectCount", "saves"),
        ] {
            if let Some(n) = stats.get(key).and_then(count) {
                parts.push(format!("{n} {word}"));
            }
        }
    }
    if let Some(t) = item.get("createTime").and_then(count).filter(|t| *t > 0) {
        parts.push(format!("posted {}", day(t)));
    }
    if let Some(d) = item
        .get("video")
        .and_then(|v| v.get("duration"))
        .and_then(count)
        .filter(|d| *d > 0)
    {
        parts.push(format!("{d} s"));
    }
    if let Some(music) = item.get("music") {
        let (title, by) = (text(music, "title"), text(music, "authorName"));
        if !title.is_empty() {
            parts.push(if by.is_empty() {
                format!("sound: {title}")
            } else {
                format!("sound: {title} by {by}")
            });
        }
    }
    let tags = if with_tags {
        hashtags(item)
    } else {
        Vec::new()
    };
    if !tags.is_empty() {
        parts.push(
            tags.iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    esc(&parts.join(" · "))
}

fn entry(item: &Value) -> Option<String> {
    let link = video_url(item)?;
    let user = text(item.get("author")?, "uniqueId");
    let caption = text(item, "desc");
    Some(format!(
        "<li><a href=\"{}\">@{}</a>: {} ({})</li>\n",
        esc(&link),
        esc(user),
        esc(if caption.is_empty() {
            "no caption"
        } else {
            caption
        }),
        facts(item, false)
    ))
}

/// Every video in the answers to `part`, once each, in the order they arrived.
fn videos(answers: &[Answer<'_>], part: &str, list: &str) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for answer in answers_for(answers, part) {
        for item in answer
            .get(list)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = text(item, "id").to_string();
            if !id.is_empty() && seen.insert(id) && out.len() < MAX_ENTRIES {
                out.push(item.clone());
            }
        }
    }
    out
}

fn list_of(items: &[Value]) -> String {
    let rows: String = items.iter().filter_map(entry).collect();
    if rows.is_empty() {
        String::new()
    } else {
        format!("<ol>\n{rows}</ol>\n")
    }
}

fn wrap(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title></head>\
         <body><article>\n<h1>{}</h1>\n{body}</article></body></html>",
        esc(title),
        esc(title)
    )
}

const MORE: &str = "<p>More of this list loads as the page is scrolled: scroll=N reads N more \
    rounds of it, scroll=auto until it stops growing.</p>\n";

fn video_document(html: &str, answers: &[Answer<'_>]) -> Option<String> {
    let state = state(html)?;
    let item = scope(&state, "webapp.video-detail")?
        .get("itemInfo")?
        .get("itemStruct")?;
    let author = item.get("author")?;
    let user = text(author, "uniqueId");
    if user.is_empty() {
        return None;
    }
    let mut body = format!(
        "<p>{}</p>\n<p>{}</p>\n",
        esc(text(item, "desc")),
        facts(item, true)
    );
    let name = text(author, "nickname");
    let mut who = format!(
        "<a href=\"https://www.tiktok.com/@{}\">@{}</a>",
        esc(user),
        esc(user)
    );
    if !name.is_empty() && name != user {
        who.push_str(&format!(" ({})", esc(name)));
    }
    if author.get("verified").and_then(Value::as_bool) == Some(true) {
        who.push_str(", verified");
    }
    if let Some(n) = item
        .get("authorStats")
        .and_then(|s| s.get("followerCount"))
        .and_then(count)
    {
        who.push_str(&format!(", {n} followers"));
    }
    body.push_str(&format!("<p>By {who}.</p>\n"));
    let captions: Vec<String> = item
        .get("video")
        .and_then(|v| v.get("subtitleInfos"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|s| text(s, "LanguageCodeName").to_string())
        .filter(|s| !s.is_empty())
        .collect();
    body.push_str(&if captions.is_empty() {
        "<p>No captions come with this video. web_video transcribes what is said in it.</p>\n"
            .to_string()
    } else {
        format!(
            "<p>Captions: {}. web_video reads them as a timeline.</p>\n",
            esc(&captions.join(", "))
        )
    });
    // The file the page plays and the captions it offers, as the element a page would hold
    // them in: `web_video` finds a video the way it finds one on any page.
    if let Some(m) = media_of(item) {
        body.push_str(&format!(
            "<video><source src=\"{}\" type=\"video/mp4\">",
            esc(&m.play)
        ));
        for (lang, url) in &m.captions {
            body.push_str(&format!(
                "<track kind=\"captions\" srclang=\"{}\" label=\"{}\" src=\"{}\">",
                esc(lang),
                esc(lang),
                esc(url)
            ));
        }
        body.push_str("</video>\n");
        let declared = serde_json::json!({
            "@context": "https://schema.org",
            "@type": "VideoObject",
            "name": text(item, "desc"),
            "description": text(item, "desc"),
            "duration": format!("PT{}S", m.seconds),
            "contentUrl": m.play,
        });
        body.push_str(&format!(
            "<script type=\"application/ld+json\">{}</script>\n",
            declared.to_string().replace("</", "<\\/")
        ));
    }

    let mut seen = std::collections::HashSet::new();
    let mut rows = String::new();
    let mut total = None;
    for answer in answers_for(answers, "/api/comment/list/") {
        total = total.or_else(|| answer.get("total").and_then(count));
        for c in answer
            .get("comments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (id, words) = (text(c, "cid").to_string(), text(c, "text"));
            if words.is_empty() || !seen.insert(id) || seen.len() > MAX_ENTRIES {
                continue;
            }
            let by = c.get("user").map(|u| text(u, "unique_id")).unwrap_or("");
            let mut facts: Vec<String> = Vec::new();
            if let Some(n) = c.get("digg_count").and_then(count) {
                facts.push(format!("{n} likes"));
            }
            if let Some(n) = c
                .get("reply_comment_total")
                .and_then(count)
                .filter(|n| *n > 0)
            {
                facts.push(format!("{n} replies"));
            }
            if let Some(t) = c.get("create_time").and_then(count).filter(|t| *t > 0) {
                facts.push(day(t));
            }
            rows.push_str(&format!(
                "<li>@{}: {} ({})</li>\n",
                esc(by),
                esc(words),
                esc(&facts.join(" · "))
            ));
        }
    }
    if rows.is_empty() {
        body.push_str(
            "<p>No comments were sent to this visit. scroll=N opens the comments and reads N \
             rounds of them.</p>\n",
        );
    } else {
        let shown = seen.len().min(MAX_ENTRIES);
        body.push_str(&match total {
            Some(t) => format!("<h2>Comments ({shown} of {t})</h2>\n"),
            None => format!("<h2>Comments ({shown})</h2>\n"),
        });
        body.push_str(&format!("<ol>\n{rows}</ol>\n"));
        body.push_str(
            "<p>More comments load as their panel is scrolled: scroll=N reads N more rounds.</p>\n",
        );
    }
    let title = {
        let d = text(item, "desc");
        if d.is_empty() {
            format!("A video by @{user}")
        } else {
            format!("@{user}: {}", d.chars().take(90).collect::<String>())
        }
    };
    Some(wrap(&title, &body))
}

/// Said when neither the hashtag nor the topic of a subject was sent.
fn not_sent(subject: &str) -> String {
    format!(
        "<p>TikTok sent no videos for this to a visitor who is not signed in: it shows some \
         hashtags and topics only after log-in. web_search(query=\"site:tiktok.com {}\") \
         finds its videos through search engines, and each video address is read in full here. \
         profile=NAME reads this page with a session signed in by web_setup.</p>\n",
        esc(subject)
    )
}

fn tag_document(name: &str, answers: &[Answer<'_>]) -> Option<String> {
    let own = videos(answers, TAG_LIST, "itemList");
    let detail = answers_for(answers, "/api/challenge/detail/").next();
    let info = detail.as_ref().and_then(|d| d.get("challengeInfo"));
    // Nothing at all was heard: a wall or a page that never loaded, left to be judged as one.
    if info.is_none() && own.is_empty() && answers.is_empty() {
        return None;
    }
    let mut body = String::new();
    if let Some(info) = info {
        let about = info.get("challenge").map(|c| text(c, "desc")).unwrap_or("");
        if !about.is_empty() {
            body.push_str(&format!("<p>{}</p>\n", esc(about)));
        }
        // The second set of totals is the exact one; the first is rounded, and its video count
        // is sent as zero.
        let exact = |key: &str| {
            info.get("statsV2")
                .and_then(|s| s.get(key))
                .and_then(count)
                .filter(|n| *n > 0)
                .or_else(|| info.get("stats").and_then(|s| s.get(key)).and_then(count))
                .filter(|n| *n > 0)
        };
        let mut totals = Vec::new();
        if let Some(n) = exact("viewCount") {
            totals.push(format!("{n} views"));
        }
        if let Some(n) = exact("videoCount") {
            totals.push(format!("{n} videos"));
        }
        if !totals.is_empty() {
            body.push_str(&format!("<p>{}</p>\n", totals.join(" · ")));
        }
    }
    let other = if own.is_empty() {
        videos(answers, TOPIC_LIST, "videoList")
    } else {
        Vec::new()
    };
    if !own.is_empty() {
        body.push_str(&format!("<h2>Videos ({})</h2>\n", own.len()));
        body.push_str(&list_of(&own));
        body.push_str(MORE);
    } else if !other.is_empty() {
        body.push_str(
            "<p>TikTok sent no videos for this hashtag to a visitor who is not signed in. These \
             are the ones it files under the same word as a topic.</p>\n",
        );
        body.push_str(&format!("<h2>Videos ({})</h2>\n", other.len()));
        body.push_str(&list_of(&other));
    } else {
        body.push_str(&not_sent(&format!("#{name}")));
    }
    Some(wrap(&format!("#{name} on TikTok"), &body))
}

fn topic_document(words: &str, searched: bool, answers: &[Answer<'_>]) -> Option<String> {
    let own = videos(answers, TOPIC_LIST, "videoList");
    let other = if own.is_empty() {
        videos(answers, TAG_LIST, "itemList")
    } else {
        Vec::new()
    };
    // Nothing at all was heard: a wall or a page that never loaded, left to be judged as one.
    if own.is_empty() && other.is_empty() && answers.is_empty() {
        return None;
    }
    let mut body = String::new();
    if searched {
        body.push_str(
            "<p>TikTok answers a search with nothing unless the visitor is signed in, so this \
             is read from what it files under the same words.</p>\n",
        );
    }
    if let Some(about) = answers_for(answers, "/api/seo/augmented_tdk/").next() {
        let d = text(&about, "description");
        if !d.is_empty() {
            body.push_str(&format!("<p>{}</p>\n", esc(d)));
        }
    }
    if !own.is_empty() {
        body.push_str(&format!("<h2>Videos ({})</h2>\n", own.len()));
        body.push_str(&list_of(&own));
        body.push_str(MORE);
    } else if !other.is_empty() {
        body.push_str(
            "<p>TikTok has no topic page for these words. These are the videos under the \
             hashtag the words make.</p>\n",
        );
        body.push_str(&format!("<h2>Videos ({})</h2>\n", other.len()));
        body.push_str(&list_of(&other));
    } else {
        body.push_str(&not_sent(words));
    }
    let related: Vec<String> = answers_for(answers, "/api/search/general/preview/")
        .flat_map(|a| {
            a.get("sug_list")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .map(|s| text(&s, "content").to_string())
        .filter(|s| !s.is_empty())
        .take(12)
        .collect();
    if !related.is_empty() {
        body.push_str("<h2>Related searches</h2>\n<ul>\n");
        for r in related {
            body.push_str(&format!("<li>{}</li>\n", esc(&r)));
        }
        body.push_str("</ul>\n");
    }
    Some(wrap(&format!("\"{words}\" on TikTok"), &body))
}

fn explore_document(answers: &[Answer<'_>]) -> Option<String> {
    let items = videos(answers, "/api/explore/item_list/", "itemList");
    if items.is_empty() {
        return None;
    }
    let body = format!(
        "<p>What TikTok shows on its explore page to a visitor from this address: the videos \
         trending there now.</p>\n<h2>Videos ({})</h2>\n{}{MORE}",
        items.len(),
        list_of(&items)
    );
    Some(wrap("Trending on TikTok", &body))
}

fn profile_document(html: &str, answers: &[Answer<'_>]) -> Option<String> {
    let state = state(html)?;
    let info = scope(&state, "webapp.user-detail")?.get("userInfo")?;
    let user = info.get("user")?;
    let handle = text(user, "uniqueId");
    if handle.is_empty() {
        return None;
    }
    let mut body = String::new();
    let bio = text(user, "signature");
    if !bio.is_empty() {
        body.push_str(&format!("<p>{}</p>\n", esc(bio)));
    }
    let mut totals = Vec::new();
    if let Some(stats) = info.get("stats") {
        for (key, word) in [
            ("followerCount", "followers"),
            ("followingCount", "following"),
            ("heartCount", "likes"),
            ("videoCount", "videos"),
        ] {
            if let Some(n) = stats.get(key).and_then(count) {
                totals.push(format!("{n} {word}"));
            }
        }
    }
    if user.get("verified").and_then(Value::as_bool) == Some(true) {
        totals.push("verified".into());
    }
    if !totals.is_empty() {
        body.push_str(&format!("<p>{}</p>\n", totals.join(" · ")));
    }
    let link = user.get("bioLink").map(|l| text(l, "link")).unwrap_or("");
    if !link.is_empty() {
        body.push_str(&format!("<p>Link in bio: {}</p>\n", esc(link)));
    }
    let items = videos(answers, "/api/post/item_list/", "itemList");
    if items.is_empty() {
        body.push_str(
            "<p>TikTok does not send a profile's videos to a visitor who is not signed in. A \
             hashtag or a topic the account posts under lists them: /tag/NAME, /discover/WORDS. \
             profile=NAME reads this page with a session signed in by web_setup.</p>\n",
        );
    } else {
        body.push_str(&format!("<h2>Videos ({})</h2>\n", items.len()));
        body.push_str(&list_of(&items));
        body.push_str(MORE);
    }
    let name = text(user, "nickname");
    let title = if name.is_empty() || name == handle {
        format!("@{handle} on TikTok")
    } else {
        format!("{name} (@{handle}) on TikTok")
    };
    Some(wrap(&title, &body))
}

fn trends_document(answers: &[Answer<'_>]) -> Option<String> {
    let mut rows = String::new();
    let mut seen = std::collections::HashSet::new();
    for answer in answers_for(answers, "/KnowledgeAPI/GetHashtagList") {
        for h in answer
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = text(h, "hashtagName");
            if name.is_empty() || !seen.insert(name.to_string()) {
                continue;
            }
            let mut facts = Vec::new();
            if let Some(n) = h.get("rankIndex").and_then(count) {
                facts.push(format!("rank {n}"));
            }
            if let Some(n) = h.get("publishCnt").and_then(count) {
                facts.push(format!("{n} posts"));
            }
            if let Some(n) = h.get("vv").and_then(count).filter(|n| *n > 0) {
                facts.push(format!("{n} views"));
            }
            let curve: Vec<String> = h
                .get("popularityCurve")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let t = p.get("timestamp").and_then(count)?;
                    let v = p.get("value").and_then(Value::as_f64)?;
                    Some(format!("{} {:.0}", day(t), v))
                })
                .collect();
            if !curve.is_empty() {
                facts.push(format!("popularity by day, 0 to 100: {}", curve.join(", ")));
            }
            let creators: Vec<String> = h
                .get("topCreators")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|c| text(c, "handleName"))
                .filter(|c| !c.is_empty())
                .take(5)
                .map(|c| format!("@{c}"))
                .collect();
            if !creators.is_empty() {
                facts.push(format!("top creators: {}", creators.join(" ")));
            }
            rows.push_str(&format!(
                "<li><a href=\"https://www.tiktok.com/tag/{}\">#{}</a>: {}</li>\n",
                esc(name),
                esc(name),
                esc(&facts.join(" · "))
            ));
        }
    }
    if rows.is_empty() {
        return None;
    }
    let body = format!(
        "<p>The top of TikTok's own ranking of hashtags. A visitor who is not signed in is \
         shown the first three; region=CC and period=7, 30 or 120 in the address choose the \
         country and the days.</p>\n<ol>\n{rows}</ol>\n"
    );
    Some(wrap("Trending hashtags on TikTok", &body))
}

/// The page as a document, from its markup and from what its app was answered. `None` when
/// neither holds the page: a wall, a removed video, an answer that never came.
pub fn document(page: &Page, html: &str, answers: &[Answer<'_>]) -> Option<String> {
    match page {
        Page::Video { .. } => video_document(html, answers),
        Page::Tag(name) => tag_document(name, answers),
        Page::Topic { words, searched } => topic_document(words, *searched, answers),
        Page::Explore => explore_document(answers),
        Page::Profile(_) => profile_document(html, answers),
        Page::Trends => trends_document(answers),
    }
}

/// Where a video's picture and its captions are, read from its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    /// The file the page itself plays.
    pub play: String,
    /// Captions as (language, address), the ones a person wrote or the app transcribed first.
    pub captions: Vec<(String, String)>,
    pub seconds: u64,
    pub title: String,
}

/// The media of a video page, from the state its markup carries.
pub fn media(html: &str) -> Option<Media> {
    let state = state(html)?;
    let item = scope(&state, "webapp.video-detail")?
        .get("itemInfo")?
        .get("itemStruct")?;
    media_of(item)
}

fn media_of(item: &Value) -> Option<Media> {
    let video = item.get("video")?;
    let play = text(video, "playAddr").to_string();
    if !play.starts_with("https://") {
        return None;
    }
    let captions = video
        .get("subtitleInfos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|s| text(s, "Format").eq_ignore_ascii_case("webvtt"))
        .map(|s| {
            (
                text(s, "LanguageCodeName").to_string(),
                text(s, "Url").to_string(),
            )
        })
        .filter(|(_, u)| u.starts_with("https://"))
        .collect();
    Some(Media {
        play,
        captions,
        seconds: video.get("duration").and_then(count).unwrap_or(0),
        title: text(item, "desc").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../fixtures/tiktok/", $name))
        };
    }

    fn answer<'a>(url: &'a str, body: &'a str) -> Answer<'a> {
        Answer { url, body }
    }

    #[test]
    fn addresses_are_told_apart() {
        let video =
            page("https://www.tiktok.com/@garlic_kitchen/video/7300000000000000001?lang=en");
        assert_eq!(
            video,
            Some(Page::Video {
                user: "garlic_kitchen".into(),
                id: "7300000000000000001".into()
            })
        );
        assert_eq!(
            page("https://www.tiktok.com/tag/cooking"),
            Some(Page::Tag("cooking".into()))
        );
        assert_eq!(
            page("https://www.tiktok.com/discover/cooking-recipes"),
            Some(Page::Topic {
                words: "cooking recipes".into(),
                searched: false
            })
        );
        assert_eq!(
            page("https://www.tiktok.com/search?q=cooking%20recipes"),
            Some(Page::Topic {
                words: "cooking recipes".into(),
                searched: true
            })
        );
        assert_eq!(page("https://www.tiktok.com/explore"), Some(Page::Explore));
        assert_eq!(
            page("https://m.tiktok.com/@nasa"),
            Some(Page::Profile("nasa".into()))
        );
        assert_eq!(
            page("https://ads.tiktok.com/business/creativecenter/inspiration/popular/hashtag/pc/en?region=US"),
            Some(Page::Trends)
        );
        for other in [
            "https://www.tiktok.com/",
            "https://www.tiktok.com/search",
            "https://www.tiktok.com/@nasa/live",
            "https://www.tiktok.com/legal/terms",
            "https://nottiktok.com/tag/cooking",
            "https://example.com/@nasa",
        ] {
            assert_eq!(page(other), None, "{other}");
        }
    }

    #[test]
    fn a_search_is_opened_as_the_topic_of_its_words() {
        let searched = page("https://www.tiktok.com/search?q=Cooking%20Recipes").unwrap();
        assert_eq!(
            address(&searched).as_deref(),
            Some("https://www.tiktok.com/discover/cooking-recipes")
        );
        assert_eq!(address(&Page::Tag("cooking".into())), None);
    }

    #[test]
    fn a_video_is_its_caption_its_counts_and_its_comments() {
        let page = Page::Video {
            user: "garlic_kitchen".into(),
            id: "7300000000000000001".into(),
        };
        let comments = [answer(
            "https://www.tiktok.com/api/comment/list/?aweme_id=7300000000000000001&cursor=0",
            fixture!("comments.json"),
        )];
        let doc = document(&page, fixture!("video.html"), &comments).expect("a document");
        for needle in [
            "Ten cloves, one pan, zero regrets",
            "23500000 plays",
            "1958333 likes",
            "sound: original sound by garlic_kitchen",
            "#garlic #recipe #cooking",
            "@garlic_kitchen",
            "Captions: eng-US, spa-ES",
            "<source src=\"https://v16-webapp-prime.tiktok.com/video/tos/fixture/1/?mime_type=video_mp4\"",
            "<track kind=\"captions\" srclang=\"eng-US\"",
            "Comments (2 of 6519)",
            "@hungry_flatmate: Made this tonight",
            "5210 likes · 14 replies",
        ] {
            assert!(doc.contains(needle), "{needle} is missing from:\n{doc}");
        }
        // Without the comments the video is still the video, and says how to get them.
        let alone = document(&page, fixture!("video.html"), &[]).expect("a document");
        assert!(alone.contains("scroll=N opens the comments"), "{alone}");
        // A page that carries no video is not turned into an empty one.
        assert_eq!(document(&page, fixture!("shell.html"), &comments), None);
    }

    #[test]
    fn a_hashtag_is_its_totals_and_its_videos_once_each() {
        let page = Page::Tag("cooking".into());
        let answers = [
            answer(
                "https://www.tiktok.com/api/challenge/detail/?challengeName=cooking",
                fixture!("tag-detail.json"),
            ),
            answer(
                "https://www.tiktok.com/api/challenge/item_list/?cursor=0",
                fixture!("tag-items.json"),
            ),
            // The same round again, as a scrolled page asks for it twice at a boundary.
            answer(
                "https://www.tiktok.com/api/challenge/item_list/?cursor=30",
                fixture!("tag-items.json"),
            ),
        ];
        let doc = document(&page, "", &answers).expect("a document");
        assert!(
            doc.contains("568556729488 views · 19764742 videos"),
            "{doc}"
        );
        assert!(doc.contains("Videos (3)"), "{doc}");
        assert_eq!(doc.matches("@weeknight_wok</a>").count(), 1, "{doc}");
        assert!(
            doc.contains("href=\"https://www.tiktok.com/@slow_bread/video/7300000000000000003\""),
            "{doc}"
        );
        assert_eq!(document(&page, "", &[]), None);
    }

    #[test]
    fn a_search_says_where_its_videos_came_from() {
        let answers = [
            answer(
                "https://www.tiktok.com/api/seo/kap/video_list/?keyword=cooking-recipes",
                fixture!("topic-videos.json"),
            ),
            answer(
                "https://www.tiktok.com/api/seo/augmented_tdk/?x=1",
                fixture!("topic-about.json"),
            ),
            answer(
                "https://www.tiktok.com/api/search/general/preview/?keyword=c",
                fixture!("suggest.json"),
            ),
        ];
        let searched = Page::Topic {
            words: "cooking recipes".into(),
            searched: true,
        };
        let doc = document(&searched, "", &answers).expect("a document");
        assert!(doc.contains("unless the visitor is signed in"), "{doc}");
        assert!(has_its_list(&searched, &answers));
        assert!(doc.contains("Videos (2)"), "{doc}");
        assert!(doc.contains("Quick weekday dinners"), "{doc}");
        assert!(doc.contains("<li>cooking recipes chicken</li>"), "{doc}");
        let topic = Page::Topic {
            words: "cooking recipes".into(),
            searched: false,
        };
        let doc = document(&topic, "", &answers).expect("a document");
        assert!(!doc.contains("signed in"), "{doc}");
    }

    #[test]
    fn a_hashtag_sent_empty_is_read_from_its_topic_and_says_so() {
        let empty = r#"{"cursor":"0","hasMore":false,"statusCode":0}"#;
        let page = Page::Tag("cooking".into());
        let (there, list) = elsewhere(&page).expect("a topic");
        assert_eq!(there, "https://www.tiktok.com/discover/cooking");
        let asked = format!("https://www.tiktok.com{list}?keyword=cooking");
        let mut answers = vec![
            answer(
                "https://www.tiktok.com/api/challenge/detail/?x=1",
                fixture!("tag-detail.json"),
            ),
            answer(
                "https://www.tiktok.com/api/challenge/item_list/?cursor=0",
                empty,
            ),
        ];
        assert!(!has_its_list(&page, &answers));
        // Nothing anywhere: the totals, and what to do about the videos.
        let doc = document(&page, "", &answers).expect("a document");
        assert!(doc.contains("19764742 videos"), "{doc}");
        assert!(
            doc.contains("web_search(query=\"site:tiktok.com #cooking\")"),
            "{doc}"
        );
        // The topic had them.
        answers.push(answer(&asked, fixture!("topic-videos.json")));
        let doc = document(&page, "", &answers).expect("a document");
        assert!(
            doc.contains("files under the same word as a topic"),
            "{doc}"
        );
        assert!(doc.contains("Videos (2)"), "{doc}");
    }

    #[test]
    fn a_search_with_no_topic_is_read_from_the_hashtag_its_words_make() {
        let page = Page::Topic {
            words: "Slow Bread".into(),
            searched: true,
        };
        let (there, _) = elsewhere(&page).expect("a hashtag");
        assert_eq!(there, "https://www.tiktok.com/tag/slowbread");
        let answers = [
            answer(
                "https://www.tiktok.com/api/search/general/preview/?keyword=s",
                fixture!("suggest.json"),
            ),
            answer(
                "https://www.tiktok.com/api/challenge/item_list/?cursor=0",
                fixture!("tag-items.json"),
            ),
        ];
        assert!(!has_its_list(&page, &answers));
        let doc = document(&page, "", &answers).expect("a document");
        assert!(doc.contains("the hashtag the words make"), "{doc}");
        assert!(doc.contains("Videos (3)"), "{doc}");
        // Heard from, with nothing to show: said, with the way to find the videos.
        let doc = document(&page, "", &answers[..1]).expect("a document");
        assert!(
            doc.contains("web_search(query=\"site:tiktok.com Slow Bread\")"),
            "{doc}"
        );
        // Not heard from at all: not a document.
        assert_eq!(document(&page, "", &[]), None);
    }

    #[test]
    fn explore_a_profile_and_the_trends_are_read() {
        let explore = [answer(
            "https://www.tiktok.com/api/explore/item_list/?categoryType=120",
            fixture!("explore-items.json"),
        )];
        let doc = document(&Page::Explore, "", &explore).expect("explore");
        assert!(
            doc.contains("Videos (2)") && doc.contains("@slow_bread"),
            "{doc}"
        );

        let doc = document(
            &Page::Profile("garlic_kitchen".into()),
            fixture!("profile.html"),
            &[],
        )
        .expect("a profile");
        for needle in [
            "Garlic Kitchen (@garlic_kitchen)",
            "One pan. Too much garlic.",
            "2500000 followers · 434 following · 46200000 likes · 327 videos · verified",
            "Link in bio: example.test/recipes",
            "not signed in",
        ] {
            assert!(doc.contains(needle), "{needle} is missing from:\n{doc}");
        }

        let trends = [answer(
            "https://ads.tiktok.com/CreativeOne/KnowledgeAPI/GetHashtagList",
            fixture!("trends.json"),
        )];
        let doc = document(&Page::Trends, "", &trends).expect("trends");
        assert!(
            doc.contains("#harvestdinner") && doc.contains("rank 1 · 255199 posts"),
            "{doc}"
        );
        assert!(doc.contains("top creators: @garlic_kitchen"), "{doc}");
        assert!(
            doc.contains("href=\"https://www.tiktok.com/tag/leftovers\""),
            "{doc}"
        );
    }

    #[test]
    fn what_a_post_says_cannot_write_markup_into_the_document() {
        let hostile = fixture!("tag-items.json").replace(
            "Ten cloves, one pan, zero regrets",
            "<script>alert(1)</script><a href=\\\"https://evil.test\\\">x</a>",
        );
        let answers = [answer(
            "https://www.tiktok.com/api/challenge/item_list/",
            &hostile,
        )];
        let doc = document(&Page::Tag("cooking".into()), "", &answers).expect("a document");
        assert!(!doc.contains("<script>"), "{doc}");
        assert!(!doc.contains("href=\"https://evil.test\""), "{doc}");
    }

    #[test]
    fn a_video_page_says_where_its_file_and_its_captions_are() {
        let m = media(fixture!("video.html")).expect("media");
        assert!(
            m.play.starts_with("https://v16-webapp-prime.tiktok.com/"),
            "{m:?}"
        );
        assert_eq!(m.captions.len(), 2);
        assert_eq!(m.captions[0].0, "eng-US");
        assert_eq!(m.seconds, 21);
        assert_eq!(media(fixture!("shell.html")), None);
    }

    #[test]
    fn days_are_counted_from_1970() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_659_110_002), "2022-07-29");
        assert_eq!(day(951_782_400), "2000-02-29");
    }
}
