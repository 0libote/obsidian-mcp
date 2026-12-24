use super::*;
use rusqlite::OptionalExtension;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

const BYTES: usize = 384 * 4;
type Request = (String, mpsc::Sender<Vec<u8>>);
static REQUESTS: OnceLock<mpsc::SyncSender<Request>> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);

pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS minilm_v1(path TEXT PRIMARY KEY, vector BLOB);
        CREATE INDEX IF NOT EXISTS pending ON minilm_v1(path) WHERE vector IS NULL;
        CREATE TRIGGER IF NOT EXISTS embed_create AFTER INSERT ON notes BEGIN
            INSERT OR REPLACE INTO minilm_v1(path) VALUES(new.path);
        END;
        CREATE TRIGGER IF NOT EXISTS embed_edit AFTER UPDATE OF hash ON notes WHEN old.hash!=new.hash BEGIN
            UPDATE minilm_v1 SET vector=NULL WHERE path=new.path;
        END;
        CREATE TRIGGER IF NOT EXISTS embed_delete AFTER DELETE ON notes BEGIN
            DELETE FROM minilm_v1 WHERE path=old.path;
        END;
        INSERT OR IGNORE INTO minilm_v1(path) SELECT path FROM notes;
    ")
}

pub fn status(db: &Connection, folder: &str) -> &'static str {
    if !READY.load(Ordering::Acquire) {
        return "lexical";
    }
    let pending = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM minilm_v1 WHERE vector IS NULL
         AND (?1='' OR (path>=?1||'/' AND path<?1||'0')))",
        [folder],
        |r| r.get::<_, bool>(0),
    );
    if pending.unwrap_or(true) {
        "indexing"
    } else {
        "ready"
    }
}

pub struct PendingQuery(mpsc::Receiver<Vec<u8>>);

impl PendingQuery {
    pub fn wait(self) -> Option<Vec<u8>> {
        self.0.recv_timeout(Duration::from_millis(750)).ok()
    }
}

pub(super) fn submit(text: &str) -> Option<PendingQuery> {
    if !READY.load(Ordering::Acquire) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    REQUESTS.get()?.try_send((text.to_owned(), tx)).ok()?;
    Some(PendingQuery(rx))
}

pub(super) fn similarity(a: &[u8], b: &[u8]) -> f32 {
    fn floats(v: &[u8; BYTES]) -> impl Iterator<Item = f32> {
        v.as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes)
    }
    let (Ok(a), Ok(b)) = (a.try_into(), b.try_into()) else {
        return 0.;
    };
    floats(a).zip(floats(b)).map(|(x, y)| x * y).sum()
}

pub(super) fn start(database: PathBuf) {
    let model = std::env::var_os("OBSIDIAN_MODEL_DIR").unwrap_or_else(|| "/app/minilm".into());
    if !Path::new(&model).join("model.onnx").is_file() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<Request>(1);
    REQUESTS.set(tx).unwrap();
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new(
            std::env::var_os("OBSIDIAN_PYTHON").unwrap_or_else(|| "/usr/bin/python3".into()),
        )
        .args(["-I", "-c", include_str!("embed.py")])
        .arg(model)
        .env_clear()
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("TOKENIZERS_PARALLELISM", "false")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn() else {
            eprintln!("Local model unavailable");
            return;
        };
        let mut encode = |text: &str| -> std::io::Result<Vec<u8>> {
            let input = child.stdin.as_mut().unwrap();
            writeln!(input, "{}", json!(text))?;
            let mut bytes = vec![0; BYTES];
            child.stdout.as_mut().unwrap().read_exact(&mut bytes)?;
            Ok(bytes)
        };
        let run = || -> Result<(), Box<dyn std::error::Error>> {
            let db =
                Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            db.busy_timeout(Duration::from_millis(300))?;
            let mut pending = db.prepare(
                "SELECT n.path,n.hash,substr(n.content,1,12000)
                 FROM minilm_v1 v JOIN notes n USING(path)
                 WHERE v.vector IS NULL ORDER BY v.path LIMIT 1",
            )?;
            let mut save = db.prepare(
                "UPDATE minilm_v1 SET vector=?1 WHERE path=?2
                 AND EXISTS(SELECT 1 FROM notes WHERE path=?2 AND hash=?3)",
            )?;
            encode("ready")?;
            READY.store(true, Ordering::Release);
            loop {
                let note = pending
                    .query_row([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .optional()?;
                if let Some((path, hash, text)) = note {
                    let title = Path::new(&path)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let vector = encode(&format!("{title}\n{text}"))?;
                    // Watcher updates can supersede a job while inference runs.
                    if let Err(err) = save.execute(params![vector, path, hash])
                        && err.sqlite_error_code() != Some(rusqlite::ErrorCode::DatabaseBusy)
                    {
                        return Err(err.into());
                    }
                } else if let Ok((text, reply)) = rx.recv_timeout(Duration::from_millis(250)) {
                    let _ = reply.send(encode(&text)?);
                }
                if let Ok((text, reply)) = rx.try_recv() {
                    let _ = reply.send(encode(&text)?);
                }
            }
        };
        let _ = run();
        READY.store(false, Ordering::Release);
        let _ = child.kill();
        let _ = child.wait();
        eprintln!("Local model stopped, using lexical search");
    });
}
