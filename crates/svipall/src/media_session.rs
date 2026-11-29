//! The session a page's media file belongs to.
//!
//! Some hosts hand a page the address of its video and then answer that address only to the
//! visitor the page was served to: the same cookies, the page as referer. A browser playing the
//! file sends both without being asked. The speech model listens to a file fetched outside the
//! browser, which sent neither and was answered 403.
//!
//! The reader that opened the page keeps, for the file it found there, the cookie header the
//! browser would send for it and the page's address. It is kept in this process only, for a
//! few minutes, keyed by the file; no value of it is written to a result, a log or the disk.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const KEPT_FOR: Duration = Duration::from_secs(600);
const MOST: usize = 32;

struct Kept {
    file: String,
    cookie: String,
    referer: String,
    at: Instant,
}

static KEPT: LazyLock<Mutex<Vec<Kept>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// A file's address without its query: the signature in the query is rewritten in transit.
fn key(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// The `Cookie` header a browser would send to `host`, from (name, value, domain) triples.
pub fn cookie_header<'a>(
    cookies: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
    host: &str,
) -> String {
    let host = host.to_ascii_lowercase();
    cookies
        .into_iter()
        .filter(|(_, _, domain)| {
            let d = domain.trim_start_matches('.').to_ascii_lowercase();
            !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")))
        })
        .map(|(name, value, _)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Keep the session for a media file found on `page_url`.
pub fn keep(file: &str, cookie: String, page_url: &str) {
    let Ok(mut kept) = KEPT.lock() else { return };
    let now = Instant::now();
    kept.retain(|k| now.duration_since(k.at) < KEPT_FOR && k.file != key(file));
    if kept.len() >= MOST {
        kept.remove(0);
    }
    kept.push(Kept {
        file: key(file).to_string(),
        cookie,
        referer: page_url.to_string(),
        at: now,
    });
}

/// The headers to send with a request for `file`, when a page that held it was read lately.
pub fn headers_for(file: &str) -> Vec<(String, String)> {
    let Ok(kept) = KEPT.lock() else {
        return Vec::new();
    };
    let now = Instant::now();
    kept.iter()
        .find(|k| k.file == key(file) && now.duration_since(k.at) < KEPT_FOR)
        .map(|k| {
            let mut out = vec![("referer".to_string(), k.referer.clone())];
            if !k.cookie.is_empty() {
                out.push(("cookie".to_string(), k.cookie.clone()));
            }
            out
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_goes_to_its_domain_and_the_hosts_under_it() {
        let jar = [
            ("chain", "abc", ".video-site.test"),
            ("sid", "s1", "www.video-site.test"),
            ("other", "x", "elsewhere.test"),
            ("bare", "b", "video-site.test"),
        ];
        assert_eq!(
            cookie_header(jar, "cdn.video-site.test"),
            "chain=abc; bare=b"
        );
        assert_eq!(
            cookie_header(jar, "www.video-site.test"),
            "chain=abc; sid=s1; bare=b"
        );
        assert_eq!(cookie_header(jar, "notvideo-site.test"), "");
    }

    #[test]
    fn a_kept_session_is_found_by_the_file_whatever_its_query() {
        keep(
            "https://cdn.video-site.test/v/1.mp4?sig=one",
            "chain=abc".into(),
            "https://www.video-site.test/watch/1",
        );
        let h = headers_for("https://cdn.video-site.test/v/1.mp4?sig=two&x=1");
        assert_eq!(
            h,
            vec![
                (
                    "referer".to_string(),
                    "https://www.video-site.test/watch/1".to_string()
                ),
                ("cookie".to_string(), "chain=abc".to_string()),
            ]
        );
        assert!(headers_for("https://cdn.video-site.test/v/2.mp4").is_empty());
    }
}
