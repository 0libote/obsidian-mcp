use super::{V, field, json};
use std::{
    fs,
    path::Path,
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    process::Command,
    sync::Notify,
    time::{sleep, timeout},
};

static WAKE: Notify = Notify::const_new();
static RUNNING: AtomicBool = AtomicBool::new(false);
static WRITES: AtomicBool = AtomicBool::new(false);
const MODE: &str = "sync-mode";

// Supply credentials through a pipe. Node's in-memory argument array is private to the CLI.
const BOOT: &str = r#"
const cli = require('node:fs').realpathSync('/usr/local/bin/ob');
const args = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
process.argv = [process.execPath, cli, ...args];
require(cli);
"#;

async fn run(args: &[&str], message: &str) -> Result<Vec<u8>, String> {
    let mut child = Command::new("node")
        .args(["-e", BOOT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "Headless client unavailable")?;
    let payload = serde_json::to_vec(args).map_err(|_| "Invalid arguments")?;
    child
        .stdin
        .take()
        .ok_or("No input pipe")?
        .write_all(&payload)
        .await
        .map_err(|_| "Cannot contact Headless")?;
    let output = timeout(Duration::from_secs(45), child.wait_with_output())
        .await
        .map_err(|_| "Obsidian request timed out")?
        .map_err(|_| "Headless failed")?;
    if !output.status.success() || output.stdout.ends_with(b"2FA code: ") {
        return Err(message.to_owned());
    }
    Ok(output.stdout)
}

pub fn configured() -> bool {
    Path::new(MODE).exists()
}

fn require_setup() -> Result<(), String> {
    if configured() {
        return Err(
            "This instance already has a vault. Use a fresh data volume for another vault.".into(),
        );
    }
    Ok(())
}
pub async fn login(input: V) -> Result<V, String> {
    require_setup()?;
    let email = field(&input, "email").trim();
    let password = field(&input, "password");
    let mfa = field(&input, "mfa").trim();
    if email.is_empty() || password.is_empty() {
        return Err("Email and password required".into());
    }
    let mut args = vec!["login", "--email", email, "--password", password];
    if !mfa.is_empty() {
        args.extend(["--mfa", mfa])
    }
    run(
        &args,
        "Sign-in failed. Check credentials and include a current 2FA code if enabled.",
    )
    .await?;
    let bytes = run(
        &["sync-list-remote", "--json"],
        "Could not list remote vaults. Check your Sync subscription.",
    )
    .await?;
    let data: V = serde_json::from_slice(&bytes).map_err(|_| "Invalid vault list")?;
    let vaults = ["vaults", "shared"]
        .iter()
        .flat_map(|k| data[*k].as_array().into_iter().flatten())
        .filter_map(|v| v["name"].as_str())
        .collect::<Vec<_>>();
    Ok(json!({"vaults":vaults}))
}
pub async fn connect(input: V) -> Result<V, String> {
    require_setup()?;
    let name = field(&input, "vault");
    let password = field(&input, "password");
    if name.is_empty() {
        return Err("Choose a vault".into());
    }
    let mut args = vec![
        "sync-setup",
        "--path",
        "vault",
        "--vault",
        name,
        "--device-name",
        "Obsidian MCP",
        "--json",
    ];
    if !password.is_empty() {
        args.extend(["--password", password])
    }
    run(
        &args,
        "Unable to link vault. Check the vault selection and encryption password.",
    )
    .await?;
    let mode = if input["write"] == true {
        "bidirectional"
    } else {
        "pull-only"
    };
    run(
        &[
            "sync-config",
            "--path",
            "vault",
            "--mode",
            mode,
            "--conflict-strategy",
            "conflict",
            "--configs",
            "",
            "--file-types",
            "",
            "--json",
        ],
        "Could not configure Sync. Synchronization has not started.",
    )
    .await?;
    fs::write("sync-mode.tmp", mode)
        .and_then(|_| fs::rename("sync-mode.tmp", MODE))
        .map_err(|_| "Cannot save sync mode")?;
    WAKE.notify_one();
    Ok(json!({}))
}
pub fn status() -> String {
    if !configured() {
        return "Not connected".into();
    }
    if !RUNNING.load(Ordering::Acquire) {
        return "Sync starting or retrying".into();
    }
    if writable() {
        "Running · bidirectional"
    } else {
        "Running · pull only"
    }
    .into()
}
pub fn writable() -> bool {
    RUNNING.load(Ordering::Acquire) && WRITES.load(Ordering::Acquire)
}
pub fn start() {
    tokio::spawn(async {
        while !configured() {
            WAKE.notified().await
        }
        let Ok(mode) = fs::read_to_string(MODE) else {
            return;
        };
        if !matches!(mode.as_str(), "pull-only" | "bidirectional") {
            return;
        }
        WRITES.store(mode == "bidirectional", Ordering::Release);
        loop {
            let child = Command::new("ob")
                .args(["sync", "--path", "vault", "--continuous"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn();
            if let Ok(mut child) = child {
                RUNNING.store(true, Ordering::Release);
                let _ = child.wait().await;
                RUNNING.store(false, Ordering::Release);
            }
            eprintln!("Sync stopped. Retrying in 30 seconds.");
            sleep(Duration::from_secs(30)).await;
        }
    });
}
