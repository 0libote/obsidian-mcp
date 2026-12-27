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
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(
        "
        DROP TRIGGER IF EXISTS embed_create;
        DROP TRIGGER IF EXISTS embed_edit;
        DROP TRIGGER IF EXISTS embed_delete;
        DROP TABLE IF EXISTS minilm_v1;
        CREATE TABLE IF NOT EXISTS minilm_v2(path TEXT PRIMARY KEY, vector BLOB);
        CREATE INDEX IF NOT EXISTS pending ON minilm_v2(path) WHERE vector IS NULL;
        CREATE TRIGGER embed_create AFTER INSERT ON notes BEGIN
            INSERT OR REPLACE INTO minilm_v2(path) VALUES(new.path);
        END;
        CREATE TRIGGER embed_edit AFTER UPDATE OF hash ON notes WHEN old.hash!=new.hash BEGIN
            UPDATE minilm_v2 SET vector=NULL WHERE path=new.path;
        END;
        CREATE TRIGGER embed_delete AFTER DELETE ON notes BEGIN
            DELETE FROM minilm_v2 WHERE path=old.path;
        END;
        INSERT OR IGNORE INTO minilm_v2(path) SELECT path FROM notes;
    ",
    )?;
    tx.commit()
}

pub fn status(db: &Connection, folder: &str) -> &'static str {
    if !READY.load(Ordering::Acquire) {
        return "lexical";
    }
    let pending = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM minilm_v2 WHERE vector IS NULL
         AND (?1='' OR (path>=?1||'/' AND path<?1||'0')))",
        [folder],
        |r| r.get::<_, bool>(0),
    );
    status_label(true, pending.unwrap_or(true))
}

fn status_label(model_ready: bool, pending: bool) -> &'static str {
    if !model_ready {
        "lexical"
    } else if pending {
        "indexing"
    } else {
        "ready"
    }
}

pub(super) fn diagnostics(db: &Connection, folder: &str) -> Result<(&'static str, Value), String> {
    // The triggers maintain one cache row per note. Count both indexes in one snapshot.
    let counts = |r: &rusqlite::Row<'_>| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
    let (indexed, pending) = if folder.is_empty() {
        db.query_row(
            "SELECT (SELECT count(*) FROM notes),
                    (SELECT count(*) FROM minilm_v2 WHERE vector IS NULL)",
            [],
            counts,
        )
    } else {
        db.query_row(
            "SELECT (SELECT count(*) FROM notes WHERE path>=?1 AND path<?2),
                    (SELECT count(*) FROM minilm_v2 WHERE vector IS NULL AND path>=?1 AND path<?2)",
            [format!("{folder}/"), format!("{folder}0")],
            counts,
        )
    }
    .map_err(|_| "semantic diagnostics unavailable".to_string())?;
    let model_ready = READY.load(Ordering::Acquire);
    Ok((
        status_label(model_ready, pending > 0),
        json!({
            "model_ready": model_ready,
            "indexed_notes": indexed,
            "embedded_notes": indexed - pending,
            "pending_notes": pending,
        }),
    ))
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
    let (left, tail_a) = a.as_chunks::<BYTES>();
    let (right, tail_b) = b.as_chunks::<BYTES>();
    if !tail_a.is_empty() || !tail_b.is_empty() {
        return 0.;
    }
    left.iter()
        .flat_map(|x| {
            right
                .iter()
                .map(move |y| floats(x).zip(floats(y)).map(|(a, b)| a * b).sum::<f32>())
        })
        .fold(0., f32::max)
}

fn sections(text: &str, title: &str) -> Vec<String> {
    use pulldown_cmark::{Event, Tag, TagEnd};

    let mut sections = Vec::new();
    let mut section = String::new();
    let mut line = String::new();
    let mut prose = false;
    let mut link = false;
    let mut skip = false;
    for event in metadata::parser(text) {
        match event {
            Event::Start(Tag::Heading { .. }) => {
                if !section.is_empty() && sections.len() < 3 {
                    sections.push(std::mem::take(&mut section));
                }
                skip = true;
            }
            Event::Start(Tag::MetadataBlock(_)) => skip = true,
            Event::End(TagEnd::Heading(_) | TagEnd::MetadataBlock(_)) => skip = false,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => link = true,
            Event::End(TagEnd::Link | TagEnd::Image) => link = false,
            Event::Text(t) | Event::Code(t) if !skip => {
                prose |= !link && t.contains(char::is_alphanumeric);
                line.push_str(&t);
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::CodeBlock) => {
                if prose {
                    section.push_str(line.trim());
                    section.push('\n');
                }
                line.clear();
                prose = false;
            }
            _ => {}
        }
    }
    if !section.is_empty() {
        sections.push(section);
    }
    if sections.is_empty() {
        sections.push(title.to_owned());
    }
    sections
}

pub(super) fn start(database: PathBuf) {
    let model = std::env::var_os("OBSIDIAN_MODEL_DIR").unwrap_or_else(|| "/app/minilm".into());
    if !Path::new(&model).join("model.onnx").is_file() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<Request>(1);
    REQUESTS.set(tx).unwrap();
    std::thread::spawn(move || {
        let worker = std::env::var_os("OBSIDIAN_EMBED_WORKER")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .map(|p| p.with_file_name("obsidian-embed"))
            });
        let Some(worker) = worker else {
            return;
        };
        let Ok(mut child) = Command::new(worker)
            .arg(model)
            .env_clear()
            .envs(std::env::var_os("ORT_DYLIB_PATH").map(|path| ("ORT_DYLIB_PATH", path)))
            .env("TOKENIZERS_PARALLELISM", "false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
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
                 FROM minilm_v2 v JOIN notes n USING(path)
                 WHERE v.vector IS NULL ORDER BY v.path LIMIT 1",
            )?;
            let mut save = db.prepare(
                "UPDATE minilm_v2 SET vector=?1 WHERE path=?2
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
                    let mut vector = Vec::new();
                    for section in sections(&text, &title) {
                        vector.extend(encode(&section)?);
                        if let Ok((text, reply)) = rx.try_recv() {
                            let _ = reply.send(encode(&text)?);
                        }
                    }
                    // Watcher updates can supersede a job while inference runs.
                    if let Err(err) = save.execute(params![vector, path, hash])
                        && err.sqlite_error_code() != Some(rusqlite::ErrorCode::DatabaseBusy)
                    {
                        return Err(err.into());
                    }
                } else if let Ok((text, reply)) = rx.recv_timeout(Duration::from_millis(250)) {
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
