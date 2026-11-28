//! Port of server.py _classify logic.
//! A 200 does not mean we actually got the page — classification decides ladder escalation.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallKind {
    None,
    Cloudflare,
    Vendor,
    Generic,
    Empty,
    Gate,
    Hold,
    Login,
    NotFound,
    /// A 200 whose body says the page is not there. No tier fixes it, so it stops the ladder the
    /// way a real 404 does.
    SoftNotFound,
    /// The article exists and is being withheld. A profile with a subscription is the only thing
    /// that changes the answer, so it escalates like a login wall rather than stopping.
    Paywall,
    Status,
    /// The challenge was passed and the site's own server then refused. Nothing to solve and no
    /// tier to climb to: it is this client or this address the origin will not serve.
    Origin,
}

static TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());

/// The reference number an edge network prints on the page it serves in place of one it has
/// refused: a server id, a hex token, the time in seconds and a second token, dot-separated.
/// A site may reword everything around it ("the site is currently unavailable", "incident
/// number"), and does; the number is the edge's own and keeps its shape.
static EDGE_REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{1,2}\.[0-9a-f]{6,10}\.1\d{9}\.[0-9a-f]{6,10}\b").unwrap());

const BLOCKED_CODES: &[u16] = &[202, 401, 403, 405, 407, 421, 429, 444, 503];

const CLOUDFLARE_SIGNS: &[&str] = &[
    "just a moment",
    "checking your browser",
    "cf-browser-verification",
    "cf_chl_opt",
    "enable javascript and cookies to continue",
    "cf-please-wait",
    "attention required! | cloudflare",
    "cloudflare ray id",
];

/// Where a vendor's give-away arrives.
///
/// The distinction is not decoration. A header name never appears in a page body and a cookie name
/// rarely does, so a sign declared without its channel gets searched for in the one place it cannot
/// be found — which is how a wall that announces itself perfectly well came to be reported as a
/// near-empty body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignChannel {
    /// The markup or the rendered text.
    Body,
    /// A response header, matched against the start of a header line.
    Header,
    /// A cookie name, matched as a prefix so a per-visitor suffix does not hide it.
    Cookie,
}

/// One give-away, and the channel it arrives on.
pub struct VendorSign {
    /// The vendor's own endpoint. The stable identifier, and the way to name a protocol without
    /// naming a product.
    pub id: &'static str,
    pub channel: SignChannel,
    pub needle: &'static str,
}

/// Every fingerprinting vendor this classifier can name, one row per give-away.
///
/// Adding a vendor is adding rows here, never a check somewhere else: the row says what to look for
/// and where, and both the classifier and `wall_is_known` read the same table.
pub const VENDOR_SIGNS: &[VendorSign] = &{
    use SignChannel::{Body, Cookie, Header};
    macro_rules! sign {
        ($id:literal, $ch:expr, $needle:literal) => {
            VendorSign {
                id: $id,
                channel: $ch,
                needle: $needle,
            }
        };
    }
    [
        // The proof-of-work vendor. It shows no challenge page at all: the give-away is its SDK,
        // the endpoints its script posts to, and the headers that must accompany every later
        // request. A 403 with these and no visible challenge is that vendor and nothing else.
        sign!("kpsdk.io", Header, "x-kpsdk-ct"),
        sign!("kpsdk.io", Header, "x-kpsdk-cd"),
        sign!("kpsdk.io", Cookie, "kpsdk"),
        sign!("kpsdk.io", Body, "kpsdk.io"),
        sign!("kpsdk.io", Body, "kpsdk"),
        sign!("kpsdk.io", Body, "/149e9513-"),
        // The sensor-cookie vendor: its clearance is the cookie, so the cookie is the tell.
        sign!("incapsula.com", Header, "x-iinfo"),
        sign!("incapsula.com", Cookie, "visid_incap_"),
        sign!("incapsula.com", Cookie, "incap_ses_"),
        sign!("incapsula.com", Cookie, "nlbi_"),
        sign!("incapsula.com", Body, "_incapsula_"),
        sign!("incapsula.com", Body, "incapsula"),
        // The per-request-signing vendor: every request carries a signature its script computes,
        // and the cookie is what the script is keyed on.
        sign!("perfdrive.com", Cookie, "reese84"),
        sign!("perfdrive.com", Body, "pardon our interruption"),
        sign!("perfdrive.com", Body, "request unsuccessful"),
        // The edge vendor's sensor and its clearance cookie.
        sign!("akamaihd.net", Cookie, "_abck"),
        sign!("akamaihd.net", Cookie, "bm_sz"),
        sign!("akamaihd.net", Cookie, "ak_bmsc"),
        sign!("akamaihd.net", Cookie, "bm_sv"),
        sign!("akamaihd.net", Body, "akamai-bot-manager"),
        sign!("akamaihd.net", Body, "_abck"),
        sign!("akamaihd.net", Body, "bm_sz"),
        // The fingerprinting vendor whose verdict sits in the top document.
        sign!("captcha-delivery.com", Cookie, "datadome"),
        sign!("captcha-delivery.com", Body, "captcha-delivery.com"),
        sign!("captcha-delivery.com", Body, "datadome"),
        sign!("perimeterx.net", Cookie, "_pxhd"),
        sign!("perimeterx.net", Cookie, "_px"),
        sign!("perimeterx.net", Body, "px-captcha"),
        // Its block page boots with `window._pxAppId`. A bare `_px_` was matched by a video
        // player's `web_player_px_controls` flag and called a whole watch page a wall.
        sign!("perimeterx.net", Body, "window._pxappid"),
        // A hosting-side product that announces itself in the page and nowhere else.
        sign!("sitelock.com", Body, "powered and protected by"),
    ]
};

const OTHER_SIGNS: &[&str] = &[
    "please wait...",
    "click the button below to continue shopping",
    "access denied",
    "verify you are a human",
    "are you a robot",
    "unusual traffic",
    "please turn javascript on",
    "javascript is disabled",
    "to continue, please verify",
];

const LOGIN_WALL_SIGNS: &[&str] = &[
    "sign up and never miss a post",
    "log in to continue",
    "sign in to continue",
    "you must log in to continue",
    "log in or sign up to view",
    "join linkedin to view",
    "sign up to see photos and videos",
];

const CAPTCHA_TITLES: &[&str] = &[
    "captcha",
    "robot check",
    "bot verification",
    "security check",
    "verification",
    "access denied",
    "attention required! | cloudflare",
];

const DEFINITE_BLOCK_TEXT: &[&str] = &[
    "just a moment",
    "checking your browser",
    "verify you are a human",
    "confirm you are a human",
    "let's confirm you are human",
    "complete the security check",
    "robot or human?",
    "press and hold",
    "press & hold",
    "access denied",
    "unusual traffic",
    "pardon our interruption",
    "click the button below to continue shopping",
];

/// The same walls in Spanish, Portuguese, French and German. Matched against the rendered text
/// only, never the markup: a storefront ships its interstitial's strings in the scripts of every
/// ordinary page, in every language it sells in.
///
/// The text is lowercased ASCII-only, which leaves an accented capital as it was, so no needle
/// starts on one ("berprüfung", not "Überprüfung"). Where a page may drop the accents, both
/// spellings are listed.
const FOREIGN_BLOCK_TEXT: &[&str] = &[
    // The marketplace interstitial, whose English form is in `DEFINITE_BLOCK_TEXT`.
    "de abajo para continuar comprando",
    "abaixo para continuar comprando",
    "ci-dessous pour continuer vos achats",
    "um mit dem einkaufen fortzufahren",
    // "Verify you are a human".
    "verifica que eres un ser humano",
    "verifica que eres humano",
    "confirma que eres humano",
    "confirma que eres un humano",
    "demuestra que eres humano",
    "que você é humano",
    "que voce e humano",
    "que você é um humano",
    "que vous êtes humain",
    "que vous etes humain",
    "que vous êtes un humain",
    "dass sie ein mensch sind",
    "dass du ein mensch bist",
    // "Unusual traffic".
    "tráfico inusual",
    "trafico inusual",
    "tráfego incomum",
    "trafego incomum",
    "trafic inhabituel",
    "ungewöhnlicher datenverkehr",
    "ungewöhnlichen datenverkehr",
    // "Checking your browser".
    "comprobando tu navegador",
    "comprobando su navegador",
    "verificando tu navegador",
    "verificando su navegador",
    "verificando seu navegador",
    "vérification de votre navigateur",
    "verification de votre navigateur",
    "berprüfung ihres browsers",
    "ihr browser wird überprüft",
];

/// "Access denied". A wall on a short page, and a phrase an article may use, so it is kept out of
/// the long-page check exactly as its English form is not.
const FOREIGN_DENIED_TEXT: &[&str] = &[
    "acceso denegado",
    "acesso negado",
    "accès refusé",
    "acces refuse",
    "zugriff verweigert",
];

/// "Press and hold".
const FOREIGN_HOLD_TEXT: &[&str] = &[
    "mantén pulsado",
    "manten pulsado",
    "mantenga pulsado",
    "pressione e segure",
    "mantenha pressionado",
    "appuyez et maintenez",
    "maintenez appuyé",
    "gedrückt halten",
];

/// Every foreign wall phrase a whole delivered page is checked for, as one automaton.
///
/// Measured: forty separate `contains` over a 200 KB page took `classify` from 158µs to 580µs,
/// against a budget of 400µs. One pass over the text finds any of them for the cost of one.
///
/// The hold phrases are not in it: "keep the power button pressed" is how a support article
/// says it, so on a long page they would turn instructions into a wall.
static FOREIGN_DEFINITE: LazyLock<Regex> = LazyLock::new(|| {
    let alternatives: Vec<String> = FOREIGN_BLOCK_TEXT
        .iter()
        .map(|s| regex::escape(s))
        .collect();
    Regex::new(&alternatives.join("|")).unwrap()
});

