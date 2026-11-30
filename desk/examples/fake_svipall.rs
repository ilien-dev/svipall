//! A stand-in `svipall` that answers what Desk asks, to try the Set up screen without touching a
//! harness. Build it, copy it next to the Desk executable as `svipall(.exe)`:
//!
//! ```sh
//! cargo build --manifest-path desk/Cargo.toml --example fake_svipall
//! ```
//!
//! It answers `setup --detect`, `setup --harness <id> [--method <m>]` (after a second, changing
//! nothing), `update --check` (a newer 2.8.0 with `FAKE_SVIPALL_UPDATE=1`; Codex's skill always behind),
//! `update` (after two seconds, 2.8.0 installed, changing nothing) and `serve` (listens on 8788 and writes `$SVIPALL_HOME/api_key`; it
//! refuses to run `serve` without `SVIPALL_HOME`, so it cannot touch a real key).

use std::io::Write;
use std::time::Duration;

const DETECT: &str = r#"{"harnesses":[
 {"id":"claude-code","name":"Claude Code","detected":true,"evidence":["~/.claude","claude on PATH"],
  "svipall":{"present":true,"kind":"plugin","paths":["~/.claude/plugins/cache/svipall"]},
  "install":{"available":true,"methods":["plugin","skill"],"default":"plugin","recommended":"plugin","note":null}},
 {"id":"codex","name":"Codex","detected":true,"evidence":["~/.codex","codex on PATH"],
  "svipall":{"present":false,"kind":null,"paths":[]},
  "install":{"available":true,"methods":["skill","mcp","mcp+skill"],"default":"skill","recommended":"skill","note":null}},
 {"id":"opencode","name":"OpenCode","detected":true,"evidence":["~/.config/opencode"],
  "svipall":{"present":false,"kind":null,"paths":[]},
  "install":{"available":true,"methods":["skill","mcp","mcp+skill"],"default":"skill","recommended":"skill","note":null}},
 {"id":"gemini-cli","name":"Gemini CLI","detected":false,"evidence":[],
  "svipall":{"present":false,"kind":null,"paths":[]},
  "install":{"available":true,"methods":["mcp"],"default":"mcp","recommended":"mcp","note":null}}
]}"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["setup", "--detect", ..] => println!("{DETECT}"),
        ["setup", "--harness", ..] => {
            std::thread::sleep(Duration::from_secs(1));
            let id = arg("--harness").unwrap_or_default();
            let method = arg("--method").unwrap_or_else(|| "skill".into());
            let (changed, note) = match id.as_str() {
                "codex" => (
                    r#"["~/.codex/skills/svipall/SKILL.md","~/.codex/config.toml"]"#,
                    r#""Restart Codex so it reads the new skill.""#,
                ),
                "opencode" => (r#"["~/.config/opencode/skills/svipall/SKILL.md"]"#, "null"),
                _ => (r#"[]"#, "null"),
            };
            println!(
                r#"{{"harness":"{id}","method":"{method}","changed":{changed},"already":false,"note":{note}}}"#
            );
        }
        // `FAKE_SVIPALL_UPDATE=1` reports a newer version, to see Desk's notice and notification.
        ["update", "--check", ..] => {
            let newer = std::env::var_os("FAKE_SVIPALL_UPDATE").is_some();
            // The plugin on this version and a skill copied into Codex long ago: Codex is behind.
            let installs = format!(
                r#"{{"harness":"Claude Code","kind":"plugin","version":"2.7.0","outdated":{newer}}},{{"harness":"Codex","kind":"cli + skill","version":null,"outdated":true}}"#
            );
            println!(
                r#"{{"current":"2.7.0","latest":"{}","update_available":{newer},"channel":"installer","install_command":"","release_url":"","installations":[{installs}]}}"#,
                if newer { "2.8.0" } else { "2.7.0" },
            );
        }
        ["update"] => {
            std::thread::sleep(Duration::from_secs(2));
            println!(
                r#"{{"current":"2.8.0","latest":"2.8.0","update_available":false,"installed":true,"skills_refreshed":[]}}"#
            );
        }
        ["serve", ..] => serve(),
        ["--version"] => println!(r#"{{"version":"2.7.0"}}"#),
        _ => {
            eprintln!("svipall (fake): unknown command {args:?}");
            std::process::exit(2);
        }
    }
}

fn serve() {
    let Some(home) = std::env::var_os("SVIPALL_HOME").filter(|h| !h.is_empty()) else {
        eprintln!("svipall (fake): set SVIPALL_HOME to a scratch directory");
        std::process::exit(2);
    };
    let home = std::path::PathBuf::from(home);
    let _ = std::fs::create_dir_all(&home);
    let key = home.join("api_key");
    if !key.is_file() {
        let _ = std::fs::write(&key, "fake-key-0123456789abcdef");
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:8788").expect("port 8788 is free");
    for mut stream in listener.incoming().flatten() {
        let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n");
    }
}
