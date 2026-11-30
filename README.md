<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark.svg">
  <img src="assets/hero-light.svg" alt="Svipall: your AI asks what happened in Lisbon today; Svipall, on your computer, visits news.example.org, gets past its checking-your-browser wall on the third way of visiting, and brings the page back to the chat as clean text." width="100%">
</picture></p>

<h1 align="center">Svipall: a local web scraping and web search MCP for your AI app</h1>

<p align="center"><b>A free Firecrawl alternative on your own computer. This web search MCP and web scraping MCP converts a website to Markdown for LLM apps, including the pages your AI's own search cannot open.</b></p>

<p align="center">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-0D0D0F?style=flat-square"></a>
  <a href="docs/privacy.md"><img alt="Telemetry: none" src="https://img.shields.io/badge/telemetry-none-0D0D0F?style=flat-square"></a>
  <a href="docs/install.md"><img alt="Runs on Windows, macOS and Linux" src="https://img.shields.io/badge/runs%20on-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-0D0D0F?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://svipall.illien.dev">Website</a> ·
  <a href="#what-your-ai-can-do-with-it">What it does</a> ·
  <a href="#read-tiktok-youtube-reddit-and-pdfs">TikTok, YouTube, Reddit</a> ·
  <a href="#how-it-gets-past-a-wall">How</a> ·
  <a href="#a-firecrawl-alternative-that-runs-on-your-computer">vs Firecrawl</a> ·
  <a href="#install">Install</a> ·
  <a href="#ask-for-something">Use</a> ·
  <a href="#where-your-data-goes">Privacy</a> ·
  <a href="#questions">Questions</a> ·
  <a href="#what-it-does-not-do">Limits</a>
</p>

---

**Svipall is a free add-on that lets your AI app read the web properly.** Ask Claude Code,
Cursor or another AI app about a page, a search or a video, and Svipall fetches it from your own
computer, gets past the "checking your browser" screens that stop the app's built-in search, and
hands back clean text. It also reads TikTok, YouTube, Reddit and PDFs. When a site still says no, your AI is told so, instead of summarising the
wall as if it were the article. There is no account to create and no key to paste.

## What your AI can do with it

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/features-dark.svg">
  <img src="assets/readme/features-light.svg" alt="A field of columns where five light up one at a time, in step with a list beside it: get past a bot wall, watch a video, search without a key, keep watch on a page, turn a list into rows." width="100%">
</picture></p>

- **Open pages that block bots.** News sites, shops and forums that show a waiting screen to
  automated visitors come back as the page itself.
- **Watch a video.** Your AI gets what is said, as a timeline of captions, and what is shown, as
  sheets of stills with the time on each.
- **Search without a key.** A web search MCP without API key or account: it asks several search
  engines at once and keeps what they agree on.
- **Keep watch on a page.** Website change monitoring for a whole page or one part of it: it says
  when the page changes, such as a price that moves.
- **Turn a list into rows.** A product listing or a table becomes a spreadsheet you can save.

The whole list, tool by tool, is in [docs/features.md](docs/features.md).

## Read TikTok, YouTube, Reddit and PDFs

These are the sites where a plain fetch usually comes back empty or as a sign-in screen. Svipall
reads each one the way a signed-out visitor sees it, and needs no API from any of them.

- **TikTok.** A video comes back with its caption, counts, sound, hashtags, author and first 20
  comments. A hashtag, a search, a profile or the trending hashtags come back as one line per
  video. `web_video` gives the TikTok transcript from its captions or its speech. TikTok keeps
  some hashtags, searches and profile lists for signed-in visitors, and the result says when that
  happened. It works as a TikTok MCP and a TikTok scraper with no script to write.
- **YouTube and Vimeo.** The captions as one timeline with the chapters, and the frames as contact
  sheets. A video with no captions is transcribed on your computer once the speech model is
  installed (`svipall models install`). That covers what people want from a YouTube MCP or a
  YouTube transcript MCP, plus the frames.
