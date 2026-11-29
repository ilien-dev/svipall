# Svipall Desk

A desktop app that shows what your AI agents asked svipall to read. Every call svipall serves (MCP, REST or CLI) goes into a journal on this machine, and Desk reads it. For each call you see who asked and what for, whether the page was read or refused and why, and each attempt up the ladder. You also see the exit, the port, the time it took, the content that came back and the record as JSON.

It is written in Rust with [Native Shell](https://nsh.dev) 0.7.1 and lives in its own Cargo workspace, so the main svipall workspace and its CI never build NSH. Of the server it links only `svipall-journal`.

## Run it

You need the `nsh` CLI 0.7.1 (the `nsh-*` crates are pinned to it) and a Rust toolchain. On Windows, keep `CARGO_TARGET_DIR` short.

```sh
cargo run --manifest-path desk/Cargo.toml
cargo test --manifest-path desk/Cargo.toml
```

`nsh run desk`, `nsh test desk` (which runs `App.test.tsx` headless) and `nsh package` build NSH's own runner in `desk/.nsh/rust`. On Windows with rustc 1.99 that build stops inside `nsh-core` with an LLVM error (`Missing .seh_endepilogue`), so those three commands have not worked here yet.

The first run turns on launch at login, which on Windows writes a value named `dev.ilien.svipall.desk` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`: the executable you ran, a debug build included, followed by `--background`. Turn it off from the tray menu or the Update screen.

Desk reads `$SVIPALL_HOME/journal.db`, or `~/.svipall/journal.db` when `SVIPALL_HOME` is unset. Until svipall writes its first call there is no file, and the Traffic screen says so. It picks the file up on its own when it appears. Desk never creates it.

To try it without a server, fill a scratch journal first. The example refuses to run without `SVIPALL_HOME`, so it cannot write into your real one:

```sh
SVIPALL_HOME=/tmp/desk-home cargo run --manifest-path desk/Cargo.toml --example seed
SVIPALL_HOME=/tmp/desk-home cargo run --manifest-path desk/Cargo.toml
```

`--background` starts it in the tray with no window, which is how it starts at login. `SVIPALL_DESK_LANG=es` or `=en` overrides the language, which otherwise follows your system (English, or Spanish when Spanish comes first).

## Package it

```sh
nsh package desk --target windows
```

This is the intended command; it hits the same build error as `nsh run`. `nsh.json` holds the app id (`dev.ilien.svipall.desk`), single instance and the window size. Settings are kept in NSH Storage, under `%APPDATA%\dev.ilien.svipall.desk\storage.json` on Windows.

## What it does

The Traffic screen has the counts for the chosen time range (calls, read, refused, median attempts, p95 time, domains), a search box that also takes `field:value` filters such as `reason:login attempts>=3`, chips for each facet with their counts, a table of 50 calls per page and a panel with four tabs for the call you pick. With "Follow live" on it reloads every 2 seconds while the window is on screen. Every read of the journal runs on NSH's blocking threads.

Closing the window leaves Desk running in the tray. The tray menu opens the window, checks for updates, turns launch at login on or off and quits. Launch at login is turned on once, the first time Desk runs. After that it is your setting.

Desk checks for a new svipall at start, every 6 hours and after the machine wakes, by running `svipall update --check` (next to the Desk executable, else on PATH) and reading its JSON. A new version shows as a notice in the corner of the window, or as a system notification when the window is closed, once per version. The Update screen shows the installed and available versions, the install channel and its command, the release link, and the svipall processes an update would close.

## Not done yet

- **Update now** shows the install command to run by hand. It does not run the update.
- The heatmap, saved views, export, grouping, column choice, the Sites, Sessions and Settings screens, and "compare with the previous visit" from the mockups are not built.
- Sorting other than newest first sorts the page shown, not the whole result: the journal only lists newest first.
- A facet chip narrows to one value at a time, since the journal's filter holds one value per field.
- The domain count stops at 50, the journal's limit for a facet list, and shows as "50+".
- The medians and the p95 are computed over at most the latest 5,000 matching calls.
- A Windows notification has no Update or Later buttons. Pressing it opens the Update screen.
- On macOS and Linux launch at login goes through NSH's login item, which takes no arguments, so Desk opens its window there. Windows writes its own `Run` value with `--background`.
- Tested on Windows only.