const HOLD_SIGNS: &[&str] = &[
    "robot or human?",
    "press & hold",
    "press and hold",
    "activate and hold",
    "let's confirm you are human",
    "complete the security check",
    "confirm you are a human",
];

/// A title that is *only* this is a template, not a piece about broken links. Matched against the
/// whole trimmed title, never as a substring, because "Understanding soft 404s" is an article.
const NOT_FOUND_TITLES: &[&str] = &[
    "404",
    "404 not found",
    "404 error",
    "error 404",
    "not found",
    "page not found",
    "file not found",
    "página no encontrada",
    "pagina no encontrada",
    "seite nicht gefunden",
    "page non trouvée",
];

/// A short 200 whose whole message is "it went wrong, try again".
///
/// This is what a soft block looks like when the vendor does not want to admit to one: no
/// challenge, no status code, no wall — the site's own error template, two hundred characters, at
/// the tier that had been working. Measured on `homedepot.com`, which answers a browser tier with
/// `200` and "Oops!! Something went wrong. Please refresh page" once it has decided about the
/// address, and `403` with the same page on the http tier.
///
/// Behind the short-page gate, so an article that discusses an outage is not one of these.
const SOFT_ERROR_TEXT: &[&str] = &[
    "something went wrong",
    "please refresh page",
    "please refresh the page",
    "please try again later",
    "temporarily unavailable",
    "we are having trouble",
    "we're having trouble",
    "an error has occurred",
    "algo salió mal",
    "algo salio mal",
];

/// Phrases a not-found template uses about itself. Only consulted on a short page: an article on
/// HTTP status codes contains every one of them.
const NOT_FOUND_TEXT: &[&str] = &[
    "page you were looking for",
    "page you requested could not be found",
    "page you are looking for does not exist",
    "page cannot be found",
    "page could not be found",
    "page does not exist",
    "we could not find the page",
    "we couldn't find the page",
    "la página que buscas no existe",
    "la pagina que buscas no existe",
];

/// A page served in place of the one asked for, until the visitor says where they are or agrees to
/// something. Short by nature, which is why it is checked with the other stand-in pages rather than
/// at the end: the tail of the classifier is unreachable for a page this size.
const GATE_PHRASES: &[&str] = &[
    "choose a country",
    "select your country",
    "choose your country",
    "select your region",
    "continue to the site",
    "are you shipping to",
];

/// The call to action a subscription stub carries where the rest of the article should be.
const PAYWALL_SIGNS: &[&str] = &[
    "subscribe to continue reading",
    "subscribe to keep reading",
    "to continue reading",
    "to keep reading",
    "this article is for subscribers",
    "subscribers only",
    "already a subscriber",
    "register to continue",
    "sign in to read the full",
    "suscríbete para seguir leyendo",
    "suscribete para seguir leyendo",
    "contenido exclusivo para suscriptores",
];

/// The publisher saying so in their own structured data. Schema.org, so it is declared rather than
/// guessed — but on a metered wall it is present on pages that were served in full, which is why
/// it corroborates a call to action instead of standing alone.
const PAYWALL_DECLARED: &[&str] = &[
    "\"isaccessibleforfree\":false",
    "\"isaccessibleforfree\": false",
    "\"isaccessibleforfree\":\"false\"",
    "\"isaccessibleforfree\": \"false\"",
];

/// Text under this is a stub, not an article, and is the only place the two checks above run. It
/// bounds their cost to short pages and keeps a long piece *about* paywalls or 404s out of reach.
const STUB_LIMIT: usize = 4_000;

/// A stub short enough that a call to action is the page rather than its footer.
const PITCH_LIMIT: usize = 1_500;

/// How much HTML is worth scanning. Beyond this a block page has long since revealed itself.
const SCAN_LIMIT: usize = 200_000;

/// Largest char boundary at or below `limit`, so slicing never panics and never silently gives up
/// on the cap. `html.get(..limit)` returns None when `limit` splits a multi-byte character, and the
/// old `unwrap_or(html)` then lowercased the *entire* document — megabytes, on every call.
fn clamp_to_boundary(s: &str, limit: usize) -> &str {
    if s.len() <= limit {
        return s;
    }
    let mut end = limit;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// How much of the end of a long document is kept for the structural check.
const TAIL_LIMIT: usize = 24_000;

/// The end of a document that runs past the scan, and nothing for one that does not.
///
/// An interstitial is a few kilobytes, so the scan covers all of it, until something on the
/// machine writes into the page. Measured: a security product puts 220 KB of its own styles in
/// the head of every document, and the interstitial's script and its line for readers without
/// scripts, which close the body, land past the cap. The end of the document is where they are.
fn tail_past_the_scan(html: &str) -> &str {
    if html.len() <= SCAN_LIMIT {
        return "";
    }
    let mut start = html.len().saturating_sub(TAIL_LIMIT).max(SCAN_LIMIT);
    while start < html.len() && !html.is_char_boundary(start) {
        start += 1;
    }
    &html[start..]
}

/// The two lowercased haystacks a classification needs, built once per response instead of once
/// per `classify` call. Every needle in this module is ASCII, so `to_ascii_lowercase` gives the
/// same answers as the Unicode-aware `to_lowercase` for roughly a tenth of the cost.
pub struct PageView<'a> {
    pub text: &'a str,
    low_html: String,
    /// The end of a document longer than the scan, lowercased. Empty for every other one. Only
    /// what an interstitial is made of is looked for here: see [`tail_past_the_scan`].
    low_tail: String,
    low_text: String,
    /// Response headers as `"\n{name}: {value}"`, lowercased. Empty unless the caller supplied
    /// them, which is why `new` costs no more than it did.
    low_head: String,
    /// Cookie names as `"\n{name}"`, lowercased. Names only — a cookie value is a session secret
    /// and has no business in a haystack that ends up in a log line.
    low_cookies: String,
    /// The body is a document a person reads in a browser. `false` for an API answer, a source
    /// file or plain text, which are answers whatever words they quote. See [`PageView::typed`].
    markup: bool,
    /// The text was read from the elements the page declares its content in. See
    /// [`PageView::declared`].
    declared: bool,
}

/// Is this body a page, as opposed to data or a file?
///
/// The declared type decides, except that a body which opens like an HTML document is one
/// whatever its header claims: a challenge page served as `application/json` is still a wall.
pub fn is_markup(content_type: &str, body: &str) -> bool {
    let ct = content_type.to_ascii_lowercase();
    if ct.trim().is_empty() || ct.contains("html") {
        return true;
    }
    let head = clamp_to_boundary(
        body.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']),
        64,
    )
    .to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html") || head.starts_with("<head")
}

/// The statuses an API answers with that are a refusal of the client, not a reply to it.
///
/// Narrower than [`BLOCKED_CODES`] on purpose: 202 ("accepted, still working") and 405 ("use
/// another method") are a wall's disguise on a page and an ordinary answer from an API.
const API_REFUSAL_CODES: &[u16] = &[401, 403, 407, 421, 429, 444, 503];

impl<'a> PageView<'a> {
    /// The page text, lowercased once, for callers that match phrases against it.
    pub fn low_text(&self) -> &str {
        &self.low_text
    }

    /// The head of the markup, lowercased once. Bounded: see `SCAN_LIMIT`.
    pub fn low_html(&self) -> &str {
        &self.low_html
    }

    pub fn new(html: &'a str, text: &'a str) -> Self {
        Self {
            text: text.trim(),
            low_html: clamp_to_boundary(html, SCAN_LIMIT).to_ascii_lowercase(),
            low_tail: tail_past_the_scan(html).to_ascii_lowercase(),
            low_text: text.trim().to_ascii_lowercase(),
            low_head: String::new(),
            low_cookies: String::new(),
            markup: true,
            declared: false,
        }
    }

    /// The text was read from elements the page declares its content in (`PageParts::declared`),
    /// some of them in a `<template>` its script would have moved into place. Such a page is
    /// megabytes of markup around a few sentences when a thread is short, and that ratio is how
    /// an unrendered shell is recognised. It is not one: what was read is the content.
    pub fn declared(mut self, yes: bool) -> Self {
        self.declared = yes;
        self
    }

    /// What the response declared itself to be. A view without it is read as a page, which is
    /// what every existing caller has always had.
    pub fn typed(mut self, content_type: &str, body: &str) -> Self {
        self.markup = is_markup(content_type, body);
        self
    }

    /// Is this a page rather than data or a file?
    pub fn is_markup(&self) -> bool {
        self.markup
    }

    /// What arrived alongside the body: response headers, and the names of the cookies now in the
    /// jar. A view without them classifies exactly as it did before, which is what keeps every
    /// existing caller honest.
    pub fn on_the_wire(mut self, headers: &[(String, String)], cookies: &[String]) -> Self {
        self.low_head = headers.iter().fold(String::new(), |mut acc, (k, v)| {
            acc.push('\n');
            acc.push_str(&k.to_ascii_lowercase());
            acc.push_str(": ");
            acc.push_str(&v.to_ascii_lowercase());
            acc
        });
        self.low_cookies = cookies.iter().fold(String::new(), |mut acc, c| {
            acc.push('\n');
            acc.push_str(&c.to_ascii_lowercase());
            acc
        });
        self
    }

    /// Did a header by this name arrive? Anchored to the start of a header line, so a policy header
    /// that merely names the vendor is not read as the vendor's own header.
    fn head_has(&self, name: &str) -> bool {
        self.low_head
            .match_indices('\n')
            .any(|(i, _)| self.low_head[i + 1..].starts_with(name))
    }

    /// Is a cookie by this name in the jar? A prefix, because these names carry a per-visitor
    /// suffix (`visid_incap_9812`) that would otherwise hide them.
    fn cookie_has(&self, name: &str) -> bool {
        self.low_cookies
            .match_indices('\n')
            .any(|(i, _)| self.low_cookies[i + 1..].starts_with(name))
    }

