//! When svipall is not on this machine at all: its binaries through the release installer (the
//! same `install.ps1`/`install.sh` and flags `svipall update` uses for its installer channel), and
//! the local REST API (`svipall serve`) for someone who wants that and nothing else.
//!
//! Everything here blocks and runs on NSH's blocking threads.

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::update::quiet;

const LATEST_RELEASE: &str = "https://api.github.com/repos/illien-dev/svipall/releases/latest";
const RAW_RELEASE: &str = "https://raw.githubusercontent.com/illien-dev/svipall";
/// `svipall serve` without `--port` and with `rest_port = 0` listens here.
pub const DEFAULT_REST_PORT: u16 = 8788;

/// Where the release installer puts the binaries by default.
pub fn prefix() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .filter(|d| !d.is_empty())
            .map(|d| PathBuf::from(d).join("Programs").join("svipall"))
    } else {
        std::env::var_os("HOME")
            .filter(|d| !d.is_empty())
            .map(|d| PathBuf::from(d).join(".local").join("bin"))
    }
}

/// The script that resolves the latest release and runs its own installer, unattended.
fn installer_command() -> Command {
    // A debug build can be pointed at a stand-in installer, to try the flow without installing.
    #[cfg(debug_assertions)]
    if let Some(fake) = std::env::var_os("SVIPALL_DESK_INSTALLER").filter(|v| !v.is_empty()) {
        let mut cmd = Command::new(if cfg!(windows) {
            "powershell.exe"
        } else {
            "sh"
        });
        if cfg!(windows) {
            cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
        }
        cmd.arg(fake);
        return cmd;
    }
    if cfg!(windows) {
        let script = format!(
            "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; \
             [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             $tag = (Invoke-RestMethod -UseBasicParsing -Uri '{LATEST_RELEASE}').tag_name; \
             if (-not $tag) {{ throw 'the latest release has no tag' }}; \
             Write-Output \"latest release: $tag\"; \
             $p = Join-Path $env:TEMP ('svipall-desk-install-' + $PID + '.ps1'); \
             Invoke-WebRequest -UseBasicParsing -Uri \"{RAW_RELEASE}/$tag/install.ps1\" -OutFile $p; \
             try {{ & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $p -Version $tag -Yes 2>&1 | \
             ForEach-Object {{ Write-Output \"$_\" }}; exit $LASTEXITCODE }} \
             finally {{ Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue }}"
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ]);
        cmd
    } else {
        let script = format!(
            "set -e; tag=$(curl -fsSL {LATEST_RELEASE} | sed -n 's/.*\"tag_name\": *\"\\([^\"]*\\)\".*/\\1/p' | head -1); \
             [ -n \"$tag\" ] || {{ echo 'the latest release has no tag' >&2; exit 1; }}; \
             echo \"latest release: $tag\"; \
             curl -fsSL {RAW_RELEASE}/$tag/install.sh | sh -s -- --version $tag --yes 2>&1"
        );
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &script]);
        cmd
    }
}

/// Runs the release installer, adding each line it prints to `log`, and answers the `svipall`
/// it installed. Never called while a `svipall` is found: that one is used instead.
pub fn install_binaries(log: Arc<Mutex<Vec<String>>>) -> Result<String, String> {
    let mut child = quiet(&mut installer_command())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("the installer did not start: {e}"))?;
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|stream| {
        let log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let line = line.trim_end().to_string();
                if !line.is_empty() {
                    log.lock().unwrap_or_else(|e| e.into_inner()).push(line);
                }
            }
        })
    })
    .collect();
    let status = child.wait().map_err(|e| e.to_string())?;
    for r in readers {
        let _ = r.join();
    }
    if !status.success() {
        let lines = log.lock().unwrap_or_else(|e| e.into_inner());
        let last = lines
            .iter()
            .rev()
            .find(|l| l.contains("svipall:"))
            .or(lines.last())
            .cloned()
            .unwrap_or_else(|| status.to_string());
        return Err(last);
    }
    let at_prefix = prefix()
        .map(|d| d.join(crate::update::CLI_NAME))
        .filter(|p| p.is_file());
    at_prefix
        .or_else(crate::update::find_cli)
        .map(|p| p.display().to_string())
        .ok_or_else(|| "the installer finished, but no svipall was found where it installs".into())
}

