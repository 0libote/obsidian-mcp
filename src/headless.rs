use super::{V, field, json};
use std::{
    fs,
    path::Path,
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::Notify,
    time::{sleep, timeout},
};

pub const RETRY_SECONDS: u64 = 30;
static WAKE: Notify = Notify::const_new();
static RUNNING: AtomicBool = AtomicBool::new(false);
static WRITES: AtomicBool = AtomicBool::new(false);
const MODE: &str = "sync-mode";

// Supply credentials through a pipe. Node's in-memory argument array is private to the CLI.
const BOOT: &str = r#"
const cli = require('node:fs').realpathSync('/usr/local/bin/ob');
const args = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
// Commander skips only the executable under node -e.
process.argv = [process.execPath, ...args];
require(cli);
"#;

async fn run(args: &[&str], message: &str) -> Result<Vec<u8>, String> {
    let mut child = Command::new("node")
        .args(["-e", BOOT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    if output.stdout.ends_with(b"2FA code: ") || diagnostic.contains("2FA code") {
        return Err("Obsidian requested a valid two-factor code.".into());
    }
    if !output.status.success() {
        let reason = if diagnostic.contains("unknown command") {
            "Headless command could not start."
        } else if diagnostic.contains("fetch failed") {
            "Could not reach Obsidian. Check server connectivity."
        } else if diagnostic.contains("HTTP Error 429") {
            "Obsidian rate limited this request. Try later."
        } else if diagnostic.contains("EACCES") || diagnostic.contains("EROFS") {
            "Headless cannot write to its data directory."
        } else {
            message
        };
        return Err(reason.to_owned());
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
    run(&args, "Obsidian Headless could not complete sign-in.").await?;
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
    configure(mode).await?;
    fs::write("sync-mode.tmp", mode)
        .and_then(|_| fs::rename("sync-mode.tmp", MODE))
        .map_err(|_| "Cannot save sync mode")?;
    WAKE.notify_one();
    Ok(json!({}))
}
pub fn attachments() -> bool {
    std::env::var("SYNC_ATTACHMENTS").as_deref() == Ok("true")
}

async fn configure(mode: &str) -> Result<(), String> {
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
            if attachments() {
                "image,audio,video,pdf,unsupported"
            } else {
                ""
            },
            "--json",
        ],
        "Could not configure Sync. Synchronization has not started.",
    )
    .await?;
    Ok(())
}

pub fn status() -> String {
    if !configured() {
        return "Not connected".into();
    }
    if !running() {
        return "Sync starting or retrying".into();
    }
    if bidirectional() {
        "Running · bidirectional"
    } else {
        "Running · pull only"
    }
    .into()
}
pub fn running() -> bool {
    RUNNING.load(Ordering::Acquire)
}
pub fn bidirectional() -> bool {
    WRITES.load(Ordering::Acquire)
}

// Classify stderr locally because CLI messages can contain private vault paths and credentials.
async fn diagnostic(mut stderr: tokio::process::ChildStderr) -> &'static str {
    let mut buf = [0; 4096];
    let mut tail = Vec::new();
    while let Ok(n @ 1..) = stderr.read(&mut buf).await {
        tail.extend_from_slice(&buf[..n]);
        tail.drain(..tail.len().saturating_sub(8192));
    }
    let text = String::from_utf8_lossy(&tail).to_ascii_lowercase();
    for code in [
        "another sync instance is already running for this vault",
        "no sync configuration found",
        "encryption key not found",
        "not logged in",
        "enotfound",
        "eai_again",
        "econnreset",
        "econnrefused",
        "etimedout",
        "enetunreach",
        "enospc",
        "eacces",
        "enomem",
        "unauthorized",
        "forbidden",
        "out of memory",
        "certificate has expired",
        "sync failed",
    ] {
        if text.contains(code) {
            return code;
        }
    }
    "no recognized diagnostic"
}
pub fn start() {
    tokio::spawn(async {
        let existing = configured();
        while !configured() {
            WAKE.notified().await
        }
        let Ok(mode) = fs::read_to_string(MODE) else {
            eprintln!("Cannot read Sync mode. Sync disabled.");
            return;
        };
        if !matches!(mode.as_str(), "pull-only" | "bidirectional") {
            eprintln!("Invalid Sync mode. Sync disabled.");
            return;
        }
        if existing {
            while let Err(reason) = configure(&mode).await {
                eprintln!("{reason} Retrying in {RETRY_SECONDS} seconds.");
                sleep(Duration::from_secs(RETRY_SECONDS)).await;
            }
        }
        WRITES.store(mode == "bidirectional", Ordering::Release);
        loop {
            let child = Command::new("ob")
                .args(["sync", "--path", "vault", "--continuous"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn();
            match child {
                Ok(mut child) => {
                    let mut diagnostic = tokio::spawn(diagnostic(child.stderr.take().unwrap()));
                    RUNNING.store(true, Ordering::Release);
                    let result = child.wait().await;
                    RUNNING.store(false, Ordering::Release);
                    let reason = match timeout(Duration::from_secs(1), &mut diagnostic).await {
                        Ok(Ok(reason)) => reason,
                        _ => {
                            diagnostic.abort();
                            "diagnostic unavailable"
                        }
                    };
                    match result {
                        Ok(status) => eprintln!(
                            "Sync stopped ({status}, {reason}). Retrying in {RETRY_SECONDS} seconds."
                        ),
                        Err(err) => eprintln!(
                            "Sync wait failed ({err}). Retrying in {RETRY_SECONDS} seconds."
                        ),
                    }
                }
                Err(err) => {
                    eprintln!("Sync start failed ({err}). Retrying in {RETRY_SECONDS} seconds.")
                }
            }
            sleep(Duration::from_secs(RETRY_SECONDS)).await;
        }
    });
}