    /// Search both haystacks without concatenating them. The old code built a third string holding
    /// a copy of both, ~250 KB per call, inside the `warm` loop that runs every 1.5s.
    fn rendered_contains(&self, needle: &str) -> bool {
        self.low_html.contains(needle) || self.low_text.contains(needle)
    }
}

/// Classify response. Returns (reason, kind). reason is None when response looks genuine.
pub fn classify(status: u16, html: &str, text: &str) -> (Option<String>, WallKind) {
    classify_view(status, html, &PageView::new(html, text))
}

/// Same as [`classify`], reusing a [`PageView`] the caller already built.
/// Is a challenge page saying it is about to let us through?
///
/// Measured on a managed challenge that passed on its own: the page reads "Verification
/// successful. Waiting for <site> to respond" and then sits there while the origin, not the
/// challenge, takes its time. A wait that gives up at that moment throws away a pass it already
/// earned. This is the one case where extending the deadline is not hoping: the page said so.
pub fn challenge_reports_progress(low_text: &str) -> bool {
    const PROGRESS: &[&str] = &[
        "verification successful",
        "waiting for ",
        "verifying you are human",
        "checking if the site connection is secure",
        "redirecting",
    ];
    PROGRESS.iter().any(|p| low_text.contains(p))
}

/// Is this an interstitial that verifies the visitor by itself, with nothing to click?
///
/// The right thing to do on one is nothing: a person reading "Just a moment" waits. Pointer
/// activity and scrolling during that wait is what a script does, not what a person does, and it
/// was the one thing the tool did on every turn of its wait.
///
/// Known by what the document is made of before by what it says. The wording changes: the page
/// that read "Just a moment" reads "Performing security verification" now, and a list of phrases
/// stopped matching it the day it did. The phrases stay for the pages that have no structure to
/// go by.
pub fn challenge_is_self_verifying(v: &PageView<'_>) -> bool {
    const SELF: &[&str] = &[
        "just a moment",
        "verify your session",
        "checking your browser",
        "verifying you are human",
        "checking if the site connection is secure",
        "please wait while we verify",
    ];
    is_interstitial_document(v)
        || SELF.iter().any(|p| v.low_text.contains(p))
        || challenge_reports_progress(&v.low_text)
}

/// More text than this is a page with something of its own to say.
const INTERSTITIAL_TEXT_LIMIT: usize = 600;

/// Is the document itself an interstitial: a page whose only job is to run a check and leave?
///
/// Two shapes. The orchestrated challenge names its own script and its options object in the
/// markup. Any other one has nothing of its own to show, reloads itself on a timer, and carries
/// a line for the reader whose scripts are off, because without scripts it can never leave.
fn is_interstitial_document(v: &PageView<'_>) -> bool {
    let has = |needle: &str| v.low_html.contains(needle) || v.low_tail.contains(needle);
    if cloudflare_is_managed_challenge(&v.low_html) || cloudflare_is_managed_challenge(&v.low_tail)
    {
        return true;
    }
    let reloads = [
        "http-equiv=\"refresh\"",
        "http-equiv='refresh'",
        "http-equiv=refresh",
    ]
    .iter()
    .any(|m| has(m));
    reloads && has("<noscript") && v.text.chars().count() < INTERSTITIAL_TEXT_LIMIT
}

/// What to call a refusal that came from the site itself once its challenge had been passed.
///
/// Not a wall to solve: the check let the visitor in, and the server behind it then said no to
/// this client or this address. Said in one place so the fetch and the solver report it alike.
pub fn origin_refusal(status: u16) -> String {
    format!(
        "origin refusal: the challenge was passed, then the site's own server answered {status}"
    )
}

/// Is this the *managed* Cloudflare challenge rather than the interstitial that clears itself?
///
/// The two are not the same wall and do not want the same tier. "Just a moment…" is a page that
/// runs a script and lets you through, which a stealth-patched headless browser clears in a couple
/// of seconds. The managed challenge scores the visitor, and a headless browser has never once
/// passed it here — so escalating to `stealth` first spends an attempt, and the attempt teaches
/// the site something, before arriving at the headful tier that had a chance all along.
///
/// The markers are the challenge page's own, not Cloudflare's: `cdn-cgi/challenge-platform` sits
/// in the markup of every Cloudflare customer page, challenge or not, and keying on it would call
/// half the web a wall.
pub fn cloudflare_is_managed_challenge(low_html: &str) -> bool {
    const SIGNS: &[&str] = &[
        "cf_chl_opt",
        "cf-chl-opt",
        "id=\"challenge-form\"",
        "challenge-error-text",
        "orchestrate/chl_page",
        "orchestrate/managed",
    ];
    SIGNS.iter().any(|s| low_html.contains(s))
}

/// Is this page guarded by the proof-of-work vendor whose clearance expires while you read?
///
/// It is the one wall that is not a page: no challenge, no widget, nothing to answer. Its script
/// earns a token by burning CPU, and that token lives 60–180 seconds — so unlike every other
/// vendor, *passing it once is not passing it*. A stateless HTTP client cannot hold it at all. The
/// warm tier can, because it holds a live browser, and `warm_needs_reissue` below is how it knows
/// the clearance is about to lapse.
pub fn is_proof_of_work_wall(v: &PageView<'_>) -> bool {
    VENDOR_SIGNS
        .iter()
        .filter(|s| s.id == POW_VENDOR)
        .any(|s| match s.channel {
            SignChannel::Body => v.low_html().contains(s.needle),
            SignChannel::Header => v.head_has(s.needle),
            SignChannel::Cookie => v.cookie_has(s.needle),
        })
}

/// The endpoint that names the proof-of-work vendor in [`VENDOR_SIGNS`].
pub const POW_VENDOR: &str = "kpsdk.io";

/// Is this domain's clearance one that only a live JavaScript runtime can hold?
///
/// The distinction decides whether keeping a page open buys anything. The proof-of-work vendor's
/// clearance is a value its SDK recomputes per request inside the page, so closing the tab throws
/// it away and the next fetch starts from nothing. Every other vendor here clears with a **cookie**,
/// which the per-domain profile already carries between fetches — keeping a page for one of those
/// would cost a Chrome tab and buy nothing measurable.
///
/// Adding a vendor to this predicate is therefore its own change, with its own baseline run to say
/// whether it was worth it.
pub fn clearance_lives_in_the_runtime(v: &PageView<'_>) -> bool {
    is_proof_of_work_wall(v)
}

/// The names of the cookies a response sets, values discarded.
///
/// A cookie value is a session secret; only the name is evidence, and only the name may travel into
/// a haystack that a reason string is built from.
pub fn cookie_names(headers: &[(String, String)]) -> Vec<String> {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .filter_map(|(_, v)| v.split(';').next())
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, _)| name.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// How long a proof-of-work clearance is assumed good for. The observed range is 60–180 seconds;
/// two thirds of the floor leaves room to re-earn it before anything 403s.
pub const POW_TOKEN_LIFETIME_SECS: u64 = 40;

/// Should a warm session re-earn its proof-of-work clearance now?
///
/// `age_secs` is how long ago the page last earned one. Re-navigating costs a second of CPU;
/// letting it lapse costs the whole session, because the next request comes back 403 and the
/// address has now been seen failing.
///
/// **The caller must do this at most once per wait.** The vendor's script is on every response,
/// including the ones that never cleared, so "stale" stays true forever on a page that is simply
/// refusing. Measured on the benchmark: an uncapped loop turned a 28-second honest failure into a
/// 90-second timeout. One fresh attempt is worth having; a second is the page saying no.
pub fn warm_needs_reissue(v: &PageView<'_>, age_secs: u64) -> bool {
    is_proof_of_work_wall(v) && age_secs >= POW_TOKEN_LIFETIME_SECS
}

/// Is this a fingerprinting vendor's hard block, as opposed to its solvable challenge?
///
/// The vendor's interstitial carries its verdict in the page itself: a small object whose `t`
/// field is `bv` — blocked visitor — when the address has been refused outright, and `fe` when a
/// challenge is being offered. The frame that would show either lives in another process, where
/// this session cannot read, but the verdict sits in the top document for anyone to see.
///
/// Measured: without this, every hit on such a wall spent the whole warm budget nudging a page
/// that had already said no.
pub fn wall_is_hard_block(low_html: &str) -> bool {
    if !low_html.contains("captcha-delivery") {
        return false;
    }
    ["'t':'bv'", "\"t\":\"bv\"", "'t': 'bv'", "\"t\": \"bv\""]
        .iter()
        .any(|needle| low_html.contains(needle))
}

/// Is something on this machine writing into the pages the browser loads?
///
/// Measured: a security product on the operator's machine injected a stylesheet and a script into
/// every page — visible to any site's JavaScript, and the only network traffic a vendor's
/// device-check page ever made went to that product rather than to the vendor. No stealth work
/// survives that; it is the first thing to rule out when a fingerprinting wall will not clear.
/// Named by the host the injected assets load from, which is the protocol-by-endpoint rule.
pub fn local_injection(low_html: &str) -> Option<&'static str> {
    const INJECTORS: &[(&str, &str)] = &[
        (
            "kaspersky-labs.com",
            "a local security product (kaspersky-labs.com)",
        ),
        ("kis.v2.scr", "a local security product (kis.v2.scr)"),
        (
            "bitdefender.com/",
            "a local security product (bitdefender.com)",
        ),
        ("avast.com/inject", "a local security product (avast.com)"),
    ];
    INJECTORS
        .iter()
        .find(|(needle, _)| low_html.contains(needle))
        .map(|(_, what)| *what)
}