/// What the REST screen shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rest {
    pub port: u16,
    pub listening: bool,
    /// The bearer key, once `svipall serve` has written it.
    pub key: Option<String>,
    pub key_path: String,
    /// The server Desk started, still running.
    pub ours: bool,
}

impl Rest {
    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}/v1/", self.port)
    }
}

/// `rest_port` from `config.toml`, when set to something other than 0.
pub fn configured_port(config: &str) -> Option<u16> {
    config.lines().find_map(|line| {
        let line = line.split('#').next()?.trim();
        let (key, value) = line.split_once('=')?;
        (key.trim() == "rest_port")
            .then(|| value.trim().parse::<u16>().ok())
            .flatten()
            .filter(|p| *p != 0)
    })
}

/// The key `svipall serve` uses: `api_key` pinned in `config.toml`, else the generated file.
pub fn configured_key(config: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != "api_key" {
            return None;
        }
        let v = value.trim();
        let v = v.split_once('#').map_or(v, |(v, _)| v).trim();
        let v = v.trim_matches('"').trim();
        (!v.is_empty()).then(|| v.to_string())
    })
}

static SERVED: Mutex<Option<Child>> = Mutex::new(None);

fn ours_running() -> bool {
    let mut served = SERVED.lock().unwrap_or_else(|e| e.into_inner());
    match served.as_mut().map(Child::try_wait) {
        Some(Ok(None)) => true,
        Some(_) => {
            *served = None;
            false
        }
        None => false,
    }
}

/// Reads the port, whether something listens on it, and the key.
pub fn rest_status() -> Rest {
    let home = crate::store::svipall_home();
    let config = std::fs::read_to_string(home.join("config.toml")).unwrap_or_default();
    let port = configured_port(&config).unwrap_or(DEFAULT_REST_PORT);
    let key_path = home.join("api_key");
    let key = configured_key(&config).or_else(|| {
        std::fs::read_to_string(&key_path)
            .ok()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
    });
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    Rest {
        port,
        listening: TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok(),
        key,
        key_path: key_path.display().to_string(),
        ours: ours_running(),
    }
}

/// Starts `svipall serve` in the background, unless something already listens on its port. It
/// keeps running after Desk quits, as a server started in a terminal would.
pub fn start_serve() -> Result<(), String> {
    if rest_status().listening {
        return Ok(());
    }
    let cli = crate::update::find_cli()
        .ok_or_else(|| "svipall not found next to this app or on PATH".to_string())?;
    let child = quiet(Command::new(&cli).arg("serve"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    *SERVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    // The key is written as the server starts: give it a moment to listen.
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(250));
        if rest_status().listening {
            return Ok(());
        }
        if !ours_running() {
            return Err(
                "svipall serve stopped as it started; run it in a terminal to see why".into(),
            );
        }
    }
    Ok(())
}

/// Stops the server Desk started; one started elsewhere is left alone.
pub fn stop_serve() {
    if let Some(mut child) = SERVED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_port_comes_from_the_config_when_set() {
        assert_eq!(configured_port("rest_port = 9000\n"), Some(9000));
        assert_eq!(configured_port("rest_port = 0   # off\n"), None);
        assert_eq!(configured_port("# rest_port = 9000\nother = 1\n"), None);
        assert_eq!(configured_port(""), None);
    }

    #[test]
    fn a_pinned_key_beats_the_file() {
        assert_eq!(
            configured_key("api_key = \"abc\" # pinned\n"),
            Some("abc".into())
        );
        assert_eq!(configured_key("api_key = \"\"\n"), None);
        assert_eq!(configured_key("rest_port = 1\n"), None);
    }

    /// The script Desk hands PowerShell parses, without running it (it would install svipall).
    #[cfg(windows)]
    #[test]
    fn the_installer_script_parses() {
        let cmd = installer_command();
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let script = args.last().unwrap();
        assert!(script.contains("-Version $tag -Yes"), "{script}");
        let check = format!(
            "$e = $null; [void][System.Management.Automation.Language.Parser]::ParseInput(@'\n{script}\n'@, [ref]$null, [ref]$e); if ($e.Count) {{ $e | ForEach-Object {{ $_.Message }}; exit 1 }}"
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &check])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    #[test]
    fn the_address_is_loopback_on_the_port() {
        let r = Rest {
            port: 8788,
            ..Rest::default()
        };
        assert_eq!(r.address(), "http://127.0.0.1:8788/v1/");
    }
}
