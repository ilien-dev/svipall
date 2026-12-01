# Svipall Desk

A desktop app that shows what your AI agents asked svipall to read. Every call svipall serves (MCP, REST or CLI) goes into a journal on this machine, and Desk reads it. For each call you see who asked and what for, whether the page was read or refused and why, and each attempt up the ladder. You also see the exit, the port, the time it took, the content that came back and the record as JSON.

It is written in Rust with [Native Shell](https://nsh.dev) 0.7.1 and lives in its own Cargo workspace, so the main svipall workspace and its CI never build NSH. Of the server it links only `svipall-journal`.

## Run it

You need the `nsh` CLI 0.7.1 (the `nsh-*` crates are pinned to it) and a Rust toolchain. On Windows, keep `CARGO_TARGET_DIR` short.

```sh
cargo run --manifest-path desk/Cargo.toml
cargo test --manifest-path desk/Cargo.toml
```

`nsh run desk`, `nsh test desk` (which runs `App.test.tsx` headless) and `nsh package` build NSH's own runner in `desk/.nsh/rust`, and the repository's `.cargo/config.toml` reaches that build too. Its `target-cpu=native` is what stopped rustc 1.99 inside `nsh-core` with `Missing .seh_endepilogue`: the same build with `RUSTFLAGS="-C target-cpu=x86-64-v2"` goes through. Set that variable for `nsh package` and `nsh test`, which both pass with it (`nsh test`: 30 of 30); `nsh run` builds the same runner and was not tried. The runner's lock still resolves 0.7.2 of `nsh-updater` and a few other `nsh-*` crates beside the pinned 0.7.1, and the build works with them.

The first run turns on launch at login, which on Windows writes a value named `dev.illien.svipall.desk` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`: the executable you ran, a debug build included, followed by `--background`. Turn it off from the tray menu or the Update screen. `nsh test` writes it as well, for its headless runner, so delete that value after a test run.

Desk reads `$SVIPALL_HOME/journal.db`, or `~/.svipall/journal.db` when `SVIPALL_HOME` is unset. Until svipall writes its first call there is no file, and the Traffic screen says so. It picks the file up on its own when it appears. Desk never creates it.

To try it without a server, fill a scratch journal first. The example refuses to run without `SVIPALL_HOME`, so it cannot write into your real one:

```sh
SVIPALL_HOME=/tmp/desk-home cargo run --manifest-path desk/Cargo.toml --example seed
SVIPALL_HOME=/tmp/desk-home cargo run --manifest-path desk/Cargo.toml
```

`--background` starts it in the tray with no window, which is how it starts at login. `SVIPALL_DESK_LANG=es` or `=en` overrides the language, which otherwise follows your system (English, or Spanish when Spanish comes first).

## Package it

```powershell
.\desk\scripts\package-windows.ps1
```

The script sets `RUSTFLAGS` to `-C target-cpu=x86-64-v2` (the baseline of svipall's own release, never `native`) and a short `CARGO_TARGET_DIR` (`C:\t\desk-pkg` unless one is set), then runs `nsh package --target windows` in `desk`. It needs the `nsh` CLI 0.7.1, Visual Studio Build Tools and, for the installer, Inno Setup 6 (`winget install JRSoftware.InnoSetup`). It writes:

```text
desk\.nsh\out\Svipall Desk\            Svipall Desk.exe and nsh\app.json
desk\.nsh\out\Svipall Desk.zip         the same, portable
desk\.nsh\out\Svipall Desk.iss         the Inno Setup script
desk\.nsh\out\Svipall Desk-setup.exe   a per-user installer
```

The installer puts the app in `%LOCALAPPDATA%\Programs\Svipall Desk` and adds a Start menu shortcut whose AppUserModelID is `dev.illien.svipall.desk`, which Windows needs to show the app's notifications. Its uninstaller also removes the `Run` value when it points at the installed copy. The fonts and the brand marks are compiled into the executable, so the folder needs nothing else. `nsh.json` has no icon yet, so the executable shows the default one.

Checked on Windows 11 on 29 November 2026, with rustc 1.99 and a cold target directory: the build took 3 min 9 s. `Svipall Desk-setup.exe /VERYSILENT` installed the app, the Start menu shortcut opened its window, and Storage landed under `%APPDATA%\dev.illien.svipall.desk`. Started with `--background` next to a stand-in `svipall` that reported a newer version, it put a notification in the Action Center under `dev.illien.svipall.desk`. The same build without the `RUSTFLAGS` override failed in `nsh-core` with the LLVM error.

Every svipall release packages Desk too, in the `desk` job of `.github/workflows/release-assets.yml`. That job runs this script on Windows, `nsh package --target macos` on an Apple-silicon runner and `nsh package --target linux` on Ubuntu 24.04, since NSH's Linux runtime needs glibc 2.39 and GTK 4.14. Each runner gets the `nsh` CLI 0.7.1 from NSH's GitHub release and checks it against a pinned SHA-256. The files are attached as `svipall-desk-<version>-<target>` plus `-setup.exe`, `.zip` or `.tar.gz`, and listed in the release's `sha256sums.txt`. [Installing Svipall](../docs/install.md#the-desktop-app) has the names. A desk build that fails leaves its files out and the release goes ahead. The installer still shows version 0.1.0 from `nsh.json`; svipall's version is only in the file names.

`nsh.json` holds the app id (`dev.illien.svipall.desk`), single instance and the window size. Settings are kept in NSH Storage, under `%APPDATA%\dev.illien.svipall.desk\storage.json` on Windows.

## What it does

The Traffic screen has the counts for the chosen time range (calls, read, refused, median attempts, p95 time, domains), a search box that also takes `field:value` filters such as `reason:login attempts>=3`, chips for each facet with their counts, a table of 50 calls per page and a panel with four tabs for the call you pick. With "Follow live" on it reloads every 2 seconds while the window is on screen. Every read of the journal runs on NSH's blocking threads.

The Set up screen opens by itself the first time the window shows, and again each time Desk starts and finds no svipall; otherwise it is in the navigation and the tray menu. It asks `svipall setup --detect` which harnesses are on this machine and lists them: the evidence for each, and whether svipall is already there and how (plugin, MCP + skill, MCP, CLI + skill). A harness without svipall gets a tick, on by default, and a choice of method when the CLI offers more than one, with the recommended one picked and marked. "Install in N selected" runs `svipall setup --harness <id> --method <m>` for each, one after the other, and each row then shows the files that changed and the CLI's note, such as restarting Codex. A harness that already has svipall is offered a switch to another method only when the CLI's note for it explains the switch. Harnesses not found are listed last, dimmed.

When no `svipall` is found (next to Desk, on PATH, or in `%LOCALAPPDATA%\Programs\svipall` where the installer puts it), the screen offers to install it into your agents, as the CLI only, or with the REST API only, or not now. Each choice runs the release installer the way `svipall update` does for its installer channel: it reads the latest tag from GitHub, downloads that tag's `install.ps1` and runs it with `-Version <tag> -Yes`, showing its output as it comes. A `svipall` already installed through another channel is used as it is, never installed twice. While svipall is in no harness the navigation says "Install svipall" with a red mark.

The REST API panel shows the address (`http://127.0.0.1:<rest_port>/v1/`, 8788 unless `config.toml` sets `rest_port`), the key from `~/.svipall/api_key` (hidden until you ask, with a copy button) and starts or stops `svipall serve`. Desk can also start it each time Desk starts. A server Desk started keeps running after Desk quits.

To try the screen without touching a harness, build the stand-in CLI and put it next to the Desk executable as `svipall.exe`:

```sh
cargo build --manifest-path desk/Cargo.toml --example fake_svipall
```

It answers the `setup` calls, `update --check` and `serve` (only with `SVIPALL_HOME` set). A debug build also runs the script named by `SVIPALL_DESK_INSTALLER` in place of the release installer. With `LOCALAPPDATA` and `PATH` pointing where no svipall is, that shows the first install without installing anything.

Closing the window leaves Desk running in the tray. The tray menu opens the window or the Set up screen, checks for updates, turns launch at login on or off and quits. Launch at login is turned on once, the first time Desk runs. After that it is your setting.

Desk checks for a new svipall at start, every 6 hours and after the machine wakes, by running `svipall update --check` (next to the Desk executable, else on PATH) and reading its JSON. A new version shows as a notice in the corner of the window, or as a system notification when the window is closed, once per version. The Update screen shows the installed and available versions, the install channel and its command, the release link, and the svipall processes running now. It also lists every harness that has svipall, with the version it runs, and names the ones Update now would change. Claude Code can be current while Codex still has a skill copied months ago, and the screen shows that. Update now runs `svipall update`, which installs the release and rewrites the skills copied by hand, and, when the Claude Code plugin is behind, `claude plugin marketplace update svipall` and `claude plugin update svipall@svipall`. Nothing is closed: the installer moves a running `svipall-mcp.exe` aside, and each session keeps the old version until its harness restarts. When a step stops, the screen says why and the install command is still there to run by hand. Desk does not update itself.

## Not done yet

- The heatmap, saved views, export, grouping, column choice, the Sites, Sessions and Settings screens, and "compare with the previous visit" from the mockups are not built.
- Sorting other than newest first sorts the page shown, not the whole result: the journal only lists newest first.
- A facet chip narrows to one value at a time, since the journal's filter holds one value per field.
- The domain count stops at 50, the journal's limit for a facet list, and shows as "50+".
- The medians and the p95 are computed over at most the latest 5,000 matching calls.
- A Windows notification has no Update or Later buttons. Pressing it opens the Update screen.
- On macOS and Linux launch at login goes through NSH's login item, which takes no arguments, so Desk opens its window there. Windows writes its own `Run` value with `--background`.
- What was run on this machine, with the stand-in CLI: the harness list in English and the light theme (ticks, a method picked, two installs one after the other, their changed files and notes); the REST panel (start, show the key, stop); the first install through "Install into my agents" in Spanish and the dark theme; a second start with no svipall, which opened on the install choices, and "Not now". Not run: "CLI only", "REST API only", "Switch to…" (the stand-in sends no note for an installed harness) and the tray items.
- `svipall setup` is not in a released svipall yet. Until it is, the Set up screen says the harnesses could not be read. It was tried against the stand-in CLI only.
- The first install was run with a stand-in installer script. The release installer was not run here, since this machine already has svipall; a test checks that the PowerShell Desk hands it parses.
- The switch to another method relies on the CLI's note: any note on an installed harness offers it.
- The macOS and Linux path of the first install uses `install.sh` and was not run.
- Tested on Windows only. The release builds for macOS and Linux have not run yet.