/// Does the wall name this machine's address as the reason?
///
/// Measured on a fingerprinting vendor's hard block: "unusual activity from your device or
/// network" with the IP printed on the page. Nothing on the page can be solved; another exit is
/// the only move, and saying so saves the caller three more tiers of waiting.
/// Does the classifier know how to recognise a wall by this name?
///
/// The benchmark labels each target with the wall it expects; a label nothing can detect makes a
/// failed run report "blocked by something" and teaches nobody anything. This is what keeps the
/// two lists honest with each other.
pub fn wall_is_known(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    if matches!(
        n.as_str(),
        "none" | "panel" | "tls" | "content" | "popular" | "waf" | "turnstile" | "press-and-hold"
    ) {
        return true;
    }
    // A vendor label counts as known when some sign the classifier scans for names it. The
    // benchmark's labels are the vendor's own endpoint or cookie, so this is a substring match in
    // both directions: "akamai" matches the `akamai-bot-manager` sign, and "captcha-delivery.com"
    // matches itself.
    let known = VENDOR_SIGNS
        .iter()
        .flat_map(|s| [s.id, s.needle])
        .chain(CLOUDFLARE_SIGNS.iter().copied())
        .chain(OTHER_SIGNS.iter().copied())
        .chain(HOLD_SIGNS.iter().copied());
    if n == "managed-challenge" || n == "cloudflare" {
        return true;
    }
    if n == "bot-manager" || n == "akamai" || n == "kasada" {
        return true;
    }
    known.into_iter().any(|s| s.contains(&n) || n.contains(s))
}

/// Does this response carry a vendor's give-away, on any channel?
///
/// Reported, never used to withhold: a page that arrived whole is a page that arrived whole, even
/// when the vendor's cookie is sitting in the jar. `quality`'s rule applied to walls.
pub fn vendor_on_the_wire(v: &PageView<'_>) -> Option<(&'static VendorSign, String)> {
    VENDOR_SIGNS.iter().find_map(|sign| {
        let hit = match sign.channel {
            // The body channel is the classifier's own cascade, which runs earlier and names the
            // sign itself. Looking again here would report a vendor twice over.
            SignChannel::Body => return None,
            SignChannel::Header => v.head_has(sign.needle),
            SignChannel::Cookie => v.cookie_has(sign.needle),
        };
        hit.then(|| {
            let where_ = match sign.channel {
                SignChannel::Header => "header",
                SignChannel::Cookie => "cookie",
                SignChannel::Body => "body",
            };
            (sign, format!("{where_} {}", sign.needle))
        })
    })
}

pub fn wall_blames_the_address(low_text: &str) -> bool {
    const BLAME: &[&str] = &[
        "activity from your device or network",
        "activity on your network",
        "access is temporarily restricted",
        "your ip address",
        "from your ip",
    ];
    BLAME.iter().any(|p| low_text.contains(p))
}

/// The page's `<title>`, trimmed and already lowercased by the caller's `PageView`.
fn title_of(low: &str) -> Option<&str> {
    TITLE_RE
        .captures(low)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim())
}

/// Is this short 2xx a stub standing in for the page — a not-found template, or an article being
/// withheld? Only called on a short body: every phrase here appears in a long piece on the subject.
fn stub_reason(low: &str, v: &PageView<'_>) -> Option<(Option<String>, WallKind)> {
    // A title that is *only* a not-found template is decisive on its own; the body phrases are
    // not, which is why they need the short-page gate this function is already behind.
    if let Some(t) = title_of(low) {
        if NOT_FOUND_TITLES.contains(&t) {
            return Some((
                Some(format!("soft 404: 200 with a not-found page (title: {t})")),
                WallKind::SoftNotFound,
            ));
        }
    }
    if let Some(p) = NOT_FOUND_TEXT.iter().find(|p| v.low_text().contains(**p)) {
        return Some((
            Some(format!("soft 404: 200 with a not-found page ({p})")),
            WallKind::SoftNotFound,
        ));
    }

    // An edge network's refusal, reworded by the site and served as 200. The first tier took
    // 171 characters of it for the listing; a browser was then given the listing itself.
    if EDGE_REFERENCE.is_match(v.low_text()) {
        return Some((
            Some("browser-fingerprinting wall (an edge refusal's reference number)".to_string()),
            WallKind::Vendor,
        ));
    }

    // Before the gate and paywall checks: a site that has decided about the address answers with
    // its own error template rather than a wall, and two hundred characters of "please refresh"
    // was being returned as the page. Escalating costs a retry; accepting it costs the fetch.
    if let Some(p) = SOFT_ERROR_TEXT.iter().find(|p| v.low_text().contains(**p)) {
        return Some((
            Some(format!(
                "the site's own error page instead of the content ({p})"
            )),
            WallKind::Generic,
        ));
    }

    if let Some(p) = GATE_PHRASES.iter().find(|p| v.low_text().contains(**p)) {
        return Some((
            Some(format!(
                "geo or consent gate instead of the requested page ({p})"
            )),
            WallKind::Gate,
        ));
    }

    // "Log in to continue reading" is both a reading pitch and a login wall, and the second is the
    // more specific thing to say: the action is signing in, and a profile is what fixes it. Left
    // to the login pass below so one place owns that vocabulary.
    if LOGIN_WALL_SIGNS.iter().any(|s| v.rendered_contains(s)) {
        return None;
    }

    // A call to action alone is a footer on most publishers. It means the page was withheld only
    // when the publisher declares the article closed, or when the pitch *is* the page.
    let pitch = PAYWALL_SIGNS.iter().find(|s| v.rendered_contains(s))?;
    let declared = PAYWALL_DECLARED.iter().any(|s| low.contains(s));
    if declared || v.text.len() < PITCH_LIMIT {
        let how = if declared {
            "declared closed in its structured data"
        } else {
            "the pitch is the whole page"
        };
        return Some((
            Some(format!("subscription stub ({pitch}; {how})")),
            WallKind::Paywall,
        ));
    }
    None
}

/// Is this refusal a challenge a browser may pass, whatever status it came with?
///
/// A vendor delivers its challenge with the status it likes: 429 from one, 401 from another, 503
/// from a third. Read as the status alone, the first is a site asking for a pause and the second
/// a site asking for credentials, and neither is climbed past.
///
/// The body decides wherever it names the challenge. Where it does not, the vendor on the wire
/// does for a 401, which no vendor's customer serves a stranger for any other reason, and for
/// anything a browser was answered: a rendered challenge has run and left no script to find. A
/// plain "too many requests" to the first tier stays a request for a pause, whatever cookie
/// came with it.
pub fn refusal_is_a_challenge(status: u16, html: &str, v: &PageView<'_>, rendered: bool) -> bool {
    if (200..400).contains(&status) || !v.markup {
        return false;
    }
    if matches!(
        classify_body(status, html, v).1,
        WallKind::Vendor | WallKind::Cloudflare | WallKind::Hold
    ) {
        return true;
    }
    (status == 401 || rendered) && vendor_on_the_wire(v).is_some()
}

/// Less text than this, from a browser, after the address was refused, is the refusal again.
const AFTER_REFUSAL_FLOOR: usize = 300;

/// Is this browser-tier page the refusal an earlier tier got, said again?
///
/// Measured on a forum's `.json` endpoint: the http tier got 403, the browser tier then rendered
/// the same refusal, 130 bytes of it, and the status override that lets rendered text win over
/// a sub-resource's status turned it into "200 OK". A page that short after a refusal is the
/// refusal. A JSON value is let through, because an API that answers the browser with a short
/// but real object has answered.
///
/// `refused_with` is the status an earlier attempt of the same fetch was refused with.
pub fn tiny_after_refusal(refused_with: Option<u16>, status: u16, text: &str) -> Option<String> {
    let refused = refused_with?;
    let text = text.trim();
    if !(200..300).contains(&status) || text.chars().count() >= AFTER_REFUSAL_FLOOR {
        return None;
    }
    if serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok() && !text.is_empty() {
        // `{"message": "Forbidden", "error": 403}` is valid JSON and still the refusal.
        let low = text.to_ascii_lowercase();
        let says_no = [
            "forbidden",
            "denied",
            "blocked",
            "unauthorized",
            "too many requests",
        ]
        .iter()
        .any(|w| low.contains(w))
            || low.contains(&format!("{refused}"));
        if !says_no {
            return None;
        }
    }
    Some(format!(
        "{} characters after an earlier tier was refused with {refused}: the refusal again, not \
         the page",
        text.chars().count()
    ))
}

pub fn classify_view(status: u16, html: &str, v: &PageView<'_>) -> (Option<String>, WallKind) {
    let (reason, kind) = classify_body(status, html, v);
    // A wire sign never invents a wall; it names one already found. `Empty` and `Status` are the
    // two verdicts that mean "blocked, cause unknown" — those, and only those, get the vendor's
    // name. Upgrading anything else would turn a short page on a protected site into a wall, which
    // is filtering, and `anti_discard` exists to stop exactly that.
    if matches!(kind, WallKind::Empty | WallKind::Status) {
        if let Some((sign, evidence)) = vendor_on_the_wire(v) {
            return (
                Some(format!(
                    "browser-fingerprinting wall ({}, {evidence})",
                    sign.id
                )),
                WallKind::Vendor,
            );
        }
    }
    (reason, kind)
}