- **Reddit.** A community's feed, a thread or a search, with author, score, time and reply depth.
  A thread gives the comments on its first page, about 25 top-level ones with their replies. It is
  a Reddit MCP for Claude that does not use the Reddit API.
- **Bluesky, Mastodon and X.** Bluesky and Mastodon profiles with their posts, and single posts on
  those and on X. A Mastodon or X post read this way comes without its replies, and says so.
- **Podcasts.** An episode's own transcript when the publisher wrote one, and otherwise a podcast
  transcript made from its audio on your computer.
- **Documents.** PDF, Word, Excel, PowerPoint and EPUB come back as text, which is PDF to Markdown
  for LLM use with nothing to upload. A scanned PDF is read page by page once the text reader is
  installed, up to 30 pages.

<a id="how-it-gets-past-a-wall"></a>

## Claude Code web fetch 403? How it gets past the wall

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/how-dark.svg">
  <img src="assets/readme/how-light.svg" alt="The hat climbs a column of five ways of visiting. On fares.example.net it gets in at the third; on members.example.com it stops at a sign-in wall and the AI is told." width="100%">
</picture></p>

Where the app's own fetch gets a 403 or a waiting screen, Svipall starts with the lightest way of
visiting and only uses a stronger one when a site pushes back:

1. **A plain request.** Most pages arrive this way, quickly.
2. **A hidden browser,** for pages that need JavaScript to show anything.
3. **A disguised browser,** for sites that check whether a robot is visiting.
4. **A real browser that moves like a person,** for sites that watch how the pointer and the
   scrolling behave.
5. **A patient visit,** which answers or waits out a challenge.

Steps three and four are what a stealth browser MCP does on every page. Svipall saves them for the
sites that need them. It remembers which way worked for each site, so the next visit starts there.
A sign-in wall stops the climb: Svipall never signs in for you, and your AI is told what happened.
The technical version is in [docs/architecture.md](docs/architecture.md).

## A Firecrawl alternative that runs on your computer

The hosted Firecrawl and Tavily APIs, and Crawl4AI's cloud, are services: your AI calls them with a key,
and each call costs credits. Svipall is one program on your own computer. It does the same jobs
(search, read a page, crawl a site, hand back Markdown) with no key, no account and no meter, and
the pages never go to anybody else's server. That makes it a self hosted Firecrawl
alternative and a Tavily alternative in one install, with nothing to host. What a service has and
Svipall does not: its proxies and its scale. Svipall visits from your own connection.

<a id="install"></a>

## Install: give Claude internet access in three lines

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/install-dark.svg">
  <img src="assets/readme/install-light.svg" alt="A Claude Code window types three lines while a checklist fills: marketplace added, add-on installed, ready." width="100%">
</picture></p>

In Claude Code, paste these three lines one at a time:

```text
/plugin marketplace add illien-dev/svipall
/plugin install svipall@svipall
/svipall:setup
```

The last line installs Svipall if it is missing, checks that it answers, and asks before it
changes anything.

**It tells you when an update is out.** You choose when to install it: ask your AI to
follow [docs/update.md](docs/update.md).

<details>
<summary><b>Another AI app (Cursor, Codex, opencode…)</b></summary>

