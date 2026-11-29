//! svipall MCP server — rmcp based, stdio transport.
//! English only. Web exploration tools with a real tier ladder plus captcha tools.

use rmcp::{
    handler::server::{router::tool::ToolRouter, tool::Parameters},
    model::*,
    tool, tool_router, ErrorData as McpError, ServerHandler,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use futures::StreamExt;
use svipall_core::cache::{CacheMode, CachedPage};
use svipall_core::classify::WallKind;
use svipall_core::profiles::identity_seed_for;
use svipall_core::{budget, extraction};
use svipall_core::{
    classify_view, domain_from_url, throttle, Config, IdentityProfile, PageParts, PageView,
    ParseWants,
};
use svipall_http::{Engine, FetcherConfig, HttpFetcher, HttpRequest};
use svipall_solver::queue::{JobType, SolverJob};

use crate::browser::{named_profile, save_png, BrowserPool, BrowserTier, PageOpts};
use crate::progress::{CrawlEvent, EventKind, ProgressSink};
use crate::search;
use crate::solver_engine::SolveEngine;
use crate::tools::*;

/// Code-hosting URLs read through their API; the one hook is `github_or_page` in `fetch_json_inner`.
mod github;
mod video_look;

/// Extensions a crawl never follows, because there is no text behind them.
///
/// `.pdf`, `.xml`, `.rss`, `.atom` and `.json` used to be on this list, which meant the crawler
/// refused exactly the formats that carry readable content: PDFs, sitemaps and feeds.
const BINARY_EXT: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp", ".ico", ".zip", ".tar", ".mp4", ".mp3",
    ".avi", ".mov", ".css", ".js", ".woff", ".woff2", ".ttf", ".otf", ".eot", ".exe", ".dmg",
];

#[derive(Clone)]
pub struct SvipallServer {
    live_policy: Option<Arc<tokio::sync::Mutex<LivePolicy>>>,
    tool_router: ToolRouter<Self>,
    solver_state: Option<Arc<svipall_solver::AppState>>,
    /// The http tier's engine, and the identity everything else must agree with.
    fetcher: Arc<dyn HttpFetcher>,
    proxy_fetchers: Arc<StdMutex<HashMap<String, Arc<dyn HttpFetcher>>>>,
    identity: Arc<IdentityProfile>,
    /// The identity the http tier wears. Equal to `identity` unless `http_firefox` is set, in
    /// which case it is a coherent Firefox while the browser tiers stay Chrome.
    http_identity: Arc<IdentityProfile>,
    /// Page cache and version history. None when the database could not be opened; everything
    /// keeps working without it, just without caching.
    store: Option<Arc<svipall_core::cache::Store>>,
    pool: Arc<BrowserPool>,
    native_pool: Arc<BrowserPool>,
    traffic: Arc<anyhow::Result<svipall_core::traffic::Ledger>>,
    cfg: Arc<Config>,
    /// Tokenised human-dashboard URL, or None when the solver DB could not be opened.
    dashboard_url: Option<Arc<str>>,
    /// Advertising and tracking hosts, loaded on first use. Empty until then, empty forever on a
    /// machine that cannot reach the sources, and that is a working state rather than an error.
    blocklist: Arc<tokio::sync::OnceCell<svipall_core::blocklist::Blocklist>>,
    /// Where `web_search` finds each engine: the real hosts, or a test's fixture server.
    search_endpoints: Arc<search::Endpoints>,
}

struct LivePolicy {
    signature: String,
    current: Option<Arc<SvipallServer>>,
    retired: Vec<Arc<SvipallServer>>,
}

#[derive(Debug)]
struct VisitRefusal {
    kind: &'static str,
    seconds: u64,
    detail: String,
}

impl std::fmt::Display for VisitRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The limiter's own wording already names the seconds and the way out.
        if self.detail.ends_with('.') {
            return write!(f, "{}: {}", self.kind, self.detail);
        }
        write!(
            f,
            "{}: {}; wait {}s before retrying",
            self.kind, self.detail, self.seconds
        )
    }
}
impl std::error::Error for VisitRefusal {}

/// The parts of `web_status` beyond its summary, in the order they are added.
const STATUS_SECTIONS: &[&str] = &[
    "holds",
    "tiers",
    "exits",
    "reputation",
    "h3",
    "browser",
    "cache",
    "crawls",
    "profiles",
    "solver",
    "models",
    "identity",
];

/// The longest a visit waiting for a slot sleeps before asking again which lane it is in.
const RELANE_SECS: u64 = 2;
/// How long a visit that found a page's window full waits for a first answer to say what its
/// route serves, and how often it looks.
const LANE_GRACE: Duration = Duration::from_secs(8);
const LANE_POLL: Duration = Duration::from_millis(250);

/// What admitting one top-level visit cost before it went out.
#[derive(Debug, Default, Clone, Copy)]
struct Admitted {
    /// Time spent waiting for a slot or for a hold to end.
    waited: Duration,
    /// What was waited for: `visit_limit` or `cooldown`; empty when nothing was.
    waited_for: &'static str,
    /// Visits still free in the window after this one.
    visits_left: Option<u32>,
    /// The lane the visit was charged in, and so the window `visits_left` is counted in.
    lane: svipall_core::lane::Lane,
}

/// What a browser tier is being asked for, beyond the URL.
///
/// One value rather than five positional flags: the arguments are all booleans and options of the
/// same shapes, and a caller that swaps two of them compiles fine and behaves differently.
struct BrowserWants<'a> {
    text_only: bool,
    mobile: bool,
    proxy: Option<String>,
    profile: Option<&'a str>,
    /// Scroll rounds before reading the document; zero reads it as loaded.
    scroll: u32,
    /// This route met the same wall on its last visits and another route read the page: it
    /// looks, and does not wait the wall out again (`automatic::probe_is_spent`).
    spent_probe: bool,
    /// Use a profile that exists only for this fetch, and delete it afterwards.
    isolated: bool,
}

/// Somewhere to say how a long job is going.
///
/// Held only when the client asked for it. A progress notification sent to a client that never
/// requested one is noise it has no way to interpret, and the protocol says so.
#[derive(Clone)]
pub struct Progress {
    peer: rmcp::service::Peer<rmcp::RoleServer>,
    token: ProgressToken,
}

impl Progress {
    fn new(peer: rmcp::service::Peer<rmcp::RoleServer>, token: ProgressToken) -> Self {
        Self { peer, token }
    }
}

impl ProgressSink for Progress {
    fn report<'a>(&'a self, e: &'a CrawlEvent) -> futures::future::BoxFuture<'a, ()> {
        Box::pin(async move {
            // Failure is ignored on purpose: a client that has stopped listening must not take the
            // crawl down with it.
            let _ = self
                .peer
                .notify_progress(ProgressNotificationParam {
                    progress_token: self.token.clone(),
                    progress: e.pages_done as f64,
                    total: e.total.map(|t| t as f64),
                    message: Some(e.message()),
                })
                .await;
        })
    }
}

/// Raw bytes a tier came back with. Deliberately unparsed: the ladder parses once, afterwards,
/// with everything the caller asked for, instead of each tier parsing for its own purposes.
struct TierOutcome {
    status: u16,
    html: String,
    final_url: String,
    content_type: String,
    /// Rounds of scrolling done before the document was read, when the caller asked for it.
    scroll_rounds: Option<u32>,
    /// Response headers, for cache validators, `Retry-After`, and the vendor signs that arrive on
    /// no other channel.
    headers: Vec<(String, String)>,
    /// The names of the cookies this response left behind. **Names only** — a cookie value is a
    /// session secret and must never reach a log line or the outward JSON, and a name is all the
    /// evidence a vendor sign needs.
    cookies: Vec<String>,
    /// What the warm wait did and why it stopped. `None` at every other tier, because no other
    /// tier waits.
    warm: Option<Value>,
    /// Whether this attempt saw a challenge on the page, and what stood in its place when the
    /// wait ended: the page, the site's own refusal, or nothing it could name. See `passage`.
    challenged: bool,
    behind: crate::passage::Behind,
    /// The key this attempt's page is filed under when it was worth keeping. `None` when nothing
    /// was kept — an isolated fetch, the http tier, or a page not worth returning to.
    kept_key: Option<String>,
    /// Set when the response was a media file read for what it says rather than a page: what it
    /// was and what reading it found. The file is the answer, so no other tier is tried.
    media: Option<Value>,
    /// Set when the response was a document whose text is not all there to read: a PDF of
    /// scanned pages. A label, reported beside the content; no other tier would read it better.
    document: Option<Value>,
    /// Set when the body was a file rather than text: saved to `out_file` as served, described
    /// (type, size, sha256) instead of decoded, cut short, or over the in-memory cap. The file is
    /// the answer, so no other tier is tried. See `body`.
    file: Option<Value>,
}

impl TierOutcome {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Result of the whole ladder. `links` is filled when the caller asked for them (crawl), so the
/// crawler never re-parses a page the ladder already parsed.
pub struct FetchOutcome {
    pub value: Value,
    pub links: Vec<String>,
    pub final_url: String,
    /// The whole document when the ladder called it a wall; `value` carries 2 000 characters of
    /// it. A caller that reads markup rather than prose (a player's boot JSON on a page that is
    /// near-empty as text) needs the rest, and should not have to write a file to get it.
    pub blocked_body: Option<String>,
}

/// A screenshot and the JSON about it.
///
/// Two protocols want the same picture in different shapes — MCP as a second `Content`, REST as
/// base64 in the body — and only one of them should own the rule about when the picture is worth
/// sending at all. `inline` is that rule, decided once in `screenshot_json`.
pub struct ShotOutcome {
    pub value: Value,
    pub png: Vec<u8>,
    /// The caller asked for the picture and it is small enough to be worth carrying.
    pub inline: bool,
}

fn ok(mut v: Value) -> Result<CallToolResult, McpError> {
    // What a model reads, and only that: see `surface::slim_response`.
    crate::surface::slim_response(&mut v);
    Ok(CallToolResult::success(vec![Content::text(v.to_string())]))
}

/// The whole chain, every tool: `{:#}` on an error with context is "launching browser: <the
/// browser's own last words>", where `to_string` was "launching browser" and nothing to act on.
fn err<E: std::fmt::Display>(e: E) -> McpError {
    McpError::internal_error(format!("{e:#}"), None)
}

/// An error as a tool result carries it: the whole chain, on one line.
fn chain(e: &anyhow::Error) -> String {
    format!("{e:#}")
}

/// How much this installation should trust HTTP/3 with one domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum H3Plan {
    /// Not built, not enabled, behind an exit, not https, never advertised, or already refused.
    Off,
    /// Advertised and never tried from here: worth one cheap attempt.
    Probe,
    /// Advertised and known to deliver: ask for it first, with the full budget.
    Use,
}

fn build_fetcher(
    identity: &IdentityProfile,
    engine: Engine,
    proxy: Option<&str>,
) -> Arc<dyn HttpFetcher> {
    let mut cfg = FetcherConfig::new(identity.clone());
    cfg.engine = engine;
    cfg.proxy = proxy.map(str::to_string);
    svipall_http::build(cfg).unwrap_or_else(|e| {
        tracing::warn!("http engine: {e}; falling back to reqwest");
        let mut fallback = FetcherConfig::new(identity.clone());
        fallback.engine = Engine::Reqwest;
        fallback.proxy = proxy.map(str::to_string);
        svipall_http::build(fallback).expect("reqwest engine always builds")
    })
}

/// Whether this outcome is a gate answering rather than a page arriving, and which gate it was.
///
/// The gates at the top of `fetch_inner` all say the same thing in the same shape — a
/// `blocked_reason`, no attempts and no status — because none of them made a request. That is the
/// difference between "the site refused us", which is an answer worth keeping, and "we decided not
/// to ask", which leaves the URL exactly as untried as it was before.
fn never_requested(v: &Value) -> Option<&'static str> {
    let untried = v
        .get("attempts")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        && v.get("status").and_then(Value::as_u64).unwrap_or(0) == 0;
    if !untried {
        return None;
    }
    match v.get("blocked_reason").and_then(Value::as_str) {
        Some("address_budget") => Some("over_budget"),
        Some("cooldown") => Some("cooldown"),
        Some("visit_limit") => Some("visit_limit"),
        Some("traffic_state") => Some("traffic_state"),
        Some("timeout") if v["network_attempted"] == false => Some("timeout"),
        _ => None,
    }
}

/// Why a warm wait stopped.
///
/// One value, decided in one place, so the log line and the fetch JSON cannot disagree about it.
/// Before this the wait had four scattered `break`s and logged only one of them: an operator could
/// not tell a pass from a timeout from a refusal, and those are three different next moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WarmEnd {
    /// The page arrived, or turned into something no wait improves.
    Cleared,
    /// A not-found template, a login wall, a gate or a subscription stub. Waiting changes none of
    /// them.
    WallKindStop,
    /// The wall named this machine's address. Another exit is the only move.
    Blamed,
    Deadline,
    /// The page said it was nearly through, the deadline moved once, and it still did not arrive.
    ExtendedThenDeadline,
    /// The challenge was passed and the site's own server then refused. Nothing left to wait for.
    OriginRefused,
}

/// How long the headful tier gives a challenge it finds itself looking at.
///
/// Measured: an interstitial that needs nothing clears five to six seconds after its document
/// starts, and one that wants a tick gets it at six (`tick`). Twelve from the first look covers
/// both and the reload that follows. A strategy already at work is never cut short by it.
const CHALLENGE_WAIT_MS: u64 = 12_000;

impl WarmEnd {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cleared => "cleared",
            Self::WallKindStop => "wall-kind",
            Self::Blamed => "blamed",
            Self::Deadline => "deadline",
            Self::ExtendedThenDeadline => "extended-then-deadline",
            Self::OriginRefused => "origin-refused",
        }
    }
}

/// `audio`, `video` or `image` when a response is one, by its declared type. Container types that
/// hold sound are read as sound; a playlist or a manifest is text and is not one of these.
fn media_kind(content_type: &str) -> Option<&'static str> {
    let ct = content_type.trim().to_ascii_lowercase();
    let main = ct.split(';').next().unwrap_or("").trim();
    if main.contains("mpegurl") || main.contains("dash+xml") || main == "image/svg+xml" {
        return None;
    }
    match main.split('/').next() {
        Some("audio") => Some("audio"),
        Some("video") => Some("video"),
        Some("image") => Some("image"),
        _ if main == "application/ogg" => Some("audio"),
        _ => None,
    }
}

/// The attempt line for a tier that raised.
///
/// The whole chain, not the outermost context: "launching browser" says where it failed, and the
/// cause underneath — the browser's own last words, a missing display, a directory another
/// instance holds — is what the reader needs to do something about it. One line, so the report
/// stays a list.
fn exc_attempt(route: &str, e: &anyhow::Error, ms: u128) -> String {
    let chain = format!("{e:#}");
    let one_line = chain.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{route}: EXC {one_line} ({ms}ms)")
}

/// What the rendered page offered as a search box.
enum SearchBox {
    /// A form that is addressable by URL: the URL for the query, how it was found, and details.
    Url(String, &'static str, Value),
    /// A box that submits by POST or by script: the report to hand back as is.
    Unusable(Value),
    /// Nothing, with what was looked at.
    None(Vec<String>),
}

/// Evaluate `js` until it returns something other than null, or `budget` runs out. A zero budget
/// asks once.
async fn poll_js(page: &svipall_cdp::page::Page, js: &'static str, budget: Duration) -> Value {
    let deadline = Instant::now() + budget;
    loop {
        let v = page
            .evaluate(js)
            .await
            .ok()
            .and_then(|r| r.value().cloned())
            .unwrap_or(Value::Null);
        if !v.is_null() || Instant::now() >= deadline {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

/// Mark `exit` unreachable and say so, naming it without its credentials.
fn exit_down_note(domain: &str, exit: &str, cause: &str) -> String {
    svipall_core::exits::mark_down(exit, cause);
    crate::tunnels::wake();
    let shown = crate::browser::split_proxy_auth(exit).0;
    let next = if svipall_core::exits::has_alternative(domain, exit) {
        "The pool has another exit, and the next fetch leaves through it."
    } else {
        "It is this domain's only exit: start it again, or declare another with web_setup do=route."
    };
    format!(
        "exit_down: the exit {shown} could not be reached ({cause}). It is passed over for {}s and loses no standing with the site. {next}",
        svipall_core::exits::DOWN_SECS
    )
}

/// Should the wait stop now, and what would it say if asked why?
///
/// Pure, so the truth table — especially the extension, which is allowed exactly once and only on
/// the page's own word — is testable without a browser.
fn warm_should_stop(
    delivered: bool,
    kind: &WallKind,
    blamed: bool,
    past_deadline: bool,
    already_extended: bool,
    reports_progress: bool,
) -> Option<WarmEnd> {
    // Before `delivered`: a server's bare refusal is a few words that read as a page.
    if *kind == WallKind::Origin {
        return Some(WarmEnd::OriginRefused);
    }
    if delivered {
        return Some(WarmEnd::Cleared);
    }
    if matches!(
        kind,
        WallKind::NotFound
            | WallKind::Login
            | WallKind::Gate
            | WallKind::SoftNotFound
            | WallKind::Paywall
    ) {
        return Some(WarmEnd::WallKindStop);
    }
    // Before the deadline check: "this address is refused" is the more specific answer, and the
    // one that names the fix.
    if blamed {
        return Some(WarmEnd::Blamed);
    }
    if past_deadline {
        return match (already_extended, reports_progress) {
            (false, true) => None,
            (true, _) => Some(WarmEnd::ExtendedThenDeadline),
            _ => Some(WarmEnd::Deadline),
        };
    }
    None
}

fn is_local(domain: &str) -> bool {
    domain == "localhost"
        || domain.starts_with("127.")
        || domain == "::1"
        || domain == "[::1]"
        || domain.ends_with(".local")
        || domain.starts_with("192.168.")
        || domain.starts_with("10.")
}

fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{}", b)) || b.ends_with(&format!(".{}", a))
}

fn looks_binary(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    BINARY_EXT.iter().any(|e| path.ends_with(e))
}

/// Drop from a response every field that carries no information.
///
/// The tool definitions are read once per session; this envelope is read once per *page* — fifty
/// times in one `web_fetch_many`, hundreds in one crawl. Measured before this existed: 370
/// characters around a page whose content was 250, and sixty of them were `"exit":null`,
/// `"native_fallback":false` and a `final_url` that repeated the `url` character for character.
///
/// None of it is withholding. A `null` says exactly what the missing key says; a flag that is
/// false says what its absence says. Removed, each one turns into a signal — `native_fallback`
/// appears precisely when a native attempt was made — which is the same trade `optimization` and
/// `quality_reasons` already make. The fields that report a *state* rather than an event stay
/// unconditional: `identity_used` is how a caller learns their real device characteristics were
/// not exposed, and silence is not an acceptable way to say that.
fn strip_silent_fields(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else { return };
    if obj.get("final_url") == obj.get("url") {
        obj.remove("final_url");
    }
    if obj.get("native_fallback") == Some(&json!(false)) {
        obj.remove("native_fallback");
    }
    if obj.get("cooldown_seconds_left") == Some(&json!(0)) {
        obj.remove("cooldown_seconds_left");
    }
    drop_nulls(v);
}

/// Remove every `null` from an object and the objects under it.
///
/// Arrays are left alone on purpose: `extracted` rows and `tables` are tabular, and a column that
/// is null on one row and missing on the next is a ragged table rather than a smaller one.
fn drop_nulls(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        obj.retain(|_, x| !x.is_null());
        for child in obj.values_mut() {
            drop_nulls(child);
        }
    }
}

/// Put everything the fetch measured onto a response.
///
/// ▲ One place, so a page served from the cache is labelled exactly as the fetch labelled it. That
/// was the whole bug: the verdict was stored and re-applied on a hit while the optimisation level
/// and the substance label were not, so the same URL answered with six fields or three depending on
/// whether the cache happened to hold it, and nothing in the response said which had happened.
///
/// The verdict is always present on a delivered page — its absence would otherwise mean both
/// "nothing wrong with it" and "nobody looked". The reasons cost tokens only when there are any.
/// `optimization` is likewise always present when it was measured, so an *absent* field means
/// nobody measured it rather than "ordinary".
fn insert_quality(obj: &mut serde_json::Map<String, Value>, r: &svipall_core::quality::Record) {
    obj.insert("quality".into(), json!(r.integrity.verdict));
    if !r.integrity.reasons.is_empty() {
        obj.insert(
            "quality_reasons".into(),
            json!(r
                .integrity
                .reasons
                .iter()
                .map(|x| x.as_str())
                .collect::<Vec<_>>()),
        );
    }
    if let Some(opt) = &r.optimization {
        obj.insert("optimization".into(), json!(opt.level));
        if !opt.traits.is_empty() {
            obj.insert(
                "optimization_traits".into(),
                json!(opt.traits.iter().map(|t| t.as_str()).collect::<Vec<_>>()),
            );
        }
    }
    // What a trained classifier makes of the page, when this machine has one. Absent rather than
    // guessed: "svipall cannot say" and "this page is junk" must never read the same. It labels
    // and nothing else — the page is returned either way, in the same position, with the same
    // content.
    if let Some(sub) = &r.substance {
        obj.insert("substance".into(), json!(sub.label));
        obj.insert("substance_confidence".into(), json!(sub.confidence));
    }
}

/// Add to a page's verdict something only this caller could know.
///
/// A single fetch sees one page; a crawl sees the site around it, and so can say that what came
/// back was almost entirely the site's own furniture. The verdict is widened rather than recomputed
/// because the fetch already looked at evidence the crawl no longer holds.
fn add_quality_reason(
    obj: &mut serde_json::Map<String, Value>,
    reason: svipall_core::quality::Reason,
) {
    let list = obj
        .entry("quality_reasons")
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(arr) = list.as_array_mut() {
        if !arr.iter().any(|v| v.as_str() == Some(reason.as_str())) {
            arr.push(json!(reason.as_str()));
        }
    }
    // Any reason at all means the page is not whole. `partial` says something more specific than
    // `thin` and is left alone.
    if obj.get("quality").and_then(|v| v.as_str()) == Some("full") {
        obj.insert(
            "quality".into(),
            json!(svipall_core::quality::Verdict::Thin),
        );
    }
}

/// Everything stored beside a cached page, if the row was written by a build that recorded it.
fn stored_quality(raw: Option<&str>) -> Option<svipall_core::quality::Record> {
    svipall_core::quality::Record::parse(raw?)
}

/// Record one observation in its class's running distribution, and say where it fell.
///
/// The order matters and is the honest one: the page is added to the history *before* it is
/// placed in it, so a value is never compared against a distribution that excludes it. With a few
/// hundred observations the difference is a rounding error; with thirty it is the difference
/// between a percentile and a statement about everyone else.
///
/// Best effort throughout. A failed `kv` write must never fail a fetch — the worst case is one
/// page missing from a histogram.
fn calibrate(
    store: Option<&svipall_core::cache::Store>,
    class: &str,
    x: f32,
) -> Option<serde_json::Value> {
    use svipall_core::quality::calibration::Distribution;
    let store = store?;
    let key = svipall_core::quality::calibration::key(class);
    let mut dist = Distribution::parse(store.kv_get(&key).as_deref());
    dist.observe(x);
    let _ = store.kv_set(&key, &dist.to_json());
    match dist.percentile(x) {
        Some(p) => Some(json!({
            "percentile": p.value,
            "observations": p.observations,
            "band": p.band,
        })),
        // Said rather than omitted: "no percentile" and "the percentile is low" must not look the
        // same, and a caller shown neither would assume the second.
        None => dist.why_not().map(|why| json!({ "unavailable": why })),
    }
}

/// What this machine has learned about a site's own furniture.
fn site_template(
    store: Option<&svipall_core::cache::Store>,
    domain: &str,
) -> svipall_core::template::Template {
    match store {
        Some(s) => svipall_core::template::Template::parse(
            s.kv_get(&svipall_core::template::key(domain)).as_deref(),
        ),
        None => svipall_core::template::Template::default(),
    }
}

/// Take the site's frame off a page, and say so on the response.
///
/// ▲ Applied on a fresh fetch and on a cache hit alike, from the same persisted record, so the two
/// answer identically. The cache stores the page at full fidelity — this is a view of it, not a
/// rewrite of it, and clearing the record brings the furniture back.
///
/// The announcement is the other half. A result that changes between two sessions because a tool
/// learned something in between, and does not say so, is worse than one that never improved.
fn apply_template(
    obj: &mut serde_json::Map<String, Value>,
    template: &svipall_core::template::Template,
    markdown: &str,
    asked: bool,
) -> String {
    if !asked {
        return markdown.to_string();
    }
    let (out, applied) = template.strip(markdown);
    if applied.removed_blocks > 0 {
        obj.insert(
            "template".into(),
            json!({
                "learned_from": applied.learned_from,
                "removed_blocks": applied.removed_blocks,
            }),
        );
    }
    out
}

/// Send a result to a file and hand back the path.
///
/// The saving is the whole point: a path is twenty tokens and the content it stands in for is often
/// tens of thousands. Relative paths are rooted under `~/.svipall/out/` rather than the working
/// directory, so a tool call cannot be talked into writing anywhere it likes.
/// Where a named output file lands.
///
/// An absolute path is taken as written; a relative one keeps only its file name, so
/// `../../etc/passwd` becomes `passwd` under the output directory rather than an escape.
fn out_path(name: &str) -> anyhow::Result<std::path::PathBuf> {
    let root = svipall_core::config::home_dir().join("out");
    let requested = std::path::Path::new(name);
    let path = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested.file_name().unwrap_or(requested.as_os_str()))
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(path)
}

/// The part of a JSON body `json_path` names, as the content to return; `None` when there is no
/// projection to give, with the reason on the response and the content left whole — a path that
/// could not be applied must never cost the caller the page.
fn project_json(
    obj: &mut serde_json::Map<String, Value>,
    body: &str,
    content_type: &str,
    path: &str,
) -> Option<String> {
    let doc: Value = match serde_json::from_str(body.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(_) => {
            obj.insert(
                "json_path_error".into(),
                json!(format!(
                    "the body is not JSON ({}), so json_path was not applied; the whole content \
                     is returned",
                    if content_type.is_empty() {
                        "no content-type"
                    } else {
                        content_type
                    }
                )),
            );
            return None;
        }
    };
    match crate::json_select::select(&doc, path) {
        Ok(found) => {
            if found.is_null() {
                let keys: Vec<&str> = match &doc {
                    Value::Object(m) => m.keys().map(String::as_str).take(40).collect(),
                    Value::Array(a) => {
                        obj.insert(
                            "json_path_note".into(),
                            json!(format!(
                                "json_path matched nothing; the document is an array of {} \
                                 elements (start with [0] or [*])",
                                a.len()
                            )),
                        );
                        return Some("null".into());
                    }
                    _ => Vec::new(),
                };
                obj.insert(
                    "json_path_note".into(),
                    json!(format!(
                        "json_path matched nothing; the top-level keys are: {}",
                        keys.join(", ")
                    )),
                );
            }
            Some(serde_json::to_string_pretty(&found).unwrap_or_default())
        }
        Err(e) => {
            obj.insert("json_path_error".into(), json!(e));
            None
        }
    }
}

/// The file a fetch asked for when it asked for the file rather than its text: an `out_file` whose
/// name is not a text name. See `body::wants_text`.
fn raw_file_target(p: &WebFetchParams) -> Option<PathBuf> {
    let name = p.out_file.as_deref().filter(|n| !n.trim().is_empty())?;
    if crate::body::wants_text(name) {
        return None;
    }
    out_path(name).ok()
}

/// A sink that keeps the response line and stops the transfer before the first byte of the body:
/// what `web_probe` asks of a server.
#[derive(Default)]
struct HeadersOnly {
    status: u16,
    final_url: Option<String>,
    headers: Vec<(String, String)>,
}

impl svipall_http::BodySink for HeadersOnly {
    fn begin(
        &mut self,
        status: u16,
        final_url: &str,
        headers: &[(String, String)],
    ) -> anyhow::Result<()> {
        self.status = status;
        self.final_url = Some(final_url.to_string());
        self.headers = headers.to_vec();
        anyhow::bail!("stopped at the headers")
    }

    fn write(&mut self, _chunk: &[u8]) -> anyhow::Result<()> {
        anyhow::bail!("stopped at the headers")
    }
}

/// The tier outcome for a body that went to disk, was cut short, or would not fit: the file is the
/// answer, and the note is what stands in for its content.
fn file_outcome(sink: &crate::body::Sink, final_url: &str, mut info: Value) -> TierOutcome {
    if let Some(ms) = sink.first_byte_ms {
        info["first_byte_ms"] = json!(ms);
    }
    let note = if info["complete"] == true {
        crate::body::binary_note(&info, true)
    } else if info["partial"] == true {
        format!(
            "The download stopped after {} bytes: {}. The bytes so far are kept in {}; {}.",
            info["bytes_written"],
            info["error"].as_str().unwrap_or(""),
            info["part_file"].as_str().unwrap_or(""),
            info["next"].as_str().unwrap_or("call again to resume")
        )
    } else {
        info["error"].as_str().unwrap_or_default().to_string()
    };
    TierOutcome {
        status: sink.status,
        html: note,
        final_url: final_url.to_string(),
        content_type: "text/plain".into(),
        scroll_rounds: None,
        cookies: svipall_core::classify::cookie_names(&sink.headers),
        warm: None,
        challenged: false,
        behind: crate::passage::Behind::Unknown,
        kept_key: None,
        headers: sink.headers.clone(),
        media: None,
        document: None,
        file: Some(info),
    }
}

/// web_fetch_many's default total, in tokens. Measured (`tests/fetch_many.rs`): 25 long pages under
/// it serialise to 40 995 characters, envelopes included, against the ~50 000 at which clients
/// refused results.
const MANY_TOTAL_TOKENS: usize = 8_000;
/// The least any one page is cut to, however many URLs share the total: below this a page is a
/// title and a cursor, and the caller would be better served by `out_dir`.
const MANY_MIN_SHARE: usize = 150;
/// The serialised size past which a web_fetch_many answer is written to a file instead.
const MANY_CEILING_CHARS: usize = 45_000;
/// "No budget": a page going to a file is written whole.
const WHOLE: usize = 100_000_000;

/// Where `out_dir` lands: an absolute path as written, a relative one by its last component under
/// `~/.svipall/out/`, the same rule `out_file` follows.
fn out_dir_path(name: &str) -> anyhow::Result<PathBuf> {
    let requested = std::path::Path::new(name);
    let dir = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        svipall_core::config::home_dir()
            .join("out")
            .join(requested.file_name().unwrap_or(requested.as_os_str()))
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `03-example.com-docs-intro.md`: the position first, so the files sort in the order asked for.
fn page_file_name(i: usize, url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let mut slug: String = rest
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug: String = slug.trim_matches('-').chars().take(60).collect();
    format!("{:02}-{slug}.md", i + 1)
}

/// The whole web_fetch_many answer to `name` (`.jsonl`: one result per line), and back a summary
/// of each result small enough to read: where it ended up and whether it arrived.
fn many_to_file(out: Value, name: &str) -> Value {
    let results = out["results"].as_array().cloned().unwrap_or_default();
    let text = if name.to_ascii_lowercase().ends_with(".jsonl") {
        results
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        serde_json::to_string_pretty(&out).unwrap_or_default()
    };
    let summary: Vec<Value> = results
        .iter()
        .map(|r| {
            let mut s = serde_json::Map::new();
            for k in [
                "url",
                "status",
                "title",
                "chars",
                "blocked_reason",
                "same_text_as",
            ] {
                if let Some(v) = r.get(k) {
                    s.insert(k.into(), v.clone());
                }
            }
            Value::Object(s)
        })
        .collect();
    match write_out(name, &text) {
        Ok((path, bytes)) => json!({
            "count": results.len(),
            "corroboration": out["corroboration"],
            "out_file": path.to_string_lossy(),
            "bytes": bytes,
            "results": summary,
        }),
        Err(e) => json!({
            "count": results.len(),
            "out_file_error": format!("{e:#}"),
            "results": summary,
        }),
    }
}

/// Text to a file, with this machine's known address masked as it is in a response. Every text
/// file goes through here; a binary one never does.
fn write_out(name: &str, content: &str) -> anyhow::Result<(std::path::PathBuf, usize)> {
    let path = out_path(name)?;
    let (content, _) = svipall_core::own_ip::mask(content, &svipall_core::own_ip::known());
    std::fs::write(&path, &content)?;
    Ok((path, content.len()))
}

/// Path (with query) of a URL, for judging whether a request landed where it asked to.
fn path_of(url: &str) -> &str {
    match url.find("://") {
        Some(i) => match url[i + 3..].find('/') {
            Some(j) => &url[i + 3 + j..],
            None => "/",
        },
        None => url,
    }
}

/// Every way out of "there is no browser", in one message.
///
/// The old text was a single line naming one config key. When a tier is skipped the ladder still
/// delivers whatever the http tier managed, so the note has to say that too — otherwise the caller
/// reads a blocked_reason and assumes it got nothing.
/// Append the causes that live on this machine to a blocked page's note.
///
/// Both of these defeat every stealth measure in the project, both are invisible from the page, and
/// until now both were only ever said in a log nobody reads while a fetch was failing. Order is by
/// how completely each one explains the block: something rewriting the page beats something wrong
/// with the browser, and either beats the site.
pub(crate) fn local_causes(note: &str, injection: Option<&str>, browser: Option<&str>) -> String {
    let mut out = note.to_string();
    if let Some(what) = injection {
        out.push_str(&format!(
            " This page was modified by {what} before the site's own scripts ran; anti-bot vendors \
             see that. Exclude svipall and its browser from the product's web protection, or \
             disable its script injection, and try again."
        ));
    }
    if let Some(advice) = browser {
        out.push(' ');
        out.push_str(advice);
    }
    out
}

/// Could something on this machine explain this outcome?
///
/// Both local causes act on the browser: an injected script is seen by a page's own scripts, and
/// an old browser by a fingerprinting vendor. Neither turns a URL into a missing page, and neither
/// is involved when no browser ran, so they are said only about a wall met by a browser tier.
pub(crate) fn local_causes_can_matter(kind: &WallKind, tier: &str) -> bool {
    tier != "http"
        && matches!(
            kind,
            WallKind::Cloudflare
                | WallKind::Vendor
                | WallKind::Generic
                | WallKind::Hold
                | WallKind::Status
                | WallKind::Empty
        )
}

/// Keep this machine's public address out of what the caller reads.
///
/// A wall that prints "Your IP: …" is the one place a page reliably names the visitor, so a wall is
/// what it is learned from, and only when the request left without a proxy: through an exit the
/// address named is the exit's. Once learned it is masked on every later page that echoes it. The
/// replacement is a label, and the response counts it in `own_ip_masked`; nothing else changes.
///
/// A text file the fetch wrote (`out_file`, never a binary one) is masked on disk too: on a first
/// wall the file was written before the address was learned from it.
fn mask_own_ip(value: &mut Value, direct: bool) {
    use svipall_core::own_ip;
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let wall = obj.get("blocked_reason").is_some_and(|r| r.is_string());
    let mut ips = own_ip::known();
    if wall {
        let named = obj
            .get("content")
            .and_then(|c| c.as_str())
            .map(own_ip::labelled)
            .unwrap_or_default();
        if direct {
            own_ip::learn(&named);
        }
        ips.extend(named);
    }
    if ips.is_empty() {
        return;
    }
    let mut masked = mask_strings(value, &ips, false);
    let text_file = value["out_file"]
        .as_str()
        .filter(|_| !value["file"]["sha256"].is_string())
        .map(PathBuf::from);
    if let Some(path) = text_file {
        let n = mask_file(&path, &ips);
        if let (true, Ok(m)) = (n > 0, std::fs::metadata(&path)) {
            value["bytes"] = json!(m.len());
        }
        masked += n;
    }
    if masked > 0 {
        value["own_ip_masked"] = json!(masked);
    }
}

/// Mask a text file in place; how many addresses it held.
fn mask_file(path: &std::path::Path, ips: &[std::net::IpAddr]) -> usize {
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    let (out, n) = svipall_core::own_ip::mask(&text, ips);
    if n > 0 && std::fs::write(path, out).is_err() {
        return 0;
    }
    n
}

/// Every string a page's text can reach (content, title, table cells, extracted rows, a
/// snapshot, a diff's blocks, an action's output), masked. Addresses the caller gave are not page
/// text: anything under a key ending in `url` is left as it is, unless `urls` asks for those too.
fn mask_strings(v: &mut Value, ips: &[std::net::IpAddr], urls: bool) -> usize {
    match v {
        Value::String(s) => {
            let (out, n) = svipall_core::own_ip::mask(s, ips);
            if n > 0 {
                *s = out;
            }
            n
        }
        Value::Array(a) => a.iter_mut().map(|x| mask_strings(x, ips, urls)).sum(),
        Value::Object(o) => o
            .iter_mut()
            .filter(|(k, _)| urls || !k.to_ascii_lowercase().ends_with("url"))
            .map(|(_, x)| mask_strings(x, ips, urls))
            .sum(),
        _ => 0,
    }
}

/// A tool other than a fetch: it masks what is already known and learns nothing, because only a
/// wall fetched over this machine's own connection can say which address is this machine's.
fn mask_known_own_ip(mut value: Value) -> Value {
    mask_own_ip(&mut value, false);
    value
}

fn no_browser_hint() -> String {
    let platform = crate::provision::platform().unwrap_or("this platform");
    format!(
        "no Chromium-based browser found, so browser tiers are unavailable and the result below is \
         whatever the http tier managed. Any of these fixes it: (1) install Microsoft Edge or \
         Google Chrome — Edge ships with Windows; (2) web_setup(do=browser, action=\"install\") downloads \
         Chrome for Testing for {platform} (~190 MB) into ~/.svipall/browser; (3) set browser_path in \
         ~/.svipall/config.toml; (4) set the SVIPALL_BROWSER environment variable."
    )
}

thread_local! {
    /// Schema compilation problems from the current fetch, so they can be reported next to the
    /// result rather than swallowed or turned into a tool error.
    static SCHEMA_ERRORS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn take_schema_errors() -> Vec<String> {
    SCHEMA_ERRORS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Scheme, host **and port**. robots.txt is per origin, and an origin includes the port: rules
/// served on `:8443` do not govern `:443`, and looking one up under the bare host would both apply
/// the wrong rules and fetch robots.txt from the wrong place.
fn origin_of(url: &url::Url) -> Option<String> {
    Some(url.origin().ascii_serialization())
}

/// One robots.txt cache for the process: `robots_for` fills it, `robots_cached` only reads it.
fn robots_cache() -> &'static RobotsCache {
    static CACHE: std::sync::OnceLock<RobotsCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| StdMutex::new(HashMap::new()))
}

/// Parsed robots.txt per origin, with the time it was fetched.
type RobotsCache = StdMutex<HashMap<String, (Arc<svipall_core::Robots>, Instant)>>;

fn jump(tiers: &[String], i: usize, target: &str) -> usize {
    match tiers.iter().position(|t| t == target) {
        Some(j) if j > i => j,
        _ => i + 1,
    }
}

/// What a resumed crawl brings back from the database.
#[derive(Default)]
struct ResumeState {
    /// Still queued, with the score it was queued at.
    pending: Vec<(String, u16, f32)>,
    /// Already fetched, so it is neither refetched nor re-queued.
    done: Vec<String>,
}

impl SvipallServer {
    pub fn new(
        solver_state: Option<Arc<svipall_solver::AppState>>,
        cfg: Config,
        dashboard_url: Option<String>,
    ) -> Self {
        Self::with_store(solver_state, cfg, dashboard_url, None)
    }

    /// Same, with the page cache supplied rather than opened from `~/.svipall`. Tests use it to get a
    /// database of their own; `None` means the default one.
    pub fn with_store(
        solver_state: Option<Arc<svipall_solver::AppState>>,
        cfg: Config,
        dashboard_url: Option<String>,
        store: Option<Arc<svipall_core::cache::Store>>,
    ) -> Self {
        let pool = Arc::new(BrowserPool::new(cfg.clone()));
        let mut native_cfg = cfg.clone();
        native_cfg.browser_identity = "native".into();
        let native_pool = Arc::new(BrowserPool::new(native_cfg));
        let traffic = Arc::new(svipall_core::traffic::Ledger::open(
            &svipall_core::config::home_dir().join("traffic.sqlite3"),
        ));
        // The browser binary decides which Chrome we may claim to be; see IdentityProfile::resolve.
        let identity = IdentityProfile::resolve(pool.browser_major(), &cfg);
        let store = store.or_else(|| match svipall_core::cache::Store::open() {
            Ok(s) => Some(Arc::new(s)),
            Err(e) => {
                tracing::warn!("page cache unavailable, continuing without it: {e}");
                None
            }
        });
        // Said once per process. Two pools are built here (the native one too) and a live
        // configuration builds a server per change, so a warning issued per pool came out twice on
        // every CLI command and again on every reload — and advice repeated is advice skimmed.
        if let Some(advice) = pool.advice(crate::provision::known_stable_major(store.as_deref())) {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!("{advice}"));
        }
        let engine = Engine::resolve(&cfg.http_engine);
        // The http tier can wear Firefox while the browser tiers stay Chrome. A domain that never
        // needs a browser then presents a Firefox that is Firefox in TLS, headers and UA together.
        let http_identity = if cfg.http_firefox {
            IdentityProfile::resolve_firefox(&cfg)
        } else {
            identity.clone()
        };
        let fetcher = build_fetcher(&http_identity, engine, None);
        tracing::info!(
            "http engine: {} | identity: {:?} {} on {:?} (browser: Chrome {})",
            svipall_http::engine_report(fetcher.engine()),
            http_identity.engine,
            http_identity.chrome_major,
            http_identity.os,
            pool.identity().chrome_major
        );
        Self {
            live_policy: None,
            tool_router: Self::tool_router(),
            solver_state,
            fetcher,
            proxy_fetchers: Arc::new(StdMutex::new(HashMap::new())),
            http_identity: Arc::new(http_identity),
            identity: Arc::new(identity),
            store,
            pool,
            native_pool,
            traffic,
            cfg: Arc::new(cfg),
            dashboard_url: dashboard_url.map(Arc::from),
            blocklist: Arc::new(tokio::sync::OnceCell::new()),
            search_endpoints: Arc::new(search::Endpoints::default()),
        }
    }

    /// Point `web_search`'s engines somewhere else: a test's fixture server.
    pub fn with_search_endpoints(mut self, endpoints: search::Endpoints) -> Self {
        self.search_endpoints = Arc::new(endpoints);
        self
    }

    /// Long-running transports refresh policy at request boundaries. Tests and benchmarks keep
    /// their explicitly supplied configuration unless they opt in to this application behavior.
    pub fn with_live_configuration(mut self) -> Self {
        let current = Arc::new(self.clone());
        self.live_policy = Some(Arc::new(tokio::sync::Mutex::new(LivePolicy {
            signature: serde_json::to_string(self.cfg.as_ref()).unwrap_or_default(),
            current: Some(current),
            retired: Vec::new(),
        })));
        self
    }

    pub async fn active(&self) -> anyhow::Result<Arc<Self>> {
        let Some(live) = &self.live_policy else {
            return Ok(Arc::new(self.clone()));
        };
        let mut state = live.lock().await;
        let mut cfg = svipall_core::config::load_in(&svipall_core::config::home_dir())?;
        let signature = serde_json::to_string(&cfg)?;
        if signature != state.signature {
            crate::provision::ensure_browser(&mut cfg).await?;
            let next = Arc::new(Self::with_store(
                self.solver_state.clone(),
                cfg,
                self.dashboard_url.as_ref().map(|s| s.to_string()),
                self.store.clone(),
            ));
            let old = state.current.replace(next).unwrap_or_else(|| {
                let mut old = self.clone();
                old.live_policy = None;
                Arc::new(old)
            });
            state.retired.push(old);
            state.signature = signature;
        }
        // In-flight calls own an Arc and explicitly opened browser sessions retain their pool.
        // Completed generations can close immediately; a configuration update never interrupts
        // a request that already started.
        let mut i = 0;
        while i < state.retired.len() {
            if Arc::strong_count(&state.retired[i]) == 1
                && state.retired[i].pool.session_ids().await.is_empty()
            {
                let old = state.retired.remove(i);
                old.pool.shutdown().await;
                old.native_pool.shutdown().await;
            } else {
                i += 1;
            }
        }
        Ok(state.current.clone().unwrap_or_else(|| {
            let mut current = self.clone();
            current.live_policy = None;
            Arc::new(current)
        }))
    }

    pub async fn reap_configuration(&self) {
        if let Ok(active) = self.active().await {
            active.pool.reap_idle().await;
            active.native_pool.reap_idle().await;
        }
    }

    pub fn solve_engine(&self) -> SolveEngine {
        match &self.solver_state {
            Some(state) => SolveEngine::with_state(self.pool.clone(), &self.cfg, state.clone()),
            None => SolveEngine::new(self.pool.clone(), &self.cfg),
        }
    }

    pub async fn shutdown_configuration(&self) {
        crate::tunnels::stop_all().await;
        self.pool.shutdown().await;
        self.native_pool.shutdown().await;
        if let Some(live) = &self.live_policy {
            let state = live.lock().await;
            if let Some(current) = &state.current {
                current.pool.shutdown().await;
                current.native_pool.shutdown().await;
            }
            for old in &state.retired {
                old.pool.shutdown().await;
                old.native_pool.shutdown().await;
            }
        }
    }

    /// Serve a cached copy when the caller allows it and the copy is still fresh.
    ///
    /// Only the http tier revalidates: a 304 is worth having there, whereas a browser tier has to
    /// render the page regardless and would save nothing.
    fn cache_lookup(&self, p: &WebFetchParams, mode: CacheMode) -> Option<(CachedPage, bool)> {
        if !mode.may_read() {
            return None;
        }
        // A dev server changes under you, so a local URL is not cached unless the caller asked
        // for caching by name. An explicit `cache:` is an instruction, not a default.
        if is_local(&domain_from_url(&p.url)) && p.cache.is_none() {
            return None;
        }
        let store = self.store.as_ref()?;
        let hit = store.get(&p.url)?;
        Some((hit.clone(), hit.is_fresh()))
    }

    /// robots.txt for a URL's origin, cached for an hour.
    ///
    /// A 4xx means there are no rules. A 5xx or a timeout is treated as "allow", which departs
    /// from RFC 9309's "disallow everything": for a tool an operator runs on their own machine, a
    /// transient 503 on robots.txt should not quietly make a domain unreachable.
    /// Boxed because fetching robots.txt goes through the ladder, which consults robots.txt: the
    /// cycle is one level deep at runtime (the inner fetch says `ignore`) but the compiler sees a
    /// recursive async fn and needs the indirection.
    fn robots_for<'a>(
        &'a self,
        url: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Option<svipall_core::Robots>> + Send + 'a>,
    > {
        Box::pin(async move {
            let cache = robots_cache();
            let parsed = url::Url::parse(url).ok()?;
            let origin = origin_of(&parsed)?;
            if let Some(r) = self.robots_cached(url) {
                return Some(r);
            }
            let out = self
                .fetch_json(WebFetchParams {
                    url: format!("{origin}/robots.txt"),
                    extraction: Some("html".into()),
                    // A sitemap is not prose and must not go through the token budget: trimmed at
                    // eight thousand tokens, a fifty-thousand-URL sitemap becomes a few hundred
                    // URLs and the crawl silently misses the rest.
                    max_tokens: Some(1_000_000),
                    max_tier: Some("http".into()),
                    timeout: Some(5_000),
                    cache: Some("bypass".into()),
                    robots: Some("ignore".into()),
                    ..Default::default()
                })
                .await;
            let status = out
                .value
                .get("status")
                .and_then(|s| s.as_u64())
                .unwrap_or(0);
            let body = out
                .value
                .get("content")
                .and_then(|c| c.as_str())
                .unwrap_or_default();
            // Only a 2xx is a real robots.txt. Anything else means "no rules we can see".
            let robots = if (200..300).contains(&status) {
                svipall_core::Robots::parse(body)
            } else {
                svipall_core::Robots::default()
            };
            cache
                .lock()
                .unwrap()
                .insert(origin, (Arc::new(robots.clone()), Instant::now()));
            Some(robots)
        })
    }

    /// robots.txt for an origin *only if it has already been fetched*.
    ///
    /// A single `web_fetch` a person asked for should not cost a second request just to annotate
    /// the answer, so `warn` reports what it already knows and stays silent otherwise. Crawling,
    /// which obeys, goes through `robots_for` and does pay for the fetch.
    fn robots_cached(&self, url: &str) -> Option<svipall_core::Robots> {
        let parsed = url::Url::parse(url).ok()?;
        let origin = origin_of(&parsed)?;
        let cache = robots_cache().lock().unwrap();
        let (r, at) = cache.get(&origin)?;
        (at.elapsed() < Duration::from_secs(3600)).then(|| (**r).clone())
    }

    /// Whether robots.txt allows this exact URL, given what is already known about the origin.
    fn robots_allows(&self, url: &str, robots: &svipall_core::Robots) -> bool {
        let Ok(parsed) = url::Url::parse(url) else {
            return true;
        };
        let path = match parsed.query() {
            Some(q) => format!("{}?{}", parsed.path(), q),
            None => parsed.path().to_string(),
        };
        robots.allows("svipall", &path)
    }

    /// Where a human can solve what svipall could not. Carries the per-run token.
    fn dashboard(&self) -> &str {
        self.dashboard_url
            .as_deref()
            .unwrap_or("the dashboard (unavailable: solver DB failed to open)")
    }

    /// Where this installation is allowed to go.
    ///
    /// Built per call rather than cached: it is three vector clones against a network request, and
    /// an operator who edits the config expects the next fetch to obey it.
    fn origin_policy(&self) -> svipall_core::policy::OriginPolicy {
        svipall_core::policy::OriginPolicy {
            allow: self.cfg.allow_origins.clone(),
            block: self.cfg.block_origins.clone(),
            refuse_private: self.cfg.refuse_private_addresses,
            local_roots: if self.cfg.local_roots.is_empty() {
                vec![svipall_core::config::home_dir().join("in")]
            } else {
                self.cfg.local_roots.iter().map(PathBuf::from).collect()
            },
        }
    }

    /// What this schema's selectors found the last time they ran on this domain, so a selector a
    /// redesign broke can be relocated. Empty without a store, without a schema, or on a first
    /// visit.
    fn selector_memory(
        &self,
        p: &WebFetchParams,
        url: &str,
    ) -> svipall_core::extraction::Fingerprints {
        let (Some(store), Some(schema)) = (self.store.as_ref(), p.schema.as_ref()) else {
            return Default::default();
        };
        let name = schema
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("items");
        svipall_core::selectors::load(store, &domain_from_url(url), name)
    }

    /// Rows to a file named by its extension, the way `web_crawl` has always done it. Returns
    /// false when the name carries no format, after saying so in the result.
    fn export_rows_into(obj: &mut serde_json::Map<String, Value>, name: &str, rows: &[Value]) {
        match svipall_core::export::Format::of(name) {
            Some(format) => {
                let text = svipall_core::export::render(rows, format);
                match write_out(name, &text) {
                    Ok((path, bytes)) => {
                        obj.insert("out_file".into(), json!(path.to_string_lossy()));
                        obj.insert("format".into(), json!(format.name()));
                        obj.insert("bytes".into(), json!(bytes));
                        obj.insert("rows".into(), json!(rows.len()));
                    }
                    Err(e) => {
                        // Returning the rows instead would defeat the request in the most
                        // expensive way available.
                        obj.insert("out_file_error".into(), json!(e.to_string()));
                    }
                }
            }
            None => {
                obj.insert(
                    "out_file_error".into(),
                    json!(
                        "name the file .csv, .json or .jsonl so the format is not \
                           something the two of us can disagree about"
                    ),
                );
            }
        }
    }

    /// Markup handed over inline or read from a local file, shaped like a response so the rest of
    /// the http tier — document sniffing, parsing, classification — does not know the difference.
    async fn local_response(url: &str) -> anyhow::Result<svipall_http::HttpResponse> {
        let (body, content_type) = if let Some(html) = url.strip_prefix("raw:") {
            (html.as_bytes().to_vec(), "text/html".to_string())
        } else {
            let path = svipall_core::policy::file_url_path(url)
                .ok_or_else(|| anyhow::anyhow!("not a file URL"))?;
            let body = tokio::fs::read(&path).await?;
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let ct = match ext.as_str() {
                "html" | "htm" | "xhtml" => "text/html",
                "pdf" => "application/pdf",
                "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "pptx" => {
                    "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                }
                "odt" => "application/vnd.oasis.opendocument.text",
                "ods" => "application/vnd.oasis.opendocument.spreadsheet",
                "odp" => "application/vnd.oasis.opendocument.presentation",
                "epub" => "application/epub+zip",
                "rtf" => "application/rtf",
                "doc" => "application/msword",
                "csv" => "text/csv",
                "xml" | "rss" | "atom" => "application/xml",
                "json" => "application/json",
                // Read for what they say, not decoded as text.
                "mp3" => "audio/mpeg",
                "m4a" => "audio/mp4",
                "wav" => "audio/wav",
                "ogg" | "oga" | "opus" => "audio/ogg",
                "flac" => "audio/flac",
                "mp4" | "m4v" => "video/mp4",
                "webm" => "video/webm",
                "mov" => "video/quicktime",
                "mkv" => "video/x-matroska",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "tif" | "tiff" => "image/tiff",
                "bmp" => "image/bmp",
                _ => "text/plain",
            };
            (body, ct.to_string())
        };
        Ok(svipall_http::HttpResponse {
            status: 200,
            final_url: url.to_string(),
            headers: Vec::new(),
            content_type,
            body,
            http_version: "local",
        })
    }

    /// The advertising and tracking hosts, fetched at most once per run.
    ///
    /// Behind a `OnceCell` rather than loaded at startup: most runs never turn this on, and a
    /// hundred thousand lines parsed for a fetch that was going to be a single page is a cost
    /// nobody asked for.
    async fn ad_hosts(&self) -> &svipall_core::blocklist::Blocklist {
        self.blocklist
            .get_or_init(|| async {
                crate::blocklists::load(&self.cfg.blocklist_sources, &self.identity).await
            })
            .await
    }

    /// The page cache, for a caller that needs to read what this installation has seen — the
    /// CLI's training-set export, which is the only thing outside the server that does.
    pub fn store(&self) -> Option<&Arc<svipall_core::cache::Store>> {
        self.store.as_ref()
    }

    /// Every operation the router carries out, by name: what the REST API and the CLI mirror one
    /// for one, and what a 1.x client may still call.
    ///
    /// The `#[tool_router]` macro generates a private `tool_router()`, so this accessor is the way
    /// in. It exists for one caller: the conformance test that fails when a new `#[tool]` is
    /// neither a REST route nor a named exclusion, which is what keeps `rest::ROUTES` from quietly
    /// falling behind `server.rs`.
    pub fn tool_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        names
    }

    /// The tool list exactly as `tools/list` hands it to the client: the twelve tools of
    /// `surface`, not the operations behind them. The model reads all of it, on every request,
    /// before choosing.
    pub fn tools(&self) -> Vec<rmcp::model::Tool> {
        crate::surface::tools()
    }

    /// The schema an operation's arguments are checked against, slimmed the way a listing was.
    pub fn operation_schema(&self, name: &str) -> Option<serde_json::Map<String, Value>> {
        let route = self.tool_router.map.get(name)?;
        let mut schema = (*route.attr.input_schema).clone();
        slim_schema(&mut schema);
        Some(schema)
    }

    /// What an operation does: its `#[tool]` doc comment, else the doc comment of its parameter
    /// struct. The generated REST reference (`docs/reference/rest.md`) is written from this, so a
    /// route's docs move with its code. `None` when neither says anything.
    pub fn operation_description(&self, name: &str) -> Option<String> {
        let route = self.tool_router.map.get(name)?;
        route
            .attr
            .description
            .as_ref()
            .map(|d| d.to_string())
            .or_else(|| {
                route
                    .attr
                    .input_schema
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .filter(|d| !d.trim().is_empty())
    }

    /// The config this server was built with, for a caller that has to bind a port or size a queue.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn pool(&self) -> Arc<BrowserPool> {
        self.pool.clone()
    }

    pub fn fetcher(&self) -> Arc<dyn HttpFetcher> {
        self.fetcher.clone()
    }

    fn fetcher_for(&self, proxy: Option<&str>) -> Arc<dyn HttpFetcher> {
        let Some(p) = proxy else {
            return self.fetcher.clone();
        };
        let mut map = self.proxy_fetchers.lock().unwrap();
        // A pool of exits means a client per exit; bounded so a long session over many domains
        // does not keep every client it ever built. Evict one, not all: `clear()` here threw away
        // the cookie jar of every exit to make room for one, so a pool of ten lost every session
        // it held whenever the eleventh domain showed up.
        if map.len() >= 16 && !map.contains_key(p) {
            if let Some(victim) = map.keys().next().cloned() {
                map.remove(&victim);
            }
        }
        map.entry(p.to_string())
            .or_insert_with(|| {
                // The exit's country, not the machine's: an `accept-language` from home leaving
                // through a proxy abroad is a one-line check any site can run.
                let identity = svipall_core::exits::identity_for_exit(&self.http_identity, Some(p));
                build_fetcher(&identity, Engine::resolve(&self.cfg.http_engine), Some(p))
            })
            .clone()
    }

    /// Charge a page opened outside the ladder.
    ///
    /// `throttle` charges every rung the ladder walks, but a browser opened by `web_act`,
    /// `web_snapshot`, `web_capture`, `web_map`, `web_site_search`, `web_screenshot`, `web_video`,
    /// `browser_open` or the solver never passes through it — and those are real visits that a
    /// host scores exactly like a fetch. Left uncharged, an agent told "this address has spent its
    /// budget" could go on spending it through any of them, which would make the whole ledger a
    /// suggestion.
    ///
    /// `web_route check` is deliberately not here: it is a probe of the operator's own exits, and
    /// charging it would make diagnosing a pool cost the thing the pool exists to protect.
    async fn charge_visit(
        &self,
        url: &str,
        tier: BrowserTier,
        proxy: Option<&str>,
    ) -> anyhow::Result<()> {
        let domain = domain_from_url(url);
        if is_local(&domain) {
            return Ok(());
        }
        // A browser opening an address is a visitor to a page, whatever the address serves.
        let lane = svipall_core::lane::Lane::Page;
        self.admit_waiting(&domain, proxy, Duration::from_secs(30), || Some(lane))
            .await?;
        self.pace_visit(&domain, proxy, tier.as_str(), lane, 0)
            .await?;
        let left = self.pending_hold(&domain, proxy)?;
        anyhow::ensure!(left == 0, "cooldown: wait {left}s before retrying");
        Ok(())
    }

    async fn pace_visit(
        &self,
        domain: &str,
        proxy: Option<&str>,
        tier: &str,
        lane: svipall_core::lane::Lane,
        declared_ms: u64,
    ) -> anyhow::Result<()> {
        // The lane's gap, or the one the host named for itself when that is longer.
        let minimum = lane.min_interval_ms(&self.cfg).max(declared_ms);
        let ledger = self
            .traffic
            .as_ref()
            .as_ref()
            .map_err(|e| anyhow::anyhow!("traffic ledger unavailable: {e}"))?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        let delay = ledger.pace(domain, proxy, now_ms, minimum)?;
        tokio::time::sleep(Duration::from_millis(delay)).await;
        throttle::throttle_in(domain, proxy, tier, Duration::from_millis(minimum), lane).await;
        Ok(())
    }

    /// The page as one of the alternates it declares, when one of them holds its content: the
    /// document to read in its place, and what it was read from. At most two are asked, each
    /// with a plain request at the first tier, paced like any visit to a data route.
    async fn read_alternate(
        &self,
        p: &WebFetchParams,
        html: &str,
        page_url: &str,
        proxy: Option<&str>,
        local: bool,
    ) -> Option<(String, String)> {
        const ASKED: usize = 2;
        let declared = svipall_core::alternate::declared(html, page_url);
        if declared.is_empty() {
            return None;
        }
        let title = svipall_core::alternate::page_title(html);
        for alternate in declared.into_iter().take(ASKED) {
            let mut ask = p.clone();
            ask.url = alternate.url.clone();
            ask.method = None;
            ask.body = None;
            ask.out_file = None;
            let mut headers = ask.headers.take().unwrap_or_default();
            headers.retain(|k, _| !k.eq_ignore_ascii_case("accept"));
            headers.insert("Accept".into(), alternate.kind.accept().into());
            ask.headers = Some(headers);
            if !local {
                let domain = domain_from_url(&alternate.url);
                if self
                    .pace_visit(&domain, proxy, "http", svipall_core::lane::Lane::Data, 0)
                    .await
                    .is_err()
                {
                    continue;
                }
            }
            let Ok(answer) = self.tier_http(&ask, proxy, None).await else {
                continue;
            };
            if !(200..300).contains(&answer.status) {
                continue;
            }
            if let Some(document) =
                svipall_core::alternate::document(alternate.kind, &answer.html, &title, page_url)
            {
                return Some((
                    document,
                    format!("{} at {}", alternate.kind.name(), alternate.url),
                ));
            }
        }
        None
    }

    /// The gap this address's host declared for itself, in milliseconds; zero when it named
    /// none. A tenth longer than declared: a host that counts one request a second refuses the
    /// one that arrives 998 milliseconds after the last, and the network decides which that is.
    fn declared_gap_ms(url: &str, proxy: Option<&str>) -> u64 {
        svipall_core::lane::declared(url, proxy).map_or(0, |pace| {
            pace.gap_ms + pace.gap_ms / 10 + u64::from(pace.gap_ms > 0) * 20
        })
    }

    /// The address budget, which no wait fixes: checked on every rung, charged by `throttle`.
    fn reputation_ok(&self, domain: &str, proxy: Option<&str>) -> Result<(), VisitRefusal> {
        match svipall_core::reputation::refusal(domain, proxy) {
            Some(r) => Err(VisitRefusal {
                kind: "address_budget",
                seconds: r.seconds_left,
                detail: "address budget is exhausted".into(),
            }),
            None => Ok(()),
        }
    }

    /// Charge one top-level visit, waiting for a free slot or for a hold to end when that fits in
    /// `budget`, and refusing with the exact seconds when it does not.
    ///
    /// The window is never turned into a hold: a full one is a wait for its oldest visit to leave.
    /// The loop asks again after each wait, because another session on this machine may have
    /// taken the slot in the meantime.
    ///
    /// `lane` is asked again on every turn as well. Thirty reads of an address nobody has visited
    /// start together as thirty pages; the first answer says what the route serves, and the ones
    /// still waiting for a page's slot are admitted as what they are.
    async fn admit_waiting(
        &self,
        domain: &str,
        proxy: Option<&str>,
        budget: Duration,
        lane: impl Fn() -> Option<svipall_core::lane::Lane>,
    ) -> Result<Admitted, VisitRefusal> {
        use svipall_core::traffic::Admission;
        let started = Instant::now();
        let mut waited_for = "";
        loop {
            let found = lane();
            let lane = found.unwrap_or_default();
            let left = budget.saturating_sub(started.elapsed());
            let fits = |secs: u64| Duration::from_secs(secs) < left;
            let (kind, seconds) = if let Some(s) = svipall_core::check_cooldown(domain) {
                ("cooldown", s)
            } else {
                self.reputation_ok(domain, proxy)?;
                let traffic_state = |e: &dyn std::fmt::Display| VisitRefusal {
                    kind: "traffic_state",
                    seconds: 0,
                    detail: e.to_string(),
                };
                let ledger = self
                    .traffic
                    .as_ref()
                    .as_ref()
                    .map_err(|e| traffic_state(e))?;
                match ledger
                    .reserve_in(
                        domain,
                        proxy,
                        lane,
                        &self.cfg,
                        svipall_core::automatic::now(),
                    )
                    .map_err(|e| traffic_state(&e))?
                {
                    Admission::Granted { visits_left } => {
                        return Ok(Admitted {
                            waited: started.elapsed(),
                            waited_for,
                            visits_left: Some(visits_left),
                            lane,
                        })
                    }
                    Admission::Full { wait } => ("visit_limit", wait),
                    Admission::Held { wait } => ("cooldown", wait),
                }
            };
            // A page's window is full, but nothing says yet that this route serves pages: a
            // first answer is on its way from a visit that started with this one.
            if kind == "visit_limit"
                && found.is_none()
                && started.elapsed() + LANE_POLL < budget.min(LANE_GRACE)
            {
                tokio::time::sleep(LANE_POLL).await;
                continue;
            }
            if !fits(seconds) {
                return Err(VisitRefusal {
                    kind,
                    seconds,
                    detail: crate::steer::limiter_refusal(
                        kind,
                        seconds,
                        domain,
                        lane.limit(&self.cfg),
                        self.cfg.request_window_seconds,
                    ),
                });
            }
            waited_for = kind;
            // A full window is looked at again within `RELANE_SECS`: the lane may have changed.
            let nap = if kind == "visit_limit" {
                seconds.min(RELANE_SECS)
            } else {
                seconds
            };
            tokio::time::sleep(Duration::from_secs(nap)).await;
        }
    }

    fn pending_hold(&self, domain: &str, proxy: Option<&str>) -> anyhow::Result<u64> {
        let ledger = self
            .traffic
            .as_ref()
            .as_ref()
            .map_err(|e| anyhow::anyhow!("traffic ledger unavailable: {e}"))?;
        Ok(ledger
            .remaining(domain, proxy, svipall_core::automatic::now())?
            .max(svipall_core::throttle::cooldown_left(domain)))
    }

    /// The exit a domain leaves through now: one of its pool, or its single route, or none.
    fn exit_for(&self, domain: &str) -> Option<String> {
        svipall_core::exits::choose_for_fetch(
            domain,
            svipall_core::exits::Strategy::parse(&self.cfg.exit_strategy),
        )
    }

    /// The newest stable Chrome major the provisioner has learned, from the store.
    ///
    /// Read rather than fetched: a status call is not the place to reach the network, and a tool
    /// that phones a release channel to answer "how are you" has a network dependency it does not
    /// need. `browser_setup` writes it whenever it looks the channel up for its own reasons.
    pub(crate) fn latest_stable_major(&self) -> Option<u16> {
        crate::provision::known_stable_major(self.store.as_deref())
    }

    fn remember_latest_stable(&self, version: &str) {
        crate::provision::remember_stable(self.store.as_deref(), version);
    }

    fn routes(&self) -> HashMap<String, String> {
        svipall_core::store::ROUTES.as_map()
    }

    fn is_html_type(content_type: &str) -> bool {
        content_type.is_empty() || content_type.contains("html") || content_type.contains("xhtml")
    }

    /// Everything the ladder will need from one document, decided before it is parsed so that a
    /// single parse can satisfy classification, the response body, the title and the crawl links.
    fn wants_for(
        p: &WebFetchParams,
        extraction_kind: &str,
        content_type: &str,
        final_url: &str,
        want_links: bool,
        memory: svipall_core::extraction::Fingerprints,
    ) -> ParseWants {
        // A schema request wants objects, not prose: skip markdown rendering entirely.
        let markdown = (Self::is_html_type(content_type)
            && extraction_kind == "markdown"
            && p.schema.is_none()
            && !p.tables.unwrap_or(false))
        .then(|| svipall_core::MarkdownOpts {
            main_content_only: p.main_content_only.unwrap_or(true),
            css_selector: p.css_selector.clone(),
            base_url: Some(final_url.to_string()),
            // The product runs the fitted defaults. The field exists so the benchmark can sweep
            // them; a tool parameter for it would ask the caller to tune an extractor.
            prune: None,
            vote: None,
            page_type: None,
        });
        // Compiled here, once per fetch. Errors are carried out rather than thrown: a mistyped
        // selector should name the offending field, not fail the whole request.
        let mut schema_errors = Vec::new();
        // `schema: "auto"` is the caller saying they have no selectors and would like the page to
        // supply them. Anything else is a schema they wrote.
        let induce_schema = p.schema.as_ref().and_then(|v| v.as_str()) == Some("auto");
        let schema = p.schema.as_ref().filter(|_| !induce_schema).and_then(|v| {
            match svipall_core::extraction::CompiledSchema::from_value(v) {
                Ok((c, errs)) => {
                    schema_errors.extend(errs);
                    Some(c.with_fingerprints(memory.clone()))
                }
                Err(e) => {
                    schema_errors.push(e);
                    None
                }
            }
        });
        SCHEMA_ERRORS.with(|c| *c.borrow_mut() = schema_errors);
        ParseWants {
            // Classification always needs the rendered text.
            text: true,
            title: true,
            markdown,
            links_base: want_links.then(|| final_url.to_string()),
            schema,
            induce_schema,
            schema_base_url: Some(final_url.to_string()),
            // The provenance observations read the byline and the publication date, so a caller
            // asking for the full quality breakdown needs the metadata whether or not they asked
            // for it separately. It is the same parse either way.
            metadata: p.include_metadata.unwrap_or(false) || p.include_quality.unwrap_or(false),
            metadata_base_url: Some(final_url.to_string()),
            links_detailed: (p.include_links.unwrap_or(false)
                || p.include_quality.unwrap_or(false))
            .then(|| final_url.to_string()),
            tables: p.tables.unwrap_or(false),
            // web_video asks for its own parse; a page fetch never needs the video elements.
            media: None,
            // Always: the degree of optimisation is reported on every delivered page, and there is
            // no second parse to collect it from later.
            signals: true,
        }
    }

    fn render_content(
        parts: &PageParts,
        html: &str,
        extraction: &str,
        content_type: &str,
        query: Option<&String>,
    ) -> String {
        let content = if !Self::is_html_type(content_type) || extraction == "html" {
            html.to_string()
        } else if extraction == "text" {
            parts.text.clone()
        } else {
            parts.markdown.clone().unwrap_or_default()
        };
        match query {
            Some(q) if !q.trim().is_empty() => extraction::bm25_filter(&content, q, 40),
            _ => content,
        }
    }

    /// Apply the token budget and fold the paging fields into the response.
    ///
    /// Ordering matters: relevance filtering (BM25) has already happened in `render_content`, so
    /// the budget trims what is left rather than keeping whatever happened to come first.
    fn budget_into(&self, value: &mut Value, content: String, p: &WebFetchParams) {
        self.budget_into_as(value, content, p, false);
    }

    /// The same, for content that is the body as it arrived rather than markdown made from it:
    /// paged by lines and returned byte for byte, because the block budget's trimming and blank
    /// line folding change a source file.
    fn budget_into_as(
        &self,
        value: &mut Value,
        content: String,
        p: &WebFetchParams,
        verbatim: bool,
    ) {
        // Asked for a file: the content goes there whole, and what comes back is a path. No token
        // budget applies, because the budget exists to protect a context this is bypassing.
        if let Some(name) = p.out_file.as_deref().filter(|n| !n.trim().is_empty()) {
            let obj = value.as_object_mut().expect("tool results are objects");
            match write_out(name, &content) {
                Ok((path, bytes)) => {
                    obj.insert("out_file".into(), json!(path.to_string_lossy()));
                    obj.insert("bytes".into(), json!(bytes));
                    obj.insert("chars".into(), json!(content.chars().count()));
                }
                Err(e) => {
                    // Falling back to returning the content would defeat the request in the most
                    // expensive way possible, so say so and return nothing.
                    obj.insert("out_file_error".into(), json!(e.to_string()));
                }
            }
            return;
        }
        let max = p.max_tokens.unwrap_or(self.cfg.max_tokens_per_fetch).max(1);
        let opts = budget::BudgetOpts {
            max_tokens: max,
            cursor: p.cursor.as_deref().and_then(budget::Cursor::decode),
            overlap_blocks: self.cfg.overlap_blocks,
        };
        let out = if verbatim {
            budget::take_lines(&content, &opts)
        } else {
            budget::take(&content, &opts)
        };
        let obj = value.as_object_mut().expect("tool results are objects");
        if p.cursor
            .as_deref()
            .is_some_and(|c| budget::Cursor::decode(c).is_none())
        {
            obj.insert("cursor_error".into(), json!(crate::steer::CURSOR_IGNORED));
        }
        obj.insert("chars".into(), json!(out.content.chars().count()));
        obj.insert("tokens_estimated".into(), json!(out.tokens));
        obj.insert("content".into(), Value::String(out.content));
        if out.truncated {
            obj.insert("truncated".into(), json!(true));
            obj.insert("blocks_returned".into(), json!(out.blocks_returned));
            obj.insert("total_blocks".into(), json!(out.total_blocks));
            if let Some(c) = out.next_cursor {
                // The view travels in the cursor, so the continuation is the same call with the
                // cursor added, whatever else the caller changes.
                let c = budget::Cursor::for_query(&c, p.query.as_deref());
                // A `raw:` url is the whole page; echoing it here would send it back twice.
                let url = if p.url.starts_with("raw:") {
                    "<the same raw: input>"
                } else {
                    p.url.as_str()
                };
                obj.insert(
                    "continue".into(),
                    json!(format!(
                        "Truncated: this part holds {} of the page's {} blocks. Next part: \
                         web_fetch(url=\"{}\", cursor=\"{c}\"{}); the cursor keeps this call's query.",
                        out.blocks_returned,
                        out.total_blocks,
                        url,
                        // The cursor carries the query, not the projection: a `json_path` has to
                        // be passed again, or the continuation pages another document.
                        p.json_path
                            .as_deref()
                            .filter(|j| !j.trim().is_empty())
                            .map(|j| format!(", json_path={j:?}"))
                            .unwrap_or_default()
                    )),
                );
                obj.insert("cursor".into(), json!(c));
            }
        }
        if out.stale_cursor {
            obj.insert("stale_cursor".into(), json!(true));
            obj.insert(
                "note".into(),
                json!("the page changed since that cursor was issued; restarted from the top"),
            );
        }
    }

    // ---- tiers -----------------------------------------------------------------------

    /// Does this page look like what the site serves for an address that does not exist?
    ///
    /// Bar-Yossef et al. (WWW 2004): the only reliable way to recognise a soft 404 is to ask the
    /// site for something that certainly is not there and compare. The answer is kept per domain,
    /// so it costs one request per site ever — and it is only ever asked about a page that has
    /// already come back thin enough to be worth the question. Being a fingerprint rather than a
    /// phrase list, it works in every language, which is the half of this a vocabulary cannot do.
    async fn matches_the_sites_missing_page(
        &self,
        p: &WebFetchParams,
        domain: &str,
        final_url: &str,
        text: &str,
        proxy: Option<&str>,
    ) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let key = format!("soft404/{domain}");
        let known = match store.kv_get(&key) {
            Some(v) => v,
            None => {
                let answer = self.probe_missing_page(p, final_url, proxy).await;
                let _ = store.kv_set(&key, &answer);
                answer
            }
        };
        // A site that answers 404 honestly has no fingerprint to compare against, and the stored
        // word says so rather than leaving us to probe it again on every thin page.
        let Ok(fingerprint) = known.parse::<u64>() else {
            return false;
        };
        svipall_core::dedup::similarity(fingerprint, svipall_core::dedup::simhash(text))
            >= svipall_core::quality::SOFT_404_SIMILARITY
    }

    /// Ask a site once for an address that is not there, and record what came back.
    ///
    /// `honest` when it answered with a status that means the page is missing, or when the request
    /// did not produce a page we could learn anything from — in both cases there is nothing to
    /// compare against, and recording that stops the question being asked again.
    async fn probe_missing_page(
        &self,
        p: &WebFetchParams,
        final_url: &str,
        proxy: Option<&str>,
    ) -> String {
        // Fixed rather than random, so the fingerprint is reproducible and a rerun of the probe
        // agrees with the stored one. Long and self-describing, so a site cannot plausibly have it.
        const NOWHERE: &str = "/svipall-probe-for-a-page-that-is-not-here-0f3a9c";
        let Some((scheme, rest)) = final_url.split_once("://") else {
            return "honest".into();
        };
        let host = rest.split('/').next().unwrap_or_default();
        if host.is_empty() {
            return "honest".into();
        }
        let probe = WebFetchParams {
            url: format!("{scheme}://{host}{NOWHERE}"),
            // The probe is one plain GET. It never carries the caller's method, body or headers,
            // and it never climbs: a wall on the probe is simply nothing learned.
            max_tier: Some("http".into()),
            timeout: p.timeout,
            ..Default::default()
        };
        match self.tier_http(&probe, proxy, None).await {
            Ok(o) if (200..300).contains(&o.status) => {
                let text = extraction::extract_text(&o.html);
                if text.trim().is_empty() {
                    return "honest".into();
                }
                svipall_core::dedup::simhash(&text).to_string()
            }
            _ => "honest".into(),
        }
    }

    /// Record what one h3 probe was worth, from whichever arm of the ladder saw the outcome.
    ///
    /// A method rather than two copies of the same five lines, because the two call sites are an
    /// error path and a success path and those are exactly the pair that drift apart.
    fn record_h3_probe(&self, probing: bool, tier: &str, domain: &str, delivered: bool) {
        if !probing || tier != "http" {
            return;
        }
        if let Some(store) = self.store.as_ref() {
            svipall_core::altsvc::remember_result(
                store,
                domain,
                delivered,
                chrono::Utc::now().timestamp(),
            );
        }
    }

    /// Everything this fetch needs to know about HTTP/3 for one domain, decided once.
    ///
    /// Two facts, and they are not the same. The site *advertised* h3 (`Alt-Svc`), and this
    /// machine has or has not *reached* it that way — a site can offer h3 while the network in
    /// between drops UDP on the floor. Keeping both is what stops a probe from being paid on every
    /// fetch for ever, and what lets the first attempt have a short budget and later ones a full
    /// one.
    fn h3_plan(&self, domain: &str, url: &str, proxy: Option<&str>) -> H3Plan {
        if !self.cfg.http3 || !svipall_http::http3_available() {
            return H3Plan::Off;
        }
        // A proxy is reached by CONNECT and QUIC does not go through one; an operator who set an
        // exit means it. And `Alt-Svc` was read off an https response, so a plaintext url has no
        // h3 to speak.
        if proxy.is_some() || !url.starts_with("https://") {
            return H3Plan::Off;
        }
        let Some(store) = self.store.as_ref() else {
            return H3Plan::Off;
        };
        let now = chrono::Utc::now().timestamp();
        if !svipall_core::altsvc::offers(store, domain, now) {
            return H3Plan::Off;
        }
        match svipall_core::altsvc::verdict(store, domain, now) {
            svipall_core::altsvc::Verdict::Works => H3Plan::Use,
            svipall_core::altsvc::Verdict::Untried => H3Plan::Probe,
            svipall_core::altsvc::Verdict::Fails => H3Plan::Off,
        }
    }

    /// The fetcher to use for this url, which is the h3 one only when a site has said it offers it.
    ///
    /// Three conditions, and all three matter. The operator turned it on; this binary was built
    /// with a QUIC stack in it; and *this domain advertised `Alt-Svc: h3` at some point and the
    /// advertisement has not expired*. That last one is Chrome's own rule — a browser never opens
    /// a first connection over QUIC — and it is what keeps a first visit indistinguishable from
    /// what svipall did before h3 existed.
    fn h3_or(
        &self,
        base: Arc<dyn HttpFetcher>,
        proxy: Option<&str>,
        url: &str,
    ) -> Arc<dyn HttpFetcher> {
        let domain = domain_from_url(url);
        let plan = self.h3_plan(&domain, url, proxy);
        if plan == H3Plan::Off {
            return base;
        }
        let mut cfg = FetcherConfig::new(base.identity().clone());
        // The full navigation budget, tried and untried alike. What bounds the bad case is not
        // this number but the handshake deadline inside the engine: a network that silently drops
        // UDP is caught in two seconds whatever the page budget says, and a slow large page over a
        // connection that *did* come up should not be punished for someone else's firewall.
        cfg.timeout = Duration::from_millis(self.cfg.browser_timeout_ms.max(1_000));
        tracing::debug!("h3: {domain} advertised it, going over QUIC ({plan:?})");
        svipall_http::with_http3(&cfg, base.clone()).unwrap_or(base)
    }
    /// The http tier, and the one detour it takes by itself: a page that is only a form its own
    /// script fills in and submits (`svipall_core::script_check`) is answered as that script
    /// would, once, on the same client so the cookie the reply sets is kept. Anything the reply
    /// turns out to be is what this tier got; a second such page is left for the ladder.
    async fn tier_http(
        &self,
        p: &WebFetchParams,
        proxy: Option<&str>,
        revalidate: Option<(Option<String>, Option<String>)>,
    ) -> anyhow::Result<TierOutcome> {
        let plain_get = p
            .method
            .as_deref()
            .is_none_or(|m| m.eq_ignore_ascii_case("GET"))
            && p.body.is_none();
        if !plain_get {
            return self.tier_http_once(p, proxy, revalidate).await;
        }
        let mut out = self.tier_http_checked(p, proxy, revalidate).await?;
        // A search, a feed's "more posts" address and the like answer 403 to a visitor the site
        // has not seen on one of its pages. That is a first visit: go where a reader would have
        // come from, then ask again.
        if out.status == 403 {
            if let Some(page) = svipall_core::reddit::first_visit(&p.url) {
                let visit = WebFetchParams {
                    url: page,
                    ..p.clone()
                };
                if let Ok(mut seen) = self.tier_http_checked(&visit, proxy, None).await {
                    // The whole visit, what the page asks for by itself included.
                    self.http_continued(&visit, proxy, &mut seen).await;
                    out = self.tier_http_checked(p, proxy, None).await?;
                }
            }
        }
        self.http_continued(p, proxy, &mut out).await;
        // A fragment never goes on the wire, so the address that answered has none. It is still
        // part of what was asked for, and a reader of the page may be keyed on it.
        if let (Ok(asked), Ok(mut got)) = (url::Url::parse(&p.url), url::Url::parse(&out.final_url))
        {
            if asked.fragment().is_some() && got.fragment().is_none() {
                got.set_fragment(asked.fragment());
                out.final_url = got.into();
            }
        }
        Ok(out)
    }

    /// A feed's first answer is its opening, and the page asks for the rest by itself as soon as
    /// it is on screen. What a reader sees is both, so both are read.
    async fn http_continued(&self, p: &WebFetchParams, proxy: Option<&str>, out: &mut TierOutcome) {
        if !(200..300).contains(&out.status) {
            return;
        }
        let Some(next) = svipall_core::reddit::continuation(&out.html, &out.final_url) else {
            return;
        };
        let more = WebFetchParams {
            url: next,
            ..p.clone()
        };
        if let Ok(more) = self.tier_http_once(&more, proxy, None).await {
            if (200..300).contains(&more.status) {
                out.html.push_str(&more.html);
            }
        }
    }

    /// One request, and the answer to a script check when that is all that came back.
    async fn tier_http_checked(
        &self,
        p: &WebFetchParams,
        proxy: Option<&str>,
        revalidate: Option<(Option<String>, Option<String>)>,
    ) -> anyhow::Result<TierOutcome> {
        let first = self.tier_http_once(p, proxy, revalidate).await?;
        let answer = (200..300)
            .contains(&first.status)
            .then(|| svipall_core::script_check::answer(&first.html, &first.final_url))
            .flatten();
        let Some(answer) = answer else {
            return Ok(first);
        };
        tracing::debug!("http: {} answered a script check", domain_from_url(&p.url));
        let asked = first.final_url.clone();
        let again = WebFetchParams {
            url: answer,
            ..p.clone()
        };
        match self.tier_http_once(&again, proxy, None).await {
            Ok(mut second) => {
                // Filed under the address that was asked for, not under the detour to it.
                if svipall_core::script_check::is_answer(&second.final_url) {
                    second.final_url = asked;
                }
                Ok(second)
            }
            Err(_) => Ok(first),
        }
    }

    async fn tier_http_once(
        &self,
        p: &WebFetchParams,
        proxy: Option<&str>,
        revalidate: Option<(Option<String>, Option<String>)>,
    ) -> anyhow::Result<TierOutcome> {
        let fetcher = self.h3_or(self.fetcher_for(proxy), proxy, &p.url);
        let mut req = HttpRequest {
            url: p.url.clone(),
            method: p.method.as_deref().unwrap_or("GET").to_uppercase(),
            // Chrome's navigation header set, in Chrome's order. The emulating engine keeps that
            // order on the wire; header order is part of the HTTP/2 fingerprint.
            headers: fetcher.identity().nav_headers(),
            body: None,
        };
        // Revalidate a stale copy instead of downloading it again. A 304 is a few hundred bytes
        // and no parsing at all, which is the whole reason the validators are stored.
        if let Some(validators) = revalidate {
            if let Some(etag) = validators.0 {
                req.set_header("if-none-match", &etag);
            }
            if let Some(lm) = validators.1 {
                req.set_header("if-modified-since", &lm);
            }
        }
        let mut has_ct = false;
        if let Some(h) = &p.headers {
            for (k, v) in h {
                if k.eq_ignore_ascii_case("content-type") {
                    has_ct = true;
                }
                req.set_header(k, v);
            }
        }
        if let Some(b) = &p.body {
            if !has_ct && b.trim_start().starts_with(['{', '[']) {
                req.set_header("content-type", "application/json");
            }
            req.body = Some(b.clone().into_bytes());
        }
        // Asked for the file: a transfer this target already started is asked for from where it
        // stopped, on the validator it was started under.
        let raw_target = raw_file_target(p);
        if let Some(target) = &raw_target {
            if let Some((from, validator)) = crate::body::resume_point(target, &p.url) {
                req.set_header("range", &format!("bytes={from}-"));
                req.set_header("if-range", &validator);
            }
        }
        let mut sink =
            crate::body::Sink::new(&p.url, raw_target.clone(), crate::body::max_body_bytes());
        let sent = if p.url.starts_with("raw:") || p.url.starts_with("file://") {
            match Self::local_response(&p.url).await {
                Ok(mut r) => svipall_http::feed(&mut sink, &mut r).map(|_| r),
                Err(e) => Err(e),
            }
        } else {
            // The caller's deadline bounds the transfer, not the page timeout of the client: a
            // download is allowed as long as the fetch is.
            let total = Duration::from_millis(p.timeout.unwrap_or(60_000).max(1_000));
            fetcher.send_streaming(req, &mut sink, Some(total)).await
        };
        let mut r = match sent {
            Ok(r) => r,
            Err(e) => {
                // A body that will not fit, or a download cut short, is an answer about this
                // file — never a reason to ask a browser for it.
                let ct = sink.content_type();
                let info = if let Some(size) = sink.over_cap {
                    Some(json!({
                        "content_type": ct,
                        "bytes": size,
                        "error": format!(
                            "the body is over the {} bytes kept in memory, so it was not read; \
                             pass out_file (a name that is not .md/.txt/.json) to stream it to disk",
                            crate::body::max_body_bytes()
                        ),
                    }))
                } else {
                    sink.partial(&e)
                };
                return match info {
                    Some(info) => Ok(file_outcome(&sink, &p.url, info)),
                    None => Err(e),
                };
            }
        };
        if let Some(info) = sink.finish() {
            return Ok(file_outcome(&sink, &r.final_url, info));
        }
        r.body = sink.take_memory();
        // Sound, a picture, or both: read for what it says, never decoded as text.
        let media_kind = (200..300)
            .contains(&r.status)
            .then(|| media_kind(&r.content_type))
            .flatten()
            // A caption file is text whatever it is sent as.
            .filter(|_| !svipall_core::video::cues::is_webvtt(&r.body));
        let mut media = None;
        let mut document = None;
        let mut file: Option<Value> = None;
        // Only decode to text once the type says it is text. `r.text()` on every response is what
        // used to mangle PDFs into lossy UTF-8 before anything could look at them.
        let mut html = if let Some(kind) = media_kind {
            let (text, found) = self
                .read_media(kind, &r.content_type, &r.final_url, r.body.clone(), None)
                .await;
            media = Some(found);
            text
        } else if svipall_core::pdf::looks_like_pdf(&r.body, &r.content_type) {
            // CPU-bound, synchronous, and capable of panicking on a malformed file: it belongs on
            // a blocking thread behind a timeout, not on the reactor.
            let body = r.body.clone();
            let extracted = tokio::time::timeout(
                Duration::from_secs(30),
                tokio::task::spawn_blocking(move || {
                    svipall_core::pdf::extract(&body, &svipall_core::pdf::PdfLimits::default())
                }),
            )
            .await;
            match extracted {
                Ok(Ok(Ok(doc))) => {
                    let mut note = if doc.truncated {
                        format!(
                            "\n\n*(truncated at {} pages)*",
                            svipall_core::pdf::PdfLimits::default().max_pages
                        )
                    } else {
                        String::new()
                    };
                    if doc.scanned() {
                        note.push_str(&format!(
                            "\n\n*({} of {} pages have no text layer: they are images of text, \
                             read only with the text reader installed)*",
                            doc.pages - doc.text_pages,
                            doc.pages
                        ));
                        document = Some(json!({
                            "kind": "pdf", "scanned": true,
                            "pages": doc.pages, "text_pages": doc.text_pages,
                        }));
                    }
                    format!("{}{}", doc.text, note).trim_start().to_string()
                }
                Ok(Ok(Err(e))) => format!("Could not read this PDF: {e}"),
                Ok(Err(e)) => format!("PDF extraction task failed: {e}"),
                Err(_) => "PDF extraction timed out after 30s".to_string(),
            }
        } else if let Some(kind) =
            svipall_core::document::looks_like_document(&r.body, &r.content_type, &r.final_url)
        {
            // Same shape as the PDF path: off the reactor, behind a timeout, and every failure is
            // content the caller can read rather than an error that hides the document.
            let body = r.body.clone();
            let extracted = tokio::time::timeout(
                Duration::from_secs(30),
                tokio::task::spawn_blocking(move || {
                    svipall_core::document::extract(
                        &body,
                        kind,
                        &svipall_core::document::DocLimits::default(),
                    )
                }),
            )
            .await;
            match extracted {
                Ok(Ok(Ok(doc))) => doc.markdown,
                Ok(Ok(Err(e))) => format!("Could not read this {} document: {e}", kind.name()),
                Ok(Err(e)) => format!("Document conversion task failed: {e}"),
                Err(_) => "Document conversion timed out after 30s".to_string(),
            }
        } else if crate::body::is_binary(&r.content_type, &r.body) {
            // Bytes, kept as bytes: written as served when the caller named a file, described
            // otherwise. Decoding them as text is what turned every archive and font into mojibake.
            let mut info = crate::body::describe(&r.content_type, &r.body);
            let saved = match p.out_file.as_deref().filter(|n| !n.trim().is_empty()) {
                Some(name) => match out_path(name).and_then(|path| {
                    std::fs::write(&path, &r.body)?;
                    Ok(path)
                }) {
                    Ok(path) => {
                        info["out_file"] = json!(path.to_string_lossy());
                        true
                    }
                    Err(e) => {
                        info["error"] = json!(format!("could not write out_file: {e:#}"));
                        false
                    }
                },
                None => false,
            };
            let note = crate::body::binary_note(&info, saved);
            file = Some(info);
            note
        } else {
            r.text()
        };
        // A PDF of scanned pages: read the picture on each page, when the reader is installed.
        if let Some(doc) = document.as_mut() {
            if crate::read_text::available() {
                let body = r.body.clone();
                let deadline = Instant::now() + Duration::from_secs(60);
                let read = tokio::task::spawn_blocking(move || {
                    crate::read_text::read_pdf(&body, 30, deadline)
                })
                .await;
                match read {
                    Ok(Ok(found)) => {
                        doc["pages_read"] = json!(found.pages_read);
                        if !found.skipped.is_empty() {
                            doc["skipped"] = json!(found.skipped);
                        }
                        if !found.text.trim().is_empty() {
                            html = found.text;
                        }
                    }
                    Ok(Err(e)) => doc["read_error"] = json!(format!("{e:#}")),
                    Err(e) => doc["read_error"] = json!(e.to_string()),
                }
            } else {
                doc["fix"] = json!("svipall models install");
            }
        }
        // Extracted PDF or document text is already prose; telling the pipeline it is HTML would
        // send it through the markdown walker for nothing. `text/markdown` rather than
        // `text/plain`, so quality judges it as the prose it is and a plain-text file as a file.
        let content_type = if media.is_some()
            || file.is_some()
            || svipall_core::pdf::looks_like_pdf(&r.body, &r.content_type)
            || svipall_core::document::looks_like_document(&r.body, &r.content_type, &r.final_url)
                .is_some()
        {
            "text/markdown".to_string()
        } else {
            r.content_type
        };
        Ok(TierOutcome {
            status: r.status,
            html,
            final_url: r.final_url,
            content_type,
            scroll_rounds: None,
            cookies: svipall_core::classify::cookie_names(&r.headers),
            warm: None,
            challenged: false,
            behind: crate::passage::Behind::Unknown,
            kept_key: None,
            headers: r.headers,
            media,
            document,
            file,
        })
    }

    /// Arrive with a history instead of out of nowhere.
    ///
    /// A browser that opens `about:blank` and goes straight to a deep URL has no referrer, no
    /// back-history, no cookies the site set on its own front page and no record of ever having
    /// been there — a visitor who materialised on the article. The patient tiers are the ones
    /// facing the scoring panels, and they are also the ones that keep a profile per domain, so
    /// this is paid once: the first visit calls at the front door, reads for as long as a person
    /// would, and then follows the link. Later visits on the same profile skip it, because by then
    /// the history is real.
    ///
    /// Best effort throughout. A front page that will not load must not cost the page that was
    /// asked for.
    async fn warm_up(
        &self,
        page: &svipall_cdp::page::Page,
        tier: BrowserTier,
        url: &str,
        first_visit: bool,
    ) {
        // A profile that has been here before does not walk in again: that would be a visitor who
        // returns to the front page before every single article, which is its own pattern.
        if !first_visit || !matches!(tier, BrowserTier::Real | BrowserTier::Warm) {
            return;
        }
        let Ok(parsed) = url::Url::parse(url) else {
            return;
        };
        if parsed.host_str().is_none() {
            return;
        }
        let root = format!("{}/", parsed.origin().ascii_serialization());
        // Already the front page: there is nothing to arrive from.
        if parsed.path() == "/" && parsed.query().is_none() {
            return;
        }
        if self.pool.navigate(page, &root).await.is_err() {
            return;
        }
        // A front door that is itself an interstitial has nothing to glance at, and a pointer
        // moving over a page that is verifying its visitor is the one thing a reader never does
        // there. The page that was asked for shows the same check and is where it is waited out.
        if let Ok((html, _)) = self.pool.content(page).await {
            if svipall_core::challenge_is_self_verifying(&PageView::new(&html, "")) {
                return;
            }
        }
        // A glance, not a read: somebody who came for the deep link looks at the front page for a
        // couple of seconds and clicks. Anything longer is measured against the fetch it delays,
        // and `dwell` saturates at nine seconds for any page worth reading — far too much to spend
        // before the page that was actually asked for.
        let seed = self.pool.identity().noise_seed;
        self.pool.nudge(page).await;
        tokio::time::sleep(crate::behavior::dwell(300, seed)).await;
    }

    fn profile_dir_for(
        &self,
        tier: BrowserTier,
        url: &str,
        profile: Option<&str>,
    ) -> Option<PathBuf> {
        let dir = match tier {
            BrowserTier::Real | BrowserTier::Warm => Some(match profile {
                Some(name) => named_profile(name),
                None => PathBuf::from(svipall_core::auto_profile_path(url, false)),
            }),
            _ => profile.map(named_profile),
        };
        // Native and emulated sessions must never reuse each other's cookies or browser files.
        // Named profiles stay explicit; automatic fallback is disabled for them.
        let dir = if self.cfg.browser_identity == "native" && dir.is_none() {
            Some(PathBuf::from(svipall_core::auto_profile_path(url, false)))
        } else {
            dir
        };
        dir.map(|p| {
            if self.cfg.browser_identity == "native" && profile.is_none() {
                let mut path = p.into_os_string();
                path.push(".native");
                PathBuf::from(path)
            } else {
                p
            }
        })
    }

    /// A profile that exists only for one fetch.
    ///
    /// Under `sessions/`, which is the directory the pool already deletes when it is done with it,
    /// so isolation is a naming decision rather than a second lifetime to get wrong. A fresh id
    /// each time means a fresh browser: that is the cost of isolation, and it is the point of it.
    fn isolated_profile() -> PathBuf {
        crate::browser::sessions_dir().join(format!("once-{}", uuid::Uuid::new_v4().simple()))
    }

    async fn tier_browser(
        &self,
        tier: BrowserTier,
        url: &str,
        wants: BrowserWants<'_>,
    ) -> anyhow::Result<TierOutcome> {
        let BrowserWants {
            text_only,
            mobile,
            proxy,
            profile,
            scroll,
            spent_probe,
            isolated,
        } = wants;
        // An isolated fetch overrides every other choice, including a named profile: asking for
        // both is asking for two different things, and the safe reading of "isolated" is the one
        // that carries nothing in and leaves nothing behind.
        let profile_dir = if isolated {
            Some(Self::isolated_profile())
        } else {
            self.profile_dir_for(tier, url, profile)
        };
        // Isolation draws a fresh emulated identity and clears profile state. This reduces
        // linkability but cannot guarantee anonymity, especially with explicit native mode.
        let first_visit = profile_dir.as_ref().is_some_and(|d| !d.exists());
        let identity_seed = if isolated {
            Some(uuid::Uuid::new_v4().as_u128() as u64)
        } else {
            identity_seed_for(profile_dir.as_deref(), url, profile)
        };
        // Read before the browser is launched, because launching creates the directory: asked
        // afterwards, every profile looks like one that has been here before.
        let opts = PageOpts {
            mobile,
            tier,
            profile_dir: profile_dir.clone(),
            proxy,
            visible: false,
            identity_seed,
        };
        // A page held from an earlier fetch of this domain, when there is one. Never for an
        // isolated fetch or one wearing a borrowed machine: both promise to share nothing with
        // anything, and a shared tab is the opposite of that.
        let kept_key = (!isolated && !mobile)
            .then(|| BrowserPool::kept_key(&opts, &domain_from_url(url), text_only));
        let (pooled, page, reused) = match &kept_key {
            Some(k) => self.pool.warm_page(&opts, k).await?,
            None => {
                let (p, pg) = self.pool.page(&opts).await?;
                (p, pg, false)
            }
        };
        if text_only && !reused {
            // Asked for prose, so the pictures are pure cost. Best effort: a browser that refuses
            // the request should still fetch the page. A reused page already has the rule in place
            // — it is page state that survives navigation, and `kept_key` carries `text_only` so a
            // page with the wrong rule is never handed over.
            let _ = self.pool.block_heavy_resources(&page).await;
        }
        if self.cfg.block_ads {
            let list = self.ad_hosts().await;
            let _ = self.pool.block_tracking(&page, list).await;
        }
        let result = async {
            // A request through the existing document retains SDK closures and still reaches the
            // network (even for cache=bypass). A full Page.navigate would destroy that runtime.
            // Only accept a complete HTML response; shells, redirects and challenges fall back
            // to normal navigation so extraction never mistakes the old document for fresh data.
            // An application read from what it is answered (`core::tiktok`).
            let app = svipall_core::tiktok::page(url);
            if reused && scroll == 0 && app.is_none() {
                if let Some(live) = self.pool.fetch_in_document(&page, url).await {
                    let parts = extraction::parse_page(&live.html, &ParseWants::text());
                    let cookies = self.pool.cookie_names(&page).await;
                    let view = PageView::new(&live.html, &parts.text).on_the_wire(&live.headers, &cookies);
                    if classify_view(live.status, &live.html, &view).0.is_none()
                        && parts.text.trim().len() >= 200
                    {
                        return Ok((live.status, live.html, live.url, None, live.headers, cookies,
                            Some(json!({"ended":"cleared","document_reused":true,"network_fetch":true})), Some(true),
                            (false, crate::passage::Behind::Unknown)));
                    }
                }
            }
            self.warm_up(&page, tier, url, first_visit).await;
            // After the front door, whose headers are not this page's; before navigating, because
            // the document's response is the first thing back and a later listener has missed it.
            let mut watch = crate::wire::DocumentWatch::start(&page).await.ok();
            // Its answers are listened for from before the first of them, and it is opened
            // where a visitor would be shown what was asked for.
            let answers = match &app {
                Some(a) => crate::capture::Answers::start(&page, svipall_core::tiktok::collects(a))
                    .await
                    .ok(),
                None => None,
            };
            let opened = app.as_ref().and_then(svipall_core::tiktok::address);
            let target = opened.as_deref().unwrap_or(url);
            let mut status = match self.pool.navigate(&page, target).await {
                Ok(status) => status,
                // A visitor it has not seen before is answered an error, and a cookie with it:
                // measured on a new profile, the same address opened a moment later loads.
                Err(_) if app.is_some() => {
                    tokio::time::sleep(Duration::from_millis(1_500)).await;
                    self.pool.navigate(&page, target).await?
                }
                Err(e) => return Err(e),
            };
            if let Some(w) = watch.as_mut() {
                w.drain();
                // The page's own status when the watch saw it answer. The one the navigation
                // reports is the frame's last finished request, or nothing read as 200: a bare
                // "403 Forbidden" came back from this tier as a delivered page.
                if let Some(own) = w.status() {
                    status = own;
                }
            }
            if self.cfg.block_ads {
                // Before the HTML is read, not after: a consent overlay that is still up when the
                // document is taken becomes part of the extracted text.
                let hidden = self.pool.hide_consent(&page).await;
                if hidden > 0 {
                    tracing::debug!(count = hidden, "removed consent overlays");
                }
            }
            // A panel the page opens on a press is scrolled where the pointer then rests, not
            // by the document's own scroll, which on a video moves on to the next one.
            let mut scroll = scroll;
            let mut kept: Vec<(String, String)> = Vec::new();
            if let (Some(a), Some(heard)) = (&app, &answers) {
                // The list arrives after the load event, and its last entries a moment after
                // its first.
                if let Some(list) = svipall_core::tiktok::awaits(a) {
                    if heard.heard(list, Duration::from_secs(12)).await {
                        tokio::time::sleep(Duration::from_millis(800)).await;
                    }
                    // A list sent empty is looked for where the same subject may be listed
                    // (`tiktok::elsewhere`): one more page in the same visit. What was heard
                    // here is kept first, because the browser lets go of it on leaving.
                    kept = heard.bodies(&page).await;
                    let so_far: Vec<svipall_core::tiktok::Answer<'_>> = kept
                        .iter()
                        .map(|(url, body)| svipall_core::tiktok::Answer { url, body })
                        .collect();
                    if !svipall_core::tiktok::has_its_list(a, &so_far) {
                        if let Some((there, list)) = svipall_core::tiktok::elsewhere(a) {
                            if self.pool.navigate(&page, &there).await.is_ok()
                                && heard.heard(list, Duration::from_secs(10)).await
                            {
                                tokio::time::sleep(Duration::from_millis(800)).await;
                            }
                        }
                    }
                }
                // A video's comments arrive once their panel is opened, the way a visitor
                // opens it: the control is waited for, pressed, and the answer waited for.
                if let Some(selector) = svipall_core::tiktok::opens(a) {
                    let had = heard.count();
                    let steps = [
                        json!({"do": "wait", "selector": selector, "ms": 10_000}),
                        json!({"do": "click", "selector": selector}),
                    ];
                    let done = self.pool.run_actions(&page, &steps).await;
                    let pressed = done.iter().all(|r| r["ok"].as_bool() == Some(true));
                    if pressed && heard.more_than(had, Duration::from_secs(8)).await {
                        if let Some(rest) = svipall_core::tiktok::scrolls(a) {
                            // The pointer is rested on the panel once: its first entry leaves
                            // the view with the first turn of the wheel.
                            if scroll > 0 {
                                tokio::time::sleep(Duration::from_millis(600)).await;
                                let hover = json!({"do": "hover", "selector": rest});
                                let _ = self.pool.run_actions(&page, &[hover]).await;
                            }
                            for _ in 0..scroll.min(25) {
                                let had = heard.count();
                                // A round is a turn of the wheel that brought an answer; one
                                // that brought none is given a second turn before giving up.
                                let mut arrived = false;
                                for _ in 0..2 {
                                    if self.pool.human_scroll(&page, 4200.0).await.is_err() {
                                        break;
                                    }
                                    if heard.more_than(had, Duration::from_secs(4)).await {
                                        arrived = true;
                                        break;
                                    }
                                }
                                if !arrived {
                                    break;
                                }
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    scroll = 0;
                }
            }
            // Filled only by the warm tier: what the wait did, and why it stopped.
            let mut warm: Option<Value> = None;
            let mut scroll_rounds = None;
            if scroll > 0 {
                let deadline = Instant::now() + Duration::from_millis(self.cfg.browser_timeout_ms);
                match self.pool.scroll_until_stable(&page, scroll, deadline).await {
                    Ok((rounds, _)) => scroll_rounds = Some(rounds),
                    Err(e) => tracing::debug!(error = %e, "scrolling stopped early"),
                }
            }
            let (mut html, mut final_url) = self.pool.content(&page).await?;
            // The page as its application was answered, when that holds it. A wall, a removed
            // video or an answer that never came leaves the markup as it is, to be judged as
            // any page is.
            if let Some(a) = &app {
                let mut bodies = kept;
                if let Some(heard) = &answers {
                    for (url, body) in heard.bodies(&page).await {
                        if !bodies.iter().any(|(had, _)| *had == url) {
                            bodies.push((url, body));
                        }
                    }
                }
                let given: Vec<svipall_core::tiktok::Answer<'_>> = bodies
                    .iter()
                    .map(|(url, body)| svipall_core::tiktok::Answer { url, body })
                    .collect();
                if let Some(document) = svipall_core::tiktok::document(a, &html, &given) {
                    // The file the page plays answers only the visitor the page was served
                    // to: its session is kept for whoever listens to it (`media_session`).
                    if let Some(m) = svipall_core::tiktok::media(&html) {
                        let host = url::Url::parse(&m.play)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_string))
                            .unwrap_or_default();
                        if let Ok(jar) = page.get_cookies().await {
                            let cookie = crate::media_session::cookie_header(
                                jar.iter()
                                    .map(|c| (c.name.as_str(), c.value.as_str(), c.domain.as_str())),
                                &host,
                            );
                            crate::media_session::keep(&m.play, cookie, url);
                        }
                    }
                    html = document;
                    final_url = url.to_string();
                    status = 200;
                }
            }
            // What the vendor said on a channel the body does not carry. Read beside the document
            // so the two always describe the same moment.
            let mut headers: Vec<(String, String)> = watch
                .as_ref()
                .map(|w| w.headers().to_vec())
                .unwrap_or_default();
            let mut cookies = self.pool.cookie_names(&page).await;

            // One parse feeds both the "did we actually get the page" check and the wall
            // classification. Previously each of those parsed the document for itself, so a warm
            // wait ran three parses of a large page every 1.5s.
            let look = |h: &str, headers: &[(String, String)], cookies: &[String]| {
                let parts = extraction::parse_page(h, &ParseWants::text());
                let view = PageView::new(h, &parts.text).on_the_wire(headers, cookies);
                let delivered = {
                    let (r, k) = classify_view(200, h, &view);
                    r.is_none() || (k == WallKind::Empty && !parts.text.trim().is_empty())
                };
                (delivered, view.text.chars().count())
            };
            // A challenge page that already resolved itself leaves real content behind a 403, and
            // the status Chromium reports may belong to a sub-resource: rendered text wins. Real
            // content, though: a 403 whose body is the 130-byte refusal is the refusal, and this
            // used to turn it into "200 OK".
            if status >= 400 {
                let (delivered, chars) = look(&html, &headers, &cookies);
                if delivered && chars >= 200 {
                    status = 200;
                }
            }
            // The strategies that answer challenges used to run only from `solve_and_continue`;
            // a plain fetch nudged the page and hoped. Now every turn of the wait is a turn of
            // the strategy loop, so a press-and-hold, a hash puzzle or an audio clip is
            // answered here rather than reported as a wall the caller has to come back for.
            let engine = match &self.solver_state {
                Some(st) => SolveEngine::with_state(self.pool.clone(), &self.cfg, st.clone()),
                None => SolveEngine::new(self.pool.clone(), &self.cfg),
            };
            // Was a challenge here, and what stands in its place now.
            let mut passage = crate::passage::Passage::default();
            // The warm tier waits on whatever it finds. The headful tier below it used to read
            // the page a second after it loaded and leave, so an interstitial that lets a
            // visitor through in six cost a failed attempt and a second visit before the tier
            // that waits. It now waits too, on a challenge and on nothing else: a page that is
            // not one is read and returned exactly as before.
            let waits = match tier {
                BrowserTier::Warm => true,
                BrowserTier::Real => {
                    let parts = extraction::parse_page(&html, &ParseWants::text());
                    let view = PageView::new(&html, &parts.text).on_the_wire(&headers, &cookies);
                    classify_view(status, &html, &view).0.is_some()
                        && (svipall_core::challenge_is_self_verifying(&view)
                            || engine.probe_only(&page).await.is_some()
                            || crate::tick::target(&page).await.is_some())
                }
                _ => false,
            };
            if waits {
                let initial_view = PageView::new(&html, "").on_the_wire(&headers, &cookies);
                let warm_budget = if tier == BrowserTier::Warm {
                    svipall_core::warm::wait_budget_ms(
                        self.cfg.warm_wait_ms, self.cfg.warm_max_wait_ms, self.cfg.warm_adaptive,
                        svipall_core::classify::is_proof_of_work_wall(&initial_view))
                } else {
                    CHALLENGE_WAIT_MS.min(self.cfg.warm_max_wait_ms)
                };
                // A probe that has met this wall before looks at it and leaves.
                let warm_budget = if spent_probe {
                    warm_budget.min(svipall_core::automatic::SPENT_PROBE_WAIT_MS)
                } else {
                    warm_budget
                };
                let wait_started = Instant::now();
                let hard_deadline = wait_started + Duration::from_millis(self.cfg.warm_max_wait_ms);
                let mut deadline = wait_started + Duration::from_millis(warm_budget);
                let mut extended = spent_probe;
                // The proof-of-work vendor's clearance expires while the page sits there, so a
                // warm wait long enough to be useful is also long enough to lose it. This is when
                // it was last earned, and whether it has already been re-earned in this wait.
                let mut cleared_at = Instant::now();
                let mut reissued = false;
                let started = Instant::now();
                let mut iterations = 0u32;
                // Turns spent doing nothing, because the page was verifying the visitor by itself.
                let mut quiet_turns = 0u32;
                // What the page looked like just before a reissue, so the log can say whether
                // re-earning the clearance achieved anything. The baseline cannot answer that.
                let mut before_reissue: Option<(WallKind, usize)> = None;
                let mut reissue_changed = false;
                // The wait leaves by exactly one door, carrying why it left and what it was
                // looking at — so the log line cannot describe a different exit than the one taken.
                let (ending, last_kind) = loop {
                    iterations += 1;
                    let parts = extraction::parse_page(&html, &ParseWants::text());
                    let view = PageView::new(&html, &parts.text).on_the_wire(&headers, &cookies);
                    let (reason, kind) = classify_view(status, &html, &view);
                    // A challenge that let the visitor through and a server behind it that then
                    // said no: nothing on that page is waiting for anything, so neither does this.
                    // `status` rather than the wire's own: a page with text to show for itself has
                    // already overruled a 4xx above, and that page is never called a refusal.
                    let behind = passage.look(
                        watch.as_ref().map_or(0, |w| w.documents()),
                        watch.as_ref().and_then(|w| w.status()).map(|_| status),
                        &kind,
                        crate::passage::walled(reason.is_some(), &kind, status, &parts.text),
                    );
                    let kind = match behind {
                        crate::passage::Behind::Refused(_) => WallKind::Origin,
                        _ => kind,
                    };
                    // The page that answered where the challenge was is the page, however little
                    // it says: there is nothing more of it to wait for.
                    let delivered = reason.is_none() || behind == crate::passage::Behind::Page;
                    if let Some((k, len)) = before_reissue.take() {
                        reissue_changed = k != kind || html.len() != len;
                    }
                    // A wall that names this machine's address cannot be solved on the page.
                    // Waiting the full budget on it is twenty seconds spent learning nothing. The
                    // words are inside the vendor's frame, in another process; the verdict is in the
                    // top document.
                    let blamed = svipall_core::wall_blames_the_address(view.low_text())
                        || (kind == WallKind::Vendor
                            && svipall_core::wall_is_hard_block(view.low_html()));
                    // One decision, one exit. Measured: a managed challenge that reads
                    // "verification successful, waiting for the site to respond" at the deadline is
                    // a pass already earned, and giving up then throws it away — so the deadline
                    // moves once, and only when the page itself says so.
                    let progress = svipall_core::challenge_reports_progress(view.low_text())
                        && (!self.cfg.warm_adaptive || Instant::now() < hard_deadline);
                    let past = Instant::now() > deadline;
                    if let Some(end) =
                        warm_should_stop(delivered, &kind, blamed, past, extended, progress)
                    {
                        break (end, kind);
                    }
                    if past && !extended {
                        extended = true;
                        deadline = if self.cfg.warm_adaptive {
                            (Instant::now() + Duration::from_secs(15)).min(hard_deadline)
                        } else {
                            Instant::now() + Duration::from_secs(15)
                        };
                    }
                    // One short turn: probe, run what applies, nudge if nothing does. Bounded so
                    // the classifier above looks at the page again soon after.
                    let left = deadline.saturating_duration_since(Instant::now());
                    let turn = Duration::from_secs(4).min(left.max(Duration::from_millis(500)));
                    // Three kinds of turn. Something to answer: answer it. An interstitial that
                    // is verifying on its own: do nothing, the way a person reading "Just a
                    // moment" does nothing — pointer activity there is the script's tell, not the
                    // person's. Anything else: the small idle activity that lets a widget see a
                    // visitor.
                    let actionable = engine.probe_only(&page).await.is_some();
                    // The proof-of-work vendor issues a clearance that lapses in about a minute.
                    // Nothing on the page says so and there is nothing to answer, so waiting the
                    // way we wait for an interstitial spends the whole budget and then 403s. A
                    // re-navigation re-runs its script and earns a fresh token, which is the one
                    // thing a stateless client cannot do at all.
                    // Once, and only once. Measured: on a page that never clears, the script is on
                    // every response, so "the token is stale" stays true forever and a loop here
                    // turned a 28-second failure into a 90-second timeout. One fresh attempt is
                    // worth having; the second is the page telling us the answer is no.
                    if !reissued
                        && !actionable
                        && svipall_core::classify::warm_needs_reissue(
                            &view,
                            cleared_at.elapsed().as_secs(),
                        )
                    {
                        tracing::info!(
                            domain = %domain_from_url(url),
                            age_secs = cleared_at.elapsed().as_secs(),
                            "proof-of-work clearance is stale; re-earning it once"
                        );
                        reissued = true;
                        before_reissue = Some((kind.clone(), html.len()));
                        let _ = self.pool.navigate(&page, url).await;
                        self.pool.settle(&page, Duration::from_millis(1500)).await;
                        cleared_at = Instant::now();
                    } else if !actionable
                        && svipall_core::challenge_is_self_verifying(&view)
                    {
                        quiet_turns += 1;
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                    } else if let Err(e) = engine.wait_and_submit(&page, turn).await {
                        tracing::debug!("warm attempt: {e}");
                    }
                    let (h, u) = self.pool.content(&page).await?;
                    html = h;
                    final_url = u;
                    // Beside the document read, so a re-navigation's headers replace the ones that
                    // came with the page it replaced.
                    if let Some(w) = watch.as_mut() {
                        w.drain();
                        headers = w.headers().to_vec();
                        if let Some(own) = w.status() {
                            status = own;
                        }
                    }
                    cookies = self.pool.cookie_names(&page).await;
                    let l = look(&html, &headers, &cookies);
                    if l.0 && l.1 >= 200 {
                        status = 200;
                    }
                };
                // Once, on the way out. Everything an operator needs to tell a pass from a timeout
                // from a refusal, and — the question the baseline could never answer — whether
                // re-earning the clearance changed anything at all.
                tracing::info!(
                    domain = %domain_from_url(url),
                    ended = ending.as_str(),
                    iterations,
                    secs = started.elapsed().as_secs_f32(),
                    reissued,
                    reissue_changed,
                    wall = ?last_kind,
                    "warm wait ended"
                );
                warm = Some(json!({
                    "ended": ending.as_str(),
                    "iterations": iterations,
                    "secs": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                    "quiet_turns": quiet_turns,
                    "reissued": reissued,
                    "reissue_changed": reissue_changed,
                    "budget_ms": warm_budget,
                    "adaptive": self.cfg.warm_adaptive,
                }));
            }
            // Is this page worth holding open between fetches? The runtime-clearance test comes
            // first and costs no parse — it reads the head of the markup, the response headers and
            // the cookie names. Only when that says yes, which for nearly every domain it does not,
            // is the page classified to see whether it actually cleared. So the extra parse happens
            // on the pages the feature exists for and nowhere else.
            let keep = {
                let cheap = PageView::new(&html, "").on_the_wire(&headers, &cookies);
                svipall_core::clearance_lives_in_the_runtime(&cheap)
                    .then(|| look(&html, &headers, &cookies).0)
            };
            Ok::<_, anyhow::Error>((
                status,
                html,
                final_url,
                scroll_rounds,
                headers,
                cookies,
                warm,
                keep,
                (passage.challenged(), passage.behind()),
            ))
        }
        .await;
        // Park it or close it — read off `result` rather than after `?`, so an error cannot carry
        // the page away unclosed, and before the isolated cleanup below. The decision itself is
        // `warm::should_keep`, which is where it is tested; nothing is re-decided here.
        let runtime_clearance = result.as_ref().ok().and_then(|r| r.7);
        let worth_keeping = svipall_core::warm::should_keep(
            true,
            isolated,
            mobile,
            runtime_clearance.unwrap_or(false),
            runtime_clearance.is_some(),
        );
        let kept_key = kept_key.filter(|_| worth_keeping);
        match &kept_key {
            Some(k) => self.pool.keep_page(k, pooled, page).await,
            None => self.pool.close_page(page).await,
        }
        if isolated {
            // The internally generated once-profile owns a dedicated browser. Close that process
            // before removing its directory; an open pooled browser keeps it locked on Windows.
            // Retirement already bounds the wait for the process to release its files.
            if let Some(dir) = &profile_dir {
                if !self.pool.retire_profile(dir).await {
                    tracing::warn!(
                        "could not remove isolated browser profile {}",
                        dir.display()
                    );
                }
            }
        }
        let (status, html, final_url, scroll_rounds, headers, cookies, warm, _, trail) = result?;
        Ok(TierOutcome {
            status,
            html,
            final_url,
            content_type: "text/html".into(),
            scroll_rounds,
            headers,
            cookies,
            warm,
            challenged: trail.0,
            behind: trail.1,
            kept_key,
            media: None,
            document: None,
            file: None,
        })
    }

    // ---- ladder ----------------------------------------------------------------------

    pub async fn fetch_json(&self, p: WebFetchParams) -> FetchOutcome {
        self.fetch_json_opts(p, false).await
    }

    /// `want_links` folds link collection into the same single parse, so the crawler never has to
    /// re-parse a page the ladder already parsed.
    ///
    /// One choke point, so the request log records every path through the ladder rather than the
    /// ones somebody remembered to instrument.
    pub async fn fetch_json_opts(&self, p: WebFetchParams, want_links: bool) -> FetchOutcome {
        let started = std::time::Instant::now();
        let is_raw = p.url.starts_with("raw:");
        // Only a page that came over the network can know this machine's address.
        let direct = (p.url.starts_with("http://") || p.url.starts_with("https://"))
            && p.proxy.is_none()
            && self.exit_for(&domain_from_url(&p.url)).is_none();
        // A cursor pages the view it was issued for. Filtered by another query, the same page is
        // another document, and the continuation used to restart from the top saying the page
        // had changed. So the cursor's own query wins, and the response says it did.
        let mut p = p;
        let mut cursor_query = None;
        if let Some(q) = p
            .cursor
            .as_deref()
            .and_then(budget::Cursor::decode)
            .and_then(|c| c.query)
        {
            if p.query.as_deref().map(str::trim).unwrap_or("") != q {
                p.query = (!q.is_empty()).then(|| q.clone());
                cursor_query = Some(q);
            }
        }
        let mut out = self.fetch_json_inner(p, want_links).await;
        mask_own_ip(&mut out.value, direct);
        if let (Some(q), Some(obj)) = (cursor_query, out.value.as_object_mut()) {
            obj.insert("cursor_query".into(), json!(q));
        }
        // A `raw:` URL is the page itself. Echoed under `url` and `final_url` it would come back
        // twice on top of the content, and go into the request log as an address.
        if is_raw {
            for key in ["url", "final_url"] {
                if out.value.get(key).is_some() {
                    out.value[key] = json!("raw:");
                }
            }
        }
        if out.value["identity_used"] == "native" || out.value["native_fallback"] == true {
            out.value["privacy_notice"] = json!("Native mode exposes real browser and device characteristics. Separate cookies do not prevent fingerprint linking; the network exit is unchanged.");
        }
        if let Some(store) = self.store.as_ref() {
            let wall = out.value["wall_kind"].as_str().unwrap_or("");
            // A URL the policy refused was never requested, so it is not a request.
            if wall != "policy" {
                store.log_request(
                    out.value["url"].as_str().unwrap_or_default(),
                    out.value["tier_used"].as_str().unwrap_or("-"),
                    out.value["status"].as_u64().unwrap_or(0) as u16,
                    (!wall.is_empty() && wall != "none").then_some(wall),
                    out.value["blocked_reason"].is_string(),
                    started.elapsed().as_millis() as u64,
                    out.value["exit"].as_str(),
                );
            }
        }
        strip_silent_fields(&mut out.value);
        out
    }

    /// An address Reddit closed to signed-out visitors is read as the public page that holds the
    /// same thing (`svipall_core::reddit`), and the answer says so. A caller who brought a
    /// signed-in profile is asking as that account, and their address is left as written.
    async fn fetch_json_inner(&self, mut p: WebFetchParams, want_links: bool) -> FetchOutcome {
        let twin = p
            .profile
            .is_none()
            .then(|| svipall_core::reddit::public_page(&p.url))
            .flatten();
        let Some(page) = twin else {
            return self.fetch_json_routed(p, want_links).await;
        };
        let asked = std::mem::replace(&mut p.url, page);
        let mut out = self.fetch_json_routed(p, want_links).await;
        if let Some(obj) = out.value.as_object_mut() {
            obj.insert("rewritten_from".into(), json!(asked));
            let note = match obj.get("note").and_then(Value::as_str) {
                Some(n) => format!("{} {n}", crate::steer::REDDIT_PUBLIC_PAGE),
                None => crate::steer::REDDIT_PUBLIC_PAGE.to_string(),
            };
            obj.insert("note".into(), json!(note));
        }
        out
    }

    async fn fetch_json_routed(&self, p: WebFetchParams, want_links: bool) -> FetchOutcome {
        let timeout = p.timeout.unwrap_or(60_000);
        let url = p.url.clone();

        // The operator's own rule about where this machine may go, checked before a request is
        // made rather than after one comes back. Inert unless configured.
        if let Err(why) = self.origin_policy().check(&url) {
            let note = match why {
                svipall_core::policy::Refusal::NotFetchable => crate::steer::not_a_url(&url),
                _ => "This origin is refused by this installation's configuration \
                      (allow_origins / block_origins / refuse_private_addresses in \
                      ~/.svipall/config.toml). Nothing was requested."
                    .into(),
            };
            return FetchOutcome {
                blocked_body: None,
                value: json!({
                    "url": url,
                    "blocked_reason": why.to_string(),
                    "wall_kind": "policy",
                    "note": note,
                }),
                links: Vec::new(),
                final_url: url,
            };
        }

        // A URL a person named is retrieval they asked for, so the default is to report what
        // robots.txt says rather than to refuse. `obey` has to be asked for, and then it refuses
        // before spending a request.
        let policy = p
            .robots
            .as_deref()
            .and_then(svipall_core::RobotsPolicy::parse)
            .unwrap_or(svipall_core::RobotsPolicy::Warn);
        let disallowed = match policy {
            svipall_core::RobotsPolicy::Ignore => false,
            svipall_core::RobotsPolicy::Obey => self
                .robots_for(&url)
                .await
                .is_some_and(|r| !self.robots_allows(&url, &r)),
            svipall_core::RobotsPolicy::Warn => self
                .robots_cached(&url)
                .is_some_and(|r| !self.robots_allows(&url, &r)),
        };
        if disallowed && policy == svipall_core::RobotsPolicy::Obey {
            return FetchOutcome {
                blocked_body: None,
                value: json!({
                    "url": url, "status": 0,
                    "blocked_reason": "robots.txt disallows this URL",
                    "wall_kind": "robots", "robots_disallowed": true,
                    "note": "Pass robots=\"warn\" to fetch it anyway and be told, or robots=\"ignore\" to say nothing.",
                    "attempts": [],
                }),
                links: Vec::new(),
                final_url: url,
            };
        }
        let annotate = |mut o: FetchOutcome| {
            if disallowed {
                if let Some(obj) = o.value.as_object_mut() {
                    obj.insert("robots_disallowed".into(), json!(true));
                }
            }
            o
        };
        // An explicit wait is time on top of the fetch, not taken out of it.
        let waits = p
            .wait
            .map_or(0, |w| w.min(crate::steer::MAX_WAIT_SECS) * 1000);
        match tokio::time::timeout(
            Duration::from_millis(timeout + waits),
            // GitHub-aware path (server/github.rs): the API for a URL that has an API shape,
            // `fetch_inner` for everything else.
            self.github_or_page(&p, want_links),
        )
        .await
        {
            Ok(o) => annotate(o),
            Err(_) => {
                let mut value = json!({"url": url, "status": 0, "blocked_reason": "timeout", "wall_kind": "timeout", "note": format!("No tier answered within {}ms. Raise timeout or lower max_tier.", timeout), "attempts": []});
                // A download the deadline cut is not lost: what arrived is on disk, and the next
                // call carries on from it.
                if let Some(target) = raw_file_target(&p) {
                    let (part, _) = crate::body::part_of(&target);
                    if let Ok(meta) = std::fs::metadata(&part) {
                        let resumable = crate::body::resume_point(&target, &url).is_some();
                        value["file"] = json!({
                            "partial": true,
                            "part_file": part.to_string_lossy(),
                            "bytes_written": meta.len(),
                            "resumable": resumable,
                        });
                        value["note"] =
                            json!(format!(
                            "The download was still running when the {timeout}ms timeout ran out; \
                             {} bytes are kept in {}. Call again with the same url and out_file{} \
                             (and a larger timeout).",
                            meta.len(),
                            part.display(),
                            if resumable { " to resume from there" } else { "" }
                        ));
                    }
                }
                FetchOutcome {
                    blocked_body: None,
                    value,
                    links: Vec::new(),
                    final_url: url,
                }
            }
        }
    }

    /// The walk, plus what admission cost it: a wait is said on the answer, and so is a visit
    /// budget about to run out, because it is shared with every other session on this machine.
    async fn fetch_inner(&self, p: &WebFetchParams, want_links: bool) -> FetchOutcome {
        let mut adm = Admitted::default();
        let mut out = self.fetch_walk(p, want_links, &mut adm).await;
        if let Some(obj) = out.value.as_object_mut() {
            let secs = adm.waited.as_secs_f64().round() as u64;
            if secs > 0 {
                obj.insert(
                    "waited".into(),
                    json!({"seconds": secs, "for": adm.waited_for,
                        "note": crate::steer::limiter_delay(adm.waited_for, secs)}),
                );
            }
            if let Some(left) = adm.visits_left.filter(|l| *l <= 2) {
                obj.insert("visit_budget".into(), self.visit_budget(left, adm.lane));
            }
        }
        out
    }

    fn visit_budget(&self, left: u32, lane: svipall_core::lane::Lane) -> Value {
        json!({"left": left, "limit": lane.limit(&self.cfg),
            "window_seconds": self.cfg.request_window_seconds, "scope": crate::steer::SHARED})
    }

    /// How long this fetch may wait for admission: what the caller asked, or half its timeout.
    fn wait_budget(p: &WebFetchParams) -> Duration {
        match p.wait {
            Some(w) => Duration::from_secs(w.min(crate::steer::MAX_WAIT_SECS)),
            None => Duration::from_millis(p.timeout.unwrap_or(60_000) / 2),
        }
    }

    async fn fetch_walk(
        &self,
        p: &WebFetchParams,
        want_links: bool,
        adm: &mut Admitted,
    ) -> FetchOutcome {
        // The network's deadline starts after an explicit wait, which the outer timeout adds on.
        let mut fetch_started = Instant::now();
        let url = p.url.clone();
        let cache_mode = p
            .cache
            .as_deref()
            .and_then(CacheMode::parse)
            .unwrap_or(CacheMode::ReadWrite);

        // Validators from a stale copy, so the http tier can ask "still the same?" instead of
        // downloading the page again.
        let mut revalidate: Option<(Option<String>, Option<String>)> = None;
        let mut stale_copy: Option<CachedPage> = None;

        // The cache holds the page's markdown, whole. A call that wants anything else of the page,
        // rows, one part of it, the raw text, has to parse it again, so for that call a hit is not
        // an answer and a 304 would not be either.
        let wants_stored_markdown = p.schema.is_none()
            && !p.tables.unwrap_or(false)
            && p.css_selector.is_none()
            && p.json_path.is_none()
            // Asked for the file: the stored text of it is not the file.
            && raw_file_target(p).is_none()
            && p.extraction.as_deref().is_none_or(|e| e == "markdown")
            && p.main_content_only.is_none_or(|m| m);
        // A fresh cached copy short-circuits the whole ladder. This is also what makes a cursor
        // continuation free: page two of a long document is a cache hit, not a second download.
        if let Some((hit, fresh)) = self.cache_lookup(p, cache_mode) {
            if !fresh
                && wants_stored_markdown
                && (hit.etag.is_some() || hit.last_modified.is_some())
            {
                revalidate = Some((hit.etag.clone(), hit.last_modified.clone()));
                stale_copy = Some(hit.clone());
            }
            if fresh && wants_stored_markdown {
                let mut value = json!({
                    "url": url, "final_url": hit.final_url, "status": hit.status,
                    "tier_used": hit.tier, "title": hit.title,
                    "attempts": [format!("cache: hit, {}s old", hit.age_secs())],
                    "from_cache": true,
                });
                let obj = value.as_object_mut().expect("object");
                if let Some(q) = stored_quality(hit.quality.as_deref()) {
                    insert_quality(obj, &q);
                }
                // The same view of the same page a fresh fetch would give. Applied here too, or a
                // cache hit would answer with furniture the fetch beside it had taken off.
                let template =
                    site_template(self.store.as_deref(), &domain_from_url(&hit.final_url));
                let markdown = apply_template(
                    obj,
                    &template,
                    &hit.markdown,
                    p.use_site_template.unwrap_or(false),
                );
                let content = match &p.query {
                    Some(q) if !q.trim().is_empty() => extraction::bm25_filter(&markdown, q, 40),
                    _ => markdown,
                };
                self.budget_into(&mut value, content, p);
                return FetchOutcome {
                    blocked_body: None,
                    value,
                    links: Vec::new(),
                    final_url: hit.final_url,
                };
            }
        }
        let mode = p.mode.as_deref().unwrap_or("auto");
        // A tier that does not exist used to be tried by name and reported as "bogus: error",
        // which reads as a network failure. It is a typo, and it says so before any request.
        for (field, value) in [
            ("mode", p.mode.as_deref()),
            ("max_tier", p.max_tier.as_deref()),
        ] {
            if let Some(v) = value {
                if v != "auto" && !crate::steer::TIERS.contains(&v) {
                    return FetchOutcome {
                        blocked_body: None,
                        value: json!({"url": url, "status": 0, "error": crate::steer::not_a_tier(field, v)}),
                        links: Vec::new(),
                        final_url: url,
                    };
                }
            }
        }
        let extraction_kind = p.extraction.as_deref().unwrap_or("markdown");
        let domain = domain_from_url(&url);
        let local =
            is_local(&domain) || !(url.starts_with("http://") || url.starts_with("https://"));
        let proxy = p
            .proxy
            .clone()
            .or_else(|| if local { None } else { self.exit_for(&domain) });
        let max_tier = p
            .max_tier
            .clone()
            .unwrap_or_else(|| self.cfg.max_tier.clone());

        // A hard-block cooldown, the visit window and the server's backoff are all admission now,
        // at the first rung, where a short one can be waited out instead of refused.

        // What this route has served before decides how it is paced: a route known for data has
        // a wider window, a shorter gap and a smaller charge. Only the http tier is ever in that
        // lane; a browser opening the same address is a visitor like any other.
        let data_lane = || {
            if local {
                Some(svipall_core::lane::Lane::Page)
            } else {
                svipall_core::lane::known(&url, proxy.as_deref())
            }
        };

        // What this address has already spent with this host. Checked after the cooldown, because
        // if the site has said no its word outranks our own accounting; and not conditioned on the
        // mode, because the budget is about the address rather than the ladder and a mode
        // parameter that switched it off would be a documented bypass. A local host never has an
        // entry, since nothing charges one.
        if let Some(r) = svipall_core::reputation::refusal(&domain, proxy.as_deref()) {
            return FetchOutcome {
                blocked_body: None,
                value: json!({"url": url, "status": 0, "blocked_reason": "address_budget",
                    "wall_kind": "reputation", "reputation_seconds_left": r.seconds_left,
                    "reputation_spent": (r.spent * 10.0).round() / 10.0, "reputation_budget": r.budget,
                    "attempts": [],
                    "note": format!("This address has spent its standing with {} ({:.0} of {:.0}); \
                                     nothing was requested. It falls back under the line in {}s. \
                                     Use web_setup do=route with a proxy, or web_status(clear_budget=\"{}\").",
                                    domain, r.spent, r.budget, r.seconds_left, domain)}),
                links: Vec::new(),
                final_url: url,
            };
        }

        // One http attempt in front of a learned tier when the domain advertises h3: what was
        // learned was learned over TCP, and QUIC is a different request rather than a repeat.
        let h3_probe = !local && self.h3_plan(&domain, &url, proxy.as_deref()) != H3Plan::Off;
        let mut tiers: Vec<String> =
            if local && (mode == "auto" || url.starts_with("raw:") || url.starts_with("file://")) {
                vec!["http".to_string()]
            } else {
                svipall_core::build_ladder(
                    mode,
                    &max_tier,
                    if self.cfg.browser_identity == "auto" {
                        ""
                    } else {
                        &domain
                    },
                    h3_probe,
                )
            };
        // Scrolling is something only a browser can do, so a fetch that asks for it never starts
        // at the http tier: the answer would be the first screen, which is what the caller is
        // trying not to get.
        if scroll_rounds(p) > 0 && !(url.starts_with("raw:") || url.starts_with("file://")) {
            tiers.retain(|t| t != "http");
            if tiers.is_empty() {
                tiers.push("browser".to_string());
            }
        }
        // A saved profile only matters inside a browser: start at `real` right away.
        if mode == "auto" && p.profile.is_some() && !local {
            let j = jump(&tiers, 0, "real");
            if j < tiers.len() {
                tiers.drain(..j);
            }
        }
        if p.method
            .as_deref()
            .map(|m| !m.eq_ignore_ascii_case("GET"))
            .unwrap_or(false)
            || p.body.is_some()
        {
            tiers = vec!["http".to_string()];
        }

        let automatic = mode == "auto" && self.cfg.browser_identity == "auto" && !local;
        let route_context = svipall_core::automatic::context(
            &url,
            proxy.as_deref(),
            &format!(
                "{:?}|{:?}|{}|{:?}|{}|{}",
                self.pool.browser_major(),
                self.identity,
                p.mobile.unwrap_or(false),
                p.profile,
                p.isolated.unwrap_or(false),
                scroll_rounds(p)
            ),
        );
        if automatic {
            let native_allowed = self.cfg.auto_native_fallback
                && p.profile.is_none()
                && !p.isolated.unwrap_or(false)
                && !p.mobile.unwrap_or(false)
                && p.body.is_none()
                && p.method
                    .as_deref()
                    .is_none_or(|m| m.eq_ignore_ascii_case("GET"));
            tiers = svipall_core::automatic::plan(
                &tiers,
                &svipall_core::automatic::load(&route_context),
                svipall_core::automatic::now(),
                native_allowed,
            );
        }
        // Reddit's pages are read by the first tier (`svipall_core::reddit`), so it is asked first
        // whatever was learned: one community answering 403 says nothing about the next, and the
        // memory above would send half an hour of reads through a browser for it.
        if mode == "auto"
            && !local
            && scroll_rounds(p) == 0
            && p.profile.is_none()
            && max_tier != "http"
            && svipall_core::reddit::is_public_site(&url)
            && tiers.first().map(String::as_str) != Some("http")
        {
            tiers.retain(|t| t != "http");
            tiers.insert(0, "http".to_string());
        }
        // A TikTok page is its application. The first tier is answered a script that says
        // "please wait" and the headless ones a skeleton, so each read began with three visits
        // that could not have worked; the headful tier is where it is read (`core::tiktok`).
        if mode == "auto"
            && !local
            && svipall_core::tiktok::page(&url).is_some()
            && tiers.iter().any(|t| matches!(t.as_str(), "real" | "warm"))
        {
            tiers.retain(|t| !matches!(t.as_str(), "http" | "browser" | "stealth"));
        }
        // A walk that failed all the way up minutes ago fails again: answered from that memory,
        // for the whole origin, without a request, unless the caller asks for a fresh walk or a
        // higher ceiling than the one that failed. Only the plain automatic request: a profile,
        // a body or a forced tier is a different visitor or a different question.
        let origin = url::Url::parse(&url)
            .ok()
            .map(|u| u.origin().ascii_serialization());
        let memory = origin.as_deref().filter(|_| {
            mode == "auto"
                && !local
                && p.profile.is_none()
                && p.body.is_none()
                && p.method
                    .as_deref()
                    .is_none_or(|m| m.eq_ignore_ascii_case("GET"))
        });
        let mut had_memory = false;
        if let (Some(origin), Ok(ledger)) = (memory, self.traffic.as_ref()) {
            let now = svipall_core::automatic::now();
            let ttl = svipall_core::traffic::FAILURE_MEMORY_SECS;
            if let Ok(Some(f)) = ledger.recall_failure(origin, proxy.as_deref(), now, ttl) {
                had_memory = true;
                let covers = svipall_core::ladder::tier_index(&f.top)
                    >= svipall_core::ladder::tier_index(&max_tier);
                if covers && !p.fresh.unwrap_or(false) {
                    if let Ok(mut value) = serde_json::from_str::<Value>(&f.record) {
                        let ago = now.saturating_sub(f.at);
                        value["url"] = json!(url);
                        value["attempts"] = json!([]);
                        value["remembered"] = json!({"seconds_ago": ago, "top_tier": f.top});
                        value["note"] = json!(crate::steer::remembered_failure(
                            ago,
                            (f.at + ttl).saturating_sub(now)
                        ));
                        return FetchOutcome {
                            blocked_body: None,
                            value,
                            links: Vec::new(),
                            final_url: url,
                        };
                    }
                }
            }
        }
        let mut admitted = false;
        let mut skipped = false;
        let mut top_tried: Option<String> = None;
        let mut hard_cooldown: Option<u64> = None;
        let mut backoff_note: Option<String> = None;
        // Whether this fetch has already waited out a server's pause and asked again.
        let mut paused_once = false;
        let mut refusal_note: Option<String> = None;
        let mut attempts: Vec<String> = Vec::new();
        let mut made = 0;
        let mut native_attempted = false;
        let mut stopped: Option<String> = None;
        let mut stopped_wait = 0;
        let mut stopped_kind = "error";
        let mut last_identity = if self.cfg.browser_identity == "native" {
            "native"
        } else {
            "emulated"
        };
        let mut last: Option<(TierOutcome, PageParts, String, WallKind, String)> = None;
        // Set when a persistent profile has been refused by a wall that judges the session, for
        // the one retry on a profile nobody has seen. See the note where it is set.
        let mut retire_profile = false;
        // The status an earlier attempt of this fetch was refused with, so a browser that renders
        // the same refusal is not taken for the page.
        let mut refused_with: Option<u16> = None;
        let mut i = 0;
        while i < tiers.len() {
            if mode == "auto" && made >= self.cfg.auto_max_attempts {
                stopped = Some(format!(
                    "attempt_limit: stopped after {made} transport attempts"
                ));
                stopped_kind = "attempt_limit";
                break;
            }
            let route = tiers[i].clone();
            let native = route.starts_with("native:");
            let tier = route.strip_prefix("native:").unwrap_or(&route).to_string();
            let identity_mode = if native || self.cfg.browser_identity == "native" {
                "native"
            } else {
                "emulated"
            };
            let attempt_pool = if native {
                &self.native_pool
            } else {
                &self.pool
            };
            let bt = BrowserTier::parse(&tier);
            if bt.is_some() && !attempt_pool.available() {
                attempts.push(format!("{}: SKIP {}", tier, no_browser_hint()));
                skipped = true;
                break;
            }
            let lane_now = || {
                if bt.is_none() {
                    data_lane()
                } else {
                    Some(svipall_core::lane::Lane::Page)
                }
            };
            let mut lane = lane_now().unwrap_or_default();
            if !local {
                // One fetch is one visit, however many rungs it climbs: charged at the first,
                // and every later rung is still paced and still checked against the budget.
                let admission = if admitted {
                    self.reputation_ok(&domain, proxy.as_deref())
                        .map(|_| Admitted::default())
                } else {
                    self.admit_waiting(&domain, proxy.as_deref(), Self::wait_budget(p), lane_now)
                        .await
                };
                match admission {
                    Ok(a) if !admitted => {
                        admitted = true;
                        lane = a.lane;
                        *adm = a;
                        if p.wait.is_some() {
                            fetch_started += a.waited;
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        adm.lane = lane;
                        stopped_wait = e.seconds;
                        stopped_kind = e.kind;
                        stopped = Some(e.to_string());
                        if e.detail.ends_with('.') {
                            refusal_note = Some(e.detail);
                        }
                        break;
                    }
                }
                // Take a turn in the spacing, then look for a hold another visit earned in the
                // meantime. Such a hold is waited out like the one a visit meets at admission,
                // when it fits what this call may wait and the time it has left: the visit is
                // already charged, and refusing it here would hand back a refusal for a pause of
                // seconds. After the pause it takes a turn again, because every visit that
                // waited the same hold wakes at the same moment.
                let held = loop {
                    let pacing_budget = Duration::from_millis(p.timeout.unwrap_or(60_000))
                        .saturating_sub(fetch_started.elapsed())
                        .saturating_sub(Duration::from_millis(100));
                    match tokio::time::timeout(
                        pacing_budget,
                        self.pace_visit(
                            &domain,
                            proxy.as_deref(),
                            &tier,
                            lane,
                            if bt.is_none() {
                                Self::declared_gap_ms(&url, proxy.as_deref())
                            } else {
                                0
                            },
                        ),
                    )
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => break Err(("traffic_state", 0, e.to_string())),
                        Err(_) => {
                            break Err((
                                "timeout",
                                0,
                                "timeout: pacing would exceed the fetch deadline; no further                                  request was sent"
                                    .to_string(),
                            ))
                        }
                    }
                    match self.pending_hold(&domain, proxy.as_deref()) {
                        Ok(0) => break Ok(()),
                        Ok(left) => {
                            let pause = Duration::from_secs(left) + Duration::from_millis(200);
                            let time_left = Duration::from_millis(p.timeout.unwrap_or(60_000))
                                .saturating_sub(fetch_started.elapsed());
                            if pause < Self::wait_budget(p).saturating_sub(adm.waited)
                                && pause + Duration::from_secs(1) < time_left
                            {
                                tokio::time::sleep(pause).await;
                                adm.waited += pause;
                                adm.waited_for = "cooldown";
                                continue;
                            }
                            break Err((
                                "cooldown",
                                left,
                                format!(
                                    "cooldown: wait {left}s; a concurrent visit triggered backoff"
                                ),
                            ));
                        }
                        Err(e) => break Err(("traffic_state", 0, e.to_string())),
                    }
                };
                if let Err((kind, left, why)) = held {
                    stopped_wait = left;
                    stopped_kind = kind;
                    stopped = Some(why);
                    break;
                }
            }
            // A host that answers one request at a time gets one at a time: the permit is held
            // until this rung has its answer.
            let _single_file = if !local
                && bt.is_none()
                && svipall_core::lane::declared(&url, proxy.as_deref()).is_some_and(|p| p.alone)
            {
                let left = Duration::from_millis(p.timeout.unwrap_or(60_000))
                    .saturating_sub(fetch_started.elapsed())
                    .saturating_sub(Duration::from_millis(100));
                let gate = throttle::single_file(&domain, proxy.as_deref());
                match tokio::time::timeout(left, gate.acquire_owned()).await {
                    Ok(permit) => permit.ok(),
                    Err(_) => {
                        stopped_kind = "timeout";
                        stopped = Some(
                            "timeout: the host answers one request at a time and the ones ahead \
                             of this took the whole deadline; no request was sent"
                                .into(),
                        );
                        break;
                    }
                }
            } else {
                None
            };
            let t0 = Instant::now();
            let remaining = Duration::from_millis(p.timeout.unwrap_or(60_000))
                .saturating_sub(fetch_started.elapsed())
                .saturating_sub(Duration::from_millis(100));
            if remaining.is_zero() {
                stopped = Some("timeout: no time remains for another route".into());
                stopped_kind = "timeout";
                break;
            }
            made += 1;
            if top_tried
                .as_deref()
                .and_then(svipall_core::ladder::tier_index)
                < svipall_core::ladder::tier_index(&tier)
            {
                top_tried = Some(tier.clone());
            }
            if native {
                attempts.push(
                    "native: last-resort fallback; real browser characteristics are exposed".into(),
                );
            }
            native_attempted |= native;
            let outcome = tokio::time::timeout(remaining, async {
                match bt {
                    None => self.tier_http(p, proxy.as_deref(), revalidate.take()).await,
                    Some(b) => {
                        let mut runner = self.clone();
                        if native {
                            runner.pool = self.native_pool.clone();
                            let mut cfg = self.cfg.as_ref().clone();
                            cfg.browser_identity = "native".into();
                            runner.cfg = Arc::new(cfg);
                        }
                        runner
                            .tier_browser(
                                b,
                                &url,
                                BrowserWants {
                                    text_only: p.text_only.unwrap_or(false),
                                    mobile: p.mobile.unwrap_or(false),
                                    proxy: proxy.clone(),
                                    profile: p.profile.as_deref(),
                                    scroll: scroll_rounds(p),
                                    spent_probe: automatic
                                        && svipall_core::automatic::probe_is_spent(
                                            &svipall_core::automatic::load(&route_context),
                                            &route,
                                            svipall_core::automatic::now(),
                                        ),
                                    isolated: p.isolated.unwrap_or(false) || retire_profile,
                                },
                            )
                            .await
                    }
                }
            })
            .await;
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(_) => {
                    stopped = Some(format!(
                        "timeout: {route} exhausted the remaining fetch time"
                    ));
                    if automatic {
                        svipall_core::automatic::record(
                            &route_context,
                            &route,
                            svipall_core::automatic::Feedback::Failed,
                            t0.elapsed().as_millis() as u64,
                        );
                    }
                    stopped_kind = "timeout";
                    break;
                }
            };
            let ms = t0.elapsed().as_millis();
            let o = match outcome {
                Ok(o) => o,
                Err(e) => {
                    attempts.push(exc_attempt(&route, &e, ms));
                    // Nothing answered at the exit, so no tier will do better through it: stop
                    // here, pass it over, and charge neither it nor the domain for it.
                    if let Some(exit) = proxy.as_deref() {
                        if svipall_core::exits::transport_fault(&format!("{e:#}")) {
                            // The attempt line has the whole chain; the note needs only its end.
                            let cause = e.root_cause().to_string();
                            stopped = Some(exit_down_note(&domain, exit, &cause));
                            stopped_kind = "exit_down";
                            break;
                        }
                    }
                    if automatic {
                        svipall_core::automatic::record(
                            &route_context,
                            &route,
                            svipall_core::automatic::Feedback::Failed,
                            ms as u64,
                        );
                    }
                    // A probe that threw is a probe that did not deliver, and it has to be
                    // remembered as one. Without this the `continue` below skips the only place
                    // that records it, and the same wasted attempt is paid on every future fetch
                    // of this domain — which is the exact cost the memory exists to remove.
                    self.record_h3_probe(h3_probe, &tier, &domain, false);
                    i += 1;
                    continue;
                }
            };
            // The site's own refusal behind a passed challenge keeps the status the site gave it.
            let mut o = o;
            if let crate::passage::Behind::Refused(s) = o.behind {
                o.status = s;
            }
            let o = o;
            // Whose answer this is. Behind a redirect to another site, every verdict below is
            // that site's: its limit, its wall, its pace.
            let judged = svipall_core::domain::answered_by(&domain, &o.final_url);
            last_identity = if bt.is_none() {
                "emulated"
            } else {
                identity_mode
            };
            // A 407 is the exit asking for credentials, never the site refusing: the site was
            // not reached. Charging it as a block would cool the domain down for the exit's fault.
            if o.status == 407 {
                if let Some(exit) = proxy.as_deref() {
                    attempts.push(format!("{route}: 407 from the exit ({ms}ms)"));
                    stopped = Some(exit_down_note(
                        &domain,
                        exit,
                        "the exit answered 407 Proxy Authentication Required",
                    ));
                    stopped_kind = "exit_down";
                    break;
                }
            }
            // A challenge served as 401, 429 or 503 is a door a browser may pass, not the site
            // asking for credentials or for a pause: it is climbed, and nothing is put on hold.
            let challenged = matches!(o.status, 401 | 429 | 503)
                && svipall_core::classify::refusal_is_a_challenge(
                    o.status,
                    &o.html,
                    &PageView::new(&o.html, "")
                        .typed(&o.content_type, &o.html)
                        .on_the_wire(&o.headers, &o.cookies),
                    bt.is_some(),
                );
            let rate_limited = matches!(o.status, 429 | 503) && !challenged;
            // A 401 asks for credentials when it says which: the header is what makes it one.
            // A page without it refused a stranger with the number it had to hand, and that is
            // climbed like the 403 it stands for. An API's 401 is its answer either way.
            let credentials = o.status == 401
                && !challenged
                && (o.header("www-authenticate").is_some()
                    || !svipall_core::classify::is_markup(&o.content_type, &o.html));
            // Whether a limit met here is an API's: the route is known for data, or the refusal
            // itself is data. A read that left before its route had answered anybody was admitted
            // as a page and may be told otherwise since, so the lane is asked again; and a route
            // nobody has seen answer says what it is by refusing in JSON.
            let data_limit = rate_limited
                && bt.is_none()
                && (svipall_core::lane::of(&url, proxy.as_deref())
                    == svipall_core::lane::Lane::Data
                    || svipall_core::quality::ContentKind::of(&o.content_type, &o.html)
                        != svipall_core::quality::ContentKind::Prose);
            if !local && rate_limited {
                use svipall_core::traffic::Backoff;
                // The server's own delay when it named one; otherwise a strike that starts short,
                // and a 503 is a server error rather than a ban.
                let named = o
                    .header("retry-after")
                    .and_then(throttle::parse_retry_after)
                    .map(|d| d.as_secs());
                let why = match (named, o.status) {
                    (Some(s), _) => Backoff::RetryAfter(s),
                    (None, 503) => Backoff::ServerError,
                    _ if data_limit => Backoff::DataRateLimited,
                    _ => Backoff::RateLimited,
                };
                let held = self.traffic.as_ref().as_ref().map(|ledger| {
                    ledger.backoff(
                        &judged,
                        proxy.as_deref(),
                        why,
                        &self.cfg,
                        svipall_core::automatic::now(),
                    )
                });
                let wait = match held {
                    Ok(Ok(wait)) => wait,
                    // Without the ledger the hold falls back to this process's cooldown, and the
                    // note says that one's length, because it is the one that exists.
                    failed => {
                        if let Ok(Err(e)) = failed {
                            tracing::warn!("cannot persist server backoff: {e}");
                        }
                        svipall_core::set_cooldown(&judged);
                        throttle::COOLDOWN_SECONDS
                    }
                };
                backoff_note = Some(crate::steer::server_backoff(
                    o.status,
                    wait,
                    named.is_some(),
                    &judged,
                ));
                stopped = Some(format!("cooldown: server requested backoff; wait {wait}s"));
                stopped_wait = wait;
                stopped_kind = "cooldown";
            }
            // Feed the pace: this is what lets a fast host be crawled quickly and a hostile one
            // be backed off, instead of every domain paying the same fixed gap.
            if !local {
                // How fast the host answered, which for a download is its first byte, not the
                // minutes the body took.
                let latency = Duration::from_millis(
                    o.file
                        .as_ref()
                        .and_then(|f| f["first_byte_ms"].as_u64())
                        .unwrap_or(ms as u64),
                );
                throttle::observe(
                    &judged,
                    proxy.as_deref(),
                    &tier,
                    match o.status {
                        _ if challenged => throttle::Outcome::Blocked,
                        429 | 503 => throttle::Outcome::RateLimited {
                            retry_after: o
                                .header("retry-after")
                                .and_then(throttle::parse_retry_after),
                        },
                        401 | 403 | 407 => throttle::Outcome::Blocked,
                        _ => throttle::Outcome::Ok { latency },
                    },
                );
                // Only the statuses that are a verdict on their own are recorded here. A 2xx/3xx
                // is not: what it really means is decided after the page is classified, below,
                // and recording an Ok here as well would count a quiet block as one success and
                // one failure of the same exit.
                if let Some(exit) = proxy.as_deref() {
                    let v = match o.status {
                        _ if challenged => Some(svipall_core::session::Verdict::Blocked),
                        429 | 503 => Some(svipall_core::session::Verdict::RateLimited),
                        401 | 403 | 407 => Some(svipall_core::session::Verdict::Blocked),
                        _ => None,
                    };
                    if let Some(v) = v {
                        svipall_core::exits::record(&judged, exit, v, ms as u32);
                    }
                }
            }
            // What the host said about its own pace, in the headers of whatever it answered.
            if !local && bt.is_none() {
                let said =
                    svipall_core::ratelimit::read(&o.headers, svipall_core::automatic::now());
                svipall_core::lane::declare(
                    &url,
                    proxy.as_deref(),
                    said.gap.map_or(0, |g| g.as_millis() as u64),
                    said.alone,
                );
                // A quota declared spent is the 429 the next request would get, said in advance.
                if let (Some(spent), false) = (said.spent_for, rate_limited) {
                    if let Ok(ledger) = self.traffic.as_ref().as_ref() {
                        let _ = ledger.backoff(
                            &domain,
                            proxy.as_deref(),
                            svipall_core::traffic::Backoff::RetryAfter(spent.as_secs().max(1)),
                            &self.cfg,
                            svipall_core::automatic::now(),
                        );
                    }
                }
            }
            // A limit is a pause, not an answer. When the server named the pause, or the route
            // serves data and the pause is an API's few seconds, the read waits it out and asks
            // once more, as long as that fits what this call may wait and the time it has left.
            // Once: a limit still there after its own pause is reported as what it is.
            if !local
                && rate_limited
                && bt.is_none()
                && !paused_once
                && stopped_kind == "cooldown"
                && (o
                    .header("retry-after")
                    .and_then(throttle::parse_retry_after)
                    .is_some()
                    || data_limit)
            {
                let pause = Duration::from_secs(stopped_wait) + Duration::from_millis(300);
                let left = Duration::from_millis(p.timeout.unwrap_or(60_000))
                    .saturating_sub(fetch_started.elapsed());
                if pause < Self::wait_budget(p) && pause + Duration::from_secs(1) < left {
                    attempts.push(format!(
                        "{route}: {} ({ms}ms) -> waited {stopped_wait}s, as the server asked",
                        o.status
                    ));
                    tokio::time::sleep(pause).await;
                    paused_once = true;
                    stopped = None;
                    stopped_kind = "error";
                    stopped_wait = 0;
                    backoff_note = None;
                    continue;
                }
            }
            // 304 Not Modified: the stored copy is still current, so serve it and push its expiry
            // out. This is the cheapest possible successful fetch.
            if o.status == 304 {
                if let Some(cached) = stale_copy.take() {
                    if let Some(store) = &self.store {
                        let _ = store.touch(&url, 3600);
                    }
                    attempts.push(format!("{}: 304 not modified ({}ms)", tier, ms));
                    let mut value = json!({
                        "url": url, "final_url": cached.final_url, "status": cached.status,
                        "tier_used": tier, "title": cached.title, "attempts": attempts,
                        "from_cache": true, "revalidated": true,
                    });
                    let obj = value.as_object_mut().expect("object");
                    if let Some(q) = stored_quality(cached.quality.as_deref()) {
                        insert_quality(obj, &q);
                    }
                    let template =
                        site_template(self.store.as_deref(), &domain_from_url(&cached.final_url));
                    let markdown = apply_template(
                        obj,
                        &template,
                        &cached.markdown,
                        p.use_site_template.unwrap_or(false),
                    );
                    let content = match &p.query {
                        Some(q) if !q.trim().is_empty() => {
                            extraction::bm25_filter(&markdown, q, 40)
                        }
                        _ => markdown,
                    };
                    self.budget_into(&mut value, content, p);
                    return FetchOutcome {
                        blocked_body: None,
                        value,
                        links: Vec::new(),
                        final_url: cached.final_url,
                    };
                }
            }

            // The one parse per tier attempt. Everything below reads from `parts`.
            let wants = Self::wants_for(
                p,
                extraction_kind,
                &o.content_type,
                &o.final_url,
                want_links,
                self.selector_memory(p, &o.final_url),
            );
            let mut o = o;
            let mut parts = extraction::parse_page(&o.html, &wants);
            let mut view = PageView::new(&o.html, &parts.text)
                .typed(&o.content_type, &o.html)
                .declared(parts.declared)
                .on_the_wire(&o.headers, &o.cookies);
            let (mut reason, mut kind) = classify_view(o.status, &o.html, &view);
            // A page the first tier cannot read may say where the same thing is in a form that
            // needs no script: a feed, an activity, an embed. One more plain request to its own
            // site, before a browser is started for it. The second parse happens only here.
            if bt.is_none() && kind == WallKind::Empty && (200..300).contains(&o.status) {
                if let Some((document, from)) = self
                    .read_alternate(p, &o.html, &o.final_url, proxy.as_deref(), local)
                    .await
                {
                    let read = extraction::parse_page(&document, &wants);
                    o.html = document;
                    o.content_type = "text/html; charset=utf-8".into();
                    parts = read;
                    // What the page declared is the page, however few words a post has.
                    view = PageView::new(&o.html, &parts.text)
                        .typed(&o.content_type, &o.html)
                        .declared(true)
                        .on_the_wire(&o.headers, &o.cookies);
                    (reason, kind) = classify_view(o.status, &o.html, &view);
                    attempts.push(format!(
                        "{route}: read from the {from} the page declares as its alternate"
                    ));
                }
            }
            // `Empty` means "needs JavaScript to render". Once a browser tier has executed the
            // page and it is still short, that is simply a short page — deliver it.
            if kind == WallKind::Empty
                && bt.is_some()
                && (200..300).contains(&o.status)
                && !parts.text.trim().is_empty()
            {
                reason = None;
            }
            // What this tier found where a challenge had been. The site's own refusal is said as
            // that, whatever its few words classify as. A page is the page however short it is:
            // 78 characters behind a passed challenge were reported as the refusal the http tier
            // had got, because that is what a short page after a refusal used to mean.
            let behind = o.behind;
            if let crate::passage::Behind::Refused(s) = behind {
                reason = Some(svipall_core::classify::origin_refusal(s));
                kind = WallKind::Origin;
            }
            // The refusal an earlier tier got, rendered again by a browser and reported as 200.
            if reason.is_none() && bt.is_some() && behind != crate::passage::Behind::Page {
                if let Some(why) =
                    svipall_core::classify::tiny_after_refusal(refused_with, o.status, &parts.text)
                {
                    reason = Some(why);
                    kind = WallKind::Status;
                }
            }
            if reason.is_some() && matches!(o.status, 401 | 403 | 429) {
                refused_with = Some(o.status);
            }
            // A media file is its own answer: a short transcript, or a note that nothing could
            // listen, is not a wall a browser would get past.
            if (o.media.is_some() || o.document.is_some() || o.file.is_some())
                && (200..300).contains(&o.status)
            {
                reason = None;
                kind = WallKind::None;
            }
            // What the route showed of itself, for the next visit's pace. A rate limit says
            // nothing either way, and neither does a page that is not there.
            if !local && bt.is_none() && (challenged || !matches!(o.status, 429 | 503)) {
                use svipall_core::lane::Served;
                let served = if reason.is_some() {
                    (!matches!(
                        kind,
                        WallKind::NotFound | WallKind::SoftNotFound | WallKind::Empty
                    ))
                    .then_some(Served::Refused)
                } else if !(200..300).contains(&o.status) {
                    None
                } else if o.file.is_some()
                    || svipall_core::quality::ContentKind::of(&o.content_type, &o.html)
                        != svipall_core::quality::ContentKind::Prose
                {
                    Some(Served::Data)
                } else {
                    Some(Served::Page)
                };
                if let Some(served) = served {
                    svipall_core::lane::observe(&url, proxy.as_deref(), served);
                }
            }

            // How much of the page arrived. Judged here rather than where the response is built,
            // because the answer decides whether the site is worth asking what its missing-page
            // template looks like: a page that came back whole is never worth the extra request.
            // ▲ What the rest of this site looks like, from the pages of it already on disk. This
            // is what makes `MostlyBoilerplate` a reason `assess` can reach rather than one the
            // crawl bolted on afterwards against a different text — and it now fires on a lone
            // `web_fetch` too, because the record outlives the crawl that built it.
            let template = site_template(self.store.as_deref(), &domain);
            let content_kind = svipall_core::quality::ContentKind::of(&o.content_type, &o.html);
            let mut evidence = svipall_core::quality::Evidence::new(o.html.len(), &parts.text)
                .between(&url, &o.final_url)
                .typed(content_kind, &o.html);
            if let Some(share) = parts.markdown.as_deref().and_then(|md| template.share(md)) {
                evidence = evidence.against_site(share);
            }
            // ▲ Judge the page the caller receives. The ratio rule keeps reading the whole
            // document — it is a ratio against the markup — and everything else now reads the
            // pruned text, so a page whose article is three lines inside a thousand words of
            // navigation is no longer called whole on the navigation.
            if let Some(d) = parts.delivered.as_deref() {
                evidence = evidence.delivered(d);
            }
            let integrity = svipall_core::quality::assess(&evidence);
            // Anything the probe can be asked of: it needs a host to ask. `raw:` and `file://`
            // have none. A loopback address does, and a development server serves soft 404s like
            // any other — excluding it would only mean the rule is never exercised.
            let has_a_host = url.starts_with("http://") || url.starts_with("https://");
            // Only a page has a missing-page template to look like; an API answer does not.
            if reason.is_none()
                && !integrity.is_full()
                && has_a_host
                && view.is_markup()
                && self
                    .matches_the_sites_missing_page(
                        p,
                        &domain,
                        &o.final_url,
                        &parts.text,
                        proxy.as_deref(),
                    )
                    .await
            {
                reason = Some(
                    "soft 404: this is the page the site serves for addresses that do not exist"
                        .to_string(),
                );
                kind = WallKind::SoftNotFound;
            }
            // Now that the page has been parsed and classified, the pacer can be told what really
            // happened rather than what the status code claimed. A `200` with an empty body, or a
            // request for a deep page that landed on the front page, are blocks that the earlier
            // status-only feed counted as successes — and so kept hammering a domain that had
            // already shut the door.
            // A file is judged by having arrived: its stand-in note is short by design, and a long
            // download is slow by being long, so neither is the quiet refusal they would look like.
            if !local && o.file.is_none() {
                let verdict =
                    svipall_core::session::Verdict::of(&svipall_core::session::Response {
                        status: o.status,
                        text_len: parts.text.len(),
                        requested_path: path_of(&url),
                        final_path: path_of(&o.final_url),
                        wall: kind != WallKind::None,
                        elapsed_ms: ms as u64,
                        typical_ms: throttle::typical_ms(&domain, proxy.as_deref()),
                        data: content_kind != svipall_core::quality::ContentKind::Prose,
                    });
                if let Some(exit) = proxy.as_deref() {
                    if (200..400).contains(&o.status) {
                        svipall_core::exits::record(&judged, exit, verdict, ms as u32);
                    }
                }
                // A held page gets the same verdict, on the same rule. `Verdict::of` knows three
                // quiet refusals the classifier does not — an empty 200, a deep request landing on
                // the front page, a sudden collapse in speed — and those are exactly how a tab goes
                // bad without saying so. Two of them retire it.
                if let Some(k) = o.kept_key.as_deref() {
                    attempt_pool.record_kept(k, verdict).await;
                }
                if verdict != svipall_core::session::Verdict::Ok && (200..400).contains(&o.status) {
                    // Only the quiet cases: an explicit 4xx/5xx was already reported above.
                    throttle::observe(
                        &judged,
                        proxy.as_deref(),
                        &tier,
                        match verdict {
                            svipall_core::session::Verdict::Blocked => throttle::Outcome::Blocked,
                            _ => throttle::Outcome::RateLimited { retry_after: None },
                        },
                    );
                }
            }
            // What this site says about HTTP/3, from whichever tier answered.
            //
            // It used to be read only at the http tier, and that was a trap with a long fuse: a
            // domain whose learned tier is `browser` never makes an http request again, so once
            // the advertisement expired — a day, by the specification's default — it could never
            // be re-learned, and h3 was off for that domain for ever. Every tier has the response
            // headers, so every tier can hear it.
            if let Some(store) = self.store.as_ref() {
                if let Some(alt) = o
                    .headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("alt-svc"))
                    .map(|(_, v)| v.as_str())
                {
                    if let Some((port, ma)) = svipall_core::altsvc::parse(alt) {
                        svipall_core::altsvc::remember(
                            store,
                            &domain_from_url(&o.final_url),
                            port,
                            ma,
                            chrono::Utc::now().timestamp(),
                        );
                    }
                }
            }
            // Was the h3 probe worth its round trip? The answer is whether the http tier delivered
            // a page, not whether QUIC connected: a wall served over HTTP/3 is still a wall, and
            // paying an extra attempt to be told so on every future fetch is the cost this
            // remembers away. It expires, because a dropped UDP port is usually the network.
            self.record_h3_probe(h3_probe, &tier, &domain, reason.is_none());
            if automatic
                && !rate_limited
                && !credentials
                && o.status != 407
                && !matches!(
                    kind,
                    WallKind::NotFound
                        | WallKind::Gate
                        | WallKind::SoftNotFound
                        | WallKind::Login
                        | WallKind::Paywall
                        | WallKind::Origin
                )
            {
                use svipall_core::automatic::Feedback;
                svipall_core::automatic::record(
                    &route_context,
                    &route,
                    if reason.is_some() && matches!(kind, WallKind::Vendor | WallKind::Hold) {
                        Feedback::FingerprintWall
                    } else if reason.is_some() {
                        Feedback::Failed
                    } else if (200..300).contains(&o.status)
                        && integrity.verdict == svipall_core::quality::Verdict::Full
                    {
                        Feedback::Useful
                    } else {
                        Feedback::Delivered
                    },
                    ms as u64,
                );
            }
            let Some(reason) = reason else {
                attempts.push(format!("{}: {} ({}ms) OK", tier, o.status, ms));
                if let (true, Some(origin), Ok(ledger)) =
                    (had_memory, memory, self.traffic.as_ref())
                {
                    let _ = ledger.forget_failure(origin, proxy.as_deref());
                }
                // A tier learned behind a redirect to another site is that site's, and the next
                // address of the resolver may lead anywhere.
                if mode == "auto" && !local && !automatic && judged == domain {
                    svipall_core::remember_tier(&domain, &tier);
                }
                if retire_profile {
                    // The fresh profile got through where the kept one could not: the kept one
                    // is what the wall remembers, and carrying it forward would earn the same
                    // refusal next time.
                    let flagged = PathBuf::from(svipall_core::auto_profile_path(&url, false));
                    if flagged.is_dir() && self.pool.retire_profile(&flagged).await {
                        attempts.push(format!("{tier}: retired the profile the wall remembered"));
                    }
                }
                let mut value = json!({
                    "url": url, "final_url": o.final_url, "status": o.status, "tier_used": tier,
                    "exit": proxy,
                    "identity_used": last_identity,
                    "native_fallback": native,
                    "title": parts.title, "attempts": attempts,
                });
                let obj = value.as_object_mut().expect("object");
                // The page stood behind a challenge that this fetch passed.
                if o.challenged {
                    obj.insert("challenge_passed".into(), json!(true));
                }
                if let Some(m) = &o.media {
                    obj.insert("media".into(), m.clone());
                }
                if let Some(d) = &o.document {
                    obj.insert("document".into(), d.clone());
                }
                if let Some(f) = &o.file {
                    obj.insert("file".into(), f.clone());
                }
                // A vendor on the wire is reported on a page that arrived, too. It says who is
                // watching this domain — worth knowing before the next fetch — and saying it here
                // is what keeps it a label rather than a reason to withhold.
                if let Some((sign, evidence)) = svipall_core::classify::vendor_on_the_wire(&view) {
                    obj.insert("wall_vendor".into(), json!(sign.id));
                    obj.insert("wall_evidence".into(), json!(evidence));
                }
                // A wait that cleared is still worth explaining: how long it took and whether
                // the clearance had to be re-earned is what says the tier is being used well.
                if let Some(w) = &o.warm {
                    obj.insert("warm".into(), w.clone());
                }
                // Everything measured about the page, in one record.
                //
                // This is a label, never a filter: the content is returned either way, and a
                // caller that wants the odd, thin, ugly page that happens to hold the answer still
                // gets it. `optimization` rides along at both levels, because a caller cannot tell
                // "measured, ordinary" from "not measured" when only one of the two is ever
                // written — and it is reported *only*: it never reorders anything, never subtracts
                // from the verdict, and never keeps a page from being returned.
                let record = svipall_core::quality::Record {
                    integrity,
                    optimization: parts
                        .signals
                        .as_ref()
                        .map(|s| svipall_core::quality::optimization(s, &parts.text)),
                    substance: crate::substance::assess(&parts.text),
                };
                insert_quality(obj, &record);
                // A page that arrived as navigation in a large document says so, and says what
                // reads the rest. Said, not done: scrolling costs half a minute, and a login
                // screen looks the same from here.
                let shown = parts.text.chars().count();
                if scroll_rounds(p) == 0
                    && view.is_markup()
                    && crate::steer::fills_on_scroll(shown, o.html.len())
                {
                    obj.insert(
                        "note".into(),
                        json!(crate::steer::unfilled_page(shown, o.html.len())),
                    );
                }

                // Everything measured, for a caller weighing a source rather than reading it.
                //
                // ▲ Observations, never a score. Nothing under here reorders a result, subtracts
                // from a verdict or keeps a page from being returned; the W3C Credible Web group's
                // own finding about signals of this kind — that acting on them favours large
                // professional publishers — is why it stops at reporting. The near-duplicate
                // lookup is the one thing here a stateless extractor could not do at all: it is
                // the cache being asked whether it has seen this page before, under any name.
                if p.include_quality.unwrap_or(false) {
                    let near: Vec<Value> = self
                        .store
                        .as_ref()
                        .map(|s| {
                            s.find_near(
                                svipall_core::dedup::simhash(
                                    parts.delivered.as_deref().unwrap_or(&parts.text),
                                ),
                                svipall_core::quality::provenance::NEAR_DUPLICATE_BITS,
                                3,
                            )
                        })
                        .unwrap_or_default()
                        .into_iter()
                        // Its own cached copy is not a duplicate of itself.
                        .filter(|d| d.url != url && d.url != o.final_url)
                        .map(|d| json!({ "url": d.url, "distance": d.distance }))
                        .collect();
                    let cred = svipall_core::quality::credibility::observe(
                        parts.metadata.as_ref(),
                        parts.links_detailed.as_ref(),
                        &o.final_url,
                        self.store.as_ref().and_then(|s| s.site_first_seen(&domain)),
                    );
                    let mut detail = serde_json::Map::new();
                    detail.insert("integrity".into(), json!(record.integrity));
                    if let Some(opt) = &record.optimization {
                        detail.insert("optimization".into(), json!(opt));
                        // Where this page's optimisation sits among the pages this machine has
                        // fetched. Two traits out of three is the `High` threshold, so the score
                        // is that count over three.
                        if let Some(c) = calibrate(
                            self.store.as_deref(),
                            "optimization",
                            opt.traits.len() as f32 / 3.0,
                        ) {
                            detail.insert("optimization_calibration".into(), c);
                        }
                    }
                    if let Some(s) = &parts.signals {
                        detail.insert("signals".into(), json!(s));
                    }
                    if let Some(sub) = &record.substance {
                        detail.insert("substance".into(), json!(sub));
                        if let Some(c) =
                            calibrate(self.store.as_deref(), "substance", sub.confidence)
                        {
                            detail.insert("substance_calibration".into(), c);
                        }
                    }
                    if !cred.is_empty() {
                        detail.insert("provenance".into(), json!(cred));
                    }
                    if !near.is_empty() {
                        detail.insert("near_dup_of".into(), json!(near));
                    }
                    obj.insert("quality_detail".into(), Value::Object(detail));
                }
                if let Some(rounds) = o.scroll_rounds {
                    obj.insert("scrolled".into(), json!(rounds));
                }
                if let Some(exit) = &proxy {
                    obj.insert("exit".into(), json!(exit));
                }
                let mut schema_errors = take_schema_errors();
                if let Some(ex) = &parts.extracted {
                    schema_errors.extend(ex.errors.iter().cloned());
                    if !ex.healed.is_empty() {
                        obj.insert("healed".into(), json!(ex.healed));
                        obj.insert(
                            "note".into(),
                            json!(format!(
                                "{} selector(s) no longer matched and were relocated by \
                                 fingerprint; update the schema with the `to` selectors so the \
                                 next fetch does not depend on the relocation",
                                ex.healed.len()
                            )),
                        );
                    }
                    // Remember what was found, so the next redesign can be survived too. Only
                    // when something was found: a page with no items teaches nothing.
                    if ex.matched > 0 {
                        if let Some(store) = self.store.as_ref() {
                            svipall_core::selectors::save(
                                store,
                                &domain_from_url(&o.final_url),
                                &ex.name,
                                &ex.fingerprints,
                            );
                        }
                    }
                }
                if !schema_errors.is_empty() {
                    obj.insert("schema_errors".into(), json!(schema_errors));
                }
                // Asked for, not merely parsed: `include_quality` needs the same two things and
                // must not silently turn on two large blocks the caller did not request.
                if let (Some(m), true) = (&parts.metadata, p.include_metadata.unwrap_or(false)) {
                    obj.insert("metadata".into(), json!(m));
                }
                if let (Some(l), true) = (&parts.links_detailed, p.include_links.unwrap_or(false)) {
                    obj.insert(
                        "links".into(),
                        json!({
                            "internal_count": l.internal.len(),
                            "external_count": l.external.len(),
                            // Capped: a link farm should not be able to dominate the response.
                            "internal": l.internal.iter().take(50).collect::<Vec<_>>(),
                            "external": l.external.iter().take(50).collect::<Vec<_>>(),
                            "images": l.media.iter().take(30).collect::<Vec<_>>(),
                        }),
                    );
                }
                let out_name = p
                    .out_file
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                    .map(str::to_string);
                if p.tables.unwrap_or(false) {
                    // Typed rows, not prose. Several tables in one file are told apart by an index.
                    let many = parts.tables.len() > 1;
                    let rows: Vec<Value> = parts
                        .tables
                        .iter()
                        .enumerate()
                        .flat_map(|(i, t)| {
                            svipall_core::extraction::table::to_rows(t, many.then_some(i))
                        })
                        .collect();
                    obj.insert("table_count".into(), json!(parts.tables.len()));
                    match &out_name {
                        Some(name) => Self::export_rows_into(obj, name, &rows),
                        None => {
                            obj.insert("tables".into(), json!(parts.tables));
                        }
                    }
                }
                // The schema the page's own structure suggested, so the caller can keep it and stop
                // paying for the induction on every visit. Named `schema` in the payload because
                // that is exactly what it is: the value to pass back next time.
                if let Some(i) = &parts.induced {
                    obj.insert(
                        "induced_schema".into(),
                        json!({
                            "base_selector": i.base_selector,
                            "fields": i.fields,
                            "matched": i.matched,
                            "margin": i.margin,
                        }),
                    );
                }
                match parts.extracted {
                    // The point of a schema: hand back the objects, not the prose they came from.
                    Some(ex) => {
                        obj.insert("extracted_count".into(), json!(ex.matched));
                        match &out_name {
                            Some(name) => Self::export_rows_into(obj, name, &ex.items),
                            None => {
                                obj.insert(
                                    "extracted".into(),
                                    json!({"name": ex.name, "count": ex.matched, "items": ex.items}),
                                );
                            }
                        }
                    }
                    None if p.tables.unwrap_or(false) => {}
                    // The bytes are already where the caller asked for them; writing the note over
                    // them is the one way left to break the file. Said in the shape `out_file`
                    // always answers in, and never cached: a description is not the page.
                    None if o.file.as_ref().is_some_and(|f| f["out_file"].is_string()) => {
                        let f = o.file.as_ref().expect("checked");
                        obj.insert("out_file".into(), f["out_file"].clone());
                        obj.insert("bytes".into(), f["bytes"].clone());
                    }
                    // Described, cut short or too large: the note is the content, and it never goes
                    // to `out_file`, which is where the file itself belongs.
                    None if o.file.is_some() => {
                        let shown = WebFetchParams {
                            out_file: None,
                            ..p.clone()
                        };
                        self.budget_into(&mut value, o.html.clone(), &shown);
                    }
                    None => {
                        let content = Self::render_content(
                            &parts,
                            &o.html,
                            extraction_kind,
                            &o.content_type,
                            p.query.as_ref(),
                        );
                        // Store the markdown at full fidelity, before any query filter or token
                        // budget. That is what lets a cursor continuation come from the cache.
                        if cache_mode.may_write() && (!local || p.cache.is_some()) {
                            if let (Some(store), Some(md)) = (&self.store, &parts.markdown) {
                                let ttl = svipall_core::cache::ttl_for(
                                    o.header("cache-control"),
                                    url.contains('?'),
                                    3600,
                                );
                                if let Some(ttl) = ttl {
                                    match store.put(
                                        &url,
                                        &o.final_url,
                                        o.status,
                                        &tier,
                                        o.header("etag"),
                                        o.header("last-modified"),
                                        &o.content_type,
                                        parts.title.as_deref(),
                                        md,
                                        ttl,
                                        // Everything measured travels with the page: a cache hit
                                        // has the text but not the markup it came out of, and
                                        // asking a model again is what a hit exists to avoid, so
                                        // neither could be arrived at a second time.
                                        serde_json::to_string(&record).ok().as_deref(),
                                    ) {
                                        Ok(change) => {
                                            if cache_mode == CacheMode::Refresh {
                                                obj.insert("change".into(), json!(change));
                                            }
                                            // ▲ Learn only from a page the cache did not already
                                            // hold in this form. Re-fetching one URL must not be
                                            // able to arm a record on its own: sixteen pages of a
                                            // domain has to mean sixteen pages.
                                            //
                                            // From the stored markdown, which is the page before
                                            // this record was applied to it — learning from the
                                            // stripped view would freeze the counts the moment the
                                            // template started working.
                                            if change != svipall_core::cache::Change::Unchanged {
                                                let mut t = site_template(Some(store), &domain);
                                                t.observe(md);
                                                let _ = store.kv_set(
                                                    &svipall_core::template::key(&domain),
                                                    &t.to_json(),
                                                );
                                            }
                                        }
                                        Err(e) => tracing::debug!("cache write skipped: {e}"),
                                    }
                                }
                            }
                        }
                        // The site's own furniture comes off what the caller receives, never off
                        // what was stored: the row above is the page at full fidelity, and this is
                        // a view of it.
                        //
                        // Markdown only. The record counts markdown blocks, so pointing it at raw
                        // HTML or at the plain-text walk would be matching one thing against the
                        // hash of another — no strip, or worse, the wrong one.
                        let content = if extraction_kind == "markdown"
                            && Self::is_html_type(&o.content_type)
                        {
                            apply_template(
                                obj,
                                &template,
                                &content,
                                p.use_site_template.unwrap_or(false),
                            )
                        } else {
                            content
                        };
                        let content = match p.json_path.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            // The text as well as the markup: a browser tier shows a JSON
                            // answer inside a `<pre>`, and its text is the document.
                            Some(path) => {
                                let body = if serde_json::from_str::<Value>(&o.html).is_ok() {
                                    o.html.as_str()
                                } else {
                                    parts.text.as_str()
                                };
                                project_json(obj, body, &o.content_type, path).unwrap_or(content)
                            }
                            None => content,
                        };
                        // The body as it arrived (a source file, plain text, JSON, the raw markup
                        // asked for) is paged by lines and kept byte for byte; markdown made from
                        // a page or a document, and an excerpt picked by `query`, by blocks.
                        let verbatim = p.query.as_deref().is_none_or(|q| q.trim().is_empty())
                            && (!Self::is_html_type(&o.content_type) || extraction_kind == "html")
                            && !o.content_type.starts_with("text/markdown");
                        self.budget_into_as(&mut value, content, p, verbatim);
                    }
                }
                return FetchOutcome {
                    blocked_body: None,
                    value,
                    links: parts.links,
                    final_url: o.final_url,
                };
            };
            attempts.push(format!("{}: {} ({}ms) -> {}", route, o.status, ms, reason));
            let terminal = rate_limited
                || credentials
                || o.status == 407
                || matches!(
                    kind,
                    WallKind::NotFound
                        | WallKind::Gate
                        | WallKind::SoftNotFound
                        | WallKind::Login
                        | WallKind::Paywall
                        | WallKind::Origin
                );
            let next = if terminal {
                tiers.len()
            } else if automatic {
                let managed = matches!(kind, WallKind::Cloudflare)
                    && svipall_core::cloudflare_is_managed_challenge(&o.html.to_lowercase());
                svipall_core::automatic::after_wall(&tiers, i, &kind, managed)
            } else {
                match kind {
                    // A page that says it does not exist says the same thing from every tier, so it
                    // stops the ladder the way a real 404 does rather than costing four climbs.
                    WallKind::NotFound | WallKind::Gate | WallKind::SoftNotFound => tiers.len(),
                    // A subscription stub is the article withheld, not the page hidden from a bot:
                    // only a signed-in profile changes the answer, exactly like a login wall.
                    WallKind::Login | WallKind::Paywall => {
                        if p.profile.is_some() {
                            tiers.len()
                        } else {
                            jump(&tiers, i, "real")
                        }
                    }
                    WallKind::Vendor | WallKind::Hold => jump(&tiers, i, "real"),
                    // "Just a moment…" is a script that lets you through, and a stealth-patched
                    // headless browser clears it in seconds. The *managed* challenge scores the
                    // visitor instead, and headless has never passed one here — so it goes straight to
                    // the headful tier rather than spending an attempt, and teaching the site
                    // something, on the way.
                    WallKind::Cloudflare => {
                        let to = if svipall_core::cloudflare_is_managed_challenge(
                            &o.html.to_lowercase(),
                        ) {
                            "real"
                        } else {
                            "stealth"
                        };
                        jump(&tiers, i, to)
                    }
                    _ => i + 1,
                }
            };
            // A hold that would not clear on a persistent profile is the profile, not the page.
            // Measured: the widget's own vendor keeps the session it once flagged, in the
            // cookies; the same page opened on a profile nobody has seen cleared twice out of
            // two. So: once, on a fresh profile, and if that works the flagged one is retired
            // rather than carried into the next fetch.
            if next >= tiers.len()
                && bt.is_some()
                && !retire_profile
                && !local
                && p.profile.is_none()
                && !p.isolated.unwrap_or(false)
                && kind == WallKind::Hold
                && !automatic
            {
                retire_profile = true;
                attempts.push(format!("{tier}: retrying on a fresh profile"));
                tiers.push(tier.clone());
            }
            last = Some((o, parts, reason, kind, tier));
            i = next;
        }

        if let Some(note) = &stopped {
            if made > 0 {
                attempts.push(note.clone());
            }
        }
        let Some((o, parts, reason, kind, tier)) = last else {
            let mut value = json!({"url": url, "status": 0, "blocked_reason": if stopped.is_some() { stopped_kind } else { "no tier could fetch the page" }, "wall_kind": stopped_kind, "attempts": attempts,
                "native_fallback": native_attempted,
                "network_attempted": made > 0,
                "cooldown_seconds_left": stopped_wait,
                "note": refusal_note.as_deref().or(stopped.as_deref()).unwrap_or("Every tier raised an error (see attempts). Check the URL, network, or browser_path.")});
            if stopped_kind == "visit_limit" {
                value["visit_budget"] = self.visit_budget(0, adm.lane);
            }
            return FetchOutcome {
                blocked_body: None,
                value,
                links: Vec::new(),
                final_url: url,
            };
        };
        // Every rung up to the top was tried and refused: worth remembering for the origin, so the
        // next call minutes from now does not pay the same thirty seconds to hear the same no.
        let full_walk = (stopped.is_none() || stopped_kind == "attempt_limit")
            && !skipped
            && top_tried
                .as_deref()
                .is_some_and(|t| BrowserTier::parse(t).is_some())
            && matches!(
                kind,
                WallKind::Cloudflare
                    | WallKind::Generic
                    | WallKind::Hold
                    | WallKind::Vendor
                    | WallKind::Status
                    | WallKind::Empty
            );
        let exhausted = matches!(tier.as_str(), "real" | "warm");
        // The site this outcome is a verdict on: the one that answered, behind any redirect.
        let judged = svipall_core::domain::answered_by(&domain, &o.final_url);
        if mode == "auto"
            && !local
            && exhausted
            && matches!(kind, WallKind::Status | WallKind::Vendor)
        {
            // A domain with another usable exit is not cooled down: the block was this exit's,
            // its health took the hit, and the next fetch leaves through a different one.
            match proxy.as_deref() {
                Some(exit) if svipall_core::exits::has_alternative(&domain, exit) => {
                    tracing::info!(domain, exit, "wall on this exit; the pool has another");
                }
                _ => {
                    // The domain has hard-blocked us. Whatever page we were holding for it is
                    // the page it refused, and reusing it would be starting the next attempt from
                    // the worse of the two states.
                    svipall_core::set_cooldown(&judged);
                    hard_cooldown = Some(throttle::COOLDOWN_SECONDS);
                    self.pool
                        .release_kept(|k| k.contains(&format!("|{judged}|")))
                        .await;
                }
            }
        }
        // The hold this outcome really left on the domain, and nothing else.
        let cooldown = hard_cooldown.or((stopped_kind == "cooldown").then_some(stopped_wait));
        let content = Self::render_content(
            &parts,
            &o.html,
            extraction_kind,
            &o.content_type,
            p.query.as_ref(),
        );
        // Read the widget off the page rather than asking the caller to go and find it. This is
        // the difference between "there is a captcha" and "call solve_turnstile with this key".
        let challenge = matches!(
            kind,
            WallKind::Cloudflare | WallKind::Generic | WallKind::Hold | WallKind::Vendor
        )
        .then(|| svipall_core::challenge::detect(&o.html))
        .flatten();
        // Everything else the page carries, straight off the table. A wall often has more than
        // one widget on it, and the one with a dedicated tool is not always the one in the way.
        let widgets = matches!(
            kind,
            WallKind::Cloudflare | WallKind::Generic | WallKind::Hold | WallKind::Vendor
        )
        .then(|| svipall_core::challenge::detect_all(&o.html))
        .filter(|w| !w.is_empty());
        let note = match (&backoff_note, &challenge, self.solver_state.is_some()) {
            // A 429 or 503 is the server's word about when to come back, said as such.
            (Some(b), _, _) => b.clone(),
            (None, Some(c), true) => format!(
                "{} {}",
                crate::steer::wall_next_step(
                    &kind,
                    &domain,
                    &tier,
                    false,
                    self.dashboard(),
                    cooldown
                ),
                crate::steer::captcha_next_step(
                    &format!("{:?}", c.kind),
                    c.kind.tool(),
                    &c.sitekey,
                )
            ),
            _ => crate::steer::wall_next_step(
                &kind,
                &domain,
                &tier,
                self.solver_state.is_some(),
                self.dashboard(),
                cooldown,
            ),
        };
        // What is wrong on this machine is the first thing to rule out when a wall will not clear,
        // and the last thing anyone looks at, because until now it was only ever said in a log.
        let note = if local_causes_can_matter(&kind, &tier) {
            local_causes(
                &note,
                svipall_core::local_injection(&o.html.to_ascii_lowercase()),
                self.pool.advice(self.latest_stable_major()).as_deref(),
            )
        } else {
            note
        };
        // Rebuilt rather than carried out of the tier loop: this runs once, on the way out, and a
        // borrow living across every tier would pin the last tier's body for the whole climb.
        let wire = svipall_core::classify::vendor_on_the_wire(
            &PageView::new(&o.html, &parts.text).on_the_wire(&o.headers, &o.cookies),
        )
        .map(|(sign, evidence)| (sign.id, evidence));
        let mut value = json!({
            "url": url, "final_url": o.final_url, "status": o.status, "tier_used": tier,
            "identity_used": last_identity,
            "native_fallback": native_attempted,
            "stopped_reason": stopped,
            "cooldown_seconds_left": stopped_wait,
            "blocked_reason": reason, "wall_kind": format!("{:?}", kind).to_lowercase(),
            "wall_vendor": wire.as_ref().map(|(id, _)| *id),
            "wall_evidence": wire.as_ref().map(|(_, e)| e.as_str()),
            "warm": o.warm,
            "challenge_passed": (kind == WallKind::Origin).then_some(true),
            "note": note,
            "challenge": challenge,
            "widgets": widgets,
            "title": parts.title, "attempts": attempts,
            "content": content.chars().take(2000).collect::<String>(),
        });
        if let (true, Some(origin), Some(top), Ok(ledger)) = (
            full_walk,
            memory,
            top_tried.as_deref(),
            self.traffic.as_ref(),
        ) {
            let mut record = value.clone();
            strip_silent_fields(&mut record);
            // Remembered where it failed. Behind a redirect to another site that is the site's
            // origin, so the resolver's next address is still asked.
            let elsewhere = (judged != domain)
                .then(|| url::Url::parse(&o.final_url).ok())
                .flatten()
                .map(|u| u.origin().ascii_serialization());
            if let Err(e) = ledger.remember_failure(
                elsewhere.as_deref().unwrap_or(origin),
                proxy.as_deref(),
                &judged,
                top,
                &record.to_string(),
                svipall_core::automatic::now(),
            ) {
                tracing::debug!("failure not remembered: {e}");
            }
        }
        // A blocked page's own markup is exactly what an operator inspects to understand the
        // wall, and two thousand characters of it is the head of a stylesheet. Asked for a file,
        // the whole document goes there — as it does for a page that was delivered.
        if let Some(name) = p.out_file.as_deref().filter(|n| !n.trim().is_empty()) {
            if let Some(obj) = value.as_object_mut() {
                match write_out(name, &o.html) {
                    Ok((path, bytes)) => {
                        obj.insert("out_file".into(), json!(path.to_string_lossy()));
                        obj.insert("bytes".into(), json!(bytes));
                    }
                    Err(e) => {
                        obj.insert("out_file_error".into(), json!(e.to_string()));
                    }
                }
            }
        }
        FetchOutcome {
            value,
            links: parts.links,
            final_url: o.final_url,
            blocked_body: Some(o.html),
        }
    }

    async fn fetch_with_ladder(&self, params: WebFetchParams) -> Result<CallToolResult, McpError> {
        ok(self.fetch_json(params).await.value)
    }

    /// Fetch several URLs with bounded parallelism, preserving order.
    async fn fetch_all(
        &self,
        urls: Vec<String>,
        template: &WebFetchParams,
        want_links: bool,
    ) -> Vec<FetchOutcome> {
        let each = urls
            .into_iter()
            .map(|u| WebFetchParams {
                url: u,
                ..template.clone()
            })
            .collect();
        self.fetch_each(each, want_links).await
    }

    /// Fetch every one of `each`, as many at once as the machine can carry, in the order given.
    async fn fetch_each(&self, each: Vec<WebFetchParams>, want_links: bool) -> Vec<FetchOutcome> {
        let Some(template) = each.first() else {
            return Vec::new();
        };
        // What the machine can carry, not just what the config asked for. Overshooting does not
        // crawl faster: it makes every page slow, and a slow page reads to the ladder as a wall,
        // so the domain learns the wrong tier and collects a cooldown it never earned.
        let needs_browser = template.mode.as_deref().is_some_and(|m| m != "http")
            || template.max_tier.as_deref().is_some_and(|t| t != "http");
        let par = svipall_core::capacity::concurrency(svipall_core::capacity::Load {
            cores: svipall_core::capacity::cores(),
            open_browsers: self.pool.open_browsers().await,
            configured: self.cfg.parallelism,
            needs_browser,
        });
        futures::stream::iter(
            each.into_iter()
                .map(|p| async move { self.fetch_json_opts(p, want_links).await }),
        )
        .buffered(par)
        .collect()
        .await
    }

    #[allow(clippy::too_many_arguments)] // one internal helper; splitting into a struct would not read better
    async fn interact(
        &self,
        tier: BrowserTier,
        url: &str,
        profile: Option<&str>,
        proxy: Option<String>,
        actions: &[Value],
        mobile: bool,
        extraction_kind: &str,
        query: Option<&str>,
    ) -> anyhow::Result<Value> {
        let profile_dir = self.profile_dir_for(tier, url, profile);
        let opts = PageOpts {
            mobile,
            tier,
            identity_seed: identity_seed_for(profile_dir.as_deref(), url, profile),
            profile_dir,
            proxy,
            visible: false,
        };
        self.charge_visit(url, opts.tier, opts.proxy.as_deref())
            .await?;
        let (_pooled, page) = self.pool.page(&opts).await?;
        let result = async {
            let status = self.pool.navigate(&page, url).await?;
            let results = self.pool.run_actions(&page, actions).await;
            let (html, final_url) = self.pool.content(&page).await?;
            Ok::<_, anyhow::Error>((status, results, html, final_url))
        }
        .await;
        self.pool.close_page(page).await;
        let (status, results, html, final_url) = result?;
        let p = WebFetchParams {
            url: url.to_string(),
            query: query.map(|q| q.to_string()),
            ..Default::default()
        };
        let wants = Self::wants_for(
            &p,
            extraction_kind,
            "text/html",
            &final_url,
            false,
            Default::default(),
        );
        let parts = extraction::parse_page(&html, &wants);
        let content = Self::render_content(
            &parts,
            &html,
            extraction_kind,
            "text/html",
            p.query.as_ref(),
        );
        Ok(
            json!({"url": url, "final_url": final_url, "status": status, "tier_used": format!("{:?}", tier).to_lowercase(), "title": parts.title, "actions": results, "chars": content.chars().count(), "content": content}),
        )
    }
}

#[tool_router]
impl SvipallServer {
    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_fetch(
        &self,
        params: Parameters<WebFetchParams>,
    ) -> Result<CallToolResult, McpError> {
        self.fetch_with_ladder(params.0).await
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_fetch_many(
        &self,
        params: Parameters<WebFetchManyParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.fetch_many_json(params.0).await)
    }

    /// The body of `web_fetch_many`, as plain JSON, so it can be exercised without the tool
    /// envelope — the same shape `fetch_json` and `crawl_json` already have.
    pub async fn fetch_many_json(&self, p: WebFetchManyParams) -> Value {
        let n = p.urls.len().max(1);
        let to_file = p.out_file.as_deref().filter(|f| !f.trim().is_empty());
        let to_dir = p.out_dir.as_deref().filter(|d| !d.trim().is_empty());
        // ▲ One budget for the whole answer. The client refuses a tool result past roughly fifty
        // thousand characters, and refusing it is the same as returning nothing; so the set gets a
        // total, split equally, and a page that does not fit its share is cut on a block boundary
        // with a cursor for the rest. A file is not a context, so a file gets every page whole.
        let total = p.max_tokens_total.unwrap_or(MANY_TOTAL_TOKENS).max(1);
        let share = (total / n).max(MANY_MIN_SHARE);
        let per_url = p
            .max_tokens
            .unwrap_or(self.cfg.max_tokens_per_fetch)
            .min(share)
            .max(1);
        // `each` is what `web_fetch` with `urls` was asked for every page: anything a single fetch
        // takes. The fields this operation always had are laid over it.
        let each = p.each.map(|e| *e).unwrap_or_default();
        let query = p.query.clone().or_else(|| each.query.clone());
        let json_path = p.json_path.clone().or_else(|| each.json_path.clone());
        let template = WebFetchParams {
            mode: p.mode.or(each.mode.clone()),
            extraction: p.extraction.or(each.extraction.clone()),
            max_tier: p.max_tier.or(each.max_tier.clone()),
            query: query.clone(),
            schema: p.schema.or(each.schema.clone()),
            tables: p.tables.or(each.tables),
            timeout: p.timeout.or(each.timeout),
            wait: p.wait.or(each.wait),
            json_path: json_path.clone(),
            main_content_only: each.main_content_only.or(Some(true)),
            max_tokens: Some(if to_file.is_some() { WHOLE } else { per_url }),
            out_file: None,
            cursor: None,
            ..each
        };
        let dir = match to_dir.map(out_dir_path).transpose() {
            Ok(d) => d,
            Err(e) => return json!({"error": format!("out_dir: {e:#}")}),
        };
        let each: Vec<WebFetchParams> = p
            .urls
            .iter()
            .enumerate()
            .map(|(i, u)| WebFetchParams {
                url: u.clone(),
                out_file: dir
                    .as_ref()
                    .map(|d| d.join(page_file_name(i, u)).to_string_lossy().into_owned()),
                ..template.clone()
            })
            .collect();
        let mut results: Vec<Value> = self
            .fetch_each(each, false)
            .await
            .into_iter()
            .map(|o| o.value)
            .collect();

        // Five results carrying one wire story are one source wearing five hostnames, and without
        // this they read as five confirmations. Nothing is removed — each result is told which
        // earlier one it repeats, and the caller decides what that is worth. A page written to a
        // file is read back for this: its text is the evidence, wherever it went.
        let hashes: Vec<u64> = results
            .iter()
            .map(|v| {
                let from_file = v
                    .get("out_file")
                    .and_then(Value::as_str)
                    .and_then(|f| std::fs::read_to_string(f).ok());
                v.get("content")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or(from_file)
                    .map(|t| svipall_core::dedup::simhash(&t))
                    .unwrap_or(0)
            })
            .collect();
        let (duplicate_of, corroboration) = svipall_core::quality::provenance::group(&hashes);
        for (i, of) in duplicate_of.iter().enumerate() {
            let Some(first) = of else { continue };
            let Some(source) = results
                .get(*first)
                .and_then(|v| v.get("final_url").or_else(|| v.get("url")))
                .cloned()
            else {
                continue;
            };
            if let Some(obj) = results[i].as_object_mut() {
                obj.insert("same_text_as".into(), source);
            }
        }
        // ▲ In the order they were asked for. This used to be reordered for diversity (four copies
        // of one wire story pushed below the page that said something else), and a caller zipping
        // its own list with `results` by position read one URL's page as another's. Repeats are
        // already marked `same_text_as`, which is the part of that idea the caller can act on.
        //
        // One continuation note for the set rather than one per page: the per-page sentence named
        // web_fetch without the query or json_path the page was cut under, and repeated it fifty
        // times.
        let mut truncated = 0;
        for r in results.iter_mut() {
            if let Some(obj) = r.as_object_mut() {
                if obj.remove("continue").is_some() {
                    truncated += 1;
                }
            }
        }
        let mut out = json!({
            "count": results.len(),
            // How many distinct documents these results actually are. Corroboration, not trust:
            // it says the same thing was said N times independently, never that it is true.
            "corroboration": corroboration,
            "results": results,
        });
        if to_file.is_none() && dir.is_none() {
            out["budget"] = json!({"per_url_tokens": per_url, "total_tokens": total});
        }
        if truncated > 0 {
            let mut same = String::new();
            for (k, v) in [("query", &query), ("json_path", &json_path)] {
                if let Some(v) = v {
                    same.push_str(&format!(", {k}={v:?}"));
                }
            }
            out["continue"] = json!(format!(
                "{truncated} of the pages were cut to fit the answer. For the rest of one, call \
                 web_fetch with its url and cursor{same}; or pass out_dir to get every page whole."
            ));
        }
        if let Some(name) = to_file {
            return many_to_file(out, name);
        }
        // The last line of defence for the same limit: a set that still came out too large (a
        // hundred URLs, each envelope small but many) goes to a file rather than being refused.
        if out.to_string().len() > MANY_CEILING_CHARS {
            let name = format!("fetch_many-{}.json", chrono::Utc::now().timestamp_millis());
            let mut summary = many_to_file(out, &name);
            summary["note"] = json!(format!(
                "The answer came to more than {MANY_CEILING_CHARS} characters, past what a client \
                 accepts, so it was written to out_file; the list below says what is in it."
            ));
            return summary;
        }
        out
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_probe(
        &self,
        params: Parameters<WebProbeParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.probe_json(params.0).await)
    }

    /// The body of `web_probe`, for the CLI, the REST API and tests.
    pub async fn probe_json(&self, p: WebProbeParams) -> Value {
        let timeout = Duration::from_millis(p.timeout.unwrap_or(15_000).max(500));
        let results: Vec<Value> = futures::stream::iter(
            p.urls
                .into_iter()
                .map(|u| async move { self.probe_one(u, timeout).await }),
        )
        .buffered(8)
        .collect()
        .await;
        json!({"count": results.len(), "results": results})
    }

    /// One address: does its name resolve, and what does a GET answer before its body. The body is
    /// never read — the transfer is stopped at the headers — so a probe of a 4 GB file costs what
    /// a probe of a page does.
    async fn probe_one(&self, url: String, timeout: Duration) -> Value {
        let started = Instant::now();
        if let Err(why) = self.origin_policy().check(&url) {
            return json!({"url": url, "error": format!("refused by this installation's policy: {why}")});
        }
        let Ok(parsed) = url::Url::parse(&url) else {
            return json!({"url": url, "error": crate::steer::not_a_url(&url)});
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return json!({"url": url, "error": "only http and https addresses can be probed"});
        }
        let host = parsed.host_str().unwrap_or_default().to_string();
        let port = parsed.port_or_known_default().unwrap_or(80);
        let domain = domain_from_url(&url);
        let local = is_local(&domain);
        let proxy = if local { None } else { self.exit_for(&domain) };
        // Resolved here, by this machine. Through an exit that resolves at its end (socks5h) the
        // answer that matters is the exit's, so a name this machine cannot resolve is still asked.
        let resolves = match tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::lookup_host((host.trim_matches(['[', ']']), port)),
        )
        .await
        {
            Ok(Ok(mut addrs)) => addrs.next().is_some(),
            _ => false,
        };
        let mut out = json!({"url": url, "resolves": resolves});
        if !resolves && proxy.is_none() {
            out["error"] = json!(format!(
                "the name {host} does not resolve; nothing was requested"
            ));
            return out;
        }
        if !local {
            // A probe is cheap and many: it waits for a slot only briefly, then says how long is left.
            let lane = svipall_core::lane::of(&url, proxy.as_deref());
            if let Err(e) = self
                .admit_waiting(&domain, proxy.as_deref(), Duration::from_secs(5), || {
                    svipall_core::lane::known(&url, proxy.as_deref())
                })
                .await
            {
                out["refused"] = json!(e.to_string());
                out["retry_in_seconds"] = json!(e.seconds);
                return out;
            }
            if let Err(e) = self
                .pace_visit(
                    &domain,
                    proxy.as_deref(),
                    "http",
                    lane,
                    Self::declared_gap_ms(&url, proxy.as_deref()),
                )
                .await
            {
                out["refused"] = json!(e.to_string());
                return out;
            }
        }
        let fetcher = self.fetcher_for(proxy.as_deref());
        let req = HttpRequest {
            url: url.clone(),
            method: "GET".into(),
            headers: fetcher.identity().nav_headers(),
            body: None,
        };
        let mut sink = HeadersOnly::default();
        let sent = tokio::time::timeout(
            timeout,
            fetcher.send_streaming(req, &mut sink, Some(timeout)),
        )
        .await;
        let final_url = match sent {
            Err(_) => {
                out["error"] = json!(format!("no answer within {}ms", timeout.as_millis()));
                return out;
            }
            // Stopped at the headers on purpose: what the sink holds is the answer.
            Ok(Err(_)) if sink.status != 0 => None,
            Ok(Err(e)) => {
                out["error"] = json!(format!("{e:#}"));
                return out;
            }
            Ok(Ok(r)) => Some(r.final_url),
        };
        let header = |name: &str| {
            sink.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.clone())
        };
        let status = sink.status;
        out["status"] = json!(status);
        // A 404 is the answer to "is it there", which is the question; it is not a wall.
        out["exists"] = json!((200..400).contains(&status));
        if let Some(f) = final_url.or(sink.final_url.clone()).filter(|f| f != &url) {
            out["final_url"] = json!(f);
        }
        if let Some(ct) = header("content-type") {
            out["content_type"] = json!(ct);
        }
        if let Some(len) = header("content-length").and_then(|v| v.trim().parse::<u64>().ok()) {
            out["length"] = json!(len);
        }
        if matches!(status, 429 | 503) {
            if let Some(ra) = header("retry-after") {
                out["retry_after"] = json!(ra);
            }
        }
        out["ms"] = json!(started.elapsed().as_millis() as u64);
        out
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn web_act(&self, params: Parameters<WebActParams>) -> Result<CallToolResult, McpError> {
        ok(self.act_json(params.0).await)
    }

    /// `web_act` without the protocol wrapper, for the CLI, the REST API and tests.
    ///
    /// Infallible on purpose, and this is the one seam where that matters. A timeout or a browser
    /// error here is a *successful report of a failed interaction* — "browser timed out after
    /// 90000ms" is the answer, not the absence of one — and an infallible signature is what stops a
    /// later caller turning it into a 500.
    pub async fn act_json(&self, p: WebActParams) -> Value {
        mask_known_own_ip(self.act_json_unmasked(p).await)
    }

    async fn act_json_unmasked(&self, p: WebActParams) -> Value {
        if let Err(why) = crate::tools::check_actions(&p.actions) {
            return json!({"url": p.url, "status": 0, "error": why});
        }
        let tier =
            BrowserTier::parse(p.tier.as_deref().unwrap_or("real")).unwrap_or(BrowserTier::Real);
        let domain = domain_from_url(&p.url);
        let proxy = p.proxy.clone().or_else(|| self.exit_for(&domain));
        let timeout = Duration::from_millis(p.timeout.unwrap_or(90_000));
        let fut = self.interact(
            tier,
            &p.url,
            p.profile.as_deref(),
            proxy,
            &p.actions,
            false,
            p.extraction.as_deref().unwrap_or("markdown"),
            None,
        );
        match tokio::time::timeout(timeout, fut).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => json!({"url": p.url, "status": 0, "error": chain(&e)}),
            Err(_) => {
                json!({"url": p.url, "status": 0, "error": format!("browser timed out after {}ms", timeout.as_millis())})
            }
        }
    }

    /// Load a crawl to continue, or mint an id for a new one.
    ///
    /// On resume the stored parameters win: the caller passes an id, not a whole request again.
    /// The three budgets are the exception, because raising them is the reason to resume a crawl
    /// that stopped on `max_pages`, `budget` or `time` in the first place.
    fn resume_or_start(&self, mut p: WebCrawlParams) -> (WebCrawlParams, String, ResumeState) {
        let mut state = ResumeState::default();
        let requested = p.crawl_id.clone();
        let (Some(id), Some(store)) = (requested.clone(), self.store.as_ref()) else {
            let id = requested
                .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()[..16].to_string());
            return (p, id, state);
        };
        let Some(saved) = store.load_crawl(&id) else {
            return (p, id, state);
        };
        if let Ok(stored) = serde_json::from_str::<WebCrawlParams>(&saved.params_json) {
            let (pages, tokens, duration) = (p.max_pages, p.max_tokens_total, p.max_duration_ms);
            p = stored;
            p.max_pages = pages.or(p.max_pages);
            p.max_tokens_total = tokens.or(p.max_tokens_total);
            p.max_duration_ms = duration.or(p.max_duration_ms);
            p.crawl_id = Some(id.clone());
        }
        p.url = saved.start_url;
        state.pending = saved.pending;
        state.done = saved.done;
        (p, id, state)
    }

    /// Write the crawl's progress. Best effort on purpose: losing resumability is a worse outcome
    /// than a crawl that fails because its bookkeeping could not be written.
    #[allow(clippy::too_many_arguments)]
    fn persist_crawl(
        &self,
        id: &str,
        start: &str,
        params_json: &str,
        status: &str,
        pages_done: usize,
        stopped_by: Option<&str>,
        fetched: &[String],
        frontier: &svipall_core::frontier::Frontier,
    ) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        // The row has to exist before its queue rows reference it.
        if let Err(e) = store.save_crawl(id, start, params_json, status, pages_done, stopped_by) {
            tracing::debug!("crawl {id} not saved: {e}");
            return;
        }
        if !fetched.is_empty() {
            if let Err(e) = store.mark_done(id, fetched) {
                tracing::debug!("crawl {id} progress not saved: {e}");
            }
        }
        if let Err(e) = store.save_frontier(id, &frontier.snapshot()) {
            tracing::debug!("crawl {id} frontier not saved: {e}");
        }
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_crawl(
        &self,
        params: Parameters<WebCrawlParams>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        // A crawl of two hundred pages is minutes of silence otherwise, and a caller with no signal
        // cannot tell a slow crawl from a hung one. Only sent when the client asked for it, by
        // passing a progress token — nothing is pushed at a client that did not.
        let progress = context
            .meta
            .get_progress_token()
            .map(|token| Progress::new(context.peer.clone(), token));
        ok(self
            .crawl_json_with(params.0, progress.as_ref().map(|p| p as &dyn ProgressSink))
            .await)
    }

    /// The crawl itself. Public so tests and the bench can drive it without the MCP wrapper.
    pub async fn crawl_json(&self, p: WebCrawlParams) -> Value {
        self.crawl_json_with(p, None).await
    }

    /// The crawl, reporting to whoever is listening.
    ///
    /// `Option<&dyn>` rather than a null sink, because the doctrine above is that a progress
    /// notification sent to a client that never asked for one is noise — and `None` costs no
    /// allocation on the path the CLI, the bench and the tests take.
    pub async fn crawl_json_with(
        &self,
        p: WebCrawlParams,
        progress: Option<&dyn ProgressSink>,
    ) -> Value {
        // A start URL nothing can fetch produced an empty crawl with a crawl_id and
        // `stopped_by: frontier_empty`, which reads as a site with no links.
        if p.crawl_id.is_none() && !(p.url.starts_with("http://") || p.url.starts_with("https://"))
        {
            return json!({"error": crate::steer::needs_http_url("web_crawl", &p.url)});
        }
        let (p, crawl_id, resume) = self.resume_or_start(p);
        // Saved before `template` moves the fields out, so a resume gets the request verbatim.
        let params_json = serde_json::to_string(&p).unwrap_or_else(|_| "{}".into());
        let already = resume.done.len();
        let start = p.url.clone();
        let domain = domain_from_url(&start);
        // Tests and dev servers run against loopback; making them wait would only slow the suite.
        let local_crawl = is_local(&domain);
        let max_pages = p.max_pages.unwrap_or(20).clamp(1, 200);
        let max_depth = p.max_depth.unwrap_or(2);
        let cap = p.max_chars_per_page.unwrap_or(8000);
        let template = WebFetchParams {
            mode: p.mode,
            extraction: p.extraction,
            query: p.query,
            schema: p.schema.clone(),
            tables: p.tables,
            scroll: p.scroll.clone(),
            timeout: Some(p.timeout.unwrap_or(45_000)),
            main_content_only: Some(true),
            ..Default::default()
        };
        let wants_rows = p.schema.is_some() || p.tables.unwrap_or(false);
        let query = template.query.clone();
        let robots_policy = p
            .robots
            .as_deref()
            .and_then(svipall_core::RobotsPolicy::parse)
            // Crawling is the automated, high-volume path robots.txt exists for, so it obeys by
            // default. A single `web_fetch` a person asked for is a different situation.
            .unwrap_or(svipall_core::RobotsPolicy::Obey);
        let robots = if robots_policy == svipall_core::RobotsPolicy::Ignore {
            None
        } else {
            self.robots_for(&start).await
        };
        let allowed = |u: &str, robots: &Option<svipall_core::Robots>| -> bool {
            let Some(r) = robots else { return true };
            let Ok(parsed) = url::Url::parse(u) else {
                return true;
            };
            let path = match parsed.query() {
                Some(q) => format!("{}?{}", parsed.path(), q),
                None => parsed.path().to_string(),
            };
            r.allows("svipall", &path)
        };

        let dedup_on = p.dedup.unwrap_or(true);
        let mut dedup = svipall_core::dedup::DedupIndex::new(3);
        let mut boilerplate = svipall_core::dedup::Boilerplate::default();
        let saturation_on = p.stop_when_saturated.unwrap_or(query.is_some());
        let mut novelty = svipall_core::saturation::Saturation::new(query.as_deref());
        let token_budget = p.max_tokens_total.unwrap_or(self.cfg.max_tokens_total);
        let deadline = Instant::now() + Duration::from_millis(p.max_duration_ms.unwrap_or(120_000));

        let mut used_tokens = 0usize;
        let mut duplicates = 0usize;
        let mut skipped_by_robots = 0usize;
        // URLs a gate declined to request. Reported, because a crawl that came back short for this
        // reason is not a crawl that ran out of pages.
        let mut refused = 0usize;
        let mut stopped_by = "frontier_empty";
        let mut coverage = 0.0f32;

        // Best-first when there is a query to aim at, breadth-first otherwise. Blind BFS spends a
        // page budget on whatever a page happened to link first. Depth-first has to be asked for:
        // it is the right answer for a manual or a paginated listing and the wrong one for a site
        // nobody has looked at yet.
        use svipall_core::frontier::Order;
        let order = match p.strategy.as_deref() {
            Some("dfs" | "depth_first") => Order::Depth,
            Some("bfs" | "breadth_first") => Order::Breadth,
            _ if query.is_some() => Order::Best,
            _ => Order::Breadth,
        };
        let best_first = order == Order::Best;
        let mut frontier = svipall_core::frontier::Frontier::new(query.as_deref()).ordered(order);
        // A resumed crawl starts from what it had queued, not from the seed. Pages fetched last
        // time are marked seen so a link back to one of them does not spend a request, and their
        // fingerprints come back so deduplication still spans the interruption.
        for u in &resume.done {
            frontier.mark_seen(u);
            if dedup_on {
                if let Some(hit) = self.store.as_ref().and_then(|s| s.get(u)) {
                    dedup.insert_or_find(hit.simhash, u);
                }
            }
        }
        // Every domain this crawl is allowed on. One is the ordinary case; several share one budget,
        // which is what "research these three sites" actually means.
        let mut domains: Vec<String> = vec![domain.clone()];
        for extra in p.also.iter().flatten() {
            let d = domain_from_url(extra);
            if !d.is_empty() && !domains.iter().any(|x| same_site(x, &d)) {
                domains.push(d);
            }
        }
        // An equal share each, so one large site cannot spend the whole run before the others are
        // touched. Rounded up: with three domains and ten pages, four each is better than three
        // each and one page nobody can use.
        let per_domain = max_pages.div_ceil(domains.len().max(1));
        let mut taken: HashMap<String, usize> = HashMap::new();
        let on_a_wanted_site = |u: &str, domains: &[String]| {
            let d = domain_from_url(u);
            domains.iter().any(|x| same_site(x, &d))
        };

        let mut skipped_unchanged = 0usize;
        if resume.pending.is_empty() && resume.done.is_empty() {
            for extra in p.also.iter().flatten() {
                frontier.push(svipall_core::frontier::Candidate::seed(extra.clone()));
            }
            // The second crawl of a site is almost entirely the first crawl again. A documentation
            // site of four hundred pages changes five in a week; re-reading the other 395 costs the
            // same as the first run did, in requests and in the site's patience.
            if p.since_last_crawl.unwrap_or(false) {
                let (queued, skipped) = self
                    .seed_from_sitemap(&start, robots.as_ref(), &mut frontier)
                    .await;
                skipped_unchanged = skipped;
                tracing::info!(queued, skipped, "incremental seed from sitemap");
            }
            // Always seed the start URL too: a sitemap that is missing, unreachable or partial must
            // not turn a crawl into no crawl at all.
            frontier.push(svipall_core::frontier::Candidate::seed(start.clone()));
        } else {
            for (u, d, score) in &resume.pending {
                frontier.restore(u.clone(), *d, *score);
            }
        }
        let mut pages: Vec<Value> = Vec::new();
        // Carrying `already` rather than zero, so a listener that joins a resumed crawl is never
        // told it is starting from the beginning of a job that is half done.
        if let Some(sink) = progress {
            let mut e = CrawlEvent::new(&crawl_id, EventKind::Started, already, frontier.len());
            e.total = Some(max_pages);
            sink.report(&e).await;
        }
        let mut depth = resume
            .pending
            .iter()
            .map(|(_, d, _)| *d as usize)
            .min()
            .unwrap_or(0);
        while !frontier.is_empty() && already + pages.len() < max_pages && depth <= max_depth {
            // Checked here and after each page, which are the two places the crawl is already
            // between things. It leaves through the ordinary exit below, so `persist_crawl` writes
            // the frontier and a cancelled crawl can be picked up again — which costs nothing and
            // is strictly better than being killed.
            if progress.is_some_and(|s| s.should_stop()) {
                stopped_by = "cancelled";
                break;
            }
            if Instant::now() > deadline {
                stopped_by = "time";
                break;
            }
            if used_tokens >= token_budget {
                stopped_by = "budget";
                break;
            }
            let room = max_pages - already - pages.len();
            // Best-first takes the highest-scoring candidates; breadth-first drains the level.
            // A depth-first walk that takes a whole level at a time is not a depth-first walk: the
            // batch has to be small enough that the links from one page reach the queue before the
            // next page is chosen.
            let take = if best_first || order == Order::Depth {
                room.min(self.cfg.parallelism.max(1))
            } else {
                room
            };
            let popped = frontier.pop_batch(take);
            let scores: HashMap<String, f32> =
                popped.iter().map(|(c, s)| (c.url.clone(), *s)).collect();
            let mut batch: Vec<String> = Vec::new();
            for (c, _) in &popped {
                // One site cannot spend the whole run. Checked here, against what was actually
                // fetched, rather than when links are queued: the queue is a guess and this is not.
                if domains.len() > 1 {
                    let d = domain_from_url(&c.url);
                    let used = taken.entry(d.clone()).or_insert(0);
                    if *used >= per_domain {
                        continue;
                    }
                    *used += 1;
                }
                batch.push(c.url.clone());
            }
            if batch.is_empty() {
                // Everything left belongs to a site that has had its share, so there is nothing to
                // do with the rest of the budget.
                stopped_by = "per_domain_share";
                break;
            }

            // Refuse disallowed URLs before spending a request on them.
            let (batch, blocked): (Vec<String>, Vec<String>) = batch.into_iter().partition(|u| {
                robots_policy != svipall_core::RobotsPolicy::Obey || allowed(u, &robots)
            });
            skipped_by_robots += blocked.len();

            let outcomes = self
                .fetch_all(batch.clone(), &template, depth < max_depth)
                .await;
            // A gate that answered before a request went out has not fetched that URL, and it must
            // not be recorded as fetched: `mark_done` is what a resume reads to decide it never
            // has to ask again, so a page held back by a cooldown or a spent budget would be lost
            // for this crawl id — content withheld with a success report on top. Every such URL
            // goes back on the frontier, including the rest of the batch behind it, and the crawl
            // stops rather than draining the queue into refusal stubs at full speed.
            let stop_at = batch
                .iter()
                .zip(&outcomes)
                .position(|(_, o)| never_requested(&o.value).is_some());
            if let Some(at) = stop_at {
                stopped_by = never_requested(&outcomes[at].value).unwrap_or("over_budget");
                for u in &batch[at..] {
                    refused += 1;
                    frontier.requeue(svipall_core::frontier::Candidate {
                        url: u.clone(),
                        depth: depth as u16,
                        source: svipall_core::frontier::Source::Link,
                        anchor: String::new(),
                        parent_score: 0.0,
                        lastmod: None,
                    });
                }
            }
            let kept = stop_at.unwrap_or(batch.len());
            let fetched: Vec<String> = batch[..kept].to_vec();
            for (u, o) in batch.iter().zip(outcomes).take(kept) {
                let mut v = o.value.clone();
                let body = v
                    .get("content")
                    .and_then(|c| c.as_str())
                    .unwrap_or_default()
                    .to_string();

                // ▲ A near-identical page is *labelled*, not emptied. This used to replace the
                // page with a four-field stub, which is the anti-discard contract's own
                // prohibition — "quality labels a page, never filters one" — being broken inside
                // the house that wrote it, on by default. Two pages of a catalogue that differ in
                // one price are near-identical and one of them may be the one that was wanted. The
                // token budget is what caps the response; `dedup` says what a page is, and the
                // caller decides.
                let mut duplicate: Option<(String, f32)> = None;
                if dedup_on && !body.is_empty() {
                    let hash = svipall_core::dedup::simhash(&body);
                    if let Some((of, similarity)) = dedup.insert_or_find(hash, u) {
                        duplicates += 1;
                        duplicate = Some((of, similarity));
                        if let Some(sink) = progress {
                            let mut e = CrawlEvent::new(
                                &crawl_id,
                                EventKind::Duplicate,
                                already + pages.len(),
                                frontier.len(),
                            )
                            .from_fetch(u, &o.value);
                            e.total = Some(max_pages);
                            sink.report(&e).await;
                        }
                    }
                }

                // Header, footer and cookie banner appear on every page; they survive density
                // pruning when they sit inside <main>, and across a crawl they are the biggest
                // single saving available.
                //
                // A duplicate is not observed: it is one page seen twice, and counting its blocks
                // again would make a page that happens to repeat look like the site's frame.
                if duplicate.is_none() {
                    boilerplate.observe(&svipall_core::budget::blocks(&body));
                }
                // How much of it was furniture, measured before it is taken away. The fetch could
                // not know this; by the time a crawl is a few pages in, it can.
                if boilerplate
                    .share(&body, 0.6)
                    .is_some_and(|s| s > svipall_core::quality::MAX_BOILERPLATE_SHARE)
                {
                    if let Some(obj) = v.as_object_mut() {
                        add_quality_reason(obj, svipall_core::quality::Reason::MostlyBoilerplate);
                    }
                }
                let body = boilerplate.strip(&body, 0.6);

                // A duplicate adds no coverage by definition; feeding it to the saturation
                // rule would make a site that repeats itself look thoroughly explored.
                if saturation_on && duplicate.is_none() {
                    let verdict = novelty.observe(&body);
                    coverage = verdict.coverage;
                    if verdict.saturated {
                        stopped_by = "saturation";
                    }
                }

                used_tokens += svipall_core::budget::estimate_tokens(&body);
                // Rows were asked for: the page carries `extracted` or `tables`, and an empty
                // `content` beside them would only say the wrong thing.
                if !wants_rows {
                    let truncated: String = body.chars().take(cap).collect();
                    v["content"] = Value::String(truncated);
                }
                if let Some((of, similarity)) = duplicate {
                    v["duplicate_of"] = json!(of);
                    v["similarity"] = json!(similarity);
                }
                if robots_policy == svipall_core::RobotsPolicy::Warn && !allowed(u, &robots) {
                    v["robots_disallowed"] = json!(true);
                }
                v["depth"] = json!(depth);
                pages.push(v);
                // Per page, not per batch. This used to fire once at the bottom of the while loop,
                // so a max_depth=2 crawl reported three times in its whole run — enough to say a
                // crawl was alive, not enough to say where it was.
                if let Some(sink) = progress {
                    let mut e = CrawlEvent::new(
                        &crawl_id,
                        EventKind::Page,
                        already + pages.len(),
                        frontier.len(),
                    )
                    .from_fetch(u, &o.value);
                    e.total = Some(max_pages);
                    sink.report(&e).await;
                }
                if stopped_by == "saturation" {
                    break;
                }
                // Term statistics from pages actually fetched, so ranking uses the site's own IDF.
                frontier.observe_page(&body);
                // Asking for the next page 40 ms after receiving this one is the cheapest signal a
                // crawler emits: nobody reads that fast and no browser renders that fast. The wait
                // is proportional to how much there was to read, and it overlaps with the pacer's
                // own gap rather than adding to it.
                if !local_crawl {
                    let dwell = crate::behavior::dwell(body.len(), self.identity.noise_seed);
                    let paced = Duration::from_millis(
                        svipall_core::throttle::typical_ms(&domain, None)
                            .min(dwell.as_millis() as u64),
                    );
                    tokio::time::sleep(dwell.saturating_sub(paced)).await;
                }

                // Page two of a listing competes with every "about" and "terms" on the site when it
                // is just one more link, so a forty-page catalogue reliably ends after the first
                // page and the crawl reports success. Queued explicitly, at the score of the page
                // it continues, it stays ahead of the furniture.
                if let Some(next) = svipall_core::pagination::next_page(u) {
                    if on_a_wanted_site(&next, &domains) {
                        frontier.push(svipall_core::frontier::Candidate {
                            url: next,
                            depth: depth as u16,
                            source: svipall_core::frontier::Source::Link,
                            anchor: String::new(),
                            parent_score: scores.get(u).copied().unwrap_or(0.5) + 0.5,
                            lastmod: None,
                        });
                    }
                }

                // Links came out of the ladder's own parse; the crawler never re-parses.
                let parent_score = scores.get(u).copied().unwrap_or(0.5);
                for link in o.links {
                    if !on_a_wanted_site(&link, &domains) || looks_binary(&link) {
                        continue;
                    }
                    if let Some(inc) = &p.include {
                        if !link.contains(inc.as_str()) {
                            continue;
                        }
                    }
                    frontier.push(svipall_core::frontier::Candidate {
                        url: link,
                        depth: depth as u16 + 1,
                        source: svipall_core::frontier::Source::Link,
                        anchor: String::new(),
                        parent_score,
                        lastmod: None,
                    });
                }

                // The second cancellation point, and it belongs *here* rather than beside the
                // progress report a few lines up: this page has already been fetched and paid for,
                // and its links are the frontier a resume would continue from. Stopping before they
                // are queued throws that away, so a cancelled crawl would come back with nothing
                // left to resume — measured, not guessed.
                if progress.is_some_and(|s| s.should_stop()) {
                    stopped_by = "cancelled";
                    break;
                }
            }
            // One transaction per batch. A kill between batches costs at most this batch, and what
            // survives on disk is exactly the queue that was still pending.
            self.persist_crawl(
                &crawl_id,
                &start,
                &params_json,
                "running",
                already + pages.len(),
                None,
                &fetched,
                &frontier,
            );
            depth += 1;
            // A gate answering instead of the site is not a reason to keep popping the frontier:
            // the next URL would meet the same gate and the whole queue would empty in
            // milliseconds without a single request.
            if matches!(
                stopped_by,
                "saturation"
                    | "over_budget"
                    | "cooldown"
                    | "visit_limit"
                    | "traffic_state"
                    | "timeout"
            ) {
                break;
            }
        }
        self.persist_crawl(
            &crawl_id,
            &start,
            &params_json,
            if frontier.is_empty() {
                "finished"
            } else {
                "stopped"
            },
            already + pages.len(),
            Some(stopped_by),
            &[],
            &frontier,
        );
        if already + pages.len() >= max_pages && stopped_by == "frontier_empty" {
            stopped_by = "max_pages";
        }
        if let Some(sink) = progress {
            let mut e = CrawlEvent::new(
                &crawl_id,
                EventKind::Finished,
                already + pages.len(),
                frontier.len(),
            );
            e.total = Some(max_pages);
            e.stopped_by = Some(stopped_by.to_string());
            sink.report(&e).await;
        }

        let summary = json!({
            "start_url": start,
            "domain": domain,
            "crawl_id": crawl_id,
            "count": pages.len(),
            "pages_before_resume": already,
            "stopped_by": stopped_by,
            "coverage": coverage,
            "duplicates_skipped": duplicates,
            "skipped_by_robots": skipped_by_robots,
            "refused_without_asking": refused,
            "skipped_unchanged": skipped_unchanged,
            "tokens_estimated": used_tokens,
            "truncated": !frontier.is_empty(),
            "pending_links": frontier.len(),
        });

        // `llms.txt` is a map of the site rather than its contents: a fraction of the tokens, and
        // usually enough to decide what is actually worth reading.
        match p.output.as_deref() {
            Some(kind @ ("llms.txt" | "llms-full.txt")) => {
                let summaries: Vec<(svipall_core::llms_txt::PageSummary, Option<String>)> = pages
                    .iter()
                    .filter(|v| v.get("duplicate_of").is_none())
                    .map(|v| {
                        (
                            svipall_core::llms_txt::PageSummary {
                                url: v["url"].as_str().unwrap_or_default().to_string(),
                                title: v["title"].as_str().map(str::to_string),
                                description: v
                                    .pointer("/metadata/description")
                                    .and_then(|d| d.as_str())
                                    .map(str::to_string),
                            },
                            v["content"].as_str().map(str::to_string),
                        )
                    })
                    .collect();
                let index = svipall_core::llms_txt::render_index(&domain, None, &summaries);
                let content = if kind == "llms-full.txt" {
                    svipall_core::llms_txt::render_full(&index, &summaries, token_budget)
                } else {
                    index
                };
                let mut value = summary;
                let obj = value.as_object_mut().expect("object");
                obj.insert("format".into(), json!(kind));
                obj.insert("content".into(), json!(content));
                value
            }
            _ => {
                let mut value = summary;
                let obj = value.as_object_mut().expect("object");
                // Two hundred pages through the model's context is the expensive way to copy a
                // file: it reads every row, pays for every row, and writes most of them back out
                // again to save them. A path and a count is the same information.
                match p.out_file.as_deref().filter(|n| !n.trim().is_empty()) {
                    // A file of rows wants the rows, one per item with the page it came from,
                    // not one line per page holding a JSON blob of them.
                    Some(name) if wants_rows => {
                        Self::export_rows_into(obj, name, &flatten_rows(&pages))
                    }
                    Some(name) => Self::export_rows_into(obj, name, &pages),
                    None => {
                        obj.insert("pages".into(), json!(pages));
                    }
                }
                value
            }
        }
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_capture(
        &self,
        params: Parameters<WebCaptureParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.capture_json(params.0).await.map_err(err)?)
    }

    /// The capture itself, callable without the MCP wrapper so tests can drive it.
    pub async fn capture_json(&self, p: WebCaptureParams) -> anyhow::Result<Value> {
        self.capture_json_unmasked(p).await.map(mask_known_own_ip)
    }

    async fn capture_json_unmasked(&self, p: WebCaptureParams) -> anyhow::Result<Value> {
        use futures::StreamExt;
        use svipall_cdp::cdp::browser_protocol::network::{
            EnableParams, EventResponseReceived, GetResponseBodyParams,
        };

        if !self.pool.available() {
            anyhow::bail!("{}", no_browser_hint());
        }
        let tier = BrowserTier::parse(p.tier.as_deref().unwrap_or("stealth"))
            .unwrap_or(BrowserTier::Stealth);
        let profile_dir = p.profile.as_deref().map(crate::browser::named_profile);
        let opts = PageOpts {
            mobile: false,
            tier,
            identity_seed: identity_seed_for(profile_dir.as_deref(), &p.url, p.profile.as_deref()),
            profile_dir,
            proxy: self.exit_for(&domain_from_url(&p.url)),
            visible: false,
        };
        self.charge_visit(&p.url, opts.tier, opts.proxy.as_deref())
            .await?;
        let (_pooled, page) = self.pool.page(&opts).await?;

        let result = async {
            page.execute(EnableParams::default()).await?;
            let mut events = page.event_listener::<EventResponseReceived>().await?;
            // Collect while the page loads. The listener has to be live *before* navigation or the
            // calls a page makes on arrival — the interesting ones — are already gone.
            // A shared buffer rather than the task's return value: the collector is stopped by
            // aborting it, and an aborted task's result is discarded — which silently threw away
            // everything it had gathered.
            let seen = std::sync::Arc::new(StdMutex::new(
                Vec::<(String, crate::capture::Captured)>::new(),
            ));
            let sink = seen.clone();
            let collector = tokio::spawn(async move {
                while let Some(ev) = events.next().await {
                    let r = &ev.response;
                    if !crate::capture::is_interesting(&r.mime_type, &format!("{:?}", ev.r#type)) {
                        continue;
                    }
                    let mut buf = match sink.lock() {
                        Ok(b) => b,
                        Err(_) => break,
                    };
                    buf.push((
                        ev.request_id.inner().clone(),
                        crate::capture::Captured {
                            url: r.url.clone(),
                            method: "GET".into(),
                            status: r.status as u16,
                            mime: r.mime_type.clone(),
                            body: None,
                        },
                    ));
                    if buf.len() >= 300 {
                        break;
                    }
                }
            });
            self.pool.navigate(&page, &p.url).await?;
            tokio::time::sleep(Duration::from_millis(p.settle_ms.unwrap_or(3_000))).await;
            collector.abort();
            let mut found = seen.lock().map(|b| b.clone()).unwrap_or_default();

            found.retain(|(_, c)| crate::capture::matches(&c.url, p.pattern.as_deref()));
            if p.bodies.unwrap_or(false) {
                let max = p.max_body.unwrap_or(20_000);
                for (id, c) in found.iter_mut() {
                    if let Ok(b) = page.execute(GetResponseBodyParams::new(id.clone())).await {
                        let (text, _) = crate::capture::cap_body(&b.result.body, max);
                        c.body = Some(text);
                    }
                }
            }
            Ok::<_, anyhow::Error>(found)
        }
        .await;
        self.pool.close_page(page).await;
        let found = result?;

        let list: Vec<crate::capture::Captured> = found.into_iter().map(|(_, c)| c).collect();
        Ok(json!({
            "url": p.url,
            "captured": list.len(),
            "endpoints": crate::capture::endpoints(&list),
            "responses": list.iter().map(|c| json!({
                "url": c.url, "status": c.status, "mime": c.mime, "body": c.body,
            })).collect::<Vec<_>>(),
        }))
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_snapshot(
        &self,
        params: Parameters<WebSnapshotParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.snapshot_json(params.0).await.map_err(err)?)
    }

    /// The snapshot itself, callable without the MCP wrapper so tests can drive it.
    pub async fn snapshot_json(&self, p: WebSnapshotParams) -> anyhow::Result<Value> {
        self.snapshot_json_unmasked(p).await.map(mask_known_own_ip)
    }

    async fn snapshot_json_unmasked(&self, p: WebSnapshotParams) -> anyhow::Result<Value> {
        let tier =
            BrowserTier::parse(p.tier.as_deref().unwrap_or("real")).unwrap_or(BrowserTier::Real);
        let profile_dir = p
            .profile
            .as_deref()
            .map(crate::browser::named_profile)
            .or_else(|| {
                Some(std::path::PathBuf::from(svipall_core::auto_profile_path(
                    &p.url, true,
                )))
            });
        let opts = PageOpts {
            mobile: false,
            tier,
            identity_seed: identity_seed_for(profile_dir.as_deref(), &p.url, p.profile.as_deref()),
            profile_dir,
            proxy: self.exit_for(&domain_from_url(&p.url)),
            visible: false,
        };
        if !self.pool.available() {
            anyhow::bail!("{}", no_browser_hint());
        }
        self.charge_visit(&p.url, opts.tier, opts.proxy.as_deref())
            .await?;
        let (_pooled, page) = self.pool.page(&opts).await?;
        let result = async {
            self.pool
                .navigate(&page, &p.url)
                .await
                .map_err(|e| anyhow::anyhow!("navigate: {e}"))?;
            let raw = page
                .evaluate(crate::snapshot::WALK_JS)
                .await
                .map_err(|e| anyhow::anyhow!("walking the page: {e}"))?
                .into_value::<Vec<Value>>()
                .unwrap_or_default();
            let (_, final_url) = self.pool.content(&page).await?;
            Ok::<_, anyhow::Error>((raw, final_url))
        }
        .await;
        self.pool.close_page(page).await;
        let (raw, final_url) = result?;

        let all = crate::snapshot::prune(&raw, p.max_depth, p.limit.unwrap_or(200));
        let shown = match p.find.as_deref() {
            Some(needle) => crate::snapshot::find(&all, needle),
            None => all.clone(),
        };
        let rendered = crate::snapshot::render(&shown);
        let mut value = json!({
            "url": p.url,
            "final_url": final_url,
            "nodes": shown.len(),
            "nodes_total": all.len(),
            "interactive": shown.iter().filter(|n| crate::snapshot::is_interactive(&n.role)).count(),
            "snapshot": rendered,
            "tokens_estimated": svipall_core::budget::estimate_tokens(&rendered),
        });
        // The same rule the fetch path follows: a `final_url` that repeats the `url` is the
        // address written twice. Pruning it on one tool and not the other would be worse than
        // either, because then absence would mean different things depending on which was called.
        strip_silent_fields(&mut value);
        Ok(value)
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn web_notes(
        &self,
        params: Parameters<WebNotesParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.notes_json(params.0).map_err(err)?)
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn web_log(&self, params: Parameters<WebLogParams>) -> Result<CallToolResult, McpError> {
        ok(self.log_json(params.0).map_err(err)?)
    }

    /// The log names the URLs that were asked for, and a URL can carry this machine's address
    /// (a redirect to `/blocked?ip=…`), so here URLs are masked too.
    pub fn log_json(&self, p: WebLogParams) -> anyhow::Result<Value> {
        let mut out = self.log_json_unmasked(p)?;
        mask_strings(&mut out, &svipall_core::own_ip::known(), true);
        Ok(out)
    }

    fn log_json_unmasked(&self, p: WebLogParams) -> anyhow::Result<Value> {
        let since = p.since_secs.unwrap_or(3_600).max(0);
        let view = p.view.as_deref().unwrap_or("recent");
        let store = match (self.store.as_ref(), view) {
            (Some(store), _) => Some(store),
            (None, "calls") => None,
            (None, _) => anyhow::bail!("the log needs the database, which could not be opened"),
        };
        match view {
            "summary" => {
                let Some(store) = store else { unreachable!() };
                let rows: Vec<Value> = store
                    .request_summary(since)
                    .into_iter()
                    .map(|(domain, requests, blocked, avg_ms)| {
                        json!({
                            "domain": domain,
                            "requests": requests,
                            "blocked": blocked,
                            "avg_ms": avg_ms,
                        })
                    })
                    .collect();
                Ok(json!({"view": "summary", "since_secs": since, "domains": rows}))
            }
            "recent" => {
                let Some(store) = store else { unreachable!() };
                let lines = store.recent_requests(
                    p.domain.as_deref(),
                    since,
                    p.limit.unwrap_or(50).clamp(1, 500),
                );
                Ok(json!({
                    "view": "recent",
                    "since_secs": since,
                    "count": lines.len(),
                    "requests": lines,
                }))
            }
            "calls" => {
                let Some(journal) = crate::journal::open() else {
                    anyhow::bail!("the journal could not be opened");
                };
                if let Some(id) = p.id {
                    let call = journal
                        .get(id)?
                        .ok_or_else(|| anyhow::anyhow!("no call {id} in the journal"))?;
                    return Ok(json!({"view": "calls", "call": call}));
                }
                let mut filter =
                    svipall_journal::Filter::from_query(p.text.as_deref().unwrap_or(""));
                filter.since_ms = Some(crate::journal::now_ms() - since * 1000);
                filter.domain = p.domain.clone().or(filter.domain);
                filter.limit = Some(p.limit.unwrap_or(50).clamp(1, 500) as u32);
                let calls = journal.list(&filter)?;
                let facets = journal.facets(&svipall_journal::Filter {
                    limit: None,
                    offset: None,
                    ..filter
                })?;
                // A listing is for finding a call: each row without the response, which `id` returns.
                let rows: Vec<Value> = calls
                    .into_iter()
                    .map(|c| {
                        json!({
                            "id": c.id, "at_ms": c.at_ms, "entry": c.entry, "client": c.client,
                            "model": c.model, "tool": c.tool, "target": c.target, "ok": c.ok,
                            "blocked_reason": c.blocked_reason, "tier_used": c.tier_used,
                            "attempts": c.attempts.iter().filter(|a| a.ms.is_some()).count(),
                            "exit": c.exit, "status": c.status, "ms": c.duration_ms,
                            "error": c.error,
                        })
                    })
                    .collect();
                Ok(
                    json!({"view": "calls", "since_secs": since, "count": rows.len(), "facets": facets, "calls": rows}),
                )
            }
            other => anyhow::bail!("unknown view '{other}'; use recent, summary or calls"),
        }
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_site_search(
        &self,
        params: Parameters<WebSiteSearchParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.site_search_json(params.0).await.map_err(err)?)
    }

    pub async fn site_search_json(&self, p: WebSiteSearchParams) -> anyhow::Result<Value> {
        use svipall_core::forms;
        if !(p.url.starts_with("http://") || p.url.starts_with("https://")) {
            anyhow::bail!(crate::steer::needs_http_url("web_search site", &p.url));
        }
        if let Err(why) = self.origin_policy().check(&p.url) {
            anyhow::bail!("{why}");
        }
        // What was tried, in order, so a search that finds nothing says where it looked.
        let mut tried: Vec<String> = Vec::new();
        let timeout = p.timeout;
        // An ordinary fetch: its content when it delivered, nothing when it did not, and an error
        // when nothing was requested at all — a cooldown or the visit limit — because every later
        // probe would meet the same refusal and report "no page" for a page never asked for.
        let read = |url: String| async move {
            let r = self
                .fetch_json(WebFetchParams {
                    url,
                    extraction: Some("html".into()),
                    max_tier: Some("http".into()),
                    timeout,
                    ..Default::default()
                })
                .await;
            if let Some(gate) = never_requested(&r.value) {
                let note = r.value["note"].as_str().unwrap_or_default();
                return Err(format!("{gate}: {note}"));
            }
            let status = r.value["status"].as_u64().unwrap_or(0);
            if !(200..300).contains(&status) || r.value["blocked_reason"].is_string() {
                return Ok(None);
            }
            Ok(r.value["content"].as_str().map(str::to_string))
        };

        // 1. The page as the server sends it, for what it declares about its own search.
        let html = match read(p.url.clone()).await {
            Ok(h) => h.unwrap_or_default(),
            Err(why) => anyhow::bail!("nothing was requested: {why}"),
        };
        let mut found: Option<(String, &str, Value)> = None;
        let described = forms::opensearch_links(&html, &p.url);
        if described.is_empty() {
            tried.push("an OpenSearch <link rel=\"search\"> on the page: none".into());
        }
        for desc in described {
            let template = read(desc.clone())
                .await
                .ok()
                .flatten()
                .and_then(|xml| forms::opensearch_template(&xml, &desc));
            match template.and_then(|t| forms::fill_template(&t, &p.query)) {
                Some(url) => {
                    found = Some((url, "opensearch", json!({"description": desc})));
                    break;
                }
                None => tried.push(format!(
                    "the OpenSearch description at {desc}: no usable results template"
                )),
            }
        }

        // 2. The rendered page: its search box, or the control that opens one.
        let mut form_note: Option<Value> = None;
        if found.is_none() {
            if !self.pool.available() || self.cfg.max_tier == "http" {
                tried.push("the rendered page: skipped, no browser tier available".into());
            } else {
                match self.find_search_box(&p.url, &p.query).await {
                    Ok(SearchBox::Url(url, how, detail)) => found = Some((url, how, detail)),
                    Ok(SearchBox::Unusable(v)) => form_note = Some(v),
                    Ok(SearchBox::None(steps)) => tried.extend(steps),
                    Err(e) => tried.push(format!("the rendered page: {}", chain(&e))),
                }
            }
        }

        // 3. The query endpoints of the common publishing platforms, by the shape of the site,
        // each believed only once it has been fetched and has answered the query.
        if found.is_none() {
            for e in forms::endpoints(&p.url, &html, &p.query) {
                match read(e.url.clone()).await {
                    Ok(Some(text)) if forms::answers_query(&text, &html, &p.query) => {
                        found = Some((e.url.clone(), "endpoint", json!({"why": e.why})));
                        break;
                    }
                    Ok(Some(_)) => tried.push(format!(
                        "{} ({}): answered, but not with this query",
                        e.url, e.why
                    )),
                    Ok(None) => tried.push(format!("{} ({}): no page", e.url, e.why)),
                    Err(why) => {
                        tried.push(format!("{}: stopped, nothing was requested ({why})", e.url));
                        break;
                    }
                }
            }
        }

        let Some((pattern, source, detail)) = found else {
            if let Some(mut v) = form_note {
                v["tried"] = json!(tried);
                return Ok(v);
            }
            return Ok(json!({
                "url": p.url,
                "found": false,
                "tried": tried,
                "note": format!(
                    "no search found on this site. Tried: {}. Try the home page, or web_crawl map=true to \
                     see whether the site publishes a sitemap instead.",
                    tried.join("; ")
                ),
            }));
        };
        let mut out = json!({
            "url": p.url,
            "found": true,
            "usable_as_url": true,
            "source": source,
            "results_url": pattern,
            "note": "Every later query is this URL with the query changed — an ordinary web_fetch, \
                     no browser needed.",
        });
        if let (Some(obj), Some(extra)) = (out.as_object_mut(), detail.as_object()) {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
        if !tried.is_empty() {
            out["tried"] = json!(tried);
        }
        if p.fetch.unwrap_or(true) {
            let results = self
                .fetch_json(WebFetchParams {
                    url: pattern.clone(),
                    timeout: p.timeout,
                    ..Default::default()
                })
                .await;
            out.as_object_mut()
                .expect("object")
                .insert("results".into(), results.value);
        }
        Ok(out)
    }

    /// The search box on the rendered page, opened first if it sits behind a control.
    ///
    /// Waits for the page to settle and polls, because a box drawn by a script arrives after the
    /// load event; walks open shadow roots; and when there is no box, goes to the control that
    /// opens one the way a person does — pointer moved there and pressed through `behavior` — then
    /// looks again.
    async fn find_search_box(&self, url: &str, query: &str) -> anyhow::Result<SearchBox> {
        use svipall_core::forms::{SearchForm, FIND_SEARCH_FORM_JS, FIND_SEARCH_TOGGLE_JS};
        let opts = PageOpts {
            mobile: false,
            tier: BrowserTier::Stealth,
            profile_dir: None,
            proxy: self.exit_for(&domain_from_url(url)),
            visible: false,
            identity_seed: identity_seed_for(None, url, None),
        };
        self.charge_visit(url, opts.tier, opts.proxy.as_deref())
            .await?;
        let (_pooled, page) = self.pool.page(&opts).await?;
        let mut steps: Vec<String> = Vec::new();
        let found = async {
            self.pool.navigate(&page, url).await?;
            let mut v = poll_js(&page, FIND_SEARCH_FORM_JS, Duration::from_secs(6)).await;
            if v.is_null() {
                steps.push(
                    "a search box on the rendered page, including open shadow roots: none".into(),
                );
                let toggle = poll_js(&page, FIND_SEARCH_TOGGLE_JS, Duration::ZERO).await;
                let rect = &toggle["rect"];
                if let (Some(x), Some(y), Some(w), Some(h)) = (
                    rect["x"].as_f64(),
                    rect["y"].as_f64(),
                    rect["w"].as_f64(),
                    rect["h"].as_f64(),
                ) {
                    let label = toggle["label"].as_str().unwrap_or("").to_string();
                    let seed = self.pool.identity().noise_seed;
                    let (px, py) = crate::behavior::aim(x, y, w, h, seed);
                    crate::behavior::Cursor::at_page(&page)
                        .click_at(&page, px, py, seed)
                        .await?;
                    self.pool.settle(&page, Duration::from_millis(600)).await;
                    v = poll_js(&page, FIND_SEARCH_FORM_JS, Duration::from_secs(4)).await;
                    if v.is_null() {
                        steps.push(format!(
                            "the control that looks like it opens search ({label}): clicked, no box appeared"
                        ));
                    } else {
                        v["opened_by"] = json!(label);
                    }
                } else {
                    steps.push("a control that opens a search box: none".into());
                }
            }
            let at = page.url().await.ok().flatten().unwrap_or_else(|| url.to_string());
            Ok::<_, anyhow::Error>((v, at))
        }
        .await;
        self.pool.close_page(page).await;
        let (v, at) = found?;
        if v.is_null() {
            return Ok(SearchBox::None(steps));
        }
        let form = SearchForm {
            action: v["action"].as_str().unwrap_or_default().to_string(),
            method: v["method"].as_str().unwrap_or_default().to_string(),
            field: v["field"].as_str().unwrap_or_default().to_string(),
            hidden: v["hidden"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .filter_map(|r| {
                            Some((
                                r.get(0)?.as_str()?.to_string(),
                                r.get(1)?.as_str().unwrap_or_default().to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        let mut detail = json!({"field": form.field});
        if let Some(by) = v.get("opened_by") {
            detail["opened_by"] = by.clone();
        }
        if v["in_shadow"] == true {
            detail["in_shadow_root"] = json!(true);
        }
        // Resolved against where the page ended up, which is where the browser would submit it.
        match svipall_core::forms::url_for(&at, &form, query) {
            Some(pattern) => Ok(SearchBox::Url(pattern, "form", detail)),
            // A POST form, or one with no named field. Saying so is the useful answer: turning it
            // into a GET would return the home page with a 200, which reads as success.
            None => Ok(SearchBox::Unusable(json!({
                "url": url,
                "found": true,
                "usable_as_url": false,
                "method": form.method,
                "field": form.field,
                "note": "the search box submits by POST, or by a script with no named field, so \
                         there is no URL for it. Use browser to type into it and press Enter.",
            }))),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn web_watch(
        &self,
        params: Parameters<WebWatchParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.watch_json(params.0).await.map_err(err)?)
    }

    pub async fn watch_json(&self, p: WebWatchParams) -> anyhow::Result<Value> {
        use svipall_core::watch::{Watch, PREFIX};
        let Some(store) = self.store.as_ref() else {
            anyhow::bail!("watches need the database, which could not be opened");
        };
        let load_all = || -> Vec<Watch> {
            store
                .kv_list(PREFIX)
                .into_iter()
                .filter_map(|(_, v)| serde_json::from_str::<Watch>(&v).ok())
                .collect()
        };
        match p.action.as_deref().unwrap_or("add") {
            "add" => {
                let Some(url) = p.url.as_deref() else {
                    anyhow::bail!("add needs a url");
                };
                if let Err(why) = self.origin_policy().check(url) {
                    anyhow::bail!("{why}");
                }
                let mut w = Watch::new(url, p.interval_secs.unwrap_or(3_600));
                w.label = p.label.clone().unwrap_or_default();
                w.css_selector = p.css_selector.clone().filter(|s| !s.trim().is_empty());
                // Adding a page already watched keeps what it has learned rather than forgetting
                // it: the point of a watch is the history.
                if let Some(existing) = store
                    .kv_get(&w.key())
                    .and_then(|v| serde_json::from_str::<Watch>(&v).ok())
                {
                    w.last_checked = existing.last_checked;
                    w.last_changed = existing.last_changed;
                    w.last_hash = existing.last_hash;
                    w.changes = existing.changes;
                }
                store.kv_set(&w.key(), &serde_json::to_string(&w)?)?;
                Ok(json!({"watching": w.url, "interval_secs": w.interval_secs, "added": true}))
            }
            "remove" => {
                let Some(url) = p.url.as_deref() else {
                    anyhow::bail!("remove needs a url");
                };
                let key = Watch::new(url, 60).key();
                let removed = store.kv_delete(&key);
                let mut out = json!({"url": url, "removed": removed});
                if !removed {
                    out["note"] = json!(crate::steer::NO_SUCH_WATCH);
                }
                Ok(out)
            }
            "list" => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let rows: Vec<Value> = load_all()
                    .into_iter()
                    .map(|w| {
                        json!({
                            "url": w.url,
                            "label": w.label,
                            "interval_secs": w.interval_secs,
                            "last_checked": w.last_checked,
                            "last_changed": w.last_changed,
                            "changes": w.changes,
                            "due": w.due(now),
                            "overdue_by_secs": w.overdue_by(now),
                        })
                    })
                    .collect();
                Ok(json!({"count": rows.len(), "watches": rows}))
            }
            "check" => {
                let watches = match p.url.as_deref() {
                    Some(url) => {
                        let key = Watch::new(url, 60).key();
                        store
                            .kv_get(&key)
                            .and_then(|v| serde_json::from_str::<Watch>(&v).ok())
                            .map(|w| vec![w])
                            .unwrap_or_default()
                    }
                    None => load_all(),
                };
                let changed = self.check_watches(watches).await;
                Ok(json!({"checked": changed.len(), "results": changed}))
            }
            other => anyhow::bail!("unknown action '{other}'; use add, list, remove or check"),
        }
    }

    /// Fetch each watch and record what it found.
    ///
    /// Sequential and through the ordinary ladder, so a watched page behind a wall is handled the
    /// same way any other page is, and a run of watches paces itself like a person rather than
    /// arriving as a burst.
    async fn check_watches(&self, watches: Vec<svipall_core::watch::Watch>) -> Vec<Value> {
        let Some(store) = self.store.as_ref() else {
            return Vec::new();
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut out = Vec::new();
        for mut w in watches {
            // A region watch is a one-field schema: the region's markdown is the item, and the
            // selector gets the same fingerprint memory and relocation a schema field gets.
            let schema = w.css_selector.as_ref().map(|sel| {
                json!({
                    "name": format!("watch/{}", svipall_core::domain::stable_hash(&w.url)),
                    "base_selector": sel,
                    "fields": [{"name": "content", "type": "markdown"}],
                })
            });
            let res = self
                .fetch_json(WebFetchParams {
                    url: w.url.clone(),
                    cache: Some("refresh".into()),
                    schema,
                    ..Default::default()
                })
                .await;
            // A blocked page is not an unchanged page, and recording it as one would make a wall
            // look like stability.
            if res.value["blocked_reason"].is_string() {
                out.push(json!({
                    "url": w.url,
                    "changed": false,
                    "blocked": res.value["blocked_reason"],
                }));
                continue;
            }
            let watched: String = match w.css_selector {
                Some(_) => res.value["extracted"]["items"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|i| i["content"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default(),
                None => res.value["content"].as_str().unwrap_or("").to_string(),
            };
            let hash = svipall_core::domain::stable_hash(&watched);
            let changed = w.observe(hash, now);
            let _ = serde_json::to_string(&w).map(|v| store.kv_set(&w.key(), &v));
            let mut row = json!({
                "url": w.url,
                "label": w.label,
                "changed": changed,
                "changes": w.changes,
            });
            if let Some(sel) = &w.css_selector {
                row["css_selector"] = json!(sel);
                if let Some(h) = res.value.get("healed") {
                    row["healed"] = h.clone();
                }
                if watched.is_empty() {
                    row["note"] = json!("the selector matched nothing on this check");
                }
            }
            out.push(row);
        }
        out
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn web_profile(
        &self,
        params: Parameters<WebProfileParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.profile_json(params.0).map_err(err)?)
    }

    pub fn profile_json(&self, p: WebProfileParams) -> anyhow::Result<Value> {
        match p.action.as_deref().unwrap_or("list") {
            "list" => {
                let dir = crate::browser::profiles_dir();
                let names: Vec<String> = std::fs::read_dir(dir)
                    .map(|entries| {
                        entries
                            .flatten()
                            .filter(|e| e.path().is_dir())
                            .map(|e| e.file_name().to_string_lossy().to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(json!({"count": names.len(), "profiles": names}))
            }
            action @ ("export" | "import") => {
                let Some(name) = p.name.as_deref() else {
                    anyhow::bail!("{action} needs a profile name");
                };
                let Some(file) = p.file.as_deref() else {
                    anyhow::bail!("{action} needs a file");
                };
                let password = p.password.as_deref().unwrap_or_default();
                let profile = crate::browser::named_profile(name);
                let archive = out_path(file)?;
                if action == "export" {
                    let (files, bytes) = crate::profiles::export(&profile, &archive, password)?;
                    Ok(json!({
                        "exported": name,
                        "file": archive.to_string_lossy(),
                        "files": files,
                        "bytes": bytes,
                    }))
                } else {
                    let files = crate::profiles::import(&archive, &profile, password)?;
                    Ok(json!({
                        "imported": name,
                        "from": archive.to_string_lossy(),
                        "files": files,
                    }))
                }
            }
            other => anyhow::bail!("unknown action '{other}'; use list, export or import"),
        }
    }

    /// Queue the sitemap's URLs, minus the ones the site says have not moved.
    ///
    /// Returns (queued, skipped). Every failure ends at "queue nothing and let the ordinary crawl
    /// happen": a missing sitemap, an unreachable one, or one that parses to nothing must never
    /// turn an incremental crawl into no crawl.
    async fn seed_from_sitemap(
        &self,
        start: &str,
        robots: Option<&svipall_core::Robots>,
        frontier: &mut svipall_core::frontier::Frontier,
    ) -> (usize, usize) {
        use svipall_core::incremental::{decide, Entry};
        let Some(store) = self.store.as_ref() else {
            return (0, 0);
        };
        let Ok(parsed) = url::Url::parse(start) else {
            return (0, 0);
        };
        // `host_str` drops the port, and a site served on one would have its sitemap looked for on
        // the default port instead — a request to a different server, or to nothing at all.
        let host = parsed.host_str().unwrap_or_default();
        let origin = match parsed.port() {
            Some(port) => format!("{}://{host}:{port}", parsed.scheme()),
            None => format!("{}://{host}", parsed.scheme()),
        };
        let (mut queued, mut skipped) = (0usize, 0usize);
        // Where robots.txt says the sitemap is, when it says: it was read a moment ago for this
        // very crawl, and a sitemap it names can live anywhere. Only a site that names none is
        // guessed at, and then by the two spellings nearly every site uses: each guess is a
        // visit out of the twelve this host allows in a minute, taken from the pages the crawl
        // is about to read.
        let named: Vec<String> = robots.map(|r| r.sitemaps.clone()).unwrap_or_default();
        let guessing = named.is_empty();
        // Popped from the end, so the first of each list is tried first.
        let mut queue: Vec<String> = if guessing {
            svipall_core::sitemap::SITEMAP_GUESSES
                .iter()
                .take(2)
                .rev()
                .map(|g| format!("{origin}{g}"))
                .collect()
        } else {
            named.into_iter().rev().collect()
        };
        // Bounded, because every document is a visit and an index can nest without end.
        let mut documents = 0usize;
        while let Some(next) = queue.pop() {
            if documents >= 6 {
                break;
            }
            let out = self
                .fetch_json(WebFetchParams {
                    url: next,
                    mode: Some("http".into()),
                    robots: Some("ignore".into()),
                    extraction: Some("html".into()),
                    ..Default::default()
                })
                .await;
            let delivered = (200..300).contains(&out.value["status"].as_u64().unwrap_or(0))
                && out.value["blocked_reason"].is_null();
            let Some(body) = out.value["content"].as_str().filter(|_| delivered) else {
                continue;
            };
            let entries = match svipall_core::sitemap::parse(body.as_bytes(), 5_000) {
                Ok(svipall_core::sitemap::Sitemap::Urls(entries)) => entries,
                // A site of any size publishes an index of sitemaps rather than one sitemap.
                Ok(svipall_core::sitemap::Sitemap::Index(children)) => {
                    if guessing && documents == 0 {
                        queue.clear();
                    }
                    documents += 1;
                    queue.extend(children.into_iter().take(5).rev());
                    continue;
                }
                Err(_) => continue,
            };
            // The guesses are spellings of one file: the first that is there ends them.
            if guessing && documents == 0 {
                queue.clear();
            }
            documents += 1;
            for e in entries {
                let entry = Entry {
                    url: e.url.clone(),
                    lastmod: e.lastmod.clone(),
                };
                if !decide(&entry, store.last_fetched(&e.url)).fetch() {
                    skipped += 1;
                    continue;
                }
                if frontier.push(svipall_core::frontier::Candidate {
                    url: e.url,
                    depth: 1,
                    source: svipall_core::frontier::Source::Sitemap,
                    anchor: String::new(),
                    parent_score: 0.5,
                    // The frontier scores freshness in seconds; the sitemap publishes a date.
                    lastmod: e
                        .lastmod
                        .as_deref()
                        .and_then(svipall_core::incremental::parse_time),
                }) {
                    queued += 1;
                }
            }
        }
        (queued, skipped)
    }

    /// The notes, without the MCP wrapper, so the behaviour can be tested without one.
    pub fn notes_json(&self, p: WebNotesParams) -> anyhow::Result<Value> {
        let Some(store) = self.store.as_ref() else {
            anyhow::bail!(
                "notes need the database, which could not be opened; everything else still works"
            );
        };
        match p.action.as_deref().unwrap_or("get") {
            "set" => {
                let (Some(key), Some(value)) = (p.key.as_deref(), p.value.as_deref()) else {
                    anyhow::bail!("set needs both key and value");
                };
                store.kv_set(key, value)?;
                Ok(json!({"key": key, "stored": true, "bytes": value.len()}))
            }
            "list" => {
                let prefix = p.prefix.as_deref().or(p.key.as_deref()).unwrap_or("");
                let notes: Vec<Value> = store
                    .kv_list(prefix)
                    .into_iter()
                    .map(|(k, v)| json!({"key": k, "value": v}))
                    .collect();
                Ok(json!({"prefix": prefix, "count": notes.len(), "notes": notes}))
            }
            "delete" => {
                let Some(key) = p.key.as_deref() else {
                    anyhow::bail!("delete needs a key");
                };
                Ok(json!({"key": key, "deleted": store.kv_delete(key)}))
            }
            "get" => {
                let Some(key) = p.key.as_deref() else {
                    anyhow::bail!("get needs a key");
                };
                // Absent and empty are different answers: "" is something somebody stored, and
                // `found: false` is a question nobody has answered yet.
                match store.kv_get(key) {
                    Some(v) => Ok(json!({"key": key, "found": true, "value": v})),
                    None => Ok(json!({"key": key, "found": false})),
                }
            }
            other => anyhow::bail!("unknown action '{other}'; use get, set, list or delete"),
        }
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_search(
        &self,
        params: Parameters<WebSearchParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.search_json(params.0).await)
    }

    /// `web_search` without the protocol wrapper, for the REST API and tests. Infallible: an engine
    /// that answered nothing is a search with no results, which `attempts` explains.
    pub async fn search_json(&self, p: WebSearchParams) -> Value {
        if p.query.trim().is_empty() {
            return json!({"query": p.query, "count": 0, "results": [], "error": crate::steer::EMPTY_QUERY});
        }
        // Each engine host leaves through its own exit, like any other site.
        let fetcher_for = |domain: &str| {
            let exit = self.exit_for(domain);
            (self.fetcher_for(exit.as_deref()), exit)
        };
        // The site's own word about when to come back, in this process or in the shared ledger.
        let held = |domain: &str, exit: Option<&str>| {
            let ledger = self
                .traffic
                .as_ref()
                .as_ref()
                .ok()
                .and_then(|l| {
                    l.remaining(domain, exit, svipall_core::automatic::now())
                        .ok()
                })
                .unwrap_or(0);
            ledger.max(throttle::hold_left(domain))
        };
        let env = search::Env {
            endpoints: self.search_endpoints.as_ref(),
            fetcher_for: &fetcher_for,
            min_gap: Duration::from_millis(self.cfg.request_min_interval_ms),
            held: &held,
        };
        let req = search::Request {
            query: &p.query,
            limit: p.limit.unwrap_or(10).clamp(1, 50),
            engine: p.engine.as_deref(),
            lang: p.lang.as_deref(),
            region: p.region.as_deref(),
        };
        let out = search::run(&env, &req).await;
        let mut v = json!({"query": p.query, "engine": out.engine, "count": out.results.len(), "results": out.results, "attempts": out.attempts, "locale": out.locale});
        if let Some(q) = out.retried_with {
            v["retried_with"] = json!(q);
        }
        if let Some(n) = out.note {
            v["note"] = json!(n);
        }
        v
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_screenshot(
        &self,
        params: Parameters<WebScreenshotParams>,
    ) -> Result<CallToolResult, McpError> {
        let shot = self.screenshot_json(params.0).await.map_err(err)?;
        let mut contents = vec![Content::text(shot.value.to_string())];
        if shot.inline {
            contents.push(Content::image(
                base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &shot.png),
                "image/png",
            ));
        }
        Ok(CallToolResult::success(contents))
    }

    /// `web_screenshot` without the protocol wrapper, for the REST API and tests.
    ///
    /// Both protocols want the same picture in different shapes — MCP as a second `Content`, REST
    /// as base64 in the body — so the rule about *when* the picture is worth sending is decided
    /// here, once, rather than restated at each of them.
    pub async fn screenshot_json(&self, p: WebScreenshotParams) -> anyhow::Result<ShotOutcome> {
        let tier =
            BrowserTier::parse(p.tier.as_deref().unwrap_or("real")).unwrap_or(BrowserTier::Real);
        let domain = domain_from_url(&p.url);
        let proxy = p.proxy.clone().or_else(|| self.exit_for(&domain));
        let profile_dir = self.profile_dir_for(tier, &p.url, p.profile.as_deref());
        let opts = PageOpts {
            mobile: p.mobile.unwrap_or(false),
            tier,
            identity_seed: identity_seed_for(profile_dir.as_deref(), &p.url, p.profile.as_deref()),
            profile_dir,
            proxy,
            visible: false,
        };
        let timeout = Duration::from_millis(p.timeout.unwrap_or(60_000));
        let fut = async {
            self.charge_visit(&p.url, opts.tier, opts.proxy.as_deref())
                .await?;
            let (_pooled, page) = self.pool.page(&opts).await?;
            let r = async {
                let status = self.pool.navigate(&page, &p.url).await?;
                self.pool.settle(&page, Duration::from_millis(800)).await;
                let png = self
                    .pool
                    .screenshot(&page, p.full_page.unwrap_or(false))
                    .await?;
                let final_url = page.url().await.ok().flatten().unwrap_or_default();
                Ok::<_, anyhow::Error>((status, png, final_url))
            }
            .await;
            self.pool.close_page(page).await;
            r
        };
        match tokio::time::timeout(timeout, fut).await {
            Ok(Ok((status, png, final_url))) => {
                let path = save_png(&p.url, &png)?;
                // Three megabytes is where a picture stops being worth carrying inline and starts
                // being worth fetching from `path`. Decided here so neither protocol restates it.
                let inline = p.inline.unwrap_or(true) && png.len() < 3_000_000;
                let value = json!({"url": p.url, "final_url": final_url, "status": status, "path": path, "bytes": png.len(), "tier_used": format!("{:?}", tier).to_lowercase()});
                Ok(ShotOutcome { value, png, inline })
            }
            // A page that would not render is a successful report of a page that would not render,
            // the same way `web_act` treats a failed interaction. There is no picture, so nothing
            // is inline.
            Ok(Err(e)) => Ok(ShotOutcome {
                value: json!({"url": p.url, "status": 0, "error": chain(&e)}),
                png: Vec::new(),
                inline: false,
            }),
            Err(_) => Ok(ShotOutcome {
                value: json!({"url": p.url, "status": 0, "error": "screenshot timed out"}),
                png: Vec::new(),
                inline: false,
            }),
        }
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_video(
        &self,
        params: Parameters<WebVideoParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.video_json(params.0).await.map_err(err)?)
    }

    /// `web_video` without the protocol wrapper, for the REST API, the CLI and tests.
    pub async fn video_json(&self, p: WebVideoParams) -> anyhow::Result<Value> {
        let look = match crate::video::Look::parse(
            p.start.as_deref(),
            p.end.as_deref(),
            &p.at,
            p.frames,
            p.crop.as_deref(),
            p.query.as_deref(),
        ) {
            Ok(l) => l,
            // Nothing ran: an argument that cannot be read is said, not guessed at.
            Err(e) => return Ok(json!({"url": p.url, "status": 0, "error": e})),
        };
        // A wait the caller asked for is on top of the read, as it is on web_fetch.
        let limit = video_look::limit(&look, p.wait);
        // The work is told a little less than the call is given, so it ends by saying what it
        // did not reach instead of being cut off mid-sentence.
        let inner = limit.saturating_sub(Duration::from_secs(8));
        match tokio::time::timeout(limit, self.video_inner(&p, &look, inner)).await {
            Ok(r) => r,
            Err(_) => Ok(json!({
                "url": p.url, "status": 0, "error": "web_video timed out",
                "note": "Read the page itself with web_fetch, or try again: a player can be slow to ask for its captions.",
            })),
        }
    }

    async fn video_inner(
        &self,
        p: &WebVideoParams,
        look: &crate::video::Look,
        limit: Duration,
    ) -> anyhow::Result<Value> {
        use crate::video::{self as vid, Found};
        use svipall_core::video::{self as v, StreamKind};

        let started = Instant::now();

        let mut url = p.url.clone();
        let mut notes: Vec<String> = Vec::new();
        let mut followed = false;
        let (page, mut info) = loop {
            if let Some(info) = v::direct(&url) {
                break (json!({"final_url": url, "tier_used": "http"}), info);
            }
            let (page, found) = self.video_page(&url, p).await;
            match found {
                Found::Video(info) => break (page, *info),
                Found::Embed(next) if !followed => {
                    notes.push(format!("the video plays from {next}; read there"));
                    url = next;
                    followed = true;
                }
                _ if page["media"].is_object() => {
                    // The address is a media file known only by its type: the fetch already read
                    // it, and there is nothing more a page could add.
                    let mut out = page["media"].clone();
                    out["url"] = json!(p.url);
                    for k in ["final_url", "status", "tier_used"] {
                        out[k] = page[k].clone();
                    }
                    let content = page["content"].as_str().unwrap_or_default().to_string();
                    self.budget_into(
                        &mut out,
                        content,
                        &WebFetchParams {
                            max_tokens: p.max_tokens,
                            cursor: p.cursor.clone(),
                            out_file: p.out_file.clone(),
                            ..Default::default()
                        },
                    );
                    return Ok(out);
                }
                _ => {
                    // A wall is not an absence: say what stopped the page, in its own words.
                    let note = match page["blocked_reason"].as_str() {
                        Some(_) => page["note"].clone(),
                        None => json!("No video found: no known player, no <video>, no VideoObject, no og:video. web_fetch reads it as a page."),
                    };
                    let mut out = json!({"url": p.url, "video": null, "note": note});
                    for k in [
                        "final_url",
                        "status",
                        "tier_used",
                        "blocked_reason",
                        "cooldown_seconds_left",
                        "visit_budget",
                    ] {
                        if !page[k].is_null() {
                            out[k] = page[k].clone();
                        }
                    }
                    return Ok(out);
                }
            }
        };
        let final_url = page["final_url"].as_str().unwrap_or(&url).to_string();

        // A stream's manifest can list caption renditions the page did not, and it is where
        // encryption is declared: read before frames are asked of a picture nobody can decode.
        let mut drm: Option<String> = None;
        let read_tracks = info.tracks.is_empty();
        if read_tracks || look.live() {
            let manifests: Vec<_> = info
                .streams
                .iter()
                .filter(|s| s.kind != StreamKind::Progressive)
                .take(2)
                .cloned()
                .collect();
            for s in manifests {
                let Ok(body) = self.video_text(&s.url, p.wait).await else {
                    continue;
                };
                let m = match s.kind {
                    StreamKind::Hls => v::manifest::hls(&body, &s.url),
                    _ => v::manifest::dash(&body, &s.url),
                };
                drm = drm.or(m.drm);
                if read_tracks {
                    info.tracks.extend(m.subtitles);
                }
            }
        }
        if info.chapters.is_empty() {
            if let Some(u) = info.chapter_tracks.first().cloned() {
                if let Some(c) = self
                    .video_text(&u, p.wait)
                    .await
                    .ok()
                    .and_then(|b| v::cues::parse(&b, false))
                {
                    info.chapters = vid::chapters_from_cues(&c);
                }
            }
        }

        let track = vid::pick_track(&info.tracks, p.lang.as_deref()).cloned();
        let borrow = v::sources::spec(info.source).and_then(|r| r.borrow.as_ref());
        // No browser here decodes a protected picture: asking would only wait out the player.
        let frames_refused = drm.is_some() && look.live();
        let mut cues = match (&track, borrow) {
            (Some(t), None) => self.video_captions(t, &mut notes, p.wait).await,
            (None, _) => {
                notes.push("no caption track on the page or in its stream manifests".into());
                Vec::new()
            }
            (Some(_), Some(_)) => Vec::new(),
        };
        let borrowing = track.as_ref().zip(borrow);
        // Words to read beside the picture: without them the picture gets twice the moments.
        let spoken = track.is_some() || info.transcript.is_some();
        let dir = Self::video_dir(&info, &final_url);
        let index = crate::video_index::Index::load(&dir);
        // The player's own thumbnails are pictures it publishes, not the stream: they are read
        // whether or not the stream is encrypted.
        let mut board = if look.off() {
            video_look::Board::default()
        } else {
            self.video_board(&info, p.wait).await
        };
        // The video itself is played for a look that asks for it, and for a search with nothing
        // else to search: no thumbnails, and no frame captured by an earlier call.
        let nothing_to_search =
            look.query.is_some() && !look.off() && board.is_empty() && index.frames.is_empty();
        let capture = (look.live() || nothing_to_search) && drm.is_none();
        // Evenly spread moments step over a slide shown for less than the gap between them. The
        // thumbnails say where one was held, and the capture stops there too.
        let with_held;
        let look = match (capture, info.duration) {
            (true, Some(d)) => {
                let mut l = look.clone();
                l.also = self.video_held(&mut board, look, d, spoken).await;
                with_held = l;
                &with_held
            }
            _ => look,
        };
        let reused = if capture {
            match Self::video_cached(&index, look, info.duration, spoken) {
                Ok(r) => r,
                Err(e) => return Ok(json!({"url": p.url, "status": 0, "error": e})),
            }
        } else {
            None
        };
        let mut captured = None;
        if borrowing.is_some() || (capture && reused.is_none()) {
            let plan = (capture && reused.is_none())
                .then(|| (look, spoken, started + limit.mul_f32(0.55)));
            let live = self
                .video_live(&final_url, &info, borrowing, plan, &mut notes)
                .await;
            if let Some(c) = live.0 {
                cues = c;
            }
            captured = live.1;
        }
        let mut track = track;
        // A transcript the publisher wrote is read before anything a model hears.
        if cues.is_empty() && info.transcript.is_none() {
            if let Some((heard, asr_track, length)) = self.video_asr(&info, p, &mut notes).await {
                cues = heard;
                track = Some(asr_track);
                info.duration = info.duration.or(Some(length));
            }
        }
        if track.is_some() && cues.is_empty() {
            notes.push("the caption track came back with nothing to read".into());
        }
        if drm.is_some() {
            notes.push(if frames_refused {
                "the stream is encrypted: reported, not read, and no frames captured".into()
            } else {
                "the stream is encrypted: reported, not read".into()
            });
        }
        let looked = self
            .video_looked(
                &info, look, &dir, index, board, captured, reused, &cues, spoken, started, limit,
                &mut notes,
            )
            .await;
        let reading = vid::Reading {
            cues,
            track,
            frames: looked.frames,
            sheets: looked.sheets,
            seen: looked.seen,
            window: look.window,
            moments_only: look.only_exact(),
            found: looked.found,
            notes,
        };
        let mut value = vid::summary(&info, &reading);
        value["url"] = json!(p.url);
        value["final_url"] = json!(final_url);
        value["tier_used"] = page["tier_used"].clone();
        if let Some(d) = drm {
            value["drm"] = json!(d);
        }
        let content = vid::content(&info, &reading);
        self.budget_into(
            &mut value,
            content,
            &WebFetchParams {
                max_tokens: p.max_tokens,
                cursor: p.cursor.clone(),
                out_file: p.out_file.clone(),
                ..Default::default()
            },
        );
        if value.get("continue").is_some() {
            value["continue"] = json!("call web_video again with this cursor for the rest");
        }
        Ok(value)
    }

    /// Fetch a video page and say what it is.
    ///
    /// The http tier first: a player page carries its boot JSON in the first response, and judged
    /// as prose it looks near-empty, which climbs the ladder for nothing (measured: 40 s up to the
    /// native tier on a page the http tier had whole). The full ladder only when the http answer
    /// held no video and was a wall.
    async fn video_page(&self, url: &str, p: &WebVideoParams) -> (Value, crate::video::Found) {
        use crate::video::Found;
        let ceilings: &[Option<&str>] = if p.profile.is_some() {
            &[None]
        } else {
            &[Some("http"), None]
        };
        let mut last = (json!({}), Found::Nothing);
        for ceiling in ceilings {
            let out = self
                .fetch_json(WebFetchParams {
                    url: url.to_string(),
                    extraction: Some("html".into()),
                    main_content_only: Some(false),
                    max_tokens: Some(10_000_000),
                    max_tier: ceiling.map(str::to_string),
                    cache: Some("bypass".into()),
                    profile: p.profile.clone(),
                    timeout: Some(60_000),
                    wait: p.wait,
                    ..Default::default()
                })
                .await;
            let mut value = out.value;
            // Refused before anything was asked: a higher ceiling meets the same limiter.
            if matches!(
                value["blocked_reason"].as_str(),
                Some("visit_limit" | "cooldown" | "address_budget" | "traffic_state")
            ) {
                return (value, Found::Nothing);
            }
            let preview = value
                .as_object_mut()
                .and_then(|o| o.remove("content"))
                .and_then(|c| c.as_str().map(str::to_string))
                .unwrap_or_default();
            // A media file known only by its type was read by the fetch itself.
            if value["media"].is_object() {
                value["content"] = json!(preview);
                return (value, Found::Nothing);
            }
            // A player page is near-empty as prose, so the ladder calls it a wall and keeps only a
            // preview; the boot JSON is in the rest.
            let html = out.blocked_body.unwrap_or(preview);
            let base = if out.final_url.is_empty() {
                url.to_string()
            } else {
                out.final_url
            };
            let parts = extraction::parse_page(
                &html,
                &ParseWants {
                    metadata: true,
                    metadata_base_url: Some(base.clone()),
                    media: Some(base.clone()),
                    ..Default::default()
                },
            );
            let (media, meta) = (parts.media.as_ref(), parts.metadata.as_ref());
            let found = match svipall_core::video::discover(&base, &html, media, meta) {
                Some(info) => Found::Video(Box::new(info)),
                None => match svipall_core::video::embedded_player(media, meta)
                    .or_else(|| svipall_core::video::sources::player_page(&base))
                {
                    Some(next) => Found::Embed(next),
                    None => Found::Nothing,
                },
            };
            value["final_url"] = json!(base);
            // A delivered page with no video is a page with no video; only a wall is climbed.
            if !matches!(found, Found::Nothing) || value["blocked_reason"].is_null() {
                return (value, found);
            }
            last = (value, found);
        }
        last
    }

    /// A caption file, playlist or manifest by the http tier, or why it did not come.
    async fn video_text(&self, url: &str, wait: Option<u64>) -> Result<String, String> {
        let out = self
            .fetch_json(WebFetchParams {
                url: url.to_string(),
                extraction: Some("html".into()),
                max_tokens: Some(10_000_000),
                max_tier: Some("http".into()),
                cache: Some("bypass".into()),
                timeout: Some(20_000),
                wait,
                ..Default::default()
            })
            .await;
        let status = out.value["status"].as_u64().unwrap_or(0);
        if !(200..300).contains(&status) {
            let why = out.value["blocked_reason"]
                .as_str()
                .or(out.value["error"].as_str())
                .unwrap_or("no answer");
            return Err(format!("{status}: {why}"));
        }
        // A short caption file is thin as prose and can come back labelled; the body is the body.
        match out.blocked_body {
            Some(b) => Ok(b),
            None => out.value["content"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| "an answer with no body".to_string()),
        }
    }

    /// Captions whose address answers anyone: a file, or a segmented rendition.
    async fn video_captions(
        &self,
        t: &svipall_core::video::Track,
        notes: &mut Vec<String>,
        wait: Option<u64>,
    ) -> Vec<svipall_core::video::Cue> {
        use svipall_core::video::{cues, manifest, CaptionKind};
        let rolling = t.kind == CaptionKind::Auto;
        let body = match self.video_text(&t.url, wait).await {
            Ok(b) => b,
            Err(why) => {
                notes.push(format!("the caption file did not come: {why}"));
                return Vec::new();
            }
        };
        if !body.trim_start().starts_with("#EXTM3U") {
            return cues::parse(&body, rolling).unwrap_or_else(|| {
                notes.push("the caption file is not WebVTT, SRT or JSON events".into());
                Vec::new()
            });
        }
        let segments = manifest::hls(&body, &t.url).segments;
        if segments.len() > crate::video::MAX_SEGMENTS {
            notes.push(format!(
                "captions come in {} segments; the first {} were read",
                segments.len(),
                crate::video::MAX_SEGMENTS
            ));
        }
        let mut out = Vec::new();
        for s in segments.iter().take(crate::video::MAX_SEGMENTS) {
            if let Some(c) = self
                .video_text(s, wait)
                .await
                .ok()
                .and_then(|b| cues::parse(&b, rolling))
            {
                out.extend(c);
            }
        }
        out
    }

    /// A response that is a media file rather than a page, read for what it says: sound through
    /// the speech model, and an image said to be one. Returns the text a model reads and the
    /// `media` record the result carries.
    async fn read_media(
        &self,
        kind: &'static str,
        mime: &str,
        url: &str,
        bytes: Vec<u8>,
        lang: Option<String>,
    ) -> (String, Value) {
        use svipall_core::video::{Stream, StreamKind, VideoInfo};
        let size = bytes.len();
        let title = svipall_core::video::file_name(url);
        let mut notes: Vec<String> = Vec::new();
        let mut info = VideoInfo {
            source: "file",
            title: title.clone(),
            streams: vec![Stream {
                url: url.to_string(),
                kind: StreamKind::Progressive,
                mime: Some(mime.to_string()),
            }],
            ..VideoInfo::default()
        };
        let mut reading = crate::video::Reading::default();
        let mut read_text: Option<String> = None;
        if kind == "image" {
            if crate::read_text::available() {
                let deadline = Instant::now() + Duration::from_secs(60);
                match tokio::task::spawn_blocking(move || crate::read_text::read(&bytes, deadline))
                    .await
                {
                    Ok(Ok(t)) if !t.trim().is_empty() => read_text = Some(t),
                    Ok(Ok(_)) => notes.push("no text found in the image".into()),
                    Ok(Err(e)) => notes.push(format!("the image could not be read: {e:#}")),
                    Err(e) => notes.push(format!("reading the image stopped: {e}")),
                }
            } else {
                notes.push(
                    "the text reader is not installed; with it (svipall models install) the text in the image is read"
                        .into(),
                );
            }
        } else if !crate::asr::available() {
            notes.push(
                "the speech model is not installed; with it (svipall models install) the audio is transcribed"
                    .into(),
            );
        } else if let Some((cues, track, total)) =
            Self::transcribe(bytes, url, lang, &mut notes).await
        {
            reading.cues = cues;
            reading.track = Some(track);
            info.duration = Some(total);
        }
        let head = format!(
            "# {}

",
            title.as_deref().unwrap_or("Untitled media file")
        );
        let content = if let Some(text) = &read_text {
            format!("{head}{text}\n")
        } else if reading.cues.is_empty() {
            let what = match kind {
                "image" => "An image",
                "video" => "A video file",
                _ => "An audio file",
            };
            format!(
                "{head}{what} ({mime}, {} KB), not a page. {}.\n",
                size.div_ceil(1024),
                notes.join("; ")
            )
        } else {
            crate::video::content(&info, &reading)
        };
        reading.notes = notes;
        let mut record = crate::video::summary(&info, &reading);
        record["kind"] = json!(kind);
        record["mime"] = json!(mime);
        record["bytes"] = json!(size);
        if read_text.is_some() {
            record["text_read"] = json!(true);
        }
        (content, record)
    }

    /// No captions anywhere: transcribe the audio of a media file with the local speech model.
    ///
    /// A file, not a segmented stream: the audio of an HLS or DASH rendition comes in pieces
    /// (often MPEG-TS, which is not decoded here), and a file is what a `<video src>`, a
    /// JSON-LD `contentUrl` or a direct link usually is. Bounded by a deadline: a long video is
    /// transcribed from the start, and the note says how far it got.
    async fn video_asr(
        &self,
        info: &svipall_core::video::VideoInfo,
        p: &WebVideoParams,
        notes: &mut Vec<String>,
    ) -> Option<(
        Vec<svipall_core::video::Cue>,
        svipall_core::video::Track,
        f64,
    )> {
        use svipall_core::video::StreamKind;
        /// A video file larger than this is not downloaded to be listened to.
        const MAX_BYTES: usize = 300 * 1024 * 1024;

        let file = info
            .streams
            .iter()
            .find(|s| s.kind == StreamKind::Progressive)?;
        if !crate::asr::available() {
            notes.push(
                "no captions: with the speech model installed (svipall models install) the audio would be transcribed"
                    .into(),
            );
            return None;
        }
        let fetcher = self.fetcher_for(self.exit_for(&domain_from_url(&file.url)).as_deref());
        // A file found on a page read a moment ago is asked for as that page's visitor.
        let mut request = HttpRequest::get(file.url.clone());
        request
            .headers
            .extend(crate::media_session::headers_for(&file.url));
        let bytes: Vec<u8> = match fetcher.send(request).await {
            Ok(r) if (200..300).contains(&r.status) && r.body.len() <= MAX_BYTES => r.body,
            Ok(r) if r.body.len() > MAX_BYTES => {
                notes.push("the media file is over 300 MB; not downloaded to transcribe".into());
                return None;
            }
            Ok(r) => {
                notes.push(format!("the media file answered {}", r.status));
                return None;
            }
            Err(e) => {
                notes.push(format!("the media file did not come: {e:#}"));
                return None;
            }
        };
        Self::transcribe(bytes, &file.url, p.lang.clone(), notes).await
    }

    /// Transcribe a media file's audio with the local speech model, within a minute. The caller
    /// has checked that the model is there.
    async fn transcribe(
        bytes: Vec<u8>,
        url: &str,
        lang: Option<String>,
        notes: &mut Vec<String>,
    ) -> Option<(
        Vec<svipall_core::video::Cue>,
        svipall_core::video::Track,
        f64,
    )> {
        use svipall_core::video::{align::clock, CaptionKind, Track};
        let deadline = Instant::now() + Duration::from_secs(60);
        let done = tokio::task::spawn_blocking(move || {
            crate::asr::transcribe(&bytes, lang.as_deref(), deadline)
        })
        .await;
        let heard = match done {
            Ok(Ok(t)) => t,
            Ok(Err(e)) => {
                notes.push(format!(
                    "speech recognition could not read the audio: {e:#}"
                ));
                return None;
            }
            Err(e) => {
                notes.push(format!("speech recognition stopped: {e}"));
                return None;
            }
        };
        if heard.covered + 1.0 < heard.total {
            notes.push(format!(
                "transcribed the first {} of {}; the rest did not fit the time",
                clock(heard.covered),
                clock(heard.total)
            ));
        }
        Some((
            heard.cues,
            Track {
                url: url.to_string(),
                lang: heard.lang,
                label: Some("local speech recognition".into()),
                kind: CaptionKind::Asr,
            },
            heard.total,
        ))
    }

    /// One live page for everything that needs the player running: captions whose address only
    /// answers the player's own request (borrowed from the network, pointed at the wanted track,
    /// fetched from inside the page), and keyframes (the main `<video>` seeked and captured).
    ///
    /// Returns the cues when captions were borrowed, and the frames written.
    async fn video_live(
        &self,
        page_url: &str,
        info: &svipall_core::video::VideoInfo,
        borrow: Option<(
            &svipall_core::video::Track,
            &svipall_core::video::sources::Borrow,
        )>,
        frames: Option<(&crate::video::Look, bool, Instant)>,
        notes: &mut Vec<String>,
    ) -> (
        Option<Vec<svipall_core::video::Cue>>,
        Option<video_look::Captured>,
    ) {
        use svipall_cdp::cdp::browser_protocol::network::{EnableParams, EventRequestWillBeSent};
        use svipall_core::video::{cues, sources, CaptionKind};

        if !self.pool.available() {
            notes.push(format!("this needs a browser: {}", no_browser_hint()));
            return (None, None);
        }
        // Headless: a windowed tier's compositor paints a paused, occluded window when it likes,
        // and measured on one video, seven of nine captures there waited out a 4 s limit; the
        // same nine took 2.7 s headless.
        let tier = BrowserTier::Stealth;
        let proxy = self.exit_for(&domain_from_url(page_url));
        let profile_dir = self.profile_dir_for(tier, page_url, None);
        let opts = PageOpts {
            mobile: false,
            tier,
            identity_seed: identity_seed_for(profile_dir.as_deref(), page_url, None),
            profile_dir,
            proxy,
            visible: false,
        };
        if let Err(e) = self
            .charge_visit(page_url, tier, opts.proxy.as_deref())
            .await
        {
            notes.push(e.to_string());
            return (None, None);
        }
        let (_pooled, page) = match self.pool.page(&opts).await {
            Ok(x) => x,
            Err(e) => {
                notes.push(format!("no browser page: {e}"));
                return (None, None);
            }
        };
        let mut out_cues = None;
        let mut out_frames = None;
        let run =
            async {
                let seen = Arc::new(StdMutex::new(Vec::<String>::new()));
                let collector = match borrow {
                    Some((_, b)) => {
                        page.execute(EnableParams::default()).await?;
                        let mut events = page.event_listener::<EventRequestWillBeSent>().await?;
                        let sink = seen.clone();
                        let endpoint = b.endpoint;
                        // Live before navigation: the player asks for captions while the page arrives.
                        Some(tokio::spawn(async move {
                            while let Some(ev) = events.next().await {
                                if ev.request.url.contains(endpoint) {
                                    match sink.lock() {
                                        Ok(mut s) => s.push(ev.request.url.clone()),
                                        Err(_) => break,
                                    }
                                }
                            }
                        }))
                    }
                    None => None,
                };
                self.pool.navigate(&page, page_url).await?;

                if let Some((t, b)) = borrow {
                    // An advert plays first and asks for its own captions; the video's come after,
                    // once it is on screen, which the watch waits for.
                    let hit = || {
                        seen.lock().ok().and_then(|s| {
                            crate::video::borrowed_request(&s, b, info.id.as_deref()).cloned()
                        })
                    };
                    watch_player(
                        &page,
                        info.duration,
                        Duration::from_secs(30),
                        |_| hit().is_some(),
                        self.pool.identity().noise_seed,
                        notes,
                    )
                    .await?;
                    let borrowed = hit();
                    if let Some(c) = &collector {
                        c.abort();
                    }
                    match borrowed.and_then(|u| sources::retarget(&u, &t.url, b)) {
                    Some(target) => {
                        let r = page.evaluate(crate::video::in_page_text_js(&target)).await?;
                        let body = r.value().and_then(|v| v.as_str()).unwrap_or_default();
                        out_cues = Some(
                            cues::parse(body, t.kind == CaptionKind::Auto).unwrap_or_default(),
                        );
                    }
                    None => notes.push(
                        "the player asked for no captions within 30 s, so none could be borrowed"
                            .into(),
                    ),
                }
                }

                if let Some((want, spoken, until)) = frames {
                    out_frames = self
                        .video_capture(&page, info, want, spoken, until, notes)
                        .await?;
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
        self.pool.close_page(page).await;
        if let Err(e) = run {
            notes.push(format!("{e:#}"));
        }
        (out_cues, out_frames)
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn browser_open(
        &self,
        params: Parameters<BrowserOpenParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.browser_open_json(params.0).await)
    }

    /// `browser_open` without the protocol wrapper, for tests. A failure is a report, not an
    /// error: the session that could not open says why, cause and all.
    pub async fn browser_open_json(&self, p: BrowserOpenParams) -> Value {
        match self
            .pool
            .open_session(p.profile.as_deref(), p.proxy, p.visible.unwrap_or(false))
            .await
        {
            Ok(s) => {
                let mut out = json!({"session_id": s.id, "tier": "real", "profile_dir": s.profile_dir.to_string_lossy(), "note": "Pass this session_id to browser with url and/or actions; close=true when done."});
                // Opening a session to go somewhere is one intention, so it is one call: the
                // first step runs here and its result rides beside the session it ran in. A blind
                // routing run sent exactly this (`open` with the login `url`) and was refused.
                if p.url.is_some() || p.actions.is_some() {
                    let step = self
                        .browser_do_json(BrowserDoParams {
                            session_id: s.id.clone(),
                            url: p.url,
                            actions: p.actions,
                            extraction: p.extraction,
                            query: p.query,
                            timeout: p.timeout,
                        })
                        .await;
                    if let (Some(out), Value::Object(step)) = (out.as_object_mut(), step) {
                        out.extend(step);
                    }
                }
                out
            }
            Err(e) => json!({"error": chain(&e)}),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn browser_do(
        &self,
        params: Parameters<BrowserDoParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.browser_do_json(params.0).await)
    }

    /// `browser_do` without the protocol wrapper, for tests.
    ///
    /// The actions are the work; the page read afterwards is a courtesy. So a read that fails —
    /// a page mid-navigation, a target that went away — still hands back every action's result,
    /// with the reason the page could not be read beside them. It used to answer
    /// `{"error":"page content"}` and nothing else, which is a step that may well have submitted a
    /// form reported as though nothing had happened.
    pub async fn browser_do_json(&self, p: BrowserDoParams) -> Value {
        mask_known_own_ip(self.browser_do_json_unmasked(p).await)
    }

    async fn browser_do_json_unmasked(&self, p: BrowserDoParams) -> Value {
        let Some(s) = self.pool.session(&p.session_id).await else {
            return json!({"error": crate::steer::unknown_session(&p.session_id)});
        };
        if let Err(why) = crate::tools::check_actions(p.actions.as_deref().unwrap_or(&[])) {
            return json!({"session_id": p.session_id, "error": why});
        }
        let timeout = Duration::from_millis(p.timeout.unwrap_or(90_000));
        // Filled as soon as the actions have run, so a deadline that lands on the page read still
        // has them to report.
        let ran: StdMutex<Option<(Option<u16>, Vec<Value>)>> = StdMutex::new(None);
        let fut = async {
            let status = match &p.url {
                Some(u) => {
                    self.charge_visit(u, BrowserTier::Real, s.proxy.as_deref())
                        .await?;
                    Some(self.pool.navigate(&s.page, u).await?)
                }
                None => None,
            };
            let results = self
                .pool
                .run_actions(&s.page, p.actions.as_deref().unwrap_or(&[]))
                .await;
            if let Ok(mut r) = ran.lock() {
                *r = Some((status, results.clone()));
            }
            let (html, final_url) = self.pool.content(&s.page).await?;
            Ok::<_, anyhow::Error>((status, results, html, final_url))
        };
        let partial = |error: String| -> Value {
            let mut out = json!({"session_id": p.session_id});
            match ran.lock().ok().and_then(|mut r| r.take()) {
                Some((status, results)) => {
                    out["status"] = json!(status);
                    out["actions"] = json!(results);
                    out["content_error"] = json!(error);
                }
                None => out["error"] = json!(error),
            }
            out
        };
        match tokio::time::timeout(timeout, fut).await {
            Ok(Err(e)) => partial(chain(&e)),
            Err(_) => partial("browser timed out".into()),
            Ok(Ok((status, results, html, final_url))) => {
                let fp = WebFetchParams {
                    url: final_url.clone(),
                    query: p.query.clone(),
                    ..Default::default()
                };
                let kind = p.extraction.as_deref().unwrap_or("markdown");
                let wants = Self::wants_for(
                    &fp,
                    kind,
                    "text/html",
                    &final_url,
                    false,
                    Default::default(),
                );
                let parts = extraction::parse_page(&html, &wants);
                let content =
                    Self::render_content(&parts, &html, kind, "text/html", fp.query.as_ref());
                json!({"session_id": p.session_id, "url": final_url, "status": status, "title": parts.title, "actions": results, "chars": content.chars().count(), "content": content})
            }
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn browser_setup(
        &self,
        params: Parameters<BrowserSetupParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.browser_setup_json(params.0).await.map_err(err)?)
    }

    /// The browser manager without the MCP wrapper, so the CLI can install one too.
    pub async fn browser_setup_json(&self, p: BrowserSetupParams) -> anyhow::Result<Value> {
        let prov = crate::provision::Provisioner::new(self.fetcher.clone(), p.artifact.as_deref());
        let action = p.action.as_deref().unwrap_or("status");
        let detected = self.pool.executable();
        match action {
            "status" => {
                let latest = prov.latest_stable().await.ok();
                // Learned here, spent later: every other caller reads this from the store rather
                // than reaching the network to phrase a warning.
                if let Some(r) = latest.as_ref() {
                    self.remember_latest_stable(&r.version);
                }
                Ok(json!({
                    "in_use": detected,
                    "chrome_major": self.pool.browser_major(),
                    "source": if detected.as_deref().map(|d| d.contains(".svipall")).unwrap_or(false) { "downloaded" } else if detected.is_some() { "detected" } else { "none" },
                    "managed_install": prov.installed(),
                    "latest_stable": latest.as_ref().map(|r| r.version.clone()),
                    "advice": self.pool.advice(self.latest_stable_major()),
                    "platform": crate::provision::platform(),
                    "note": if detected.is_some() { "a browser is available; nothing to do" } else { "call web_setup(do=browser, action=\"install\") to download one" },
                }))
            }
            "install" | "update" => {
                let release = prov.latest_stable().await?;
                self.remember_latest_stable(&release.version);
                // Progress is collected rather than streamed: it lands in the tool result so the
                // caller can see what a multi-minute download actually did.
                let mut log: Vec<String> = Vec::new();
                let installed = {
                    let mut sink = |line: String| {
                        tracing::info!("browser_setup: {line}");
                        log.push(line);
                    };
                    prov.install(&release, &mut sink).await?
                };
                svipall_core::config::update_in(
                    &svipall_core::config::home_dir(),
                    json!({"browser_path":installed.exe}),
                )?;
                Ok(json!({
                    "installed": installed,
                    "progress": log,
                    "note": "the next request uses the installed browser; existing sessions keep their browser",
                }))
            }
            "remove" => {
                let freed = prov.remove_all()?;
                let mut patch = json!({"browser_auto_install":false});
                if std::path::Path::new(&self.cfg.browser_path)
                    .starts_with(crate::browser::managed_browser_dir())
                {
                    patch["browser_path"] = json!("");
                }
                svipall_core::config::update_in(&svipall_core::config::home_dir(), patch)?;
                Ok(json!({"removed": true, "freed_bytes": freed}))
            }
            other => anyhow::bail!("unknown action '{other}' (status|install|update|remove)"),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn solve_and_continue(
        &self,
        params: Parameters<SolveAndContinueParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.solve_and_continue_json(params.0).await.map_err(err)?)
    }

    /// `solve_and_continue` without the protocol wrapper, for the REST API and tests.
    pub async fn solve_and_continue_json(
        &self,
        p: SolveAndContinueParams,
    ) -> anyhow::Result<Value> {
        self.solve_and_continue_unmasked(p)
            .await
            .map(mask_known_own_ip)
    }

    async fn solve_and_continue_unmasked(
        &self,
        p: SolveAndContinueParams,
    ) -> anyhow::Result<Value> {
        self.charge_visit(&p.url, BrowserTier::Real, None).await?;
        let engine = match &self.solver_state {
            Some(st) => SolveEngine::with_state(self.pool.clone(), &self.cfg, st.clone()),
            None => SolveEngine::new(self.pool.clone(), &self.cfg),
        };
        let wait = Duration::from_secs(p.timeout_s.unwrap_or(120));
        let crate::solver_engine::InPlace {
            html,
            final_url,
            solved,
            status,
            challenged,
            behind,
        } = engine
            .solve_in_place(&p.url, p.profile.as_deref(), wait)
            .await?;

        let kind = p.extraction.as_deref().unwrap_or("markdown");
        let fp = WebFetchParams {
            url: final_url.clone(),
            extraction: Some(kind.to_string()),
            max_tokens: p.max_tokens,
            ..Default::default()
        };
        let wants = Self::wants_for(
            &fp,
            kind,
            "text/html",
            &final_url,
            false,
            Default::default(),
        );
        let parts = extraction::parse_page(&html, &wants);
        let view = PageView::new(&html, &parts.text);
        // Judged by the status the page itself answered with: a server's bare "403 Forbidden"
        // read as a 200 is a few words and no wall, and was reported as a solved challenge.
        let judged = crate::solver_engine::judged_status(status, &html, &parts.text);
        let (reason, wall) = match behind {
            crate::passage::Behind::Refused(s) => (
                Some(svipall_core::classify::origin_refusal(s)),
                WallKind::Origin,
            ),
            // What answered where the challenge was is the page, however little it says.
            crate::passage::Behind::Page => (None, WallKind::None),
            _ => classify_view(judged, &html, &view),
        };

        let mut value = json!({
            "url": p.url,
            "final_url": final_url,
            "solved": solved && reason.is_none(),
            "still_blocked": reason.is_some(),
            "wall_kind": format!("{:?}", wall).to_lowercase(),
            "title": parts.title,
        });
        // The challenge itself was passed, whatever stood behind it.
        if challenged && (reason.is_none() || wall == WallKind::Origin) {
            value["challenge_passed"] = json!(true);
        }
        if let Some(r) = reason {
            let obj = value.as_object_mut().expect("object");
            obj.insert("blocked_reason".into(), json!(r));
            obj.insert(
                "note".into(),
                json!(crate::steer::solve_did_not_clear(
                    &wall,
                    &domain_from_url(&final_url),
                    self.solver_state.is_some(),
                    self.dashboard(),
                )),
            );
        }
        let content = Self::render_content(&parts, &html, kind, "text/html", None);
        self.budget_into(&mut value, content, &fp);
        Ok(value)
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_diff(
        &self,
        params: Parameters<WebDiffParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.diff_json(params.0).await.map_err(err)?)
    }

    /// `web_diff` without the protocol wrapper, for the REST API and tests.
    pub async fn diff_json(&self, p: WebDiffParams) -> anyhow::Result<Value> {
        self.diff_json_unmasked(p).await.map(mask_known_own_ip)
    }

    async fn diff_json_unmasked(&self, p: WebDiffParams) -> anyhow::Result<Value> {
        if !(p.url.starts_with("http://") || p.url.starts_with("https://")) {
            anyhow::bail!(crate::steer::needs_http_url(
                "web_watch action=diff",
                &p.url
            ));
        }
        let Some(store) = self.store.clone() else {
            anyhow::bail!("the page cache is unavailable, so there is nothing to compare against");
        };
        let before = store.get(&p.url);

        if p.refetch.unwrap_or(true) {
            // `refresh` forces a fetch and stores the result, which is what produces the comparison.
            let fetch = WebFetchParams {
                url: p.url.clone(),
                cache: Some("refresh".into()),
                ..Default::default()
            };
            let _ = self.fetch_json(fetch).await;
        }
        let after = store.get(&p.url);

        let (Some(before), Some(after)) = (before, after) else {
            // Not a change: nothing to compare against. `true` here answered "did it change?"
            // with yes on every first sight.
            return Ok(json!({
                "url": p.url,
                "changed": Value::Null,
                "first_seen": true,
                "note": "no earlier copy to compare against; this fetch is now the baseline",
            }));
        };

        let changed = before.content_hash != after.content_hash;
        // A set difference over blocks, not a longest-common-subsequence: reordering a page is
        // noise to a reader, and LCS is quadratic for no gain here.
        let old_blocks: HashSet<&str> = budget::blocks(&before.markdown).into_iter().collect();
        let new_blocks: HashSet<&str> = budget::blocks(&after.markdown).into_iter().collect();
        let added: Vec<&&str> = new_blocks.difference(&old_blocks).take(40).collect();
        let removed: Vec<&&str> = old_blocks.difference(&new_blocks).take(40).collect();

        Ok(json!({
            "url": p.url,
            "changed": changed,
            "similarity": svipall_core::dedup::similarity(before.simhash, after.simhash),
            "previous_fetched_at": before.fetched_at,
            "fetched_at": after.fetched_at,
            "title_changed": before.title != after.title,
            "added": added,
            "removed": removed,
            "versions_known": store.versions(&p.url, 20).len(),
        }))
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = true))]
    async fn web_map(&self, params: Parameters<WebMapParams>) -> Result<CallToolResult, McpError> {
        ok(self.map_json(params.0).await.map_err(err)?)
    }

    /// The map itself, so the CLI and the tests can call it without the MCP wrapper.
    pub async fn map_json(&self, p: WebMapParams) -> anyhow::Result<Value> {
        let limit = p.limit.unwrap_or(1000).min(50_000);
        // A conventional location is a guess, and every guess is a visit. On a site with no
        // sitemap, no llms.txt and no feed there were twelve of them, which is a host's whole
        // window: the home page, the one source that had anything, was then refused, and so was
        // every page the caller meant to read next. So unless the caller named the sources, the
        // guesses share half the window, most likely location first, and the rest are left
        // untried and said to be.
        let guess_budget = if p.sources.is_some() {
            usize::MAX
        } else {
            (self.cfg.request_limit as usize / 2).max(2)
        };
        let mut guesses = 0usize;
        let mut untried = 0usize;
        let sources: Vec<String> = p.sources.unwrap_or_else(|| {
            ["robots", "sitemap", "llms", "feeds", "links"]
                .map(String::from)
                .to_vec()
        });
        let want = |s: &str| sources.iter().any(|x| x.eq_ignore_ascii_case(s));

        let base = url::Url::parse(&p.url)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .ok_or_else(|| {
                anyhow::anyhow!(crate::steer::needs_http_url("web_crawl map", &p.url))
            })?;
        // With its port: a site on `:8080` has its robots.txt and feeds there too.
        let origin = base.origin().ascii_serialization();
        let mut urls: Vec<Value> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut sitemaps: Vec<String> = Vec::new();
        let mut feeds: Vec<String> = Vec::new();
        let mut robots_info = json!({"present": false});
        let mut notes: Vec<String> = Vec::new();

        // A file the site actually serves, or nothing. A 404 page, a wall, or the application
        // shell a single-page site answers every path with all carry `content` too, and reading
        // one as robots rules or a sitemap is how `robots.present` came to be true on a site
        // without one.
        let get = |u: String| async move {
            let r = self
                .fetch_json(WebFetchParams {
                    url: u,
                    extraction: Some("html".into()),
                    max_tier: Some("http".into()),
                    ..Default::default()
                })
                .await;
            let status = r.value["status"].as_u64().unwrap_or(0);
            if !(200..300).contains(&status) || r.value["blocked_reason"].is_string() {
                return None;
            }
            r.value
                .get("content")
                .and_then(|c| c.as_str())
                .filter(|c| !svipall_core::sitemap::looks_like_html(c))
                .map(str::to_string)
        };

        let mut robots: Option<svipall_core::Robots> = None;
        if want("robots") || want("sitemap") {
            if let Some(body) = get(format!("{origin}/robots.txt")).await {
                let parsed = svipall_core::Robots::parse(&body);
                robots_info = json!({
                    "present": true,
                    "allowed": parsed.allows("svipall", base.path()),
                    "crawl_delay_ms": parsed.crawl_delay("svipall").map(|d| d.as_millis() as u64),
                    "sitemaps": parsed.sitemaps.clone(),
                });
                sitemaps.extend(parsed.sitemaps.clone());
                robots = Some(parsed);
            }
        }

        if want("sitemap") {
            // Whatever robots.txt named, then the conventional locations.
            let mut queue: Vec<String> = sitemaps.clone();
            let guessing = queue.is_empty();
            if guessing {
                // Reversed, because the queue is popped: `/sitemap.xml` is tried first.
                queue.extend(
                    svipall_core::sitemap::SITEMAP_GUESSES
                        .iter()
                        .rev()
                        .map(|g| format!("{origin}{g}")),
                );
            }
            // The sitemap guesses may take half of what the guesses have, so a feed still gets
            // its turn.
            let sitemap_share = (guess_budget / 2).max(1);
            let mut documents = 0usize;
            // Bounded: a nested index could otherwise walk a site forever.
            while let Some(next) = queue.pop() {
                if documents >= 50 || urls.len() >= limit {
                    break;
                }
                if guessing && documents == 0 {
                    if guesses >= sitemap_share {
                        untried += 1;
                        continue;
                    }
                    guesses += 1;
                }
                let Some(body) = get(next.clone()).await else {
                    continue;
                };
                // The guesses are spellings of one file: the first that is there ends them.
                if guessing && documents == 0 {
                    queue.clear();
                }
                documents += 1;
                match svipall_core::sitemap::parse(body.as_bytes(), limit) {
                    Ok(svipall_core::sitemap::Sitemap::Index(children)) => {
                        if !sitemaps.contains(&next) {
                            sitemaps.push(next);
                        }
                        queue.extend(children.into_iter().take(50));
                    }
                    Ok(svipall_core::sitemap::Sitemap::Urls(entries)) => {
                        if !sitemaps.contains(&next) {
                            sitemaps.push(next);
                        }
                        for e in entries {
                            if urls.len() >= limit || !seen.insert(e.url.clone()) {
                                continue;
                            }
                            urls.push(
                                json!({"url": e.url, "lastmod": e.lastmod, "source": "sitemap"}),
                            );
                        }
                    }
                    Err(_) => {}
                }
            }
        }

        // The site's own list of the pages worth reading, where it publishes one.
        if want("llms") && urls.len() < limit && guesses >= guess_budget {
            untried += 1;
        } else if want("llms") && urls.len() < limit {
            guesses += 1;
            if let Some(body) = get(format!("{origin}{}", svipall_core::sitemap::LLMS_TXT)).await {
                for l in svipall_core::sitemap::parse_llms_txt(&body, &origin, limit) {
                    if urls.len() >= limit || !seen.insert(l.url.clone()) {
                        continue;
                    }
                    urls.push(json!({"url": l.url, "title": l.title, "source": "llms"}));
                }
            }
        }

        if want("feeds") {
            for guess in svipall_core::sitemap::FEED_GUESSES {
                if urls.len() >= limit {
                    break;
                }
                if guesses >= guess_budget {
                    untried += 1;
                    continue;
                }
                guesses += 1;
                let Some(body) = get(format!("{origin}{guess}")).await else {
                    continue;
                };
                if let Ok(items) = svipall_core::sitemap::parse_feed(body.as_bytes(), 200) {
                    if items.is_empty() {
                        continue;
                    }
                    feeds.push(format!("{origin}{guess}"));
                    for it in items {
                        if urls.len() >= limit || !seen.insert(it.url.clone()) {
                            continue;
                        }
                        let mut row = json!({
                            "url": it.url, "title": it.title,
                            "lastmod": it.published, "source": "feed"
                        });
                        // A podcast's episode is its recording: `web_fetch` reads that address
                        // for what is said, and a published transcript before it.
                        if let Some(e) = it.enclosure {
                            row["enclosure"] =
                                json!({"url": e.url, "mime": e.mime, "duration": e.duration});
                        }
                        if let Some(t) = it.transcript {
                            row["transcript"] = json!(t);
                        }
                        urls.push(row);
                    }
                }
            }
        }

        if want("links") && urls.len() < limit {
            // Never answered from the cache: a stored page is its markdown, not its links, so a
            // hit or a 304 came back with none and the map said the home page linked nowhere.
            // `refresh` fetches it and keeps the copy current for whoever reads it next.
            let mut out = self
                .fetch_json_opts(
                    WebFetchParams {
                        url: p.url.clone(),
                        cache: Some("refresh".into()),
                        ..Default::default()
                    },
                    true,
                )
                .await;
            // A navigation that a script draws has no links in the markup. The http tier
            // delivering a page with none is the sign; one rendered visit is the answer.
            let delivered = out.value["blocked_reason"].is_null()
                && (200..300).contains(&out.value["status"].as_u64().unwrap_or(0));
            if out.links.is_empty() && delivered && out.value["tier_used"] == "http" {
                if self.pool.available() && self.cfg.max_tier != "http" {
                    let rendered = self
                        .fetch_json_opts(
                            WebFetchParams {
                                url: p.url.clone(),
                                mode: Some("browser".into()),
                                cache: Some("bypass".into()),
                                ..Default::default()
                            },
                            true,
                        )
                        .await;
                    if !rendered.links.is_empty() {
                        notes.push(
                            "the page's markup has no links; they were read from a rendered visit"
                                .into(),
                        );
                        out = rendered;
                    }
                } else {
                    notes.push(
                        "the page's markup has no links and no browser tier is available to render it"
                            .into(),
                    );
                }
            }
            // A home page the limiter or a wall kept back is why there are no links, and a map
            // that says nothing about it reads as a site that links nowhere.
            if let Some(why) = out.value["blocked_reason"].as_str() {
                notes.push(format!(
                    "the home page was not read ({why}), so its links are missing: {}",
                    out.value["note"].as_str().unwrap_or("see web_status")
                ));
            }
            for link in out.links {
                if urls.len() >= limit || !seen.insert(link.clone()) {
                    continue;
                }
                urls.push(json!({"url": link, "source": "links"}));
            }
        }
        if untried > 0 {
            notes.push(format!(
                "{untried} conventional sitemap and feed locations were not tried, to leave this host visits in its window; name `sources` (sitemap, llms, feeds) to try all of one"
            ));
        }

        if let Some(inc) = &p.include {
            urls.retain(|u| u["url"].as_str().unwrap_or("").contains(inc.as_str()));
        }
        // Anything robots.txt disallows is flagged rather than removed: the caller may have a
        // reason to look at it, and hiding it would be a silent edit of their results.
        if let Some(r) = &robots {
            for u in &mut urls {
                if let Some(s) = u["url"].as_str() {
                    if let Ok(parsed) = url::Url::parse(s) {
                        let path = match parsed.query() {
                            Some(q) => format!("{}?{}", parsed.path(), q),
                            None => parsed.path().to_string(),
                        };
                        if !r.allows("svipall", &path) {
                            u["robots_disallowed"] = json!(true);
                        }
                    }
                }
            }
        }

        // The sources that produced a URL in this answer, and no others. A source that was asked
        // and found nothing is not a source that was used.
        let mut used: Vec<&str> = Vec::new();
        for u in &urls {
            if let Some(s) = u["source"].as_str() {
                if !used.contains(&s) {
                    used.push(s);
                }
            }
        }
        let mut out = json!({
            "domain": domain_from_url(&p.url),
            "sources_used": used,
            "count": urls.len(),
            "urls": urls,
            "sitemaps": sitemaps,
            "feeds": feeds,
            "robots": robots_info,
        });
        if !notes.is_empty() {
            out["note"] = json!(notes.join("; "));
        }
        Ok(out)
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn browser_close(
        &self,
        params: Parameters<BrowserSessionParams>,
    ) -> Result<CallToolResult, McpError> {
        match self.pool.close_session(&params.0.session_id).await {
            Ok(()) => ok(json!({"closed": params.0.session_id})),
            Err(_) => ok(json!({"error": crate::steer::unknown_session(&params.0.session_id)})),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn web_login(
        &self,
        params: Parameters<WebLoginParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        if !self.pool.available() {
            return ok(json!({"error": no_browser_hint(), "wall_kind": "no_browser"}));
        }
        let domain = domain_from_url(&p.url);
        let (name, dir) = match &p.profile {
            Some(n) => (n.clone(), named_profile(n)),
            None => (
                format!("auto:{}", domain),
                PathBuf::from(svipall_core::auto_profile_path(&p.url, true)),
            ),
        };
        let timeout = Duration::from_secs(p.timeout_s.unwrap_or(300).clamp(10, 3600));
        match self.pool.login(&p.url, dir.clone(), timeout).await {
            Ok(closed) => ok(
                json!({"profile": name, "path": dir.to_string_lossy(), "closed_by_user": closed,
                "note": if p.profile.is_some() { "Pass profile=NAME to web_fetch / web_view / browser to reuse these cookies." } else { "Saved in the domain auto profile: real and warm tiers use it automatically." }}),
            ),
            Err(e) => ok(json!({"error": chain(&e)})),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn web_route(
        &self,
        params: Parameters<WebRouteParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.route_json(params.0).await.map_err(err)?)
    }

    /// `web_route` without the protocol wrapper, for the CLI and tests.
    pub async fn route_json(&self, p: WebRouteParams) -> anyhow::Result<Value> {
        if p.check.unwrap_or(false) {
            return self.check_exits(&p).await;
        }
        let home = svipall_core::config::home_dir();
        let _ = std::fs::create_dir_all(&home);
        let file = home.join("proxies.json");
        // Through `ROUTES`, never the file: the fetch path reads its cache, and a write past it
        // left a removed route in use and a new one ignored until the cache next looked at disk.
        let routes = &svipall_core::store::ROUTES;
        if let Some(domain) = p.domain {
            let domain = domain.trim().trim_start_matches("www.").to_lowercase();
            if p.remove.unwrap_or(false) {
                routes.remove(&domain);
                svipall_core::exits::set_pool(&domain, &[]);
                svipall_core::exits::forget(&domain);
            } else if let Some(pool) = p.proxies.filter(|p| !p.is_empty()) {
                if let Some(bad) = pool.iter().find_map(|x| crate::steer::not_a_proxy(x)) {
                    anyhow::bail!(bad);
                }
                // A pool: every exit's country is declared alongside it, by position.
                let countries = p.countries.unwrap_or_default();
                for (i, proxy) in pool.iter().enumerate() {
                    let cc = countries.get(i).or(p.country.as_ref());
                    if let Some(cc) = cc {
                        if !svipall_core::store::set_proxy_region(proxy, cc) {
                            anyhow::bail!(
                                "unknown country {cc:?}. Known: {}",
                                svipall_core::geo::known_countries()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            );
                        }
                    }
                }
                svipall_core::exits::set_pool(&domain, &pool);
                svipall_core::exits::forget(&domain);
                routes.insert(&domain, &pool[0]);
            } else if let Some(proxy) = p.proxy {
                if let Some(bad) = crate::steer::not_a_proxy(&proxy) {
                    anyhow::bail!(bad);
                }
                svipall_core::exits::set_pool(&domain, &[]);
                if let Some(cc) = p.country.as_deref() {
                    if !svipall_core::store::set_proxy_region(&proxy, cc) {
                        anyhow::bail!(
                            "unknown country {cc:?}. Known: {}",
                            svipall_core::geo::known_countries()
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
                routes.insert(&domain, &proxy);
            }
        }
        Ok(json!({
            "routes": routes.as_map(),
            "pools": svipall_core::exits::pools(),
            "exit_strategy": self.cfg.exit_strategy,
            "file": file.to_string_lossy(),
            "proxy_regions": svipall_core::store::PROXY_REGIONS.as_map(),
        }))
    }

    /// Check the exits configured for a domain, without any third-party service.
    ///
    /// Coherence, not location: does the exit answer, how fast, does its scheme leak DNS. The
    /// country is what the operator declared; nothing here calls a geolocation API. A `socks5://`
    /// exit is flagged because it resolves names on this machine — the fix is `socks5h://`, which
    /// resolves at the exit, and svipall says so rather than leaking quietly.
    async fn check_exits(&self, p: &WebRouteParams) -> anyhow::Result<Value> {
        let domain = p
            .domain
            .as_deref()
            .map(|d| d.trim().trim_start_matches("www.").to_lowercase());
        let exits: Vec<String> = match &domain {
            Some(d) => svipall_core::exits::exits_for(d),
            // No domain: check every configured route.
            None => self.routes().into_values().collect(),
        };
        if exits.is_empty() {
            anyhow::bail!(
                "no exits configured{}",
                domain.map(|d| format!(" for {d}")).unwrap_or_default()
            );
        }
        // A neutral, cheap endpoint the operator can override. Not wired to any provider: it is
        // just a page fetched through the proxy to prove the proxy carries traffic.
        let url = p
            .check_url
            .clone()
            .unwrap_or_else(|| "https://example.com/".to_string());
        let mut results = Vec::new();
        for proxy in exits {
            let scheme_leak = proxy.starts_with("socks5://");
            let identity =
                svipall_core::exits::identity_for_exit(&self.http_identity, Some(&proxy));
            let fetcher = build_fetcher(
                &identity,
                Engine::resolve(&self.cfg.http_engine),
                Some(&proxy),
            );
            let started = std::time::Instant::now();
            let req = HttpRequest {
                url: url.clone(),
                method: "GET".into(),
                headers: identity.nav_headers(),
                body: None,
            };
            let outcome = tokio::time::timeout(Duration::from_secs(20), fetcher.send(req)).await;
            let (ok, status, ms, error) = match outcome {
                Ok(Ok(resp)) => (
                    (200..500).contains(&resp.status),
                    resp.status,
                    started.elapsed().as_millis() as u64,
                    None,
                ),
                Ok(Err(e)) => (
                    false,
                    0,
                    started.elapsed().as_millis() as u64,
                    Some(e.to_string()),
                ),
                Err(_) => (false, 0, 20_000, Some("timed out".to_string())),
            };
            let region = svipall_core::store::region_for_proxy(&proxy).map(|r| r.country);
            results.push(json!({
                "exit": proxy,
                "ok": ok,
                "status": status,
                "ms": ms,
                "declared_country": region,
                "dns_leak": scheme_leak,
                "error": error,
                "note": scheme_leak.then_some("socks5:// resolves DNS on this machine; use socks5h:// so the exit resolves it"),
            }));
        }
        Ok(json!({
            "checked": url,
            "domain": domain,
            "exits": results,
        }))
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn web_status(
        &self,
        params: Parameters<WebStatusParams>,
    ) -> Result<CallToolResult, McpError> {
        ok(self.status_json(params.0).await.map_err(err)?)
    }

    /// What this installation has learned, without the MCP wrapper.
    pub async fn status_json(&self, params: WebStatusParams) -> anyhow::Result<Value> {
        if let Some(patch) = &params.configure {
            let object = patch
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("configure must be an object"))?;
            for key in object.keys() {
                anyhow::ensure!(
                    [
                        "browser_identity",
                        "auto_native_fallback",
                        "auto_max_attempts",
                        "request_limit",
                        "request_window_seconds",
                        "request_cooldown_seconds",
                        "request_min_interval_ms",
                        "browser_auto_install",
                        "browser_path",
                        "max_tier",
                        "browser_timeout_ms",
                        "warm_wait_ms",
                        "warm_max_wait_ms",
                        "warm_adaptive",
                        "warm_keep_max",
                        "warm_keep_secs",
                        "browser_idle_secs",
                        "parallelism",
                        "locale",
                        "timezone",
                        "block_ads",
                        "http_engine",
                        "http_firefox",
                        "http3"
                    ]
                    .contains(&key.as_str()),
                    "{key} is not a live browser policy setting; configure it through the CLI"
                );
            }
            let cfg =
                svipall_core::config::update_in(&svipall_core::config::home_dir(), patch.clone())?;
            let mut value = serde_json::to_value(cfg)?;
            value["api_key"] = json!("[redacted]");
            return Ok(
                json!({"saved":true,"config":value,"applies":"next request; existing sessions retain their policy"}),
            );
        }
        // An action answers with what it did. The whole report on top of it was eleven thousand
        // characters nobody had asked for.
        let mut done = serde_json::Map::new();
        if let Some(d) = &params.clear_cooldown {
            // Every kind of hold on the domain: the hard-block cooldown, the server's backoff and
            // its strikes in the shared ledger, the visit window, and a remembered failed walk.
            let cooldown = svipall_core::clear_cooldown(d);
            let ledger = match self.traffic.as_ref() {
                Ok(l) => json!(l.clear(d)?),
                Err(e) => json!(format!("traffic ledger unavailable: {e}")),
            };
            // An operator resetting a domain means a clean start, and a page held from before the
            // block is not one.
            self.pool
                .release_kept(|k| k.contains(&format!("|{d}|")))
                .await;
            done.insert(
                "cleared_cooldown".into(),
                json!({"domain": d, "hard_block_cooldown": cooldown, "ledger": ledger,
                    "scope": "every session on this machine"}),
            );
        }
        if let Some(d) = &params.forget_tier {
            svipall_core::forget_tier(d);
            svipall_core::automatic::forget(d);
            svipall_core::lane::forget(d);
            done.insert("forgot_tier".into(), json!(d));
        }
        if let Some(d) = &params.clear_budget {
            svipall_core::reputation::clear(d);
            done.insert("cleared_budget".into(), json!(d));
        }
        if let (Some(what), Some(store)) = (&params.clear_cache, &self.store) {
            let n = match what {
                Value::String(domain) => store.clear(Some(domain)),
                _ => store.clear(None),
            };
            done.insert("cache_cleared".into(), json!(n));
        }
        let wanted: Vec<String> = params
            .sections
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if !done.is_empty() && wanted.is_empty() {
            return Ok(Value::Object(done));
        }
        let mut status = if done.is_empty() {
            self.status_summary().await
        } else {
            Value::Object(done)
        };
        for name in self.status_sections(&wanted) {
            let section = self.status_section(name).await;
            if let (Some(obj), Some(add)) = (status.as_object_mut(), section.as_object()) {
                obj.extend(add.clone());
            }
        }
        let unknown: Vec<&String> = wanted
            .iter()
            .filter(|w| w.as_str() != "all" && !STATUS_SECTIONS.contains(&w.as_str()))
            .collect();
        if !unknown.is_empty() {
            status["unknown_sections"] = json!(unknown);
            status["known_sections"] = json!(STATUS_SECTIONS);
        }
        Ok(status)
    }

    fn status_sections(&self, wanted: &[String]) -> Vec<&'static str> {
        if wanted.iter().any(|w| w == "all") {
            return STATUS_SECTIONS.to_vec();
        }
        STATUS_SECTIONS
            .iter()
            .copied()
            .filter(|s| wanted.iter().any(|w| w == s))
            .collect()
    }

    /// What is in the way right now, and where to look for the rest.
    async fn status_summary(&self) -> Value {
        let (pending, solving, solved) = if let Some(state) = &self.solver_state {
            state.db_pool.read().await.stats()
        } else {
            (0, 0, 0)
        };
        let now = svipall_core::automatic::now();
        json!({
            "home": svipall_core::config::home_dir().to_string_lossy(),
            "version": env!("CARGO_PKG_VERSION"),
            "cooldowns": svipall_core::list_cooldowns(),
            "server_holds_active": self.traffic.as_ref().as_ref().ok().and_then(|l| l.active_holds(now).ok()),
            "request_limits": {"visits":self.cfg.request_limit,"window_seconds":self.cfg.request_window_seconds,
                "backoff_max_seconds":self.cfg.request_cooldown_seconds,"minimum_interval_ms":self.cfg.request_min_interval_ms,
                "scope":"top-level visits per site and exit, shared by every session on this machine",
                "ledger_available":self.traffic.is_ok()},
            "identity": self.cfg.browser_identity,
            "browser": {"available": self.pool.available(), "chrome_major": self.pool.browser_major(), "advice": self.pool.advice(self.latest_stable_major())},
            "solver": {"pending": pending, "solving": solving, "solved": solved, "dashboard": self.dashboard_url.as_deref()},
            "sections": format!("more with sections=all or any of: {}", STATUS_SECTIONS.join(", ")),
        })
    }

    async fn status_section(&self, name: &str) -> Value {
        match name {
            "holds" => json!({"cooldowns": svipall_core::list_cooldowns()}),
            // Read only under emulated and native identity: under auto the ladder learns per
            // route instead, and showing a file nothing reads would explain nothing.
            "tiers" => {
                let mut v = json!({
                    "automatic": {"identity":self.cfg.browser_identity,
                        "native_last_resort":self.cfg.auto_native_fallback,"max_attempts":self.cfg.auto_max_attempts,
                        "learning":"local per route family, exit and environment; emulated first; evidence expires after 24 hours"},
                });
                if self.cfg.browser_identity != "auto" {
                    v["domain_tiers"] = json!(svipall_core::load_tiers());
                }
                v
            }
            "exits" => json!({
                "proxy_routes": self.routes(),
                "exit_pools": svipall_core::exits::pools(),
                "exit_health": svipall_core::exits::status(),
                "tunnels": crate::tunnels::status(),
            }),
            "reputation" => json!({"reputation": svipall_core::reputation::status()}),
            // Three separate things, and a caller wondering why a site with an `Alt-Svc` is still
            // being fetched over TCP needs to see which of them is false.
            "h3" => json!({
                "h3_offered_by": self.store.as_ref().map(|s| svipall_core::altsvc::offered(s, chrono::Utc::now().timestamp())),
                "http3": {
                    "built": svipall_http::http3_available(),
                    "enabled": self.cfg.http3,
                    "in_use": self.cfg.http3 && svipall_http::http3_available(),
                },
            }),
            "browser" => json!({
                "browser": {"executable": self.pool.executable(), "available": self.pool.available(), "chrome_major": self.pool.browser_major(), "advice": self.pool.advice(self.latest_stable_major()), "open": self.pool.open_browsers().await, "sessions": self.pool.session_ids().await, "kept": self.pool.kept_pages().await},
                "http_engine": svipall_http::engine_report(self.fetcher.engine()),
                // A host with no usable GPU is not a fingerprint svipall can spoof away: Chrome
                // falls back to a software rasteriser, and `SwiftShader`/`llvmpipe` in the WebGL
                // renderer is the signature of a server or a VM. Named here rather than hidden.
                "gpu": {
                    "renderer": self.identity.webgl_renderer,
                    "software": svipall_core::coherence::is_software_renderer(&self.identity.webgl_renderer),
                    "note": svipall_core::coherence::is_software_renderer(&self.identity.webgl_renderer)
                        .then_some("no usable GPU: the WebGL renderer is a software rasteriser, which reads as a server or a VM to every site that checks"),
                },
            }),
            "cache" => json!({"cache": self.store.as_ref().map(|s| json!({
                "pages": s.page_count(),
                "bytes": s.size_bytes(),
                "path": svipall_core::cache::db_path().to_string_lossy(),
            }))}),
            "crawls" => {
                json!({"resumable_crawls": self.store.as_ref().map(|s| s.resumable_crawls().into_iter()
                .map(|(id, url, pending)| json!({"crawl_id": id, "start_url": url, "pending": pending}))
                .collect::<Vec<_>>())})
            }
            "profiles" => {
                let profiles: Vec<String> =
                    std::fs::read_dir(svipall_core::profiles::profiles_dir())
                        .map(|rd| {
                            rd.flatten()
                                .filter(|e| e.path().is_dir())
                                .map(|e| e.file_name().to_string_lossy().to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                let auto_profiles = std::fs::read_dir(svipall_core::profiles::auto_profiles_dir())
                    .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).count())
                    .unwrap_or(0);
                json!({"profiles": profiles, "auto_profiles": auto_profiles, "secrets": crate::secrets::names()})
            }
            "solver" => {
                let (pending, solving, solved) = if let Some(state) = &self.solver_state {
                    state.db_pool.read().await.stats()
                } else {
                    (0, 0, 0)
                };
                // Which challenge types are actually working, from the reports callers send back.
                let outcomes: Vec<Value> = match &self.solver_state {
                    Some(state) => state
                        .db_pool
                        .read()
                        .await
                        .outcomes_by_type()
                        .into_iter()
                        .map(|(kind, solved, failed)| json!({"type": kind, "solved": solved, "failed": failed}))
                        .collect(),
                    None => Vec::new(),
                };
                json!({"solver": {"pending": pending, "solving": solving, "solved": solved, "dashboard": self.dashboard_url.as_deref(), "outcomes_by_type": outcomes}})
            }
            // Which models answer, and which copy: the operator's file or the embedded one.
            "models" => json!({"models": {
                "embedded": svipall_models::compiled_in(),
                "grid": crate::grid::locate().map(|l| l.describe()).or_else(|| crate::grid::available().then(|| "detector standing in".to_string())),
                "detect": crate::detect::locate().map(|l| l.describe()),
                "segment": crate::segment::locate().map(|l| l.describe()),
                "ocr": crate::ocr::locate().map(|l| l.describe()),
                "audio": crate::audio::locate().map(|l| l.describe()),
                "zeroshot": crate::zeroshot::available(),
                "asr": crate::asr::available(),
                "read": crate::read_text::available(),
                "substance": crate::substance::locate().map(|l| l.describe()),
            }}),
            "identity" => json!({
                "identity": {"mode": self.cfg.browser_identity, "chrome_major": self.identity.chrome_major, "user_agent": self.identity.user_agent, "os": self.identity.os, "timezone": self.identity.timezone, "locale": self.identity.accept_language},
                "config": {"max_tier": self.cfg.max_tier, "browser_timeout_ms": self.cfg.browser_timeout_ms, "warm_wait_ms": self.cfg.warm_wait_ms, "parallelism": self.cfg.parallelism},
            }),
            _ => json!({}),
        }
    }

    // --- Captcha tools ---

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn solve_image_captcha(
        &self,
        params: Parameters<SolveImageParams>,
    ) -> Result<CallToolResult, McpError> {
        let state = self
            .solver_state
            .as_ref()
            .ok_or_else(|| McpError::internal_error("solver not available", None))?;
        let is_base64 = params
            .0
            .is_base64
            .unwrap_or(!params.0.image.starts_with("http"));
        let image_data = if is_base64 {
            params.0.image.clone()
        } else {
            match self
                .fetcher
                .send(HttpRequest::get(params.0.image.clone()))
                .await
            {
                Ok(r) => {
                    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &r.body)
                }
                Err(e) => return Err(err(e)),
            }
        };
        let db = state.db_pool.read().await;
        let rec = db
            .create_job("ImageToText", None, None, Some(&image_data))
            .map_err(err)?;
        let task_id = rec.task_id.clone();
        drop(db);
        state.queue.push(SolverJob {
            task_id: task_id.clone(),
            job_type: JobType::ImageToText,
            sitekey: None,
            page_url: None,
            image_data: Some(image_data),
            created_at: chrono::Utc::now(),
        });
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let db = state.db_pool.read().await;
            if let Ok(Some(r)) = db.get_by_task_id(&task_id) {
                if r.status == "solved" {
                    return ok(json!({"taskId": task_id, "status": "solved", "text": r.text}));
                }
                if r.status == "failed" {
                    return Err(McpError::internal_error(
                        r.error.unwrap_or_else(|| "solver failed".to_string()),
                        None,
                    ));
                }
            }
        }
        ok(
            json!({"taskId": task_id, "status": "processing", "note": "CAPCHA_NOT_READY — poll captcha task_id"}),
        )
    }

    async fn enqueue(
        &self,
        kind: &str,
        job_type: JobType,
        sitekey: String,
        page_url: String,
    ) -> Result<CallToolResult, McpError> {
        // An empty sitekey used to be queued for a person at the dashboard, who could do nothing
        // with it either.
        if let Some(why) = crate::steer::widget_request_error(&sitekey, &page_url) {
            return Err(McpError::invalid_params(why, None));
        }
        let state = self
            .solver_state
            .as_ref()
            .ok_or_else(|| McpError::internal_error("solver not available", None))?;
        let db = state.db_pool.read().await;
        let rec = db
            .create_job(kind, Some(&sitekey), Some(&page_url), None)
            .map_err(err)?;
        let task_id = rec.task_id.clone();
        drop(db);
        state.queue.push(SolverJob {
            task_id: task_id.clone(),
            job_type,
            sitekey: Some(sitekey),
            page_url: Some(page_url),
            image_data: None,
            created_at: chrono::Utc::now(),
        });
        ok(
            json!({"taskId": task_id, "status": "processing", "note": format!("poll captcha task_id; humans can solve at {}", self.dashboard())}),
        )
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn solve_recaptcha_v2(
        &self,
        params: Parameters<SolveRecaptchaV2Params>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        self.enqueue("RecaptchaV2", JobType::RecaptchaV2, p.sitekey, p.page_url)
            .await
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn solve_turnstile(
        &self,
        params: Parameters<SolveTurnstileParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        self.enqueue("Turnstile", JobType::Turnstile, p.sitekey, p.page_url)
            .await
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = true))]
    async fn solve_hcaptcha(
        &self,
        params: Parameters<SolveHCaptchaParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        self.enqueue("HCaptcha", JobType::HCaptcha, p.sitekey, p.page_url)
            .await
    }

    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn captcha_status(
        &self,
        params: Parameters<CaptchaStatusParams>,
    ) -> Result<CallToolResult, McpError> {
        let state = self
            .solver_state
            .as_ref()
            .ok_or_else(|| McpError::internal_error("solver not available", None))?;
        let db = state.db_pool.read().await;
        let rec = db.get_by_task_id(&params.0.task_id).map_err(err)?;
        match rec {
            Some(r) => ok(
                json!({"taskId": r.task_id, "status": r.status, "token": r.token, "text": r.text, "error": r.error}),
            ),
            None => Err(McpError::internal_error(
                crate::steer::unknown_task(&params.0.task_id),
                None,
            )),
        }
    }

    #[tool(annotations(read_only_hint = false, open_world_hint = false))]
    async fn report_captcha(
        &self,
        params: Parameters<ReportCaptchaParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        tracing::info!(task_id = %p.task_id, good = p.good, note = p.note.as_deref().unwrap_or(""), "captcha report");
        let Some(state) = &self.solver_state else {
            return Err(err("solver unavailable"));
        };
        let db = state.db_pool.read().await;
        let Some(job) = db.get_by_task_id(&p.task_id).map_err(err)? else {
            return Err(err(crate::steer::unknown_task(&p.task_id)));
        };
        // The report used to be acknowledged and thrown away. Recording it is what lets the solver
        // know a token was refused, and lets `web_status` say which challenge types are working.
        if p.good {
            db.record_report(&p.task_id, true, p.note.as_deref())
                .map_err(err)?;
        } else {
            let attempts = db.bump_attempts(&p.task_id);
            db.record_report(&p.task_id, false, p.note.as_deref())
                .map_err(err)?;
            return ok(json!({
                "taskId": p.task_id,
                "good": false,
                "recorded": true,
                "attempts": attempts,
                "job_type": job.job_type,
                "note": if attempts >= 3 {
                    "this challenge has been refused repeatedly; captcha with url solves it on \
                     the page itself, which avoids the session binding a bare token cannot carry"
                } else {
                    "recorded; retrying may work, and captcha with url avoids the token being \
                     bound to a different session"
                },
            }));
        }
        ok(json!({"taskId": p.task_id, "good": true, "recorded": true, "job_type": job.job_type}))
    }
}

/// One row per extracted item or table row across crawled pages, each row carrying the `url` of
/// the page it came from. Table rows are keyed by their header cells, `col1`.. where a header is
/// missing.
fn flatten_rows(pages: &[Value]) -> Vec<Value> {
    let mut rows = Vec::new();
    for page in pages {
        let url = page["url"].clone();
        if let Some(items) = page["extracted"]["items"].as_array() {
            for item in items {
                let mut row = serde_json::Map::new();
                row.insert("url".into(), url.clone());
                if let Some(fields) = item.as_object() {
                    for (k, v) in fields {
                        row.insert(k.clone(), v.clone());
                    }
                }
                rows.push(Value::Object(row));
            }
        }
        if let Some(tables) = page["tables"].as_array() {
            for (t, table) in tables.iter().enumerate() {
                let header: Vec<String> = table["header"]
                    .as_array()
                    .map(|h| {
                        h.iter()
                            .map(|c| c.as_str().unwrap_or_default().trim().to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                for cells in table["rows"].as_array().into_iter().flatten() {
                    let mut row = serde_json::Map::new();
                    row.insert("url".into(), url.clone());
                    row.insert("table".into(), json!(t + 1));
                    for (i, cell) in cells.as_array().into_iter().flatten().enumerate() {
                        let key = header
                            .get(i)
                            .filter(|h| !h.is_empty())
                            .cloned()
                            .unwrap_or_else(|| format!("col{}", i + 1));
                        row.insert(key, cell.clone());
                    }
                    rows.push(Value::Object(row));
                }
            }
        }
    }
    rows
}

/// Strip what schemars emits and no client validates: `$schema` and `title` at the root,
/// `"default": null`, `nullable`, the integer `format` and a `minimum` of 0 on every optional
/// field. Measured on the full list it was a third of the characters, and every one of them is
/// read past by the model. Descriptions, types, `required` and real defaults stay.
pub fn slim_schema(schema: &mut serde_json::Map<String, Value>) {
    schema.remove("$schema");
    schema.remove("title");
    // The struct's doc comment: at best the tool description again, at worst a note to whoever
    // maintains the struct. The tool's own description is the one the model reads.
    schema.remove("description");
    fn slim(v: &mut Value) {
        let Value::Object(m) = v else { return };
        if m.get("default").is_some_and(Value::is_null) {
            m.remove("default");
        }
        m.remove("nullable");
        m.remove("format");
        if m.get("minimum") == Some(&Value::from(0)) {
            m.remove("minimum");
        }
        // `Option<T>` on a `with =` type arrives as `anyOf: [T, {const: null}]`. Omitting the
        // field is how null is expressed; the model only needs T.
        if let Some(Value::Array(branches)) = m.get("anyOf") {
            let real: Vec<Value> = branches
                .iter()
                .filter(|b| b.get("const") != Some(&Value::Null))
                .cloned()
                .collect();
            if let [only] = real.as_slice() {
                let own_description = m.get("description").cloned();
                if let Value::Object(inner) = only {
                    m.remove("anyOf");
                    for (k, val) in inner {
                        m.insert(k.clone(), val.clone());
                    }
                    // The field's own doc wins over the type's.
                    if let Some(d) = own_description {
                        m.insert("description".into(), d);
                    }
                }
            } else {
                m.insert("anyOf".into(), Value::Array(real));
            }
        }
        for child in m.values_mut() {
            slim(child);
        }
    }
    for prop in schema
        .get_mut("properties")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|p| p.values_mut())
    {
        slim(prop);
    }
}

impl SvipallServer {
    /// The configuration this server runs with.
    pub fn cfg(&self) -> &Config {
        &self.cfg
    }

    /// What `call_tool` does, apart from journaling it.
    async fn serve_call(
        &self,
        mut request: CallToolRequestParam,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        // Read the arguments for what they mean before serde judges them, and refuse a key the
        // tool does not have: a call that ran without the limit its caller set is worse than one
        // that did not run. See `params`. A listed tool is checked against what the model was
        // shown and then rewritten onto the operation that carries it out (`surface`); an
        // operation called by its own name, as a 1.x client does, is checked against its own.
        let check = |tool: &str, schema: &serde_json::Map<String, Value>, args: &mut _| {
            let unknown = crate::params::normalize(schema, args);
            if unknown.is_empty() {
                return Ok(());
            }
            Err(McpError::invalid_params(
                crate::params::unknown_message(tool, &unknown, &crate::params::declared(schema)),
                None,
            ))
        };
        if let Some(schema) = crate::surface::listed_schema(request.name.as_ref()) {
            let mut args = request.arguments.take().unwrap_or_default();
            check(request.name.as_ref(), &schema, &mut args)?;
            let (operation, args) = crate::surface::translate(request.name.as_ref(), args)
                .map_err(|why| McpError::invalid_params(why, None))?;
            request.name = operation.into();
            request.arguments = Some(args);
        } else if let Some(route) = self.tool_router.map.get(request.name.as_ref()) {
            let schema = route.attr.input_schema.clone();
            let args = request.arguments.get_or_insert_with(Default::default);
            check(request.name.as_ref(), &schema, args)?;
        }
        let mut active = self.active().await.map_err(err)?;
        // Sessions opened before a policy change finish with their original browser.
        if let Some(id) = request
            .arguments
            .as_ref()
            .and_then(|a| a.get("session_id"))
            .and_then(Value::as_str)
        {
            if active.pool.session(id).await.is_none() {
                if let Some(live) = &self.live_policy {
                    for old in &live.lock().await.retired {
                        if old.pool.session(id).await.is_some() {
                            active = old.clone();
                            break;
                        }
                    }
                }
            }
        }
        let client = context
            .peer
            .peer_info()
            .map(|info| info.client_info.name.clone());
        let call =
            rmcp::handler::server::tool::ToolCallContext::new(active.as_ref(), request, context);
        let mut result = active.tool_router.call(call).await?;
        // Once per process, and never inside the Claude Code plugin, whose hook says it itself.
        if self.cfg.update_check {
            if let Some(notice) = crate::update::mcp_notice_once(client.as_deref()) {
                result
                    .content
                    .get_or_insert_with(Vec::new)
                    .push(Content::text(notice));
            }
        }
        Ok(result)
    }
}

impl ServerHandler for SvipallServer {
    async fn call_tool(
        &self,
        request: CallToolRequestParam,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        // Every call goes into the journal as the client received it, refusals and errors too.
        let started = std::time::Instant::now();
        let at = crate::journal::now_ms();
        let tool = request.name.to_string();
        let args = Value::Object(request.arguments.clone().unwrap_or_default());
        let info = context.peer.peer_info();
        let origin = crate::journal::Origin {
            entry: svipall_journal::Entry::Mcp,
            client: info.map(|i| i.client_info.name.clone()),
            client_version: info.map(|i| i.client_info.version.clone()),
            model: None,
        };
        // Claude Code names each tool call in `_meta`; its plugin hook reported the model under the
        // same id a moment ago (`svipall hook claude-call`), and the journal joins the two on it.
        let tool_use_id = context
            .meta
            .0
            .get("claudecode/toolUseId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let result = self.serve_call(request, context).await;
        let ms = started.elapsed().as_millis() as u64;
        let call = match &result {
            Ok(r) => {
                let text: String = r
                    .content
                    .iter()
                    .flatten()
                    .filter_map(|c| c.raw.as_text().map(|t| t.text.as_str()))
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let value = serde_json::from_str::<Value>(&text)
                    .unwrap_or_else(|_| json!({ "content": text }));
                let failed = r.is_error.unwrap_or(false);
                if failed {
                    crate::journal::build_call(&origin, &tool, &args, Err(&text), ms, at)
                } else {
                    crate::journal::build_call(&origin, &tool, &args, Ok(&value), ms, at)
                }
            }
            Err(e) => crate::journal::build_call(&origin, &tool, &args, Err(&e.message), ms, at),
        };
        let call = svipall_journal::Call {
            tool_use_id,
            ..call
        };
        crate::journal::record(&self.cfg, call);
        result
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParam>,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "svipall".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            instructions: Some(crate::surface::INSTRUCTIONS.to_string()),
        }
    }
}

/// How many scroll rounds a fetch asked for: `scroll: "auto"` is the default budget, a number is
/// that many rounds, anything else is none.
fn scroll_rounds(p: &WebFetchParams) -> u32 {
    match p.scroll.as_deref().map(str::trim) {
        Some("auto") => svipall_core::growth::DEFAULT_MAX_ROUNDS,
        Some(n) => n.parse().unwrap_or(0),
        None => 0,
    }
}

/// Evaluate in the isolated world: the page's own scripts see neither the call nor what it
/// builds. Falls back to the page's world when the isolated one is not there yet.
async fn quiet_eval(page: &svipall_cdp::Page, js: String) -> anyhow::Result<Option<Value>> {
    let mut p = svipall_cdp::cdp::js_protocol::runtime::EvaluateParams::new(js);
    p.context_id = page.secondary_execution_context().await.ok().flatten();
    Ok(page.evaluate_expression(p).await?.value().cloned())
}

/// Watch the page's player until `done` says so or `patience` runs out, and return what it was
/// showing last. An advert extends the wait (to [`ADVERT_WAIT`] in all) and is run through at
/// speed; a video the player has parked off the page is started, muted, since nothing else will
/// start it headless; and a player that loads nothing until its play button is pressed gets a
/// press, through `behavior`.
async fn watch_player(
    page: &svipall_cdp::Page,
    want: Option<f64>,
    patience: Duration,
    done: impl Fn(crate::video_frames::Playing) -> bool,
    seed: u64,
    notes: &mut Vec<String>,
) -> anyhow::Result<crate::video_frames::Playing> {
    use crate::video_frames::{self as vf, Playing};
    let start = Instant::now();
    let cap = start + ADVERT_WAIT;
    let mut deadline = start + patience;
    let (mut advert, mut woke): (bool, Option<Instant>) = (false, None);
    let mut pressed = 0u8;
    loop {
        let probe = quiet_eval(page, vf::probe_js())
            .await?
            .unwrap_or(Value::Null);
        let now = vf::playing(&probe, want);
        let due = woke.is_none_or(|w| w.elapsed() > Duration::from_secs(3));
        if let (Playing::Advert { .. }, Some(want)) = (now, want) {
            advert = true;
            deadline = deadline.max((Instant::now() + Duration::from_secs(20)).min(cap));
            if due {
                quiet_eval(page, vf::hurry_js(want)).await?;
                woke = Some(Instant::now());
            }
        } else if now == Playing::Cued && due {
            quiet_eval(page, vf::wake_js()).await?;
            woke = Some(Instant::now());
        } else if let (Playing::Nothing, Some((x, y, w, h))) = (now, vf::idle_box(&probe)) {
            // Nothing loads until play is pressed: press it, as a person would, twice at most.
            if pressed < 2 && due {
                let (px, py) = crate::behavior::aim(x, y, w, h, seed ^ pressed as u64);
                crate::behavior::Cursor::at_page(page)
                    .click_at(page, px, py, seed)
                    .await?;
                pressed += 1;
                woke = Some(Instant::now());
            }
        }
        if done(now) || Instant::now() > deadline {
            if advert {
                notes.push(format!(
                    "an advert played first, run through muted at speed; the video came on after {} s",
                    start.elapsed().as_secs()
                ));
            }
            return Ok(now);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The longest an advert is waited out, from the start of the watch. Run at speed, a pod of two
/// takes seconds; this bounds a player that resets the rate.
const ADVERT_WAIT: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raised_attempt_names_its_cause_on_one_line() {
        let e = anyhow::anyhow!(
            "Browser process exited with status 21, stderr: \"Lock file
can not be created\""
        )
        .context("launching browser");
        let line = exc_attempt("warm", &e, 1874);
        assert_eq!(
            line,
            "warm: EXC launching browser: Browser process exited with status 21, stderr: \"Lock file can not be created\" (1874ms)"
        );
    }

    const WALL: &str = "This looks like a Cloudflare wall. Try web_setup do=login once by hand.";

    #[test]
    fn a_clean_machine_leaves_the_note_exactly_as_it_was() {
        assert_eq!(local_causes(WALL, None, None), WALL);
    }

    #[test]
    fn an_injected_page_names_the_product_and_says_what_to_do() {
        let note = local_causes(WALL, Some("a local security product (example.test)"), None);
        assert!(note.starts_with(WALL), "the wall guidance still leads");
        assert!(note.contains("example.test"), "names the product: {note}");
        assert!(
            note.contains("web protection"),
            "says what to change: {note}"
        );
    }

    #[test]
    fn a_browser_problem_is_appended_after_the_wall_guidance() {
        let note = local_causes(WALL, None, Some("Chrome 150 is old."));
        assert_eq!(note, format!("{WALL} Chrome 150 is old."));
    }

    #[test]
    fn local_causes_are_said_only_about_a_wall_a_browser_met() {
        assert!(local_causes_can_matter(&WallKind::Vendor, "real"));
        assert!(local_causes_can_matter(&WallKind::Status, "browser"));
        assert!(!local_causes_can_matter(&WallKind::Vendor, "http"));
        for kind in [
            WallKind::NotFound,
            WallKind::SoftNotFound,
            WallKind::Login,
            WallKind::Paywall,
            WallKind::Gate,
        ] {
            assert!(!local_causes_can_matter(&kind, "warm"), "{kind:?}");
        }
    }

    #[test]
    fn both_local_causes_appear_together_and_in_order() {
        // A rewritten page explains a block more completely than a stale browser, so it goes first.
        let note = local_causes(
            WALL,
            Some("a local security product (example.test)"),
            Some("Chrome 150 is old."),
        );
        let injection = note.find("example.test").expect("injection");
        let browser = note.find("Chrome 150 is old.").expect("browser");
        assert!(injection < browser, "injection before browser: {note}");
    }

    #[test]
    fn a_stale_channel_reading_survives_a_restart() {
        // The advice is only as good as the number, and the number is learned by a tool the
        // operator runs once. Losing it on restart would mean the warning fires once and never
        // again, which is worse than not having it.
        let dir = std::env::temp_dir().join(format!("svipall-kv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("cache.db");
        let store = Arc::new(svipall_core::cache::Store::open_at(&db).unwrap());
        let server = SvipallServer::with_store(
            None,
            svipall_core::Config::default(),
            None,
            Some(store.clone()),
        );
        assert_eq!(server.latest_stable_major(), None, "nothing learned yet");
        server.remember_latest_stable("158.0.7444.12");
        assert_eq!(server.latest_stable_major(), Some(158));

        // A second server over the same store reads what the first one learned.
        let again =
            SvipallServer::with_store(None, svipall_core::Config::default(), None, Some(store));
        assert_eq!(again.latest_stable_major(), Some(158));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_string_that_is_not_one_teaches_nothing() {
        let dir = std::env::temp_dir().join(format!("svipall-kv-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Arc::new(svipall_core::cache::Store::open_at(&dir.join("cache.db")).unwrap());
        let server =
            SvipallServer::with_store(None, svipall_core::Config::default(), None, Some(store));
        server.remember_latest_stable("not a version");
        assert_eq!(server.latest_stable_major(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod warm_tests {
    use super::*;

    #[test]
    fn a_warm_wait_stops_for_a_reason_it_can_name() {
        // Every exit from the wait used to be an anonymous `break`. An operator reading the log
        // could not tell "it cleared" from "the budget ran out" from "the wall named this address",
        // and those three call for three different next moves.
        assert_eq!(
            warm_should_stop(true, &WallKind::Vendor, false, false, false, false),
            Some(WarmEnd::Cleared)
        );
        assert_eq!(
            warm_should_stop(false, &WallKind::Paywall, false, false, false, false),
            Some(WarmEnd::WallKindStop),
            "a subscription stub does not become the article by being waited on"
        );
        // Blamed beats the deadline: it is the more specific thing to say, and the one that names
        // the fix.
        assert_eq!(
            warm_should_stop(false, &WallKind::Vendor, true, true, false, false),
            Some(WarmEnd::Blamed)
        );
        assert_eq!(
            warm_should_stop(false, &WallKind::Vendor, false, true, false, false),
            Some(WarmEnd::Deadline)
        );
        // Still inside the budget with something to wait for: keep going.
        assert_eq!(
            warm_should_stop(false, &WallKind::Vendor, false, false, false, false),
            None
        );
        // The site's own refusal behind a passed challenge ends the wait at once, with time left
        // and even though its few words read as a delivered page.
        assert_eq!(
            warm_should_stop(true, &WallKind::Origin, false, false, false, false),
            Some(WarmEnd::OriginRefused)
        );
    }

    #[test]
    fn a_wait_the_page_says_is_nearly_done_is_extended_once_and_then_never_again() {
        // Measured: a managed challenge reading "verification successful" at the deadline is a pass
        // already earned. Extending on the page's own word is not hoping — but twice would be.
        assert_eq!(
            warm_should_stop(false, &WallKind::Cloudflare, false, true, false, true),
            None,
            "the page said it was nearly through, so the deadline moves"
        );
        assert_eq!(
            warm_should_stop(false, &WallKind::Cloudflare, false, true, true, true),
            Some(WarmEnd::ExtendedThenDeadline),
            "already extended once; the second time is the page saying no"
        );
        // Without the page's own word, the deadline is the deadline.
        assert_eq!(
            warm_should_stop(false, &WallKind::Cloudflare, false, true, false, false),
            Some(WarmEnd::Deadline)
        );
    }
}