fn classify_body(status: u16, html: &str, v: &PageView<'_>) -> (Option<String>, WallKind) {
    let low = &v.low_html;
    let body_text = v.text;

    // Data and files are answers, judged by their status alone. Every phrase below is a sentence
    // a wall shows a person, and an API answer quotes such sentences as data: a search result
    // about an issue titled "access denied" is not a bot wall, and reading it as one sent the
    // whole ladder up through four browsers to fetch the same JSON again.
    if !v.markup {
        return match status {
            200..=299 => (None, WallKind::None),
            300..=399 => (
                Some(format!("{status}: a redirect that was not followed")),
                WallKind::Empty,
            ),
            404 | 410 => (
                Some(format!("http {status} (nothing exists at this URL)")),
                WallKind::NotFound,
            ),
            s if API_REFUSAL_CODES.contains(&s) => (Some(format!("http {s}")), WallKind::Status),
            // 400, 405, 409, 422, 500…: the server's answer about the request, with a body that
            // says why. The caller needs that body, and no other tier would get a different one.
            _ => (None, WallKind::None),
        };
    }

    // No bytes at all is the strongest signal there is that nothing was delivered, and it was the
    // one signal nothing looked at: a page with an empty `<body>` was caught below, while a
    // response with no document whatsoever fell through every check and came out a success.
    //
    // Measured on two real sites: a `302` whose body was empty, and a `200` from a tier that had
    // been quietly refused. Both were reported as delivered pages, both stopped the ladder from
    // climbing, and both returned zero characters to the caller with no reason given.
    if html.trim().is_empty() {
        return (
            Some(match status {
                300..=399 => format!(
                    "{status} with no body: a redirect that was not followed, or a silent refusal"
                ),
                _ => format!("{status} with no document at all"),
            }),
            WallKind::Empty,
        );
    }

    // A redirect that still has a body is a redirect nobody followed. The fetcher follows ten, so
    // reaching here means a loop, a longer chain, or a tier that does not redirect at all — and
    // the body of a 3xx is a courtesy sentence, never the page. `https://x.com/explore` answered
    // `302` with seventy-four bytes reading "Found. Redirecting to /i/flow/login", and without
    // this the ladder took that for the timeline and stopped climbing.
    if (300..400).contains(&status) && body_text.len() < STUB_LIMIT {
        return (
            Some(format!(
                "{status} carrying only a redirect notice: the redirect was not followed"
            )),
            WallKind::Empty,
        );
    }

    // A stub that answers 200 has to be caught before the delivered-content shortcut below, which
    // only asks whether the page is long enough. A soft 404 and a subscription stub both clear
    // 2000 characters routinely, and both were coming back as the article that was asked for.
    if (200..300).contains(&status) && body_text.len() < STUB_LIMIT {
        if let Some(reason) = stub_reason(low, v) {
            return reason;
        }
    }

    // Delivered content check first — vendor scripts appear on every page of customer sites
    if (200..300).contains(&status) && body_text.len() >= 2000 {
        let has_block = DEFINITE_BLOCK_TEXT.iter().any(|s| v.low_text.contains(s))
            || FOREIGN_DEFINITE.is_match(&v.low_text);
        if !has_block {
            return (None, WallKind::None);
        }
    }

    // Hold detection first — specific actionable truth
    for sign in HOLD_SIGNS {
        if v.rendered_contains(sign) {
            return (
                Some(format!("human-verification challenge ({})", sign)),
                WallKind::Hold,
            );
        }
    }
    if let Some(sign) = FOREIGN_HOLD_TEXT.iter().find(|s| v.low_text.contains(**s)) {
        return (
            Some(format!("human-verification challenge ({sign})")),
            WallKind::Hold,
        );
    }

    for sign in CLOUDFLARE_SIGNS {
        if low.contains(sign) {
            return (
                Some(format!("cloudflare wall ({})", sign)),
                WallKind::Cloudflare,
            );
        }
    }
    for sign in VENDOR_SIGNS {
        if sign.channel == SignChannel::Body && low.contains(sign.needle) {
            return (
                Some(format!("browser-fingerprinting wall ({})", sign.needle)),
                WallKind::Vendor,
            );
        }
    }
    for sign in LOGIN_WALL_SIGNS {
        if v.rendered_contains(sign) {
            return (Some(format!("login wall ({})", sign)), WallKind::Login);
        }
    }
    for sign in OTHER_SIGNS {
        if low.contains(sign) {
            return (Some(format!("bot wall ({})", sign)), WallKind::Generic);
        }
    }
    if let Some(sign) = FOREIGN_BLOCK_TEXT
        .iter()
        .chain(FOREIGN_DENIED_TEXT)
        .find(|s| v.low_text.contains(**s))
    {
        return (Some(format!("bot wall ({sign})")), WallKind::Generic);
    }

    if let Some(caps) = TITLE_RE.captures(low) {
        if let Some(title) = caps.get(1) {
            let t = title.as_str().trim();
            if CAPTCHA_TITLES.contains(&t) {
                // A title says something is in the way; the widget on the page says what, and
                // whether a loop or a model is what answers it.
                let reason = match crate::challenge::detect_all(html).first() {
                    Some(w) => format!("challenge page (title: {t}, widget: {})", w.widget),
                    None => format!("challenge page (title: {t})"),
                };
                return (Some(reason), WallKind::Generic);
            }
        }
    }

    if BLOCKED_CODES.contains(&status) {
        return (Some(format!("http {}", status)), WallKind::Status);
    }

    if status == 404 || status == 410 {
        return (
            Some(format!("http {} (page does not exist at this URL)", status)),
            WallKind::NotFound,
        );
    }

    // Non-HTML replies are legitimately short
    let looks_html =
        low.contains("<html") || low.contains("<body") || low.contains("<!doctype html");
    if !(200..300).contains(&status) || !looks_html {
        return (None, WallKind::None);
    }

    let body = body_text;
    if v.declared && !body.is_empty() {
        return (None, WallKind::None);
    }
    if body.len() < 200 {
        // A short page is only suspicious when the HTML is large (an app shell that never
        // rendered) or shows SPA / noscript hints with almost no text. Small static pages
        // such as example.com are genuine and must pass.
        let spa_hint = low.contains("<noscript")
            || low.contains("id=\"root\"")
            || low.contains("id=\"app\"")
            || low.contains("id=\"__next\"")
            || low.contains("__nuxt")
            || low.contains("data-reactroot");
        if body.is_empty() || html.len() > 6_000 || (spa_hint && body.len() < 60) {
            return (
                Some("near-empty body (unrendered SPA, interstitial or silent wall)".to_string()),
                WallKind::Empty,
            );
        }
        return (None, WallKind::None);
    }

    if html.len() > 60_000 && body.len() < 3_000 && (body.len() as f64 / html.len() as f64) < 0.02 {
        return (
            Some(format!(
                "shell page: {} chars of text in {} of HTML (JS not executed)",
                body.len(),
                html.len()
            )),
            WallKind::Empty,
        );
    }

    (None, WallKind::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_two_hundred_that_says_the_page_is_gone_is_not_a_delivered_page() {
        // Measured shape of a soft 404: the server answers 200 and the body is a short template
        // saying the thing is not there. Today that is delivered as content, and the caller reads
        // a "page not found" notice as if it were the article it asked for. No tier fixes it, so
        // it also has to stop the ladder rather than cost four climbs.
        let html = "<!doctype html><html><head><title>Page not found</title></head><body>\
             <h1>404</h1><p>Sorry, we could not find the page you were looking for.</p>\
             <a href=\"/\">Back to home</a></body></html>";
        let text = "404 Sorry, we could not find the page you were looking for. Back to home";
        let (reason, kind) = classify(200, html, text);
        assert_eq!(kind, WallKind::SoftNotFound);
        assert!(reason.is_some());
    }

    #[test]
    fn an_edge_refusal_reworded_by_the_site_is_a_wall_by_its_reference_number() {
        let text = "We're sorry for any inconvenience, but the site is currently unavailable.              Please contact our support team for help. Submit Incident Number:              18.52a3cf17.1795902430.290d73e1";
        let html = format!("<!doctype html><html><body><h1>{text}</h1></body></html>");
        let (reason, kind) = classify(200, &html, text);
        assert_eq!(kind, WallKind::Vendor, "{reason:?}");
        // A version number, an address and a date are not one.
        for plain in [
            "Release 18.2.1795902430 is out. Download it from 10.0.0.1 today.",
            "Order 18.52a3cf17 shipped on 2026.11.28 and arrives soon.",
        ] {
            let html = format!("<!doctype html><html><body><p>{plain}</p></body></html>");
            assert_eq!(classify(200, &html, plain).1, WallKind::None, "{plain}");
        }
    }

    #[test]
    fn a_page_that_discusses_404s_at_length_is_not_mistaken_for_one() {
        // The obvious way to get this wrong is to match the phrase anywhere. An article *about*
        // broken links carries every phrase a soft 404 does, and is the page the caller asked for.
        let body = "Sorry, we could not find the page you were looking for is the message most \
             servers show. In this article we look at how a 404 not found response differs from a \
             soft 404, why search engines care, and what a page not found template should say. "
            .repeat(20);
        let html = format!(
            "<!doctype html><html><head><title>Understanding soft 404s</title></head>\
             <body><article>{body}</article></body></html>"
        );
        let (reason, kind) = classify(200, &html, &body);
        assert_eq!(kind, WallKind::None, "{reason:?}");
    }

    #[test]
    fn a_subscription_stub_is_told_apart_from_the_article_it_is_hiding() {
        // The publisher declares it themselves in JSON-LD, and the stub carries the call to action
        // where the rest of the article should be. Either signal alone is weak; together they are
        // the difference between having the article and having its first paragraph.
        let html = "<!doctype html><html><head><title>The story</title>\
             <script type=\"application/ld+json\">{\"@type\":\"NewsArticle\",\"isAccessibleForFree\":false}</script>\
             </head><body><h1>The story</h1><p>The first paragraph is free.</p>\
             <div class=\"paywall\">Subscribe to continue reading.</div></body></html>";
        let text = "The story The first paragraph is free. Subscribe to continue reading.";
        let (reason, kind) = classify(200, html, text);
        assert_eq!(kind, WallKind::Paywall, "{reason:?}");
    }

    #[test]
    fn a_whole_article_with_a_subscribe_box_at_the_bottom_is_still_the_article() {
        // Nearly every publisher puts a subscription pitch under the piece. Matching that would
        // report a paywall on exactly the pages that got past one.
        let body = "The council voted on Tuesday to approve the measure after a long debate. "
            .repeat(60)
            + " Subscribe to continue reading our award-winning journalism.";
        let html = format!(
            "<!doctype html><html><head><title>Council votes</title></head>\
             <body><article>{body}</article></body></html>"
        );
        let (reason, kind) = classify(200, &html, &body);
        assert_eq!(kind, WallKind::None, "{reason:?}");
    }

    #[test]
    fn an_interstitial_that_verifies_on_its_own_is_recognised_as_one() {
        let says = |text: &str| challenge_is_self_verifying(&PageView::new("", text));
        // A person reading "Just a moment" waits; pointer activity there is what a script does.
        assert!(says("just a moment...\nwe must verify your session"));
        assert!(says("verification successful. waiting for x to respond"));
        assert!(!says("press and hold the button to confirm"));
        assert!(!says("select all images with a bus"));
    }

    #[test]
    fn an_interstitial_is_known_by_what_it_is_made_of_whatever_it_says() {
        // The page as a browser rendered it on a live site, with the wording of the day:
        // "Performing security verification". None of the phrases this was keyed on is in it.
        let html = include_str!("../fixtures/walls/interstitial-verifying.html");
        let text = "www.example.test\nPerforming security verification\n\nThis website uses a \
                    security service to protect against malicious bots. This page is displayed \
                    while the website verifies you are not a bot.\n\nRay ID: a593f17def41a670";
        assert!(challenge_is_self_verifying(&PageView::new(html, text)));
        // Measured on this machine: a security product writes 220 KB of its own styles into the
        // head of every page the browser loads, which puts everything the interstitial is made
        // of past the part of the markup that is scanned.
        let injected = html.replace(
            "<style></style>",
            &format!("<style>{}</style>", ".abn{display:none}".repeat(13_000)),
        );
        assert!(injected.len() > SCAN_LIMIT + 200_000);
        assert!(challenge_is_self_verifying(&PageView::new(&injected, text)));
        // Reworded again tomorrow, it is still the same page.
        let reworded = html.replace("Just a moment...", "One second");
        assert!(challenge_is_self_verifying(&PageView::new(
            &reworded,
            "Confirming this visit"
        )));
        // A page with nothing of its own to show, that reloads itself and tells a reader without
        // scripts to turn them on, is one too, whoever serves it.
        let plain = "<html><head><title>Hold on</title><meta name=\"robots\" content=\"noindex\">\
                     <meta http-equiv=\"refresh\" content=\"30\"></head><body><p>One moment.</p>\
                     <noscript>Turn on JavaScript to continue.</noscript>\
                     <script src=\"/check.js\"></script></body></html>";
        assert!(challenge_is_self_verifying(&PageView::new(
            plain,
            "One moment."
        )));
        // An article on a site behind the same network is not: the network's script is on every
        // page it serves, and a long page that refreshes itself is a live blog.
        let body = "The council met on Tuesday and voted on the budget. ".repeat(40);
        let article = format!(
            "<html><head><meta http-equiv=\"refresh\" content=\"300\"></head><body>\
             <script src=\"/cdn-cgi/challenge-platform/scripts/jsd/main.js\"></script>\
             <article>{body}</article><noscript>Enable JavaScript for comments.</noscript>\
             </body></html>"
        );
        assert!(!challenge_is_self_verifying(&PageView::new(
            &article, &body
        )));
    }

    #[test]
    fn a_refusal_behind_a_passed_challenge_names_what_happened() {
        let why = origin_refusal(403);
        assert!(why.starts_with("origin refusal"), "{why}");
        assert!(
            why.contains("403") && why.contains("challenge was passed"),
            "{why}"
        );
    }

    #[test]
    fn the_proof_of_work_wall_is_recognised_from_its_sdk_and_not_from_a_challenge_page() {
        // It shows nothing. The only evidence is its SDK and its headers, so those are what the
        // classifier looks for.
        let sdk = "<script src=\"https://x.kpsdk.io/ips.js\"></script>";
        assert!(is_proof_of_work_wall(&PageView::new(sdk, "")));
        assert!(is_proof_of_work_wall(&wire(
            SHELL,
            &[("x-kpsdk-ct", "abc")],
            &[]
        )));
        let ordinary = "<html><body>an ordinary page</body></html>";
        assert!(!is_proof_of_work_wall(&PageView::new(ordinary, "")));
    }

    #[test]
    fn a_proof_of_work_clearance_is_re_earned_before_it_lapses_and_never_otherwise() {
        let pow = PageView::new("<script src=\"https://x.kpsdk.io/ips.js\"></script>", "");
        // Fresh: leave it alone.
        assert!(!warm_needs_reissue(&pow, 0));
        assert!(!warm_needs_reissue(&pow, POW_TOKEN_LIFETIME_SECS - 1));
        // Old enough that the next request would 403: re-earn it.
        assert!(warm_needs_reissue(&pow, POW_TOKEN_LIFETIME_SECS));
        // The observed floor is 60s, so the reissue point has to sit below it with room to spare.
        const { assert!(POW_TOKEN_LIFETIME_SECS < 60) };
        // Any other wall is not re-navigated: a Cloudflare interstitial verifying itself is made
        // worse by reloading, not better.
        assert!(!warm_needs_reissue(
            &PageView::new("just a moment...", ""),
            600
        ));
    }

    #[test]
    fn every_wall_the_benchmark_names_is_one_the_classifier_knows() {
        // The two lists have to agree, or a failed run reports "blocked by something".
        for name in [
            "kasada",
            "akamai",
            "captcha-delivery.com",
            "managed-challenge",
            "bot-manager",
            "turnstile",
            "press-and-hold",
            "none",
        ] {
            assert!(wall_is_known(name), "{name}");
        }
        assert!(!wall_is_known("a vendor nobody has heard of"));
    }

    #[test]
    fn every_vendor_sign_is_declared_once_with_the_channel_it_arrives_on() {
        // A vendor announces itself on one of three channels, and which one decides where to look
        // for it. A header name never appears in a body; a cookie name rarely does. Declaring the
        // channel beside the needle is what stops a sign from being searched for in the one place
        // it cannot be.
        for sign in VENDOR_SIGNS {
            assert!(
                sign.id.contains('.'),
                "a sign is identified by the vendor's endpoint, never its brand: {}",
                sign.id
            );
            assert_eq!(
                sign.needle,
                sign.needle.to_ascii_lowercase(),
                "haystacks are lowercased once, so needles must already be: {}",
                sign.needle
            );
        }
        for (i, a) in VENDOR_SIGNS.iter().enumerate() {
            for b in &VENDOR_SIGNS[i + 1..] {
                assert!(
                    !(a.channel == b.channel && a.needle == b.needle),
                    "declared twice on the same channel: {}",
                    a.needle
                );
            }
        }
        // Every vendor in the table is one the benchmark can name, and the reverse.
        for name in ["kpsdk.io", "incapsula", "perfdrive.com", "perimeterx.net"] {
            assert!(wall_is_known(name), "{name}");
        }
    }

    /// A shell: what a walled site serves when it has decided to say nothing. No vendor string
    /// anywhere in it — the whole point is that the body gives nothing away.
    const SHELL: &str = "<html><head></head><body><div id=\"root\"></div></body></html>";

    fn wire<'a>(html: &'a str, headers: &[(&str, &str)], cookies: &[&str]) -> PageView<'a> {
        let h: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let c: Vec<String> = cookies.iter().map(|s| (*s).to_string()).collect();
        PageView::new(html, "").on_the_wire(&h, &c)
    }

    #[test]
    fn a_wall_whose_only_tell_is_a_response_header_is_named_from_it() {
        // The measured failure this exists for: the proof-of-work vendor's block came back as
        // "near-empty body", because its only give-away is a header and the classifier only read
        // bodies. A block whose cause is knowable must not be reported as a block of unknown cause.
        let v = wire(SHELL, &[("x-kpsdk-ct", "2|abc|def")], &[]);
        let (reason, kind) = classify_view(403, SHELL, &v);
        assert_eq!(kind, WallKind::Vendor);
        assert!(
            reason.as_deref().unwrap_or_default().contains("x-kpsdk-ct"),
            "the reason names the evidence: {reason:?}"
        );
    }

    #[test]
    fn a_player_flag_that_happens_to_contain_px_is_not_a_fingerprinting_wall() {
        // Measured on a video watch page: its player config carries `web_player_px_controls`, and
        // the bare `_px_` needle called the whole page a vendor wall and sent the ladder to warm,
        // while the http tier had the complete page.
        // Little visible text in a large document, as a script-built page arrives at the http tier.
        let words = "Never gonna give you up. ".repeat(20);
        let html = format!(
            "<html><head><script>var cfg = {{\"web_player_px_controls\":true}};</script></head><body><h1>Video</h1><p>{words}</p></body></html>"
        );
        let (reason, kind) = classify(200, &html, &words);
        assert_ne!(kind, WallKind::Vendor, "{reason:?}");
    }

    #[test]
    fn the_fingerprinting_vendors_block_page_is_still_named_from_its_body() {
        // Without its captcha mount (which the hold check names first): only the boot script.
        let html = "<html><head><script>window._pxAppId = 'PXabc123';window._pxJsClientSrc = '/abc123/init.js';</script></head><body></body></html>";
        let (_, kind) = classify(403, html, "");
        assert_eq!(kind, WallKind::Vendor);
    }

    #[test]
    fn a_wall_whose_only_tell_is_a_cookie_is_named_from_it() {
        let v = wire(SHELL, &[], &["visid_incap_9812"]);
        let (reason, kind) = classify_view(200, SHELL, &v);
        assert_eq!(kind, WallKind::Vendor);
        assert!(
            reason
                .as_deref()
                .unwrap_or_default()
                .contains("visid_incap_"),
            "a per-visitor suffix must not hide the sign: {reason:?}"
        );
    }

    #[test]
    fn a_header_value_that_merely_mentions_a_vendor_is_not_read_as_that_header_arriving() {
        // A policy header listing the vendor's script host is not the vendor's header arriving.
        // Matching anywhere in the haystack would call every site that merely allows the script a
        // wall.
        let v = wire(
            SHELL,
            &[(
                "content-security-policy",
                "script-src https://x.kpsdk.io x-kpsdk-ct",
            )],
            &[],
        );
        assert!(vendor_on_the_wire(&v).is_none());
    }

    #[test]
    fn a_page_that_really_arrived_is_still_delivered_when_the_vendor_is_on_the_wire() {
        // The fence around the whole feature. A wire sign labels a page; it never withholds one.
        let text = "word ".repeat(700);
        let body = format!("<html><body><article>{text}</article></body></html>");
        let headers = [("x-kpsdk-ct".to_string(), "2|abc".to_string())];
        let v = PageView::new(&body, &text).on_the_wire(&headers, &[]);
        let (reason, kind) = classify_view(200, &body, &v);
        assert_eq!(reason, None, "a delivered page stays delivered");
        assert_eq!(kind, WallKind::None);
        assert!(
            vendor_on_the_wire(&v).is_some(),
            "and the vendor is still reported"
        );
    }

    #[test]
    fn a_clearance_only_a_live_runtime_can_hold_is_told_apart_from_a_cookie_one() {
        // The predicate that decides whether keeping a page open is worth a Chrome tab.
        let sdk = "<script src=\"https://x.kpsdk.io/ips.js\"></script>";
        assert!(clearance_lives_in_the_runtime(&PageView::new(sdk, "")));
        assert!(clearance_lives_in_the_runtime(&wire(
            SHELL,
            &[("x-kpsdk-ct", "abc")],
            &[]
        )));
        // Cookie-borne clearances: the per-domain profile already carries these between fetches, so
        // a kept page would buy nothing. Each is a real wall — just not one worth a held tab.
        for cookie in ["_abck", "bm_sz", "visid_incap_9", "datadome", "reese84"] {
            assert!(
                !clearance_lives_in_the_runtime(&wire(SHELL, &[], &[cookie])),
                "{cookie} clears with a cookie, not a runtime"
            );
        }
        assert!(!clearance_lives_in_the_runtime(&PageView::new(
            "just a moment...",
            ""
        )));
        assert!(!clearance_lives_in_the_runtime(&PageView::new(
            "<html><body>an ordinary page</body></html>",
            ""
        )));
    }

    #[test]
    fn a_lapsed_clearance_is_re_earned_when_only_the_wire_says_so() {
        // This is the assertion the live target fails today: the clearance is stale, nothing in the
        // body says so, and the header does.
        let v = wire(SHELL, &[("x-kpsdk-ct", "2|abc")], &[]);
        assert!(!warm_needs_reissue(&v, 0));
        assert!(warm_needs_reissue(&v, POW_TOKEN_LIFETIME_SECS));
    }

    #[test]
    fn a_cookie_name_is_read_off_a_set_cookie_line_and_its_value_is_left_behind() {
        let headers = [
            (
                "set-cookie".to_string(),
                "visid_incap_9=abc; path=/; HttpOnly".to_string(),
            ),
            ("content-type".to_string(), "text/html".to_string()),
        ];
        assert_eq!(cookie_names(&headers), vec!["visid_incap_9".to_string()]);
    }

    #[test]
    fn a_vendors_hard_block_is_told_apart_from_its_challenge() {
        // Measured on a real wall: the verdict sits in the top document as `'t':'bv'`, while the
        // words that explain it live in a frame this session cannot read.
        let block = "<script>var dd={'rt':'c','cid':'x','t':'bv','host':'geo.captcha-delivery.com'}</script>";
        let challenge = "<script>var dd={'rt':'c','cid':'x','t':'fe','host':'geo.captcha-delivery.com'}</script>";
        assert!(wall_is_hard_block(block));
        assert!(
            !wall_is_hard_block(challenge),
            "a challenge can still be answered"
        );
        assert!(
            !wall_is_hard_block("var dd={'t':'bv'}"),
            "only that vendor's object means this"
        );
    }

    #[test]
    fn a_page_a_local_product_has_written_into_is_recognised() {
        // The only traffic a vendor's device check ever made went to the antivirus, not to the
        // vendor. Nobody would find that from the wall's own wording.
        let html = "<html><head><link rel=\"stylesheet\" href=\"https://gc.kis.v2.scr.kaspersky-labs.com/x/abn/main.css\"></head></html>";
        assert!(local_injection(html).is_some());
        assert!(local_injection("<html><body>plain</body></html>").is_none());
    }

    #[test]
    fn a_challenge_that_says_it_passed_is_worth_waiting_for() {
        // The page said so; extending the deadline here is not hoping.
        assert!(challenge_reports_progress(
            "we must verify your session\nverification successful. waiting for www.x.test to respond"
        ));
        assert!(!challenge_reports_progress("access denied"));
        assert!(!challenge_reports_progress(""));
    }

    #[test]
    fn a_wall_that_names_the_address_is_recognised_as_one() {
        // Nothing on that page can be solved: another exit is the only move.
        assert!(wall_blames_the_address(
            "we detected unusual activity from your device or network. reasons may include"
        ));
        assert!(wall_blames_the_address("access is temporarily restricted"));
        assert!(!wall_blames_the_address(
            "please complete the security check"
        ));
    }

    #[test]
    fn a_response_with_no_document_at_all_is_never_a_delivered_page() {
        // The signal nothing looked at. A page with an empty `<body>` was caught; a response with
        // no document whatsoever fell through every check and came out a success, which stopped
        // the ladder climbing and handed the caller zero characters with no reason given.
        for (status, html) in [(200u16, ""), (302, ""), (301, "   "), (200, "\n\n")] {
            let parts = crate::extraction::parse_page(html, &crate::ParseWants::text());
            let view = PageView::new(html, &parts.text);
            let (reason, kind) = classify_view(status, html, &view);
            assert_eq!(kind, WallKind::Empty, "{status} {html:?}");
            assert!(reason.is_some(), "{status} {html:?}");
        }
    }

    #[test]
    fn a_redirect_with_no_body_says_it_was_a_redirect() {
        // The next step differs: a redirect wants following, a refusal wants another tier. A
        // caller told only "empty" cannot tell those apart.
        let parts = crate::extraction::parse_page("", &crate::ParseWants::text());
        let view = PageView::new("", &parts.text);
        let (reason, _) = classify_view(302, "", &view);
        assert!(
            reason.as_deref().is_some_and(|r| r.contains("redirect")),
            "{reason:?}"
        );
    }

    /// A redirect with a courtesy sentence in it is still a redirect. This is the exact body
    /// `https://x.com/explore` answers with, and taking it for the timeline is what stopped the
    /// ladder from ever opening a browser on that URL.
    #[test]
    fn a_redirect_carrying_only_a_notice_is_not_the_page() {
        let html = r#"<p>Found. Redirecting to /i/flow/login?redirect_after_login=%2Fexplore</p>"#;
        let parts = crate::extraction::parse_page(html, &crate::ParseWants::text());
        let view = PageView::new(html, &parts.text);
        let (reason, kind) = classify_view(302, html, &view);
        assert_eq!(kind, WallKind::Empty, "{reason:?}");
        assert!(
            reason.as_deref().is_some_and(|r| r.contains("redirect")),
            "{reason:?}"
        );
    }

    /// The two Cloudflare walls are not the same wall and do not want the same tier. The
    /// discriminator has to be the challenge page's own markup: `cdn-cgi/challenge-platform` is on
    /// every Cloudflare customer page, and keying on it would send half the web to the headful
    /// tier.
    #[test]
    fn the_managed_challenge_is_told_apart_from_just_a_moment() {
        let managed = r#"<html><body><div id="challenge-form" class="cf-chl"></div>
            <script>window._cf_chl_opt={cvId:"3"}</script></body></html>"#;
        assert!(cloudflare_is_managed_challenge(&managed.to_lowercase()));

        let interstitial =
            "<html><head><title>just a moment...</title></head><body>checking your browser</body></html>";
        assert!(!cloudflare_is_managed_challenge(interstitial));

        // An ordinary page of a Cloudflare customer: the bot-management script is present and no
        // challenge was served. This is the one that must not be caught.
        let delivered = r#"<html><body><article>The article, in full.</article>
            <script src="/cdn-cgi/challenge-platform/h/b/scripts/jsd/main.js"></script></body></html>"#;
        assert!(!cloudflare_is_managed_challenge(&delivered.to_lowercase()));
    }

    /// A site that has decided about your address does not always say so. This is verbatim what
    /// `homedepot.com` returns to a browser tier once it has: a `200`, its own error template, two
    /// hundred characters, no challenge and no status code. It was being returned as the page.
    #[test]
    fn the_sites_own_error_template_is_not_the_page() {
        let html = "<html><head><title>The Home Depot</title></head><body>\
            <p>#1 Home Improvement Retailer</p>\
            <h1>Oops!! Something went wrong. Please refresh page</h1><button>Refresh</button>\
            <p>How doers get more done. Need Help? Visit our Customer Service Center</p>\
            </body></html>";
        let parts = crate::extraction::parse_page(html, &crate::ParseWants::text());
        let view = PageView::new(html, &parts.text);
        let (reason, kind) = classify_view(200, html, &view);
        assert_eq!(kind, WallKind::Generic, "{reason:?}");
        assert!(
            reason.as_deref().is_some_and(|r| r.contains("error page")),
            "{reason:?}"
        );
    }

    /// A page that is *about* an outage is not an outage. The short-page gate is what keeps the
    /// phrase list from eating articles, so it is worth a test of its own.
    #[test]
    fn an_article_about_things_going_wrong_is_still_an_article() {
        let body = "Something went wrong at the datacentre that night, and the postmortem is \
                    worth reading in full. "
            .repeat(60);
        let html = format!("<html><head><title>The outage</title></head><body><article><p>{body}</p></article></body></html>");
        let parts = crate::extraction::parse_page(&html, &crate::ParseWants::text());
        let view = PageView::new(&html, &parts.text);
        let (reason, kind) = classify_view(200, &html, &view);
        assert_eq!(kind, WallKind::None, "{reason:?}");
    }

    /// …and a redirect that really does carry the page does not trip it. Some sites answer a 3xx
    /// with the full document beside the `Location` header, and throwing that away would cost a
    /// page that was delivered.
    #[test]
    fn a_redirect_that_carries_a_whole_page_is_left_alone() {
        let body = "Real article text. ".repeat(300);
        let html = format!("<html><body><article><p>{body}</p></article></body></html>");
        let parts = crate::extraction::parse_page(&html, &crate::ParseWants::text());
        let view = PageView::new(&html, &parts.text);
        let (reason, kind) = classify_view(301, &html, &view);
        assert_eq!(kind, WallKind::None, "{reason:?}");
    }

    #[test]
    fn a_real_page_is_not_caught_by_the_empty_document_rule() {
        let html = "<html><body><p>Real content, long enough that nothing here mistakes it for a \
                    wall or an unrendered application shell of any kind at all.</p></body></html>";
        let parts = crate::extraction::parse_page(html, &crate::ParseWants::text());
        let view = PageView::new(html, &parts.text);
        assert_eq!(classify_view(200, html, &view).1, WallKind::None);
    }

    #[test]
    fn test_cloudflare() {
        let html = "<html><title>Just a moment...</title><div>Checking your browser</div></html>";
        let (reason, kind) = classify(200, html, "Checking your browser");
        assert_eq!(kind, WallKind::Cloudflare);
        assert!(reason.is_some());
    }

    #[test]
    fn test_hold() {
        let html = "<html>press and hold to verify</html>";
        let (_, kind) = classify(200, html, "press and hold");
        assert_eq!(kind, WallKind::Hold);
    }

    #[test]
    fn small_static_page_is_genuine() {
        let html = "<!doctype html><html><head><title>Example Domain</title></head><body><h1>Example Domain</h1><p>This domain is for use in documentation examples.</p></body></html>";
        let (reason, kind) = classify(
            200,
            html,
            "Example Domain This domain is for use in documentation examples.",
        );
        assert_eq!(kind, WallKind::None, "{reason:?}");
    }

    #[test]
    fn unrendered_spa_shell_is_empty() {
        let html = format!(
            "<html><body><div id=\"root\"></div><script>{}</script></body></html>",
            "x".repeat(7000)
        );
        let (_, kind) = classify(200, &html, "");
        assert_eq!(kind, WallKind::Empty);
        let html2 = "<html><body><noscript>Enable JS</noscript><div id=\"app\">Loading…</div></body></html>";
        let (_, kind2) = classify(200, html2, "Enable JS Loading…");
        assert_eq!(kind2, WallKind::Empty);
    }

    #[test]
    fn clamp_to_boundary_never_splits_a_character() {
        assert_eq!(clamp_to_boundary("abc", 10), "abc");
        assert_eq!(clamp_to_boundary("abcdef", 3), "abc");
        // 'é' is two bytes: cutting at 2 would split it, so we fall back to 1.
        assert_eq!(clamp_to_boundary("aé", 2), "a");
        assert_eq!(clamp_to_boundary("aé", 3), "aé");
    }

    /// The scan cap has to hold even when it lands mid-character. `html.get(..200_000)` returns
    /// None there, and the old `unwrap_or(html)` quietly lowercased the whole document instead —
    /// so a wall sign far past the cap would be found, and huge pages paid for it every call.
    #[test]
    fn scan_cap_holds_at_a_multibyte_boundary() {
        // Put 'é' straddling byte 200_000 so the naive slice would fail.
        let prefix = "<html><body>";
        let mut html = format!("{}{}", prefix, "a".repeat(SCAN_LIMIT - 1 - prefix.len()));
        html.push('é');
        assert!(!html.is_char_boundary(SCAN_LIMIT));
        html.push_str("<div>just a moment</div>");
        let (reason, kind) = classify(200, &html, "");
        assert_ne!(
            kind,
            WallKind::Cloudflare,
            "the cloudflare sign sits past the scan cap and must not be reached: {reason:?}"
        );
    }

    #[test]
    fn geo_gate_is_detected() {
        // Long enough to clear the short-page branch, short enough to stay under the gate cap.
        let body = format!(
            "Welcome. {} Please select your country to continue.",
            "We ship to many places. ".repeat(12)
        );
        let html = format!("<html><body><p>{}</p></body></html>", body);
        let (reason, kind) = classify(200, &html, &body);
        assert_eq!(kind, WallKind::Gate, "{reason:?}");
    }

    #[test]
    fn test_none() {
        let html = "<html><body><p>Hello world ".repeat(500);
        let text = "Hello world ".repeat(500);
        let (reason, kind) = classify(200, &html, &text);
        assert_eq!(kind, WallKind::None);
        assert!(reason.is_none());
    }

    fn data(status: u16, ct: &str, body: &str) -> (Option<String>, WallKind) {
        classify_view(status, body, &PageView::new(body, body).typed(ct, body))
    }

    #[test]
    fn data_is_never_phrase_matched_and_api_answers_are_answers() {
        let body = r#"{"items":[{"title":"Access denied"},{"title":"Verify you are a human"}]}"#;
        assert_eq!(data(200, "application/json", body).1, WallKind::None);
        assert_eq!(
            data(200, "text/plain", "Just a moment...").1,
            WallKind::None
        );
        for status in [202, 400, 405, 409, 422, 500] {
            assert_eq!(
                data(status, "application/json", "{}"),
                (None, WallKind::None),
                "{status}"
            );
        }
        // An empty 204 is "done", not a silent refusal.
        assert_eq!(data(204, "application/json", "").1, WallKind::None);
        for status in [401, 403, 429, 503] {
            assert_eq!(data(status, "application/json", "{}").1, WallKind::Status);
        }
        assert_eq!(data(404, "application/json", "{}").1, WallKind::NotFound);
        // The same 405 on a page is still what it always was.
        assert_eq!(
            classify(405, "<html><body>x</body></html>", "x").1,
            WallKind::Status
        );
    }

    #[test]
    fn a_page_labelled_as_data_is_still_read_as_a_page() {
        let wall = "<!DOCTYPE html><html><head><title>Just a moment...</title></head></html>";
        assert!(is_markup("application/json", wall));
        assert_eq!(data(200, "application/json", wall).1, WallKind::Cloudflare);
        assert!(!is_markup("application/json", "{\"a\":1}"));
        assert!(
            is_markup("", "{\"a\":1}"),
            "no type at all is the old behaviour"
        );
    }

    #[test]
    fn walls_in_spanish_portuguese_french_and_german_are_walls() {
        for (text, kind) in [
            (
                "Haz clic en el botón de abajo para continuar comprando",
                WallKind::Generic,
            ),
            (
                "Clique no botão abaixo para continuar comprando",
                WallKind::Generic,
            ),
            (
                "Cliquez sur le bouton ci-dessous pour continuer vos achats",
                WallKind::Generic,
            ),
            (
                "Klicke auf die Schaltfläche unten, um mit dem Einkaufen fortzufahren",
                WallKind::Generic,
            ),
            ("Hemos detectado tráfico inusual", WallKind::Generic),
            ("Acesso negado", WallKind::Generic),
            (
                "Wir führen eine Überprüfung Ihres Browsers durch",
                WallKind::Generic,
            ),
            ("Mantén pulsado el botón", WallKind::Hold),
            ("Appuyez et maintenez le bouton", WallKind::Hold),
        ] {
            let html =
                format!("<html><head><title>x</title></head><body><p>{text}</p></body></html>");
            assert_eq!(classify(200, &html, text).1, kind, "{text}");
        }
        // A long Spanish article is not a wall for using the language.
        let body =
            "El ayuntamiento aprobó el proyecto del puerto tras un largo debate. ".repeat(60);
        let html = format!("<html><body><article>{body}</article></body></html>");
        assert_eq!(classify(200, &html, &body).1, WallKind::None);
        // Nor a German how-to for telling the reader to hold a key down.
        let howto =
            "Um das Gerät neu zu starten, die Shift-Taste gedrückt halten und warten. ".repeat(40);
        let html = format!("<html><body><article>{howto}</article></body></html>");
        assert_eq!(classify(200, &html, &howto).1, WallKind::None);
    }

    #[test]
    fn a_tiny_browser_page_after_a_refusal_is_the_refusal() {
        let reason =
            tiny_after_refusal(Some(403), 200, r#"{"message": "Forbidden", "error": 403}"#);
        assert!(reason.is_some());
        assert!(tiny_after_refusal(Some(403), 200, "Blocked. Too many requests.").is_some());
        // A short real answer from an API.
        assert!(tiny_after_refusal(Some(403), 200, r#"{"ok":true,"id":7}"#).is_none());
        // Nothing was refused: a short page is a short page.
        assert!(tiny_after_refusal(None, 200, "Hello").is_none());
        // Enough text to be the page.
        assert!(tiny_after_refusal(Some(403), 200, &"word ".repeat(80)).is_none());
    }

    #[test]
    fn a_short_page_read_from_its_declared_elements_is_not_an_unrendered_shell() {
        let html = format!(
            "<!DOCTYPE html><html><body>{}<shreddit-post post-title=\"Short\"></shreddit-post></body></html>",
            "<script>var a = 1;</script>".repeat(4_000)
        );
        let text = "Short\nr/x, u/someone, 3 points, 0 comments";
        let (reason, kind) = classify_view(200, &html, &PageView::new(&html, text));
        assert_eq!(kind, WallKind::Empty, "{reason:?}");
        let (reason, kind) = classify_view(200, &html, &PageView::new(&html, text).declared(true));
        assert_eq!((reason, kind), (None, WallKind::None));
        // Declared elements that held nothing are still nothing.
        let (_, kind) = classify_view(200, &html, &PageView::new(&html, "").declared(true));
        assert_eq!(kind, WallKind::Empty);
    }
}