Paste this into the app's chat and let it do the setup. It asks whether you want CLI + Skill
(lighter on the AI's memory) or MCP + Skill (every tool, always loaded):

```text
Install and configure Svipall by following the instructions here:
https://raw.githubusercontent.com/illien-dev/svipall/main/docs/install.md
```
</details>

<details>
<summary><b>From a terminal</b></summary>

```bash
curl -fsSL https://raw.githubusercontent.com/illien-dev/svipall/main/install.sh | sh   # macOS, Linux
irm https://raw.githubusercontent.com/illien-dev/svipall/main/install.ps1 | iex        # Windows
```

Homebrew, Scoop, npm and a container image are in [docs/install.md](docs/install.md).
</details>

If you have never installed anything from a terminal, [GET-STARTED.md](GET-STARTED.md) walks
through it with nothing assumed.

## Ask for something

Talk to your AI app as usual. It picks Svipall by itself when a question needs the web:

- "Read this page and summarise the pricing."
- "What does this video say about battery life?"
- "Watch this listing and tell me when the price moves."
- "Get me every row of that table as a spreadsheet."

> [!TIP]
> When a site shows a puzzle that needs a person, Svipall puts it on a page on your own computer,
> `http://localhost:8787/human`, where you answer it once.

## Where your data goes

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/privacy-dark.svg">
  <img src="assets/readme/privacy-light.svg" alt="Your computer as a fenced yard holding Svipall and your AI app; a line goes out to one site at a time and its page comes back, beside the tags no sign-up, no key to paste and no server in between." width="100%">
</picture></p>

Svipall runs on your computer. Pages go from the site to you and then to your AI app; no Svipall
server sits in between, and nothing about you or your pages is collected. It does reach the sites
you ask about, downloads a browser the first time one is needed, and checks once a day whether a
newer version exists, which you can turn off. What your AI app does with the text depends on that
app. The details are in [docs/privacy.md](docs/privacy.md).

## Questions

<details>
<summary><b>Do I need an account, a key or a subscription?</b></summary>

No. Svipall needs none of them. A site you visit may still ask you to sign in.
</details>

<details>
<summary><b>Which AI apps and computers does it work with?</b></summary>

Claude, Claude Code, Cursor, Codex, VS Code, Zed, Windsurf, Cline, opencode, JetBrains, Warp, and
any other AI app that takes add-ons through MCP, the common way to give an AI new tools. It runs on
Windows, macOS and Linux, on Intel and Apple processors.
</details>

<details>
<summary><b>Does it always get in?</b></summary>

No. Some sites still refuse it, and some only let a person through. When that happens your AI is
told which wall it met, so it does not answer from a waiting screen.
</details>

<details>
<summary><b>Is it allowed to read any site?</b></summary>

Svipall gives you no permission a site has not given you. Following the law and each site's terms
is up to the person using it; read [DISCLAIMER.md](DISCLAIMER.md).
</details>

<details>
<summary><b>Does it search code on GitHub?</b></summary>

For code across GitHub repositories, your AI should prefer the searchGitHub tool of the grep.app
add-on when it has it. Svipall still reads a known repo, file, issue or pull request, and does all
of it when that tool is absent.
</details>

More answers are in [docs/faq.md](docs/faq.md).

## What it does not do

- **It never signs in for you.** You can sign in to a site once yourself, and Svipall keeps that
  login for later visits.
- **It brings no proxies.** It visits from your own internet connection unless you set up your own.
- **It pays no captcha service.** It is its own captcha solver for AI agents: puzzles are answered
  on your computer, or by you.
- **It does not get past every wall.** Some sites refuse it whatever it tries.

The full list is in [docs/limits.md](docs/limits.md).

## License

AGPL-3.0, see [LICENSE](LICENSE); the extraction engine is MIT or Apache-2.0
([NOTICE](NOTICE)). The Svipall name and logo are trademarks, not covered by the licence: a
modified version you share takes another name. The technical documentation starts at
[docs/README.md](docs/README.md), and at [svipall.illien.dev/docs](https://svipall.illien.dev/docs/).


<p align="center">
  <sub>
    <b>Keywords:</b> web search MCP · web scraping MCP · Firecrawl alternative · website to
    Markdown for LLM · web search MCP without API key · give Claude internet access · stealth
    browser MCP · TikTok MCP · TikTok scraper · YouTube MCP · YouTube transcript MCP · Reddit MCP ·
    PDF to Markdown · Tavily alternative · Crawl4AI alternative · website to spreadsheet · Model
    Context Protocol · Claude Code · Cursor · Codex · local-first
  </sub>
</p>
