# Changelog

## Unreleased

The docs are now a site, built from this repository. https://svipall.illien.dev/docs/ is rendered
from `docs/` at the latest release, and `docs/README.md` is its index: each `##` is a group, the
links under it are the pages in order, and a page not linked there is not published.

- **`docs/reference/` is generated from the code.** `tools.md` lists every MCP tool with each of its
  parameters, as the server describes them, and `rest.md` every REST route with the body it
  takes. `crates/svipall/tests/reference_docs.rs` renders both and fails when the committed pages
  differ; `SVIPALL_BLESS_DOCS=1 cargo test -p svipall --test reference_docs` rewrites them.
- **The README is for the person who will use it.** What Svipall is, what an AI can do with it and
  how to set it up, in plain words. The technical sections moved to the docs; the comparison with
  similar projects is now at the end of `docs/faq.md`.
- Same-page links in `docs/faq.md`, `docs/features.md`, `docs/captcha.md` and `docs/privacy.md`
  that pointed at headings no longer in those files now point at the page that holds them.

## [2.12.0](https://github.com/illien-dev/svipall/compare/v2.11.0...v2.12.0) (2026-12-01)


### Features

* run the update from svipall desk ([#87](https://github.com/illien-dev/svipall/issues/87)) ([9ac83ff](https://github.com/illien-dev/svipall/commit/9ac83ff2e64e55e537418a0e4829adca2fa5895f))


### Bug Fixes

* update a running svipall on windows without closing it ([#86](https://github.com/illien-dev/svipall/issues/86)) ([d02f3db](https://github.com/illien-dev/svipall/commit/d02f3db30e0cc14220669a2db2d53311fb69b4a4))

## [2.11.0](https://github.com/illien-dev/svipall/compare/v2.10.0...v2.11.0) (2026-11-30)


### Features

* show which harnesses an update changes ([#81](https://github.com/illien-dev/svipall/issues/81)) ([f7988ba](https://github.com/illien-dev/svipall/commit/f7988bae8f05e20fcf049a5d7b0d5641bec4d724))


### Bug Fixes

* give svipall desk its own icon ([#79](https://github.com/illien-dev/svipall/issues/79)) ([59c5d99](https://github.com/illien-dev/svipall/commit/59c5d99d92f247941e2ecbf89f2767f9ca61f05b))
* hold svipall desk to a centred column on wide windows ([#80](https://github.com/illien-dev/svipall/issues/80)) ([ed77dc9](https://github.com/illien-dev/svipall/commit/ed77dc98f53d896190c074fd6f15cddabfca4837))
* point every link and install path at the renamed illien-dev account ([#82](https://github.com/illien-dev/svipall/issues/82)) ([3aecf4d](https://github.com/illien-dev/svipall/commit/3aecf4d2895d6534700eb73d0d91f43d7a4f8ebc))

## [2.10.0](https://github.com/illien-dev/svipall/compare/v2.9.0...v2.10.0) (2026-11-29)


### Features

* name tiktok, youtube, reddit and pdfs in the readme and manifests ([#77](https://github.com/illien-dev/svipall/issues/77)) ([6f67a8c](https://github.com/illien-dev/svipall/commit/6f67a8c03d551cddc597f5ddcc14e2c6c6f13976))

## [2.9.0](https://github.com/illien-dev/svipall/compare/v2.8.0...v2.9.0) (2026-11-29)


### Features

* switch a harness to another install method from svipall setup ([#72](https://github.com/illien-dev/svipall/issues/72)) ([6d44fb9](https://github.com/illien-dev/svipall/commit/6d44fb9c0721e6ce858b98c3368d8670571ea93e))

## [2.8.0](https://github.com/illien-dev/svipall/compare/v2.7.0...v2.8.0) (2026-11-29)


### Features

* add svipall desk, a desktop reader of the call journal ([#66](https://github.com/illien-dev/svipall/issues/66)) ([8641acd](https://github.com/illien-dev/svipall/commit/8641acd9ffb4246711d59af792e8526ee9be7cad))
* detect harnesses and install svipall into them from the cli ([#67](https://github.com/illien-dev/svipall/issues/67)) ([d43cade](https://github.com/illien-dev/svipall/commit/d43cade4be2b9a0fbc571dbb6dae17654de77709))
* set up svipall from svipall desk ([#68](https://github.com/illien-dev/svipall/issues/68)) ([ba1fdd2](https://github.com/illien-dev/svipall/commit/ba1fdd246908fe88577d0d8420bba4667d01a7ee))

## [2.7.0](https://github.com/illien-dev/svipall/compare/v2.6.0...v2.7.0) (2026-11-29)


### Features

* keep a local journal of every call served ([#63](https://github.com/illien-dev/svipall/issues/63)) ([df25417](https://github.com/illien-dev/svipall/commit/df25417d7dbda04b56ee27fa6e782f1c10598a2a))
* say how svipall reached each harness in update --check ([#64](https://github.com/illien-dev/svipall/issues/64)) ([a88b50a](https://github.com/illien-dev/svipall/commit/a88b50a3461f97ff9647ffab7e923535901fdfc0))

## [2.6.0](https://github.com/illien-dev/svipall/compare/v2.5.0...v2.6.0) (2026-11-29)


### Features

* read tiktok from what its own app is answered ([#61](https://github.com/illien-dev/svipall/issues/61)) ([4a923f3](https://github.com/illien-dev/svipall/commit/4a923f3a47eb1f03e0c3b933926d36bd0f22e693))

## [2.5.0](https://github.com/illien-dev/svipall/compare/v2.4.0...v2.5.0) (2026-11-28)


### Features

* say when a thin page would fill in if it were scrolled ([#58](https://github.com/illien-dev/svipall/issues/58)) ([14cd248](https://github.com/illien-dev/svipall/commit/14cd24819a2d702259f47a7d10b03c56a6c30837))


### Bug Fixes

* climb past a challenge served as 401, 429 or 503 ([#55](https://github.com/illien-dev/svipall/issues/55)) ([f6b3c92](https://github.com/illien-dev/svipall/commit/f6b3c92e5881f0dd0624ee3603ea35b48a0c2700))
* read an edge refusal served as 200 as the wall it is ([#57](https://github.com/illien-dev/svipall/issues/57)) ([5f13e88](https://github.com/illien-dev/svipall/commit/5f13e88372613b3a5beb0f9a4db442f4413f0463))


### Performance

* stop waiting out a wall the same route met twice ([#56](https://github.com/illien-dev/svipall/issues/56)) ([b3fd2c7](https://github.com/illien-dev/svipall/commit/b3fd2c7b31c99126ba70a5a7233d23891013df02))

## [2.4.0](https://github.com/illien-dev/svipall/compare/v2.3.0...v2.4.0) (2026-11-27)


### Features

* read an unreadable page from the alternate it declares ([#51](https://github.com/illien-dev/svipall/issues/51)) ([76a302e](https://github.com/illien-dev/svipall/commit/76a302eb04d1e286dbcb6de26d153ed4b104b5d7))


### Bug Fixes

* ask an api at the pace it declares and wait out its 429 ([#47](https://github.com/illien-dev/svipall/issues/47)) ([bc41d16](https://github.com/illien-dev/svipall/commit/bc41d1697634d1f9340d5bafd83d12993f3818cd))
* file a verdict under the site that answered, not its redirector ([#52](https://github.com/illien-dev/svipall/issues/52)) ([d7b78fc](https://github.com/illien-dev/svipall/commit/d7b78fc648f3c5c313d658873ecc6facc1ae2b4b))
* keep the log retention test inside one second of the clock ([#50](https://github.com/illien-dev/svipall/issues/50)) ([b4c7ec9](https://github.com/illien-dev/svipall/commit/b4c7ec992e60c18bf35ab7771dc018aeb346357f))

## [2.3.0](https://github.com/illien-dev/svipall/compare/v2.2.0...v2.3.0) (2026-11-27)


### Features

* read a script-only page from the schema.org data it declares ([#48](https://github.com/illien-dev/svipall/issues/48)) ([9a5adb2](https://github.com/illien-dev/svipall/commit/9a5adb2ded8dcf6828dca9f31205ddeaad97f6f8))


### Bug Fixes

* pace a route that serves data as data, not as a page ([#46](https://github.com/illien-dev/svipall/issues/46)) ([bdfd9d2](https://github.com/illien-dev/svipall/commit/bdfd9d2bf1eaddb7b90e3f4f077a2d7b97063fca))

## [2.2.0](https://github.com/illien-dev/svipall/compare/v2.1.0...v2.2.0) (2026-11-26)


### Features

* read reddit from its public pages at the http tier ([#42](https://github.com/illien-dev/svipall/issues/42)) ([d1a4fa3](https://github.com/illien-dev/svipall/commit/d1a4fa398bfe6634914daf52852987cfa6001ad7))

## 2.1.0 — 2026-11-13

`web_video` shows a video as well as reading it. Until now it returned at most 24 frames, whatever
the length, and chose them by how much the colours changed.

Both choices were wrong for the same reason. A 29-minute screen recording has few colour changes
and a lot to look at, and 24 frames of an hour is one every two and a half minutes. Published
comparisons put colour-histogram selection below plain even sampling (45.9 against 47.5 on
Video-MME at 8 frames), and the agents that do well on hour-long video look at the whole of it
small, then at a part of it closer. That is what the tool does now.

- **A plain call shows the whole video.** When the player or the stream publishes seek-bar
  thumbnails, they are drawn onto contact sheets: sixteen moments a sheet, the time written in
  the corner of every cell. No browser is opened and nothing is played. On a 28:41 video this
  was 64 moments on 4 sheets, about 1,200 tokens a sheet, in 12 s. `frames=0` turns it off.
- **Four places thumbnails come from.** A known player's storyboard, as before, and three new
  ones: a WebVTT `metadata` track of `#xywh` sprites, the tiled pictures a DASH manifest
  describes (`thumbnail_tile`), and the image playlist an HLS master lists
  (`EXT-X-IMAGE-STREAM-INF`). An HLS I-frame playlist is video and is left alone.
- **`start` and `end` look at a part.** Frames are captured from the player, spread evenly over
  the part, and the timeline that comes back is that part too. The number follows the length:
  16 for half a minute, 32 up to ten minutes, 64 up to an hour, 100 past that, twice as many
  when nothing is said, never more than four a second or 120 a call. `frames=N` sets it by hand.
  One minute of that video at six frames took 10 s.
- **A slide shown between two moments is not stepped over.** Evenly spread moments miss a
  picture that lasts less than the gap between them. Where the thumbnails show one held there,
  two or more alike in a row with no chosen moment among them, its last thumbnail is added, to
  the sheets and to a capture. Footage of the world has no such runs and gets nothing added.
  Nine frames over 5:20 of that video became ten.
- **`at` captures exact moments**, and returns the passages they fall in instead of the whole
  transcript.
- **`crop` reads small text.** `crop=x,y,w,h`, in fractions of the frame, returns that part cut
  from a capture as large as the video is (up to 3840 px wide).
- **The text on a frame is read** when the text reader is installed, and lands in the timeline
  under its frame as `on screen:`. A slide held for ten frames is said once. Without the
  reader the answer says how to get it.
- **`query` finds a moment**: where the words are said (captions), written (text read off the
  frames captured so far), or shown. The last one compares the words with the thumbnails
  through an image-text pair, and returns the pictures it found on a sheet of their own. Asked
  for "a table of benchmark results", the four best pictures of that video were its four
  benchmark tables; the search took 20 s in a debug build, 240 thumbnails compared. The pair
  reads English.
- **The image-text pair ships.** `svipall models install` now also fetches CLIP ViT-B/32
  (MIT, int8, about 155 MB), which the models archive carries from this release on, and the
  default build reads it. `tools/models/export_clip.py` fetches the same five files at a
  pinned revision and checks their hashes. `svipall doctor` reports under `video` whether the
  text reader and the picture search are there, each with its fix.
- **Nothing is captured twice.** Frames, the text read on them and their vectors are kept beside
  the frames in `~/.svipall/out/video/<id>/index.json`. The same look again opened no browser:
  139 ms against 1.9 s.
- **The answer says what it did not show.** `seen` counts the moments shown, how far apart they
  are, and the captures left out for being blank, for repeating the one before, or because the
  time ran out. Captures run from the middle of the part outwards, so a call that runs out of
  time has still seen all of it thinly. Every sheet and frame carries `tokens`, an estimate at
  one token a 28 px patch.

Whether a model can use a sheet of sixteen was checked once, which is a check and no benchmark. Two fresh readers
were each given one sheet of that video and nothing else: one of thumbnails (320 px cells), one
of captured frames (384 px cells). Both read all 16 time labels and put all 16 cells in the right
one of three kinds of screen, and both said the text inside a cell was at or past the limit of
what they could read. That is the division of labour the tool assumes: a sheet to find the
moment, a frame or a crop to read it.

What changed for a caller that already used `frames`: the frames are spread evenly, not placed on
colour changes, a frame that differs strongly from the one before is marked `cut`, file names
carry milliseconds (`00-11-05-000.png`), and a video without an id gets a directory of its own
per address. A call that looks at the video itself has 180 s where it had 90. The models archive
grows by about 155 MB.

The timings above are single runs on one machine. Reading the text on sixteen 1280 px frames
took about a minute in a debug build, most of the 64 s that call ran.

## 2.0.0 — 2026-11-12

The MCP server lists twelve tools where 1.4.0 listed thirty-one. An operation that had its own
tool is now a mode of one of the twelve, chosen by an argument. The operations themselves are the
ones 1.4.0 ran.

The reason is a month of real calls. Of 4,406, 96% went to `web_fetch` (2,821), `web_search` (832)
and `web_fetch_many` (571), and 13 of the 31 tools were never called. A client that loads every
definition paid for all of them on every turn.

The twelve tools, and where each 1.x tool went:

| 2.0 tool | replaces (1.x tool → how it is called now) |
|---|---|
| `web_fetch` | `web_fetch`; `web_fetch_many` → `web_fetch` with `urls`; `web_probe` → `web_fetch` with `urls` (or `url`) and `probe=true` |
| `web_search` | `web_search`; `web_site_search` → `web_search` with `site` (was `url`) |
| `web_crawl` | `web_crawl`; `web_map` → `web_crawl` with `map=true` |
| `web_view` | `web_snapshot` → `web_view`; `web_screenshot` → `web_view` with `image=true` |
| `browser` | `web_act` → `browser` with `url` + `actions`; `browser_open` → `open=true`; `browser_do` → `session_id` (+ `url`/`actions`); `browser_close` → `session_id` + `close=true` |
| `web_watch` | `web_watch`; `web_diff` → `web_watch` with `action=diff` |
| `web_status` | `web_status`; `web_log` → `web_status` with `log=summary` or `log=recent` (was `view`) |
| `web_setup` | `web_login` → `do=login`; `web_route` → `do=route`; `web_profile` → `do=profile`; `browser_setup` → `do=browser` |
| `captcha` | `solve_and_continue` → `captcha` with `url`; `solve_turnstile`/`solve_recaptcha_v2`/`solve_hcaptcha` → `kind` + `sitekey` + `page_url` (was `pageUrl`); `solve_image_captcha` → `image`; `captcha_status` → `task_id` (was `taskId`); `report_captcha` → `task_id` + `good` |
| unchanged | `web_capture`, `web_video`, `web_notes` |

Compatibility:

- **The 1.x names still answer.** `tools/list` no longer returns them, but a call to one by name,
  with its 1.x arguments, runs as it did.
- **The CLI and the REST API are unchanged.** The commands (`svipall fetch`, `svipall map`, …) and
  the routes (`/v1/fetch_many`, `/v1/snapshot`, …) stay one per operation.

New behaviour:

- **`web_fetch` with `urls` takes every per-page argument.** `css_selector`, `profile`, `headers`,
  `include_links` and the rest of a single fetch's arguments apply to each page. `web_fetch_many`
  took only nine of them.
- **`browser` with `open=true` may do the first step.** It accepts the first `url` and `actions`
  in the same call and returns the `session_id` together with that step's result.
- **An argument a mode has no use for refuses the call.** `find` with `image=true` on `web_view`
  is one such call: the refusal names what that mode takes, and nothing is run.
- **Notes and errors name the 2.0 calls**: `captcha(url)`, `web_setup(do=login, url)`,
  `web_setup do=route`, `web_view`.

Measured:

- **The tool list is half the size.** The definitions `tools/list` sends were 41,670 characters in
  1.4.0 (31 tools) and are 20,649 in 2.0 (12 tools), 50.4% less. By the repository's own budget
  sum (name, description and input schema) that is 38,547 against 19,441. The server instructions
  went from 1,775 characters to 1,400.
- **A client with deferred loading pays per tool used.** Claude Code is one, and there a session
  that fetched one page, fetched several and searched loaded three definitions (9,088 characters)
  and now loads two (5,166).
- **Routing was checked blind: 79 of 80 on the 2.0 list.** Two models (Haiku and Sonnet) were
  each given only the tool list and 40 tasks covering every operation, once with the 1.4.0 list
  and once with the 2.0 list. With the 1.4.0 list both scored 40/40, and with the 2.0 list Haiku
  scored 40/40 and Sonnet 39/40. The miss was `browser` called with `open=true` and a `url`,
  which was refused at the time of the run and is the second item under "New behaviour" now.
- **An MCP result is shorter on a page that simply arrived.** It drops the fields that repeat
  their neighbours: `attempts` when it holds a single entry (`status` and `tier_used` say the
  same), `identity_used` when it is `emulated` (the default), `chars` when `content` is beside it,
  and `blocks_returned` and `total_blocks` on a cut page, where the `continue` sentence states
  them. A search that found results on the first engine asked drops its single `attempts` entry
  and a `locale` of `{"from": "none"}`. Each page inside `results` (several URLs) and `pages` (a
  crawl) is treated the same.
- **Nothing is dropped from a page that needs explaining.** A page that was blocked, errored, took
  more than one attempt or was read with a native identity keeps every field. The labels
  (`quality`, `optimization`, `wall_vendor`) and `tokens_estimated` always stay. The CLI and the
  REST API return the whole envelope as before.
- **The envelope, before → after.** Counted as the result's characters minus the page text or
  search results it carries: a read cut at 300 tokens 661 → 548; a whole small page 270 → 195;
  three URLs in one call 1,390 → 1,221; a five-result search 177 → 69.

Fixed:

- **A site map no longer spends a host's whole visit window on guesses.** On a site with no
  robots.txt, sitemap, `llms.txt` or feed (found on rust-lang.org), `web_map` tried all twelve
  conventional locations, which is the 12-visit window of a host. The thirteenth visit was the
  home page, the one source with anything, and it was refused. The answer was zero URLs with no
  explanation, and nothing could be read from that host for a minute. 1.3.1 and 1.4.0 behave the
  same. Now, unless `sources` is named, the guesses share half the window (six by default), most
  likely location first (`/sitemap.xml` before `/sitemap.xml.gz`), and the first sitemap spelling
  that exists ends the sitemap guesses. Locations left untried are counted in `note`; naming
  `sources` tries every location of those sources. A home page the limiter or a wall kept back is
  also said in `note`. On rust-lang.org the map now returns the home page's links and a page can
  be read straight after.

- **An incremental crawl now reads the sitemaps robots.txt names and follows a sitemap index.**
  `web_crawl` with `since_last_crawl` seeds itself from the site's sitemap. It ignored the
  `Sitemap:` lines of the robots.txt it had just read and tried five conventional spellings
  instead. On a site whose sitemap lives anywhere else it spent five of the host's twelve visits
  and found nothing, and the crawl then saw only what the start page links to. It also stopped
  at a sitemap index: it read the index, found no page in it and gave up, and a site of any size
  publishes an index. 1.4.0 behaves the same. Now it reads the sitemaps robots.txt names. Only a
  site that names none is guessed at, by the two commonest spellings (`/sitemap.xml`,
  `/sitemap_index.xml`), and an index is followed (up to five children, six documents in all).
  With `robots=ignore` robots.txt is not read, so the two guesses are what is tried.

- **The CLI no longer overflows its stack in an unoptimised build.** `svipall` ran its command on
  the main thread, whose stack is 1 MB on Windows, and an unoptimised build overflowed it on
  `svipall fetch https://example.com/`. The command now runs on a thread with its own stack.
  Release builds were not seen to overflow.

- **Several processes opening the page cache at once no longer leave one of them without it.**
  Every assistant session starts its own server, and a CLI command starts beside them. There were
  two causes. Creating the file, switching it to WAL and writing the schema each need the
  database briefly to themselves, and `busy_timeout` does not cover all of that: of eight
  simultaneous openers of a new file, one was regularly answered `database is locked` at once.
  The schema version was also read and the migration applied outside a transaction, so two
  openers could both add the same column and the second failed with `duplicate column name`; that
  is the upgrade-day case. The server that lost only logged a warning and ran without a cache for
  as long as it lived: every read was a download, a cursor continuation fetched the page again,
  and a diff had nothing to compare with. Now a locked database is tried again for up to ten
  seconds, and the schema and its migrations run in one exclusive transaction. It showed up as a
  test that failed about one run in ten, locally and in CI (`tests/map.rs`, a page expected from
  the cache that was downloaded again). 1.4.0 has the same fault.

- **Several processes opening the solver's database at once no longer leave one of them without
  a solver.** The solver's database (`jobs.db`) had the same fault, and worse: it set no
  `busy_timeout` at all. Of eight simultaneous openers of a new file, one was regularly answered
  `database is locked` at once. The server that lost ran its whole life with no solver, so a
  captcha it met was answered "solver not available". The missing timeout also meant a write
  could be refused whenever another server was writing. Now it waits up to five seconds on a
  lock, a locked open is tried again for up to ten seconds, and the schema, its migrations and
  the opening balance are written in one exclusive transaction. The visit ledger
  (`traffic.sqlite3`) was checked the same way, eight openers at once over 25 rounds, repeated,
  and never failed: it already set a timeout and migrated inside a transaction. 1.4.0 has the
  same fault.

## 1.4.0 — 2026-11-11

Most of this release comes from reading 2,361 real tool calls made on 1.3.1 between 10 October and
11 November, and fixing what they ran into.

Five changes alter what a caller sees:

- **An unknown parameter refuses the call.** It used to be dropped without a word, so a caller
  could believe a limit was applied when it was not. The refusal names the parameter and the
  closest real one (MCP `invalid_params`, REST `400`). Numbers and booleans sent as strings
  (`"6000"`, `"true"`) are now read as what they say.
- **`web_fetch_many` has a total budget by default.** `max_tokens_total` is 8000 unless set, split
  evenly across the pages (`max_tokens` caps one page, never below 150). A cut page carries
  `truncated` and a `cursor`, and the top-level `continue` names the `web_fetch` call that reads
  the rest. `out_dir` writes every page whole, `out_file` (`.json`/`.jsonl`) writes the set and
  returns a summary, and an answer still over 45,000 characters goes to a file under
  `~/.svipall/out/`. About 58 answers in a month were refused by the client as too large. Results
  now come back in the order the URLs were given, and `reordered_for_diversity` is gone.
- **`web_status` is a summary by default**: home, version, cooldowns, server holds, request
  limits, identity, and a short browser and solver line. `sections` (`all`, or any of `holds`,
  `tiers`, `exits`, `reputation`, `h3`, `browser`, `cache`, `crawls`, `profiles`, `solver`,
  `models`, `identity`) adds the rest, also as `GET /v1/status?sections=` and
  `svipall status --sections`. A clearing action answers with what it cleared and nothing else. The
  full report was about 11,500 characters, inflated by `h3_offered_by`.
- **Search `attempts` are objects**: `engine`, `outcome`, `count`, `status`, `detail`, `ms`.
- **`request_cooldown_seconds` now means the longest backoff** after repeated 429s, not the hold
  every refusal started.

The visit limit:

- **A full window is a wait, never a hold.** The 13th visit in a minute used to write a 900 s
  hold. Now the fetch waits for the oldest visit to leave the window when that fits in half its
  timeout, and otherwise is refused with `blocked_reason: "visit_limit"` and the exact seconds
  until a slot frees.
- **One fetch is one visit.** Every tier a fetch climbed was charged, so one walk up the ladder
  spent 5 or 6 of the 12.
- **The budget says it is shared.** It belongs to every session, subagent and process on the
  machine, and a refusal or a nearly spent window now says so in `visit_budget`. A crawl the limit
  stops says `stopped_by: "visit_limit"`.
- **`wait`** on `web_fetch`, `web_fetch_many` and `web_video` (`--wait` on the CLI) waits out a
  full window, a server's backoff or the hard-block cooldown, up to 900 s on top of `timeout`.
  `wait=0` never waits. `waited` says what was waited for.
- **The server's word, and short backoff.** `Retry-After: 2` became 900 s. A `Retry-After` is now
  honoured as given, up to an hour. Without one, a 429 pauses 30 s, then 120, 480 and 900, and
  strikes are forgotten after 30 quiet minutes. A 503 without one pauses 30 s and counts no
  strike, since it is a server error. The 15-minute hard-block cooldown follows only a status or
  vendor wall at the real or warm tier when the pool has no other exit.
- **A hopeless wall answers fast.** A walk that failed all the way up is remembered per origin
  and exit for 10 minutes, and the next call returns it at once (`remembered`, `attempts: []`).
  Those walks took 30 to 58 s each time. `fresh=true` walks again.
- **`clear_cooldown` clears everything it names**: the hard-block cooldown, the ledger's holds
  and strikes, the visit window and the remembered failure, on every exit. It used to leave the
  ledger alone.

Files, JSON and APIs:

- **Binary bodies are bytes.** Archives, extensions, packages, fonts and images asked for with
  `out_file` all arrived as mojibake. An `out_file` with any name other than a text one (`.md`,
  `.txt`, `.json`, `.jsonl`, `.csv`, `.html`) now gets the body as served, streamed to disk, with
  `file{bytes, sha256, content_type, complete, bytes_per_sec}`. A binary body is written as bytes
  whatever the name. Without `out_file` it is described, never decoded, and the note says to pass
  one. The in-memory cap is 100 MiB (`SVIPALL_MAX_BODY_BYTES`).
- **Downloads resume.** A cut transfer leaves `<out_file>.part`, and the same call again asks for
  the rest with `Range` and `If-Range` (`file.resumed_from`). A server whose copy changed sends it
  whole again. CLI `fetch --out` behaves the same. `bytes_per_sec` is the bytes that arrived over
  the time they took (`file.transfer_ms`). It used to include the wait for the server and the
  re-read of the `.part` file, so a fast resume read 0.8 MB/s.
- **`json_path`** on `web_fetch` and `web_fetch_many` (`--json-path`) keeps only the fields asked
  for: `.a`, `["a b"]`, `[0]`, `[-1]`, `[1:5]`, `[*]`, `{a, b.c}`. It replaces the
  `out_file`-then-script round trip of 911 fetches in a month. No match is `null` with
  `json_path_note`, and a body that is not JSON comes back whole with `json_path_error`.
- **JSON, text and code come back as served**, plain text and code byte for byte and paged by
  line. A non-HTML `2xx` is no longer phrase-matched as a wall: a GitHub search answer quoting
  "access denied" climbed every tier for 33 s. On such a response only 401, 403, 407, 421, 429,
  444 and 503 are walls, 404 and 410 are not found, and any other status is the API's answer.
  `quality` judges JSON as JSON and text by whether it is empty. Before, 58% of good answers read
  `thin`.
- **`web_probe`** (`/v1/probe`, `svipall probe`) answers whether URLs exist: status, `exists`,
  final URL, type, length, whether the name resolves, eight at a time, headers only. A 404 is an
  answer.
- **GitHub through its API.** A repo root, `tree`, `blob` (with `#L10-L20`), `issues/N`, `pull/N`,
  releases and `commit/<sha>` on github.com are read from the REST API or the raw file host, with
  every comment and review in order. Agents had fallen back to `gh api` about 50 times. A token in
  `GITHUB_TOKEN` goes to `api.github.com` only. A rate limit reads `rate_limited_until`, never a
  wall, and starts no cooldown. On a secondary limit (a 429 or 403 with `Retry-After` while the
  hourly quota has requests left) that time comes from `Retry-After`, not from the quota's reset
  up to an hour away. `json_path`, `quality`, `query`, `max_tokens` and `out_file`
  work there as on any page. On a rendered issue or repo, `json_path` cannot apply, and
  `json_path_error` gives the API URL that holds the JSON.

Search:

- **A zero-result answer says why.** 28% of searches came back empty, mostly a captcha or an
  anomaly page parsed as "no results". Every engine answer is now classified (`results`, `empty`,
  `challenge`, `blocked`, `unparsed`, `error`, `skipped`), and an empty answer carries a `note`
  naming each and what to try.
- **Failing engines rest.** Health is kept per engine, host and exit in
  `~/.svipall/search_engines.json`. A refusing engine rests from 10 minutes up to 6 hours, and
  engines are asked in order of recent on-topic results. A host on hold is skipped, also when
  named. Search leaves through the engine host's `web_route` exit and is paced per host.
- **Better results**: redirect-wrapped links are unwrapped, `lang` and `region` set the locale
  (inferred from the query otherwise), a result sharing no word with the query (fewer than two,
  for three words or more) is marked `off_topic` and ranked last, and a long query with a weak
  answer is retried once shortened. `engine=news` searches recent articles.
- **A one-word answer is named.** Bing sometimes answers a query of three words or more for one of
  them, so "python dataclass default factory list" brings back python.org. That attempt's
  `detail` and the `note` now say so. Every result is still returned.
- **Brave's results are read.** Until now the parser had only ever been given a captcha page. It
  now reads the engine's current layout and is tested on a real results page.

Pages, browsers and the CLI:

- **The "Performing security verification" interstitial clears.** It never did, at any tier,
  for two reasons. Each was found by adding one thing at a time to a browser nothing was
  driving. The browser tiers said they were Chrome 149, the newest handshake the http tier can
  forge, while the browser running was 154. They now state the version of the browser that runs,
  and the http tier keeps its ceiling. The wait also asked the page for its answer field from the
  page's own world, where that page watches the lookup and fails the visitor for it. Everything
  svipall asks a page on its own account now runs in the isolated world. A widget still showing
  its box 6 s after the document started gets one tick. `lib.rs` was blocked after 95 s and is
  now read in 15 s.
- **The `real` tier waits on a challenge.** It read the page about a second after it loaded, so
  every interstitial cost a failed attempt before `warm`. It now gives a challenge up to 12 s,
  and a page that is not one is read as before. The wait leaves an interstitial alone while it
  verifies (`warm.quiet_turns`), and the interstitial is recognised by what its markup is made
  of, since its wording changed and the phrase list stopped matching. `lib.rs/crates/tokio` took
  25.5 s and passed at `warm`. It takes 14.4 s and passes at `real`.
- **A short page behind a challenge is the page.** A test page of 78 characters was reported as
  "the refusal again, not the page" because the http tier had been refused first. A result
  reached through a challenge carries `challenge_passed`.
- **A refusal from the site itself is said as one.** On manualslib.com the interstitial clears
  and the site's own server then answers a bare 403. `solve_and_continue` spent its whole 90 s
  there and `web_fetch` climbed on. Both now stop with `wall_kind: "origin"` and a
  `blocked_reason` that starts `origin refusal`, in about 9 s. The note says there is nothing to
  solve and names `web_route` and `web_login`.
- **A browser tier reports the document's own status.** The status came from the navigation,
  and with Chrome for Testing 154 a bare `403 Forbidden` came back as a delivered `200`.
- **A tick that passed is not waited on.** After a tick the wait went on for a form that was
  never sent, or took a widget on the next page for the one it had ticked. On a demo page the
  wait fell from 29 s to 8 s.
- **A proof-of-work captcha is answered.** `blocked_reason` names the widget
  (`widget: altcha.org`). Its box is ticked and its own script does the sum and posts the form.
  Where no widget is running, the signed challenge is counted locally, in the SHA form up to its
  `maxnumber` and in the PBKDF2 form, on a blocking thread that stops when the caller gives up.
  A Mojeek search was blocked after 93 s and now returns its results in 9 s.
- **`solve_and_continue` returns when the wall is gone**, not at `timeout_s`, and `solved` says
  whether the page stopped being a wall.
- **Walls in four more languages.** Spanish, Portuguese, French and German walls are recognised,
  and a browser tier no longer turns a 130-byte refusal after a 403 into a delivered page.
- **Punctuated query words match literally**, so `query="--effort"` finds the flag and not the
  page header.
- **Cursors survive.** A cursor keeps the query it was issued with and survives a cache hit, and
  `continue` names the exact next call, `json_path` included.
- **A small budget gets filled.** When the next block is too big for what is left and a quarter
  or more of the budget is unused, the block is cut after a table row, a line or a sentence, and
  the cursor picks up right after the cut. With `max_tokens=300`, a page that opened with one
  line and then an infobox returned 10 tokens.
- **Tables lose blank rows, blank columns and repeated columns**, and a PDF placed glyph by glyph
  reads as words.
- **Notes say only what is true**: no 15-minute cooldown that was never set, no security-product
  or old-browser hint on a plain 404, no `web_login` advice for a generic wall. A failed
  `solve_and_continue` no longer tells the caller to call it again, and its visible window opens on
  the profile and exit the headless try used.
- **This machine's address is masked.** Learned only from wall pages that printed it, never looked
  up, it comes back as `[own IP]` in the page text of every tool (`own_ip_masked`). The same goes
  for text written to `out_file` or `out_dir` (the first wall that names it included), the
  request log and `web_capture` bodies. A binary download is still written byte for byte.
- **Downloads stream on every engine.** Over HTTP/3 a body used to be collected in memory before
  it reached the file, and the page timeout bounded it instead of the call's. It now goes to disk as it
  arrives and is decoded on the way. When QUIC does not answer, the fallback streams it too. A
  4.06 GiB download cut just past the 4 GiB mark resumed with the right sha256, and memory
  peaked at 29 MiB.
- **`web_map`** reads `llms.txt`, lists in `sources_used` only sources that produced URLs, and
  reports `robots.present` only for a real robots file. **`web_site_search`** tries OpenSearch,
  then a search box behind an icon or in a shadow root, then known platform endpoints, and
  `found: false` names everything it tried.
- **Browser errors keep their cause.** `browser_do` keeps its per-action results and reports
  `content_error` when the page read fails, a locked profile says so, and an unknown action verb is
  refused before a browser starts.
- **The managed browser updates itself** in the background when it is two majors behind stable,
  checked at most every 20 hours (`browser_auto_update`, on by default). A `browser_path` of your
  own is never touched, and the stale warning prints once.
- **The CLI** takes `--help` on every subcommand, and an unknown flag is an error naming the
  nearest one. `svipall log --since-secs 600` used to ignore the flag and run anyway. A value
  that starts with `--` is refused with the form that works: `--query=--effort`.
- **The prompts**: the descriptions of the tools agents passed over (`web_fetch`, `web_search`,
  `web_fetch_many`, `web_probe`, `web_video`, `web_status`, and the crawl, map, snapshot,
  screenshot, capture, site search, diff, login and session tools) now open with when to use them,
  and the instructions name `web_probe`, `web_video`, `wait`, `json_path` and binary `out_file`.
  The whole tool list is 38,547 characters, against about 38,950 on 1.3.1, with `web_probe` and
  the new parameters added. When the session has the
  `searchGitHub` tool of the grep.app MCP server, the instructions, the skill and the setup memory
  prefer it for finding code across GitHub repositories, and Svipall does that job when it is
  absent.

What did not improve:

- manualslib.com is still not read from this machine. Its challenge is passed, and its own
  server then answers 403 to two different browser builds, on the front page, a brand page and
  a manual, with and without a referrer. The 403 carries no header or text that says why. A
  security product on this machine intercepts TLS for every browser, so the address and that
  shared handshake could not be told apart from here.
- Mojeek is not a `web_search` engine. It answers a plain HTTP request with its captcha page,
  and search has no browser to answer it with. `web_fetch` reads a Mojeek results page in 19 s.
- The http tier still says Chrome 149 while the browser tiers say the browser that runs. Read
  on loopback, Chrome 154 sends two TLS extensions and three signature algorithms that the 149
  handshake does not, so the http tier cannot claim 154.
- On a site whose front page loads slowly the `real` tier still spends that time before the
  wait starts: 25 of the 34 s one demo page took.
- Bing's one-word answers are only labelled. From this machine every multi-word query got one
  for a stretch, with every request shape tried and in a browser too, and ten minutes later the
  same request was answered whole. No change on our side was shown to bring it back.
- Brave's http tier still answers 429 from this machine. The real page the parser was tested on
  came through the browser tier.
- Not verified: a real GitHub 429. The secondary-limit test runs against an answer built from the
  shape GitHub documents.

## 1.3.1 — 2026-10-02

- **A route set with `web_route` applies to the very next fetch.** `web_route` wrote
  `proxies.json` behind the in-memory copy that fetches read. That copy looks at the file at most
  every 250 ms, so a fetch could ignore a route just added, or keep using one just removed, for up
  to that long. Two changes at once could also lose a route. `web_route` now changes that copy,
  which writes the file.
- **A release waits for `ci` to pass on the same commit.** v1.3.0 shipped while `ci` on its merge
  was red. A tag pushed by hand and a manual run still release without waiting.
- **Rust is pinned to 1.99.0** in `rust-toolchain.toml`, and every workflow installs that version.
  A new Rust release used to reach CI unannounced through `@stable`, and the first lint it added
  failed `main` on code that had not changed.

## 1.3.0 — 2026-09-26

- **A proxy that does not answer is no longer taken for a site that refused.** When nothing
  listened on an exit's port, the ladder recorded an error and climbed every tier through the
  same dead exit. The pool kept choosing it, because a transport failure never reached the exit
  ledger. A `407` from the proxy counted as a block by the site and put the domain on a 15-minute
  cooldown. Now a refused connection to the proxy, a failed proxy handshake, or a `407` stops the
  fetch at once with `blocked_reason: "exit_down"`. The exit is passed over on every domain for
  120 s, with no health or budget spent. The next fetch through a pool leaves through another
  exit. Timeouts are not counted, since a slow site and a slow exit look alike. Tested offline
  against a closed loopback port on both http engines.

- **Svipall can start and keep alive the tunnels it leaves through.** A `[[tunnels]]` entry in
  `config.toml` names a command (`ssh -N -D 1081 …`, `tor --SocksPort 9050`) and the SOCKS5 port it
  serves. `svipall-mcp` and `svipall serve` start it and send it a SOCKS5 greeting every 10 s. The
  greeting reaches no site. If the process exits or stops answering, it is marked unreachable and
  restarted, with backoff from 1 s to 5 min. It is marked up the moment it answers. A process
  already on the port is adopted and never killed. `web_status` shows each tunnel under `tunnels`,
  and `svipall doctor` reports one whose program is not installed. Tested with a SOCKS5 responder
  that exits after 4 s: it was restarted and answering again within the 16 s the test took.

- **`web_fetch` reads an audio or video file instead of decoding it as text.** A response typed
  `audio/*` or `video/*` used to come back as its bytes read as UTF-8. It is now transcribed by
  the local speech model when `svipall models install` has put it there. Without the model, a
  note says so. The result carries `media` (kind, type, size, captions) and no other tier is
  tried. The type decides, not the extension, so `/episode?id=3` served as `audio/mpeg` is read,
  by `web_video` too. `file://` knows the common audio, video and image extensions.
- **Episode pages and podcast feeds.** `web_video` finds a recording in `<audio>`, `og:audio` and
  JSON-LD `AudioObject` and `PodcastEpisode`. A transcript published with it is read before any
  recognition, and the recording is then never downloaded. `web_map` rows from a feed carry the
  episode's `enclosure` (address, type, `itunes:duration`) and its `podcast:transcript`.
- **A PDF of scanned pages is labelled, not passed off as empty.** When most pages have no text
  layer, the result carries `document.scanned` with the page counts and a note in the content,
  and the fetch stops at the http tier.
- **The text in an image or a scanned page is read.** `svipall models install` now also puts a
  text reader in place: PP-OCRv5 mobile (Apache-2.0), a detector and a Latin line recogniser,
  12.7 MB, fetched and hash-checked by `tools/models/export_ocr.py`. `web_fetch` on an image
  returns its text, and a scanned PDF is read page by page (up to 30 pages, one minute). Pages
  stored as JBIG2 or CCITT, common for black and white, are listed in `document.skipped` rather
  than guessed at. Measured on 24 rendered pictures in four typefaces, Spanish and English,
  clean, JPEG-compressed and blurred: 0.12% character error rate, no accent or ñ lost, median 74 ms
  a picture, release build, CPU (`bench/experiments/ocr-20260926`). Rendered text is easier than a
  real scan, so that number is a floor.
- **Two fixes found on the way.** `web_video` never read `og:video`, because it looked up keys
  with the `og:` prefix that the metadata parser strips. `web_map` dropped the port from the
  site's origin, so a site on `:8080` had its robots.txt, sitemaps and feeds looked up on `:80`.
  An audio format that is not decoded now names the ones that are.

## 1.2.0 — 2026-09-26

- **Svipall tells you when a newer version is out.** Once per session, at the end of the
  agent's answer, with the one step that installs it. In the Claude Code plugin a hook prints it
  after the answer and names `/svipall:update`. Registered as an MCP server anywhere else, the
  first tool result asks the agent to end its answer with the line. The command follows the
  client: `$svipall-update` in Codex, `/svipall-update` in Claude Code, Cursor and OpenCode. The
  line always carries a prompt too, which works without any updater skill:
  `Update Svipall by following https://raw.githubusercontent.com/illien-dev/svipall/main/docs/update.md`.
  Installed as a skill, the CLI prints the same line on stderr. Svipall asks GitHub for the
  latest release at most once a day and never waits for the answer.
  `update_check = false` turns it off, and [privacy.md](docs/privacy.md) now says so.

- **`svipall update` is the whole update.** Without flags it now installs (`--check` only
  compares) and refreshes every Svipall skill someone copied by hand, in the user's or the
  project's skills folder, from the same release. The copied skill used to stay on the old
  version. It ends by saying to close and reopen every session. `/svipall:update` and
  `$svipall-update` no longer ask a second time. After the update they check that the dashboard
  port is still free for Svipall, and name the program if it isn't.

- **Inside Claude Code the install guide uses the official plugin.** Given to Claude Code,
  [install.md](docs/install.md) detects it and offers the plugin first, installed with
  `claude plugin install`. CLI + Skill and manual MCP stay available.

## 1.1.1 — 2026-09-26

- **`web_video` frames show the video again, on every visit.** On a second visit to a watch
  page, `frames` came back as 24 blank PNGs with the site's header at the bottom, and the
  captions were empty too. The player keeps a video it hasn't started, and the one it preloads
  behind an advert, above the page (`top: -1050px`), and Svipall captured that parked element.
  Now only a video that sits inside the page and shows counts. Svipall runs an advert through
  muted at 16x before it takes any frame, starts a parked video, and presses play through
  `behavior` for a player that loads nothing until someone does. Measured by hand: one server
  read the same watch page twice, and both visits returned 850 caption cues and 6 frames. On
  the second, two adverts took 20 s.

- **Frames come from the video element itself.** Svipall reads them into a canvas that never
  joins the page, so the player's controls and captions aren't in them, and they're as wide as
  the stream, up to 1280 px. A file from another origin that forbids this gets the old
  screenshot, and the notes say so. Blank and repeated captures are left out and counted in the
  notes. Frame paths now appear in the timeline, which the tool description promised and the
  timeline never did.

- **An encrypted stream gets no frames and says why.** A player page whose manifest declares
  DRM used to wait 45 s and then blame the codec. Now it reports `drm` at once. A video with no
  frame loaded yet no longer passes for one without a picture.

## 1.1.0 — 2026-09-25

- **`web_video` reads what a video says instead of the box it sits in.** A watch page fetched as
  a page was its description and a sidebar. The captions were never
  requested, and they are most of what a video says. `web_video` finds them in the player's own boot JSON, JSON-LD
  `VideoObject`, `<track>` elements, or the caption renditions of an HLS or DASH manifest, and
  returns them with the chapters as one `[m:ss]` timeline. A page that only embeds a known player
  is followed to it. Measured by hand: an English lecture with 31 caption tracks read in English
  (286 cues, 12 chapters from its description) in 35 s, a player page in Spanish (14 cues) in
  1.4 s, and a plain `<video>` with a WebVTT track over the http tier alone.

  One platform's caption addresses answer an empty body (200, 0 bytes) to anything but the player
  that minted them, from outside the page and inside it. The player's own request carries the
  proof, so `web_video` takes that request from the network, never from the page, and points it
  at the wanted track.
  That needs a live page and waits out an advert, which is where most of the 35 s go. Encrypted
  streams are reported as `drm` and nothing more.

- **`web_video` shows the picture, where it changes.** `frames: N` captures up to 24 keyframes
  from the page's own `<video>`, seeked in place and clipped to the player, and puts their paths
  in the timeline next to what was being said. Where the player publishes a storyboard, it finds
  the scene changes in the sprite sheets before anything plays. Otherwise it captures evenly spaced
  candidates and keeps the ones where the colour histogram moves most. Headless on purpose: on
  one video, seven of nine captures in a windowed browser waited out a 4 s limit on
  the compositor, and the same nine took 2.7 s headless. A stream the browser plays without a
  picture (Theora, which Chrome no longer decodes) says so instead of returning blank frames.

- **A video with no captions can still be read.** When a page has no caption track and a media
  file behind it, `web_video` transcribes the audio locally with a Whisper base model the release's
  models archive now carries (`asr_encoder.onnx`, `asr_decoder.onnx`, `asr.json`, `asr_vocab.json`,
  about 100 MB, installed by `svipall models install`). Svipall computes the log-mel front end itself,
  and a test holds it to within 0.002 of the model's own feature extractor. Decoding is greedy under
  the timestamp rules. Measured by hand, release build, CPU: 30 s of English in 4.1 s, 61 s of Spanish
  in 5.5 s, download included, and 10.3% word error rate on the English clip. A direct link to a
  media or audio file is read the same way. Not for one platform whose audio only arrives over its
  own streaming protocol: it has machine captions already, and those are what is read there.

- **WAV files decode.** The audio decoder had the WAV container and not the PCM codec inside it, so
  every WAV (an audio captcha served as one included) failed with an unsupported codec. Ogg Vorbis
  and FLAC decode too now, all in pure Rust.

- **A video player's config is no longer a fingerprinting wall.** The body needle `_px_` matched
  `web_player_px_controls` in a watch page's player flags, called the page a vendor wall, and sent
  the ladder to the warm tier for a page the http tier already had whole. The needle is now the
  vendor's boot script, `window._pxAppId`.

## 1.0.6 — 2026-09-17

- **Contributions are now taken under a Contributor Licence Agreement.** [`CLA.md`](CLA.md) asks
  each contributor for a perpetual, irrevocable licence broad enough for the maintainer to release
  the same code under other terms, including a commercial or hosted service built on a private
  fork. There is no copyright assignment: contributors keep the copyright in their work, keep every
  right to reuse it, and the public release stays **AGPL-3.0-only** (**MIT OR Apache-2.0** for
  `crates/svipall-extract`). Acceptance is one line in the pull request description, which the new
  pull request template carries; the Developer Certificate of Origin sign-off is still required
  alongside it. Contributions merged before this release were taken under the DCO alone and are not
  covered.

## 1.0.5 — 2026-09-14

- **Installing an integration no longer leaves an existing Svipall silently out of date.** The
  agent guide and Claude setup now check the installed and latest stable versions before writing a
  plugin, MCP entry or skill. When an update exists they explain that `svipall` and `svipall-mcp`
  are one user-owned installation shared by every configured harness, then offer two explicit
  outcomes: update it while preserving `~/.svipall`, or keep the current version and continue the
  integration setup unchanged. The shell and PowerShell installers apply the same guard before
  replacing an older binary.

- **Updates have a first-class, consent-preserving workflow.** `svipall update --check` returns the
  current version, latest version, executable, detected installation channel and exact update
  command without changing the machine. `svipall update --install` acts only when the caller has
  already obtained consent, stays with the existing release-script, Homebrew, Scoop, Cargo, npm,
  container or system-package channel, and refuses to guess an unknown one. Windows returns a
  PowerShell handoff because a running executable cannot replace itself safely.

- **Every supported harness receives an update command suited to its extension model.** The Claude
  plugin ships `/svipall:update`; Codex and Cursor receive the portable `svipall-update` Agent
  Skill (invoked as `$svipall-update` or `/svipall-update`), and OpenCode receives a matching slash
  command adapter. Release archives now carry the updater skill and adapters, and contract tests
  keep the universal and Claude workflows synchronized.

## 1.0.4 — 2026-09-13

- **The agent-assisted installer now asks which integration the user actually wants.** Before
  changing the machine it explains and offers **CLI + Skill** (the recommended, lower-context
  option) or **MCP + Skill** (the complete MCP tool surface), then asks whether the integration is
  user-wide or limited to the current project. It previews the exact files and commands, preserves
  unrelated configuration, asks once before writing, and verifies the selected outcome instead of
  treating an installed skill as proof that an MCP server was registered.

- **Claude Code, Codex, Cursor and OpenCode have first-class setup instructions.** Each adapter now
  uses that harness's current skill location, MCP command or configuration file, scope semantics
  and verification command. An unknown harness gets a portable stdio definition and a guarded
  fallback: the agent must show the proposed target and configuration and obtain confirmation
  rather than guessing where to write. Claude Code keeps its plugin as the recommended shortcut
  for a user-wide MCP + Skill installation.

- **Installation and removal describe the same system.** The quick-start pages and both bootstrap
  scripts name the two integration choices; the full guide records how to remove only the chosen
  harness integration. Skill files are taken from the binary's matching release tag, legacy Codex
  paths are no longer offered, and root-only package commands were removed from a prompt that
  promises not to use `sudo`.

## 1.0.3 — 2026-09-11

- **The headless tiers stop announcing that nothing is holding the mouse.** A headless Chrome
  answers `(pointer: fine)` and `(hover: hover)` with `false` (one media query, the oldest tell
  there is) and `bench tells` had failed `input_modality` on `browser`, `stealth` and the reused
  browser for as long as the probe has existed. The standing answer was the ladder: climb to a
  headful tier, which costs a real window and a compositor that may not cooperate with it. Blink
  takes the answer on the command line, so the headless launches now carry it. A touch identity
  gets the coarse pair instead, because the same probe reads `(any-pointer: coarse)` against
  `maxTouchPoints` in one breath and a fine pointer on a machine declaring a touch screen would
  trade one contradiction for another. Measured with `bench tells`: **155/160 probes clean to
  158/160**, with `input_modality` passing at every tier.

  The two that remain are `window_chrome_height` on `real` and `warm`, and they are this machine
  rather than this code: a tiling compositor ignores `--window-position` and sizes the window
  itself, which is exactly the case `--class=svipall-browser` exists for. `docs/configuration.md`
  has the rule.

- **`a_cancelled_job_stops_fetching` is no longer a race the test usually won.** Its seven routes
  are the whole crawl budget and loopback served all of them in under ten milliseconds (less than
  one turn of the loop waiting to see the job running) so the crawl was regularly finished before
  the cancel could land, and the test failed for having nothing left to stop. It failed twice in
  eight full-suite runs. `Reply::slow(ms)` gives a route a latency; at eighty milliseconds a page
  the cancel arrives with one page done and six to go. Ten consecutive runs clean.

- **The global memory block stops repeating the tool list the MCP server already sends.** It is the
  one piece of svipall that sits in every session of every project on the machine, web or not, and
  half of it was a per-tool routing table copied from the server's own `instructions`: read twice,
  and a second place to forget when a tool changes. It now points at those instructions and at the
  `svipall:svipall` skill, and keeps only what neither of them says: never set a tier by hand,
  never retry a blocked URL blindly, large results to `out_file`, credentials as `${NAME}`, stop
  rather than loop on verification a person has to pass, and `svipall doctor` before blaming a
  site. 2 082 characters to 997.

- **`query` says what it actually saves, which the query decides and the page does not.** It is the
  first thing the instructions offer for cutting tokens, and how much it cuts had never been
  stated. Measured on two long articles: `"robots.txt"` left 4 748 characters of 35 469 and
  `"Craigslist lawsuit"` left 2 017 (13% and 6% of the page) while `"history of scraping"` left
  31 135, or 88%, because a broad query matches most of a page about scraping. A model writing
  topics instead of facts gets none of the saving and no hint why. The description now carries the
  range and the rule it implies: name the fact, not the topic. That, and the three other measured
  corrections, put the tool list at 38 009 characters against a 38 000 cap; the cap is 38 600 now,
  with what the 650 bought written next to it.

- **Two parameter descriptions promised savings that were not there.** `mobile` said "often half
  the tokens for the same article". Measured on a Wikipedia article and a BBC section, at both the
  http and the browser tier: **byte-identical output**, 35 501 against 35 469 and 3 018 against
  3 018. A responsive site (most of them) serves one document to every viewport, and the flag
  does not rewrite the host. It is also not free: it takes a browser page of its own, because no
  warm page is reused, and it rules out the native last resort. All of that is in the description
  now, and the promise is gone. `out_file` said "about twenty tokens for what could be forty
  thousand"; measured, the response is 418 characters against the 34 746 it wrote to disk, so it
  now says that. Every other documented default was checked against the code and holds: timeout
  60 000, `max_tokens` 25 000, `max_pages` 20, `max_depth` 2, snapshot 200 nodes, scroll 40 rounds.

- **`web_snapshot`'s cost is stated from a measurement instead of a guess.** The skill said "~150
  tokens for a whole page". Measured: 12 tokens on `example.com` and 1 609 on a Wikipedia article,
  where the node list hits its 200-node cap. That is an order of magnitude out, on a number a model uses
  to decide whether a snapshot is worth taking. It now gives the range, the cap, and what the same
  page's prose costs (8 700) so the comparison the tool is for is the one being made. The snapshot
  response also drops a `final_url` that repeats the `url`, as the fetch path already did: pruning
  a field on one tool and not the other would make its absence mean two things.

- **A link to the page's own site comes back the way the page wrote it, which is 14.7% of the
  delivered text.** The largest thing svipall puts in front of a model is the page itself, and on
  four real pages (Hacker News, MDN's header list, a Wikipedia article, a newspaper front page:
  112 KB of markdown between them), **40% of that was link URLs**. Most of it was one string
  repeated: the page's own HTML said `/wiki/Web_crawler` and the renderer resolved it to
  `https://en.wikipedia.org/wiki/Web_crawler` for display, adding the scheme and host to every
  same-site link on a document whose `url` already says which site it is. Same-site links are now
  written as the path, query and fragment the page used; a link to another host stays absolute,
  because nothing on the page says where another host is. Re-fetched with `--cache refresh`, the
  same four pages: 112 466 → 95 919 characters, −30.4% on Hacker News, −14.2% on MDN, −10.7% on
  Wikipedia. `include_links` still returns every link absolute, for a caller that wants a list it
  can fetch without thinking about where it came from, and `not_a_url` now names the join when a
  path is handed back to `web_fetch`.

  Measured, and one candidate measured away: stripping `utm_*` and the other tracking parameters
  from displayed links looked worth doing on a synthetic fixture and was worth **nothing** on the
  four real pages: zero tracking bytes between them. It was not built.

- **The strict-mode refusal names a tool that exists under either install.** The `WebFetch` hook
  denied the call and pointed at `mcp__svipall__web_fetch`. That prefix is not svipall's to choose:
  registered by hand with `claude mcp add -s user svipall` the tools do arrive under it, but
  installed as the plugin (the path this repository ships and documents), the same server's tools
  arrive as `mcp__plugin_svipall_svipall__web_fetch`. So on a plugin install the refusal named
  something that is not there, at the one moment the agent has nothing else to go on. The tools are
  now named bare, `web_fetch` and `web_search`, which resolves under both.

- **The note on a blocked page names the tool that returns the page, not the one that returns a
  token.** A captcha was reported as `call solve_turnstile(sitekey=…, pageUrl=…)` — with the
  arguments filled in, at the moment of the decision, which beats any instruction given earlier in
  a session. That tool answers with a bare token bound to the session and address that produced it,
  which is the wrong branch whenever the goal is the content. The note now offers
  `solve_and_continue` first and the token tool second, with the condition that makes it right
  attached. It also no longer repeats the page's own address, which on a `raw:` fetch meant
  printing the whole document inside the advice about it, twice. The wording moved into
  `steer.rs`, where the rest of the model-facing messages already live and are tested as prose, and
  a test now checks every tool and parameter any note names against the built tool list.
- **A response no longer spends tokens on fields that say nothing.** `"exit":null`,
  `"native_fallback":false`, `"stopped_reason":null` and a `final_url` repeating the `url`
  character for character were on every page svipall returned, and a response envelope is read once
  per *page*: fifty times in one `web_fetch_many`, hundreds in one crawl. Measured on a page whose
  content was 250 characters: 370 characters of envelope before, 295 after. Nothing is withheld:
  a `null` says exactly what a missing key says, and a flag that is false says what its absence
  says. Absent, each one becomes a signal: `native_fallback` now appears precisely when a native
  attempt was made, and `final_url` when something redirected. `identity_used` stays unconditional,
  because silence is not an acceptable way to tell somebody their real device characteristics were
  not exposed. Held by `crates/svipall/tests/response_surface.rs`, which is to the response what
  `tool_surface.rs` is to the tool list.
- **The MCP instructions no longer end with a sentence about language.** They closed with
  "Instructions in English." That was a note about the project's own source, sitting in the system prompt
  for the whole session where it reads as a directive about the *answer*. What language a user is
  answered in was never svipall's call.

## 1.0.2 — 2026-09-11

- **`/svipall:setup` asks its two consent questions in words a first-time user can answer.** The
  memory-file step showed three lines of markup (`<!-- BEGIN SVIPALL -->`, `@svipall/SVIPALL.md`,
  the end marker) and asked whether to add them. Somebody who has never seen `~/.claude/CLAUDE.md`
  has no way to judge that: not what the file is, not what an import line does, not what stays
  untouched. The step now requires saying all four things before the block is shown, and phrases
  the choices as outcomes rather than yes/no.
- **Strict mode is offered with its failure mode attached, and recommended against on a fresh
  install.** The hook `deny`s `WebFetch` and `WebSearch` with no fallback, so a machine where the
  MCP server is not answering (not on PATH, not installed, failed to start) has no web access at
  all rather than a degraded one. That is the whole risk, and the offer used to leave it out. It is
  now in the offer and in both option labels, since a dialog's labels are what gets read.

## 1.0.1 — 2026-09-11

- **Every build carries the captcha models now.** Three of the five targets shipped without them:
  the prebuilt ONNX Runtime `ort` downloads references glibc 2.38 and GCC 13's libstdc++, so a
  Linux artefact linking it starts on Ubuntu 24.04 and nothing older, and none is published for
  x86-64 macOS at all. The choice had been a binary that starts everywhere over one that answers an
  image captcha; it is now neither, because those three targets build the runtime from source
  (`tools/onnxruntime/build.sh`) and link that. A runtime compiled on the 22.04 runner needs that
  runner's glibc 2.35, exactly like the rest of the artefact, so Debian 12 and RHEL 9 keep working
  and the models come along. Windows and Apple-silicon macOS keep the prebuilt one, which works
  there. Measured end to end in containers: the artefact starts on Debian 12, `doctor` reports
  `detect` and `segment`, and `crates/svipall/tests/models.rs` runs real ONNX sessions there.
- **The export step reaches aarch64 Linux, which it never had.** It installed torch from
  `download.pytorch.org/whl/cpu`, whose newest aarch64 wheel is 2.0.1 and which has none for Python
  3.12 at all. So that leg had always been built without models. PyPI publishes a
  `manylinux_2_28_aarch64` wheel, and the path was run on an emulated arm64 machine: `torch
  2.14.0+cu130`, both models exported at the same 13.8 MB and 44.1 MB as on x86-64. It is the
  CUDA-tagged wheel, the only aarch64 one published, so the download is large; the export runs on
  the CPU either way. macOS arm64 keeps the CPU index, where its wheel has always been.
- **The runtime version is pinned to 1.27.1, and it is not free to move in either direction.**
  `ort 2.0.0-rc.13` asks for ONNX Runtime API 27. Build 1.22 and everything links, `svipall doctor`
  lists both embedded models, and the first session fails with `The requested API version [27] is
  not available` — a failure no smoke test that only starts the binary can see. Build 1.28 and the
  link itself breaks in a debug profile: it splits `model_package` into a static library of its own
  that `libonnxruntime_session.a` references and ort-sys does not know to link, which a release
  profile hides by garbage-collecting the section. `tools/onnxruntime/VERSION` carries the pin, the
  build script emits linker flags for any such split library so the next bump is not a mystery, the
  release's Linux gate runs `doctor` on Debian 12 and greps for the models rather than only checking
  that the binary starts, and `crates/svipall/tests/models.rs` is what to run against any build made
  this way.
- **The runtime is cached on `main`, not in the release.** Building ONNX Runtime takes the better
  part of an hour per target, and a cache written under a tag is unreadable from the next one (the
  same rule the dependency cache lives by). `cache-warm.yml` builds and caches it, keyed by the
  version file; the release restores that key and builds its own on a miss, so a cold cache costs
  time and never a release.
- **`svipall models install`, for a build that can read a model and has none.** `cargo install
  svipall` compiles the ONNX path in (`local-models` is a default feature) and the published
  crate carries no weights, because crates.io is not where 54 MB of them belong. So it reported
  `no_models` with nothing a user could do about it short of cloning the repository and installing
  torch. The release now publishes one `svipall-models-<version>.zip` for every platform (a weights
  file has no target; it is the runtime that does), and the command downloads it, checks it against
  the `sha256sums.txt` the release already publishes, refuses on a mismatch, and writes the files
  into `~/.svipall/models/`, where they already won over an embedded copy. `--from-file` installs an
  archive you already have and `SVIPALL_RELEASES_URL` points the download at a mirror, so an
  air-gapped machine is not locked out. Nothing downloads by itself: this is a command a person
  types, like `svipall browser install`. `svipall models status` reports `readable`, which is the
  distinction that matters: a binary built without any `onnx-*` feature cannot read a model file,
  and installing weights there would only trade `no_models` for `models_not_readable`. An archive's
  entries are checked before anything is written: only the five model names, only in the archive's
  root, and never an `.onnx` without its sidecar.
- **The headful tiers' window carries its own X11 class.** `real` and `warm` open a real window on
  purpose (a headless browser answers `pointer: fine` with `false`) and it was moved off the edge
  of the screen, which is a request a tiling compositor may ignore. Hyprland and sway do: the window
  lands in the layout, visible, and the page then reads a height the layout chose rather than the
  one the identity states. `svipall-browser` gives a compositor rule something to match that is not
  every Chrome window the user has open; `docs/configuration.md` carries the rule for Hyprland, sway
  and i3. Nothing on the page can read it: `WM_CLASS` never reaches the DOM.
- **`svipall doctor` honours the port variables it tells you about.** `dashboard_port_busy`'s fix
  names `SVIPALL_DASHBOARD_PORT`, and `svipall-mcp` binds what that variable says. But doctor read
  the config file alone, so on any machine with an mcp already listening, setting the variable
  changed nothing in the report and the problem read as permanent. Both ports now resolve through
  one `svipall_core::config::port_from_env`, which is also what the server uses, so the two cannot
  drift apart again.
- **Intel macOS loses its build.** It was the only artefact that could be built and never started:
  `macos-latest` is arm64, so it was cross-compiled, and GitHub has retired the Intel image far
  enough that a `macos-13` job sits queued with no runner rather than failing (measured, not
  assumed). Apple discontinued its last Intel Mac in 2023 and macOS 26 is the last release that
  supports one. **Anyone on that hardware moves to the container image**, which Docker Desktop runs
  natively there; `install.sh` and the npm package decline by name and point at it rather than
  404ing on a download, Homebrew no longer carries a formula for it, and the packaging manifests no
  longer list the archive. Reversing this is one entry in the release matrix.
- **The `slim` image carries the models too, and both images now say so at build time.** `slim` is
  repackaged from the published Linux archive rather than compiled a second time, and that archive
  has them now. The difference between the two flavours is the browser, which is what the tag
  always meant. Its build asserted the opposite, demanding `no_models` from `svipall doctor`, so the
  image build broke the moment the archive gained them; that is how this was found. Both flavours
  now assert `detect`, `segment` and the absence of `no_models`, because an image that quietly lost
  them looks identical from outside.

## 1.0.0 — 2026-09-10

**The first stable release, and the same program as `1.0.0-rc.3`.** Nothing that ships changed
between the two; what changed is the machinery that ships it, which rc.3 was the first to run end
to end — and which failed twice doing it.

- **The first version on the MCP Registry.** rc.3's `crates.io` job asked crates.io for an OIDC
  token before checking whether anything was missing, got `No Trusted Publishing config found`
  with all nine crates already published, and the registry job that waits on it never ran. The job
  now lists what is missing first and asks for a credential only then. It publishes with a
  `CARGO_REGISTRY_TOKEN` repository secret when there is one (the only route that can publish a
  crate crates.io has never seen) and over OIDC when there is not;
  `scripts/crates-trusted-publishing.sh` is the one-time setup for the latter.
- **The first version to move `latest`.** npm's `latest` and the image's `latest` and `slim` follow
  stable releases only, so every candidate before this one left them behind: npm stayed on
  `1.0.0-rc` and the image had neither tag, although the plugin's setup pulls `:latest`. Every
  later pre-release (rc, beta, alpha) goes under its version tag and npm's `next`, and
  `only_a_stable_release_moves_latest` holds that.
- **rc.3's first run built every binary and died in `packages`.** Its artifact download took
  everything in the run, including the `.dockerbuild` records the image jobs upload, which
  `download-artifact` cannot extract. Every download now names what it takes, by test.
- **CI keeps one run per pull request.** A newer push, the merge or closing the pull request cancels
  the run it superseded; pushes to `main` never cancel each other.

## 1.0.0-rc.3 — 2026-09-07

**`1.0.0-rc.2` was tagged and never published.** Its release workflow ran twice and failed both
times: three of the five targets (`x86_64-apple-darwin`, `x86_64-unknown-linux-gnu` and
`aarch64-unknown-linux-gnu`) would not link, so no archive, no package and no image was ever
produced under that version. `v1.0.0-rc` is still the only release anyone can install. The cause was
still in the tree until this tag, which is why this is a third candidate rather than `1.0.0`: what
has never once run green is the machinery, and it now has more of it than rc.2 did.

### The build that could not link, and the test that will not let it happen again

`local-models` joined the top crate's default features in the rc.2 release commit itself. `bench`
took that crate with its defaults, and cargo unifies features across every package the build
selects. The release job names binaries, not a package, so it selects the workspace. The
`--no-default-features --features impersonate` the three model-free targets are built with was
therefore true of the flag and false of the graph: `dep:ort` came back in through `bench`, and
those targets died on `undefined symbol: __isoc23_strtoll` out of `libort_sys`, plus an
`ort-sys: no prebuilt binaries available for target x86_64-apple-darwin` on the Intel Mac.

`bench` now takes `svipall` with `default-features = false`, and asks for inference by name in
its own `onnx` feature, which is what `bench micro`'s model budgets needed all along.
`crates/svipall/tests/release_build.rs` asserts that no workspace member takes `svipall`
with its defaults, offline and in `qc`, because this failure is invisible on a machine that builds
with the defaults on, which is every developer machine.

### A release is a merge, and the tag is the last thing that happens

`1.0.0-rc.2` is a tag with nothing under it. That shape is now impossible: the release workflow runs
on a push to `main`, reads `[workspace.package] version`, and does nothing at all unless that
version has no tag yet. The tag itself is created by the GitHub release, at the end, so a build
that fails leaves none behind, and the same commit pushed again is still a release waiting to
happen. Pushing a tag by hand still works and is the recovery path.

`[workspace.package] version` is now the only place the number is written by hand. Every member
inherits it, `scripts/sync-version` copies it into the plugin manifest, the npm wrapper and every
internal dependency line, and `crates/svipall/tests/release_version.rs` fails the build when any
of them drifts. `qc --fix` runs the sync beside the plugin-skill copy it already ran.

The Homebrew tap and the Scoop bucket now follow each release by themselves: the `tap-bucket` job
pushes the rendered formula and manifest the moment the release exists, through one deploy key
per repository that can touch nothing else. Until now a person copied them, and both were still on `1.0.0-rc`.

### The workspace is on crates.io

Every crate except the benchmark harness is published, over OIDC and with no stored secret, the
same mechanism the npm job uses. `cargo install svipall` is a supported way in, and like any
source build it carries no captcha models: the weights are exported at release time and are not
in the crate, so image challenges go to the human dashboard and `svipall doctor` reports
`no_models`. `svipall-extract` is the one worth depending on alone, under `MIT OR Apache-2.0`.

The two vendored forks, `svipall-cdp` and `svipall-quic`, go up under their own names because
crates.io resolves every dependency of a published crate, optional ones included: `svipall` and
`svipall-http` cannot exist there while either is missing. Publishing is permanent (there is no
unpublish, only `yank`) so the crates go up one at a time, in dependency order, after the release
exists, and a version already on the registry is skipped rather than reported. CI packages all nine
manifests on every run, because a metadata error found on release day is found after the crates
before it are already permanent.

### Routing that learns which way in worked here

The ladder used to try the same tiers in the same order on every site. `core::automatic` now scores
each route by what it delivered on this machine, halving that weight every twelve hours and
expiring it after a day, promotes an emulated winner after two supporting observations, and skips a
route that has refused twice for thirty minutes. It stores a SHA-256 digest of (origin, first path
segment, exit, environment) — never a URL, a query value or proxy credentials — and generates no
exploration traffic of its own.

`browser_identity` defaults to `auto`: emulated routes first, and at most one native attempt,
always last. That fallback is refused outright for named profiles, isolated visits, mobile
requests, non-`GET` methods and forced tiers, and pauses itself when it fails repeatedly. Privacy
stays a constraint rather than a score delivery can outweigh.

`core::traffic` adds a transactional SQLite ledger, so visit admission, pacing and holds survive
across processes and restarts. A reservation is taken before any network work; a refused call does
not extend a cooldown, and a concurrent success cannot shorten a server's `Retry-After`.

Native mode builds a real browser rather than undoing individual JS patches afterwards, so
`--disable-ipc-flooding-protection`, `IsolateOrigins`, `site-per-process` and client-side phishing
detection are no longer switched off where a visitor would have them. `fetch_in_document` refetches
same-origin HTML through the page's own fetch, keeping its SDK and in-memory state alive. The
vendored CDP grows one deviation: `worker_init_script` is carried per browser instead of per
process, which is what lets an emulated pool and a native pool disagree in the same process without
either contradicting its own workers, recorded in `crates/svipall-cdp/PATCHES.md`.

**No public-site delivery rate is claimed for `auto`**, because none was measured for it. The
`local-20260905` figures below describe different policies and must not be read as automatic-mode
results.

### What the local comparison measured, published whole

`bench/experiments/` now carries the raw responses rather than a summary of them.

- **`local-20260905`** is a paired before/after comparison: 27 runs, 918 samples, three arms across
  three rounds, frozen executable and browser hashes, target orders audited. Native mode raises
  `hard12` delivery from 9/12 and 8/12 to **11/12** on both visits, and the repeatable substantive
  recoveries are G2, Idealista and Crunchbase. The record also carries what went the other way: the
  default's Zillow regression, six challenge renewals that recovered nothing, zero live document
  reuses, and a content audit that disqualifies the Home Depot cells its own scoring rule had
  counted as delivered.
- **`auto-20260905`** records the automatic policy verified offline: full QC, 1,177 test executions, 160
  automation probes, eight browser fixtures.
- **`cpu-budgets-20260907`**: the CPU budget table had no log behind its `Measured` column. It now
  has one, and the column names the machine and the date it was taken on, because a CPU timing
  depends on the machine and the table never said so. The budget column is the part that does not
  move, and `bench micro --assert` is what holds it.

Absolute home paths were replaced by `<repo>` and `<home>` before publication, which both protocols
record; no measurement, verdict or hash changed, and the recorded SHA-256 values still verify.

### The extraction corpora, run rather than cited

`bench extract` was run against WCXB, DAnIEL and TECO and the raw output committed, so the figures
`README.md` and `docs/extraction.md` publish have a log somebody else can check. Every figure they
already stated reproduces: WCXB held-out **93.3% recall, 11.3% leak, 0.870 F1** over 505 pages;
WCXB development **0.806** over 1,476; the forum detector at precision **1.000**; DAnIEL over five
languages with **0.608** as its worst; TECO at **P 0.727, R 0.747, F1 0.676**, with cross-page
template removal firing on 2 of 11 armed sites, saving 3.4% and costing one labelled word. TECO's
licence requires published results, so this is also that. The three corpora are fetched on demand
and gitignored: WCXB is 193 MB, DAnIEL 176 MB, and the TECO forum archive unpacks to 13 GB.

**Four claims the runs did not back, corrected:**

- *"third of fourteen on that benchmark's published leaderboard."* The harness scores Svipall; it
  does not rank it against other people's submissions, and nothing here computes a placement.
- *"Turnstile cleared in all recorded runs … 1.5–2.1 s on hard12, 1.7–2.4 s on public31."*
  `bench/baseline/public31.txt` records `nowsecure-cf` clearing on the real tier in 2.7, 1.7 and
  1.7 seconds, and `canadianinsider` staying gated on http in all three runs. No tracked log
  carries `hard12` Turnstile timings at all.
- **The winget and AUR manifests were announced as package manager support** without saying neither
  is submitted, four lines before `docs/install.md` offered `winget uninstall` for a channel nobody
  could have installed from.
- *"Nine local strategies."* Nothing counts nine: the captcha table lists eleven, `WIDGETS` declares
  fifteen widget families and `Modality` has twelve variants, eleven of which reach the live page
  loop. The two counts the source supports are the ones now stated.

### Packaging

- **The Windows archives shipped without four Visual Studio runtime DLLs** an import audit found
  they depended on. Release packaging stages the redistributables beside the binaries and
  `install.ps1` copies their hash-checked manifest, so a loaded-module check proves the MCP process
  uses its own artefact directory rather than whatever the machine happens to have.
- **The installers no longer ask a separate browser-download question.** Provisioning happens when a
  request needs it; `browser_auto_install = false` turns it off.
- **A browser launched with no profile now gets a directory of its own.** Every profile-less browser
  was sent to one shared temporary directory, and Chrome refuses to start on a directory another
  instance holds (`ProcessSingleton`, exit 21). Each now gets a `scratch-*` directory under
  `sessions/` that goes when it does, and shutting a pool down waits for the process to leave, so
  "close, then open again" is a sequence rather than a race.
- **Headful Chrome on a Linux session with no display** exited within two seconds and the attempt
  line said only "launching browser". The pool now refuses before launching, in words, when neither
  `DISPLAY` nor `WAYLAND_DISPLAY` is set; attempt lines carry the whole error chain; and the Linux
  CI job holds an Xvfb display, as the Windows and macOS runners already hold a desktop session.
- `pkgconfiglite` is gone from the Windows dependency step: nothing built there uses pkg-config, and
  it downloads over plain HTTP with no checksum, which Chocolatey refused once already.
- The brand marks and the readme diagrams live under `assets/brand/` and `assets/readme/`. The
  diagrams previously sat outside the repository and the README pointed at nothing.
- **npm publishes over OIDC**, with no stored secret.
- A build-cache defect that shipped silently: `svipall-models/build.rs` read an
  `env!("CARGO_MANIFEST_DIR")` path captured under the workspace's previous name, so `doctor`
  reported inference enabled with no embedded weights. It reads Cargo's runtime environment now,
  and a regression asserts that assets present at build time are actually embedded.

### The README, cut to its first minute

It was 1,863 lines, and four sections were 59% of it: somebody arriving at this repository scrolled
past 487 lines of benchmark tables to find out how to install the thing. Nine sections move into
`docs/` as files of their own (proof, features, captcha, configuration, privacy, limits,
architecture, development, faq) with their links repointed for their new depth, and nothing
deleted. Nineteen same-page anchors pointed at subheadings that had moved and now point into the
file each landed in. What stays is what a reader needs first: what it is, how to install it, what it
can do, how the ladder works, the tool table, the REST routes, how it compares, and the closing
matter. `docs/local-configuration.md` documents the new settings and their presets.

### The gates, run against this tree

Offline, on Windows 11, at the commit this tag names. No network, so these say nothing about
delivery. The evasion sets are not re-taken here, and the figures `v1.0.0-rc.2` published for
them still carry the dates and policies they were measured under.

| gate | result |
|---|---|
| `cargo test --workspace` | **1218 passing**, 22 ignored |
| `bench tells --assert` | **160/160** probes clean, five browser passes |
| `bench fingerprint --engine chrome` | **8/8** identities coherent, 1500 drawn machines |
| `bench micro --assert` | 11 CPU budgets + 4 structural checks, with and without the model features |
| clippy | clean on the default set and on all nine feature configurations |

`bench extract --assert` is not in that list: the corpora are not on this machine. The run that
does back the extraction figures is the one committed under `bench/experiments/` above.

### The tool surface, rewritten for the model that reads it

Claude Code shows a model only the tool *names* and the server's `instructions` when a session
starts, loads a tool's description and schema the moment it is picked, and truncates descriptions
and instructions at 2 KB. Measured on the built `tools/list`, the 29 definitions cost 36 176
characters, about 9 000 tokens, and a third of that was schema furniture no client validates.
Nine descriptions were one line each; three tools had parameters with no description at all;
nothing said when to use `web_act` rather than `browser_open` + `browser_do`, or why a
`solve_turnstile` token is rarely worth having.

- **Every description now opens with what the tool does, says when to use it, names the sibling to
  prefer for the neighbouring case, and ends with what comes back.** The pattern is the one the
  best-regarded MCP servers converge on and Anthropic's own guidance asks for: a screenshot says
  it cannot be clicked and points at `web_snapshot`; each token-returning solver points at
  `solve_and_continue`; `web_status` and `web_log` say which is state and which is history.
- **`instructions` is a task-to-tool map**, about 1 300 characters, since it is the one piece of
  prose visible before a choice is made.
- **Schemas are slimmed on the way out**: `$schema`, `title`, `"default": null`, `nullable`, the
  integer `format` and `minimum: 0` are gone (`slim_schema`). Every parameter has a description; the
  measurement essays that lived in three of them moved to code comments. `web_fetch` went from
  8 116 to 5 864 characters with more said.
- **Annotations**: every tool declares `readOnlyHint` and `openWorldHint`, which is what a client
  uses to decide whether to ask before running it.
- **`actions` on `web_act` and `browser_do` is typed**: `do` is an enum of the fourteen verbs and
  every field says which verb reads it, in place of `items: true` and a paragraph. A second blind
  run, with the definitions loaded, named this the weakest point of the surface. `schema` on
  `web_fetch` declares its two shapes, `"auto"` or an object, instead of no type at all.
- **`web_screenshot` takes `mobile`**, as `web_fetch` already did; both blind runs asked for it.
  **`web_fetch_many` and `web_crawl` take `schema` and `tables`**, so a listing spread over known
  pages, or over pages nobody has enumerated, comes back as rows instead of prose to parse. A
  crawl's `out_file` then holds one row per item, each carrying the `url` of its page.
- **`web_snapshot` leaves nothing on the page.** A reference used to be stamped onto its element as
  a `data-` attribute so a click could find it again: readable by any script on the page, and the
  one thing the project's rule forbids at every tier. A reference is now the walk's own index and
  nothing else; `web_act` and `browser_do` resolve it by running the same walk on the live page
  and asking for that element's `:nth-child` path. A reference past the end of the page says so
  and asks for a new snapshot. A page that changed underneath can still renumber, as it could
  before: a snapshot is of the page as it was.
- **`raw:` markup is no longer echoed back** as `url` and `final_url`, which sent the whole page
  twice on top of the content and wrote it into the request log as an address.
- **A cache hit honours what the call asked for.** The cache holds a page's markdown, and a hit
  answered with it whatever the parameters said: `css_selector` was ignored, `extraction: text`
  came back as markdown, and a stale copy revalidated with a 304 skipped `schema` and `tables`
  too. A call that wants anything but the stored markdown now parses the page again.
- **`web_diff` on a page never seen** answers `changed: null` with `first_seen: true`, not
  `changed: true`. **`web_status`** drops `cache_cleared: null` and shows `soft_line` as 0.7
  rather than an f32 printed through f64.
- `crates/svipall/tests/tool_surface.rs` holds the shape: per-tool and whole-list budgets, no
  boilerplate, every parameter described, every description naming its alternative, no vendor
  names, and every family reachable from `instructions`.

## 1.0.0-rc.2 — 2026-09-06

The first release, and a release candidate on purpose. The code below has been in the tree and
measured for a while. What has never run even once is the machinery that publishes it: the tag job,
the package manifests, the `.deb` and `.rpm`, the build attestation, the multi-architecture image
push. The `-rc` is about that pipeline. If it comes out clean, `1.0.0` is the same tree with a
different tag.

Two things behave differently while this is a pre-release. The container tags `:latest` and `:slim`
are not moved, and GitHub's `/releases/latest` does not name a pre-release, so `install.sh` and
`install.ps1` fall back to the newest release of any kind and say that is what they are installing.

### What it is

A local-first MCP server and CLI, in Rust, that gives an LLM agent a real window onto the web:
**29 MCP tools**, **19 REST routes**, **nine crates** (seven of our own plus two vendored: a
patched Chrome DevTools Protocol client and a patched QUIC/HTTP-3 stack). No cloud, no API keys, no
paid captcha service, no telemetry. Nothing leaves the machine it runs on.

### Installing it

Until this tag the only way in was to build from source: a Rust toolchain, BoringSSL's four build
dependencies, a `MAX_PATH` workaround on Windows, and a `python tools/models/export.py` that no
page listed as a prerequisite. A release workflow existed and had never run, because nothing had
ever been tagged. This is what it produces.

- **`install.sh` and `install.ps1`**, one line each, verifying the published sha256 before they
  unpack anything, writing only into a directory the user owns and that user's own PATH, and
  saying which file they touched. `--uninstall` reverses it. Both are exercised end to end in CI,
  on every platform, against the binaries that job just built.
- **`svipall --version`** and **`svipall doctor`**: what this build is (version, target triple,
  compiled-in features) and whether it will work here (browser, captcha models, http engine,
  ports, home directory) with the exact command that fixes anything that is wrong. The judgement
  is a pure function of collected facts, so it is tested against machines this one is not.
- **A Claude Code plugin** in `plugins/svipall/`, with a marketplace in this repository:
  `/plugin marketplace add illien-dev/svipall`. It registers the MCP server, ships the skill, and
  adds `/svipall:setup`, `/svipall:doctor` and `/svipall:uninstall`. `setup` installs the binary if
  it is missing, and offers to add a routing block to the
  user's global `CLAUDE.md` between removable markers, asking each time and never assuming. A test keeps the plugin's copy of
  `SKILL.md` byte-identical to the canonical one.
- **`svipall hook claude-web`**, a `PreToolUse` answer that declines Claude Code's own `WebFetch`
  and `WebSearch` in favour of the svipall tool that does the same job. Registered by the plugin
  from the start and **inert** until `~/.svipall/claude_strict` exists, so installing the plugin
  changes nothing about how anybody's fetches behave.
- **Package manager manifests**, plus `.deb`, `.rpm` and an npm wrapper, all rendered from the
  release's own `sha256sums.txt` by `scripts/render-packaging.sh`, so no checksum is ever typed
  twice. Homebrew and Scoop are published and installable. The winget and AUR manifests are
  rendered but not submitted, so neither is an install channel yet.
- **`docs/install.md`**, written to be executed by an agent rather than read, and
  **`GET-STARTED.md`** for somebody who has never installed anything from a terminal.

Every channel below was installed from the published `v1.0.0-rc` the way a user would, and each one
ends with a real `svipall fetch https://example.com` returning `200 Example Domain`:

| Channel | Where it was run |
|---|---|
| `install.sh` | `debian:bookworm-slim` — real download, checksum, PATH |
| `install.ps1` | Windows 11 — real download, all seven features present |
| `.deb` | `dpkg -i` on Debian 12, installs as `1.0.0~rc` |
| `.rpm` | `rpm -i` on Fedora 41, installs as `1.0.0~rc-1` |
| Homebrew | `brew install illien-dev/svipall/svipall` in `homebrew/brew` |
| Scoop | `scoop bucket add` + `scoop install` in a sandboxed Scoop root |
| Container | `:1.0.0-rc` reports `ok: true` with the models and Chrome 152; `:1.0.0-rc-slim` is a real amd64 + arm64 manifest |
| Claude Code plugin | `/plugin marketplace add illien-dev/svipall`, then install: five skills, one hook, one MCP server |

**macOS is not on that list, and is not claimed.** There is no Mac here. The release smoke test runs
the arm64 binary on its own runner; the Intel one is cross-built and cannot be run where it is made.
**npm is unpublished.**

### Getting in

- **A tiered fetch ladder** (`http → browser → stealth → real → warm`) learned per domain and
  remembered between runs, that climbs only as far as a page requires.
- **Chrome- and Firefox-accurate TLS/HTTP2** on BoringSSL: JA4, SETTINGS order, header order,
  GREASE, and the post-quantum key share (`X25519MLKEM768`).
- **An opt-in HTTP/3 engine** (`--features http3`) on a vendored quiche, whose QUIC ClientHello
  carries twelve of Chrome's thirteen extensions, permutes them as Chrome does, and GREASEs a
  transport parameter as Chrome does. Triggered only by `Alt-Svc`, never on a first visit (Chrome's
  own rule) with a two-second handshake deadline of its own so a network that silently
  drops UDP costs seconds rather than the page budget.
- **One coherent identity per session** across TLS, headers, CDP, the stealth script and every
  worker realm, checked against itself offline in a gate that fails the build on a contradiction.
- **Human-like input**: Bézier pointer paths that land off-centre, typing cadence by digraph,
  wheel-notch scrolling. Never a bare `click()`.
- **Sessions retired rather than reused** when a site turns on one, and exits keyed by
  `(domain, exit)` with health that heals.
- **A local captcha strategy engine** that orders strategies by what has worked on this route, and
  a human-in-the-loop dashboard that finishes a live challenge from a phone.

### Reading

- Any URL as LLM-ready Markdown; tables as typed rows; docx, xlsx, pptx, odt, epub, rtf, csv and
  pdf as prose.
- `schema: "auto"` induces a schema from a listing's own repeated structure, and a schema's
  selectors are fingerprinted per domain so a redesign relocates them by similarity rather than
  breaking.
- `web_capture` returns the JSON the page fetched while loading, usually the site's real API.
- Hidden text never reaches the model.

### What is measured, and what it says

Every evasion figure is the **median of three runs with its range**, fresh order each run,
cooldowns cleared, from **one residential address with no proxy**. Raw logs are committed under
`bench/baseline/`, including the rounds that improved nothing.

| gate | result | network |
|---|---|---|
| `cargo test --workspace` | **1143 passing**, 16 ignored | no |
| `bench tells --assert` | **160/160** probes clean, five browser passes | no |
| `bench fingerprint --engine chrome` | **8/8** identities coherent | no |
| `bench micro --assert` | 11 CPU budgets + 4 structural checks | no |
| `bench extract --assert` | median F1 **0.920** (floor 0.900), content loss 11.8% (ceiling 15.0%), 3,975 pages | no, corpus on disk |
| `bench evasion --set public31` | **26/31** (25..26), zero hard blocks | yes |
| `bench evasion --set hard12` | **7/12** (range 7..8) | yes |
| `bench evasion --set vendors8` | **3/8** (range 2..3) | yes |

`public31` was re-taken against this tree on 2026-09-05, once the reputation gate allowed it. It
refused for the better part of two hours first, and `--ignore-budget` was not used. It moved from
25/31 to 26/31, which by this project's rule counts as an improvement because the median left the
previous range. The annotation matters more than the number: **the one cell that moved is
`indeed-jobs`**, a Cloudflare managed challenge this benchmark has watched flip in both directions
across four rounds, and what was different was that the address had rested two hours. A number that
moves when the address rests is a number about the address.

`hard12` (2026-09-04) and `vendors8` (2026-09-05) still carry their committed figures and **predate parts of this tree: the HTTP/3 SETTINGS work,
the CDP change and the window-geometry corrections in this release.** They were not re-taken because
running `public31` spends the same addresses they score, and taking all three back to back is the
exact thing that produced a round this project already published as a warning.

### What it does not do, stated plainly

The six `public31` cells and the walls in `vendors8` that do not open are decided by **IP
reputation**, not by fingerprint: the fingerprinting vendor returns `blocked visitor` for this
address with a clean browser, a fresh profile and a rotated machine identity.
Svipall's answer is `web_route` (send the domain through an exit you supply) and that is
the one thing a local-only tool cannot provide for itself. It will never bundle proxies, never call
a captcha farm, and never report a block as a success.

`evasion --exit URL` runs the whole set through an operator-supplied exit, so *"Svipall cannot"*
can be separated from *"this address cannot"*. **No committed baseline has ever used it**; every
one reads `"exit": null`. Until somebody does, that qualifier applies to every number above.

### Closed in this release

- **The container image carried no captcha models.** The `Dockerfile` never ran
  `tools/models/export.py` and never passed the `onnx-*` features, so any image built from it
  answered image challenges by sending them to the human dashboard, while the README said
  "models ship in the release binary". True of the tarballs, false of the image. The `full` image
  now exports and compiles them in, and the release smoke test checks that they arrived.
- **`-p 8787:8787` did not reach the dashboard.** `dashboard_bind` defaults to loopback, which
  inside a container is the container. The entrypoint now writes a `/data/config.toml` binding
  `0.0.0.0` on first start, and never touches one you wrote.
- **The image was `linux/amd64` only** while arm64 tarballs were built. `slim` is now built for
  both. `full` stays amd64, because Chrome for Testing publishes no linux-arm64 build and an arm64
  image with no browser in it is worse than an honest slim one, and that is now stated up front.
- **The Windows artefact was a `.tar.gz`**, which winget will not accept, Scoop will not accept,
  and Windows Explorer will not open without help. It is a `.zip`.
- **Nothing about a release would have been verifiable.** macOS builds are now signed ad-hoc and every artefact
  carries a GitHub build attestation. Notarisation still needs an Apple Developer ID this project
  does not have, and `docs/install.md` says so.
- **The image build was not reproducible, and `slim` carried 223 MB it could not use.**
  `svipall-models` embeds whatever weights are in its directory, and that directory is gitignored
  but present on any machine that has run the export, so the same `docker build` produced a
  different image depending on whose tree it ran in, and a `slim` image built on a developer's
  machine shipped 58 MB of ONNX with no `onnx-*` feature able to read it. The build context now
  excludes them; `slim` went from 449 MB to 226 MB.
- **`doctor` separates having weights from being able to read them** (`models_not_readable`).
  Listing `models.embedded` on a build with no inference feature reads as a capability and is not.
- Release artefacts are named `svipall-<version>-<target>`, so a manifest can construct the URL.

- **The HTTP/3 SETTINGS frame.** `bench h3-ref` runs a QUIC server on loopback that a real Chrome
  completes a handshake with, so the frame can be read at all. Chrome for Testing 152.0.7977.75,
  four runs, sends `QPACK_MAX_TABLE_CAPACITY=65536`, `MAX_FIELD_SECTION_SIZE=262144`,
  `QPACK_BLOCKED_STREAMS=100`, `H3_DATAGRAM=1` and one fresh GREASE, in that order. We were sending
  upstream quiche's two, one of them a draft codepoint Chrome does not use. Now matched, asserted
  offline. `crates/svipall-quic/PATCHES.md` entry 10.
- **No private key in the repository.** The loopback server that reference needs a certificate for
  generates one in-process and deletes it when the run ends, on the BoringSSL already linked here.
  rustls, hyper and quiche all commit a test key; a key in a public tree is still a finding every
  scanner raises and some push protections block, and a committed certificate expires on somebody
  else's watch. `crates/svipall-quic/PATCHES.md` entry 11.
- **A log that misreported its own severity.** The CDP client raised `error!` for every event from a
  protocol domain newer than its pinned definitions: 55 lines per `tells` run, about a thousand per
  evasion baseline. An event has no `id` and nothing waits on it; a response does, and still errors
  loudly. `crates/svipall-cdp/PATCHES.md` entry 9.
- **The extraction gate, run rather than skipped.** `qc` has carried it for rounds and it printed
  *"skipped: set `SVIPALL_CORPUS`"* on a machine without the corpora. Run against the SIGIR-23 gold
  standard it reproduces the figures `docs/extraction.md` already publishes, exactly — including
  the three published extractors this project is **below** on median and says so.

- **The Linux binary only ran on the distribution that built it.** `ubuntu-latest` is 24.04, so the
  first published artefact wanted `GLIBC_2.39` and would not start on Debian 12, Ubuntu 22.04,
  RHEL 9 or Amazon Linux 2023. Neither would the `.deb` and `.rpm`, which carry the same binaries.
  Linux builds on 22.04 now, and a release step starts the binary inside a `debian:bookworm-slim`
  container before packaging it, because this failure is invisible on the machine that produces it.
- **Linux and macOS Intel gave up the model features to get there.** The ONNX Runtime builds `ort`
  downloads reference glibc 2.38 and GCC 13's libstdc++, so a Linux binary either uses them or
  starts on Debian 12. It starts. The container image keeps the models, because a container carries
  its own glibc, and `svipall doctor` reports `no_models` wherever they are absent.
- **The `.deb` and `.rpm` versions.** RPM rejects a hyphen outright, and dpkg takes `1.0.0-rc` and
  then sorts it *above* `1.0.0`, so somebody on the candidate would never be offered the release.
  Both are `1.0.0~rc`.
- **A browser in a shared `bin` directory read its version off a neighbour.** The arm64 image
  reported Chromium at major 11, because `/usr/bin/X11` is a directory and the sibling-directory
  lookup read the first number out of any name it found. It matters past a wrong field in `doctor`:
  the browser major feeds the identity, and a user agent naming a Chrome the running binary is not
  is the cross-layer contradiction this project spends the most effort avoiding.
- **The container images were built through QEMU.** `slim` was still emulating arm64 after
  thirty-two minutes while the native amd64 half finished in eight. Each architecture now builds on
  a runner of that architecture, and the tags are assembled from the digests.

### Still open, and named so it is not lost

- `trust_anchors` is sent with an empty payload where Chrome sends a populated list.
- Extension `0x12e0` is absent from the linked BoringSSL, which gives the h3 engine a Chrome
  version ceiling of its own, set by the age of that library rather than by a user agent.
- The QUIC Initial's own shape (connection id lengths, padding, version negotiation) is
  unmeasured.
- `MAX_EMULATED_CHROME` is 149, bounded by the newest emulation profile available to the TCP
  engine, while the provisioned browser is 152.

### Licence

AGPL-3.0-only. See `DISCLAIMER.md` for what this tool is and is not for.
