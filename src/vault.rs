// Keep the range visible to SQLite so scoped reads can seek into the path index.
macro_rules! folder_sql {
    ($folder:expr, $select:literal, $suffix:literal) => {
        if $folder.is_empty() {
            concat!($select, " WHERE ?1='' ", $suffix)
        } else {
            concat!(
                $select,
                " WHERE n.path>=?1||'/' AND n.path<?1||'0' ",
                $suffix
            )
        }
    };
}

mod batch_write;
mod files;
mod history;
mod markdown;
mod operations;
mod search;
pub use search::start_query;
pub mod semantic;

type Args = serde_json::Map<String, Value>;
mod browse;
mod metadata;
mod move_note;

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rand::RngCore;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

const MAX_NOTE: u64 = 8 * 1024 * 1024;
const VAULT_DIR: &str = "vault";
const TRASH_DIR: &str = ".trash";

fn generated(text: &str) -> bool {
    text.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace())
        .starts_with("<!-- obsidian-mcp:index -->")
}

fn db_err(e: impl std::fmt::Display) -> String {
    format!("vault database error: {e}")
}

fn rev_err(e: impl std::fmt::Display) -> String {
    format!("vault error: {e}")
}

fn revision(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn mtime_nanos(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let rand = rand::rng().next_u64();
    format!("{nanos:x}-{rand:016x}")
}

fn ensure_root(root: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(root) {
        if meta.file_type().is_symlink() {
            return Err("vault root must not be a symlink".to_string());
        }
        if !meta.is_dir() {
            return Err("vault root is not a directory".to_string());
        }
        return Ok(());
    }
    fs::create_dir_all(root).map_err(rev_err)?;
    let meta = fs::symlink_metadata(root).map_err(rev_err)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("vault root is not a safe directory".to_string());
    }
    Ok(())
}

fn validate_segments(value: &str, what: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    if value.contains('\0') || value.contains('\\') {
        return Err(format!("{what} contains invalid characters"));
    }
    if value.starts_with('/') || value.ends_with('/') {
        return Err(format!("{what} must not start or end with a slash"));
    }
    for seg in value.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') {
            return Err(format!("{what} contains a disallowed path segment"));
        }
    }
    Ok(())
}

fn validate_folder(folder: &str) -> Result<(), String> {
    if folder.is_empty() {
        return Ok(());
    }
    validate_segments(folder, "folder")
}

fn validate_note_path(path: &str, folder: &str) -> Result<(), String> {
    validate_segments(path, "path")?;
    if !path.to_ascii_lowercase().ends_with(".md") {
        return Err("only Markdown (.md) files are supported".to_string());
    }
    if !folder.is_empty() && !path.starts_with(&format!("{folder}/")) {
        return Err("path is outside the allowed folder scope".to_string());
    }
    Ok(())
}

fn normalize_rel(path: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for seg in path.split('/') {
        out.push(seg);
    }
    for comp in out.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err("invalid relative path".to_string());
        }
    }
    Ok(out)
}

fn path_is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("md"))
        .unwrap_or(false)
}

fn relative_string(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_str()?.to_string()),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// Verify every component of a vault-relative path has no symlinks and follows
/// the expected directory/file shape. Missing components are allowed only when
/// `allow_missing` is true.
fn check_components(root: &Path, rel: &Path, allow_missing: bool) -> Result<(), String> {
    let mut cur = root.to_path_buf();
    let components: Vec<_> = rel.components().collect();
    for (idx, comp) in components.iter().enumerate() {
        let Component::Normal(name) = comp else {
            return Err("invalid relative path".to_string());
        };
        cur.push(name);
        let is_last = idx + 1 == components.len();
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("symlinks are not allowed in the vault".to_string());
                }
                if !is_last && !meta.is_dir() {
                    return Err("path component is not a directory".to_string());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if allow_missing {
                    return Ok(());
                }
                return Err("path does not exist".to_string());
            }
            Err(e) => return Err(rev_err(e)),
        }
    }
    Ok(())
}

fn checked_existing_file(root: &Path, rel: &Path) -> Result<PathBuf, String> {
    check_components(root, rel, false)?;
    let full = root.join(rel);
    let meta = fs::symlink_metadata(&full).map_err(rev_err)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("path is not a regular file".to_string());
    }
    let canon_root = fs::canonicalize(root).map_err(rev_err)?;
    let canon_full = fs::canonicalize(&full).map_err(rev_err)?;
    if !canon_full.starts_with(&canon_root) {
        return Err("path escapes the vault".to_string());
    }
    Ok(full)
}

fn ensure_parent_dirs(root: &Path, rel: &Path) -> Result<(), String> {
    let parent = rel
        .parent()
        .ok_or_else(|| "path has no parent folder".to_string())?;
    let mut cur = root.to_path_buf();
    for comp in parent.components() {
        let Component::Normal(name) = comp else {
            return Err("invalid relative path".to_string());
        };
        cur.push(name);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("symlinks are not allowed in the vault".to_string());
                }
                if !meta.is_dir() {
                    return Err("path parent is not a directory".to_string());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&cur).map_err(rev_err)?;
            }
            Err(e) => return Err(rev_err(e)),
        }
    }
    Ok(())
}

fn ensure_trash(root: &Path) -> Result<PathBuf, String> {
    let trash = root.join(TRASH_DIR);
    match fs::symlink_metadata(&trash) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err("trash path is not a safe directory".to_string());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&trash).map_err(rev_err)?;
        }
        Err(e) => return Err(rev_err(e)),
    }
    Ok(trash)
}

fn atomic_write(root: &Path, rel: &Path, bytes: &[u8], must_not_exist: bool) -> Result<(), String> {
    if bytes.len() as u64 > MAX_NOTE {
        return Err("Note exceeds 8 MiB".into());
    }
    ensure_parent_dirs(root, rel)?;
    let target = root.join(rel);
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if must_not_exist {
                return Err("note already exists".to_string());
            }
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("target is not a regular file".to_string());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !must_not_exist {
                return Err("note does not exist".to_string());
            }
        }
        Err(e) => return Err(rev_err(e)),
    }

    let parent = target
        .parent()
        .ok_or_else(|| "path has no parent folder".to_string())?;
    let tmp = parent.join(format!(".tmp-{}", unique_suffix()));
    let write_result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(rev_err)?;
        file.write_all(bytes).map_err(rev_err)?;
        file.sync_all().map_err(rev_err)?;
        if must_not_exist {
            fs::hard_link(&tmp, &target).map_err(rev_err)?;
            let _ = fs::remove_file(&tmp);
        } else {
            fs::rename(&tmp, &target).map_err(rev_err)?;
        }
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}

fn scan_markdown_files(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let ft = e.file_type();
            if ft.is_symlink() {
                return false;
            }
            let hidden = e
                .file_name()
                .to_str()
                .map(|n| n.starts_with('.'))
                .unwrap_or(true);
            !hidden
        })
    {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !path_is_markdown(path) {
            continue;
        }
        if let Some(rel) = relative_string(root, path)
            && validate_note_path(&rel, "").is_ok()
        {
            files.push((rel, path.to_path_buf()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn init_schema(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS notes (
            path TEXT PRIMARY KEY NOT NULL,
            content TEXT NOT NULL,
            hash TEXT NOT NULL,
            size INTEGER NOT NULL,
            mtime INTEGER NOT NULL
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
            content, content='notes', content_rowid='rowid',
            tokenize = 'unicode61'
        );
        CREATE TRIGGER IF NOT EXISTS notes_insert AFTER INSERT ON notes BEGIN
            INSERT INTO notes_fts(rowid, content) VALUES(new.rowid, new.content);
        END;
        CREATE TRIGGER IF NOT EXISTS notes_delete AFTER DELETE ON notes BEGIN
            INSERT INTO notes_fts(notes_fts,rowid,content) VALUES('delete',old.rowid,old.content);
        END;
        CREATE TRIGGER IF NOT EXISTS notes_update AFTER UPDATE OF content ON notes BEGIN
            INSERT INTO notes_fts(notes_fts,rowid,content) VALUES('delete',old.rowid,old.content);
            INSERT INTO notes_fts(rowid, content) VALUES(new.rowid, new.content);
        END;",
    )
    .map_err(db_err)
}

fn init_root(db: &Connection, root: &Path) -> Result<(), String> {
    ensure_root(root)?;
    ensure_trash(root)?;
    init_schema(db)?;
    semantic::init(db).map_err(db_err)?;
    history::init(db)
}

pub fn init(db: &Connection) -> Result<(), String> {
    init_root(db, Path::new(VAULT_DIR))
}

const UPSERT_NOTE: &str = "INSERT INTO notes(path, content, hash, size, mtime)
    VALUES(?1, ?2, ?3, ?4, ?5)
    ON CONFLICT(path) DO UPDATE SET
        content = excluded.content,
        hash = excluded.hash,
        size = excluded.size,
        mtime = excluded.mtime";

fn remove_note_row(db: &Connection, path: &str) -> Result<(), String> {
    db.execute("DELETE FROM notes WHERE path = ?1", params![path])
        .map_err(db_err)?;
    Ok(())
}

enum Scan {
    Incremental,
    Startup,
    Rebuild,
}

fn sync_index(db: &Connection, root: &Path, mode: Scan) -> Result<(), String> {
    ensure_root(root)?;
    let files = scan_markdown_files(root)?;

    db.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let result = (|| -> Result<(), String> {
        let existing: HashMap<String, (String, i64, i64)> = {
            let mut stmt = db
                .prepare("SELECT path, hash, size, mtime FROM notes")
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                })
                .map_err(db_err)?;
            let mut map = HashMap::new();
            for row in rows {
                let (path, hash, size, mtime) = row.map_err(db_err)?;
                map.insert(path, (hash, size, mtime));
            }
            map
        };

        let mut seen: HashSet<String> = HashSet::new();
        let mut upsert = None;
        for (rel, full_path) in files {
            let meta = match fs::symlink_metadata(&full_path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_NOTE {
                continue;
            }
            let size = meta.len() as i64;
            let mtime = mtime_nanos(&meta);
            if matches!(mode, Scan::Incremental)
                && let Some((_, old_size, old_mtime)) = existing.get(&rel)
                && *old_size == size
                && *old_mtime == mtime
            {
                seen.insert(rel);
                continue;
            }
            let bytes = match fs::read(&full_path) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let content = String::from_utf8_lossy(&bytes);
            if generated(&content) {
                continue;
            }
            let hash = revision(&bytes);
            seen.insert(rel.clone());
            if let Some((old_hash, old_size, old_mtime)) = existing.get(&rel)
                && old_hash == &hash
            {
                if size == *old_size && mtime == *old_mtime {
                    continue;
                }
                db.execute(
                    "UPDATE notes SET size = ?1, mtime = ?2 WHERE path = ?3",
                    params![size, mtime, rel],
                )
                .map_err(db_err)?;
                continue;
            }

            let stmt = match &mut upsert {
                Some(stmt) => stmt,
                None => upsert.insert(db.prepare(UPSERT_NOTE).map_err(db_err)?),
            };
            stmt.execute(params![rel, content, hash, size, mtime])
                .map_err(db_err)?;
        }

        for old_path in existing.keys() {
            if !seen.contains(old_path) {
                remove_note_row(db, old_path)?;
            }
        }
        if matches!(mode, Scan::Rebuild) {
            db.execute("INSERT INTO notes_fts(notes_fts) VALUES('rebuild')", [])
                .map_err(db_err)?;
        }
        db.execute(
            "INSERT OR REPLACE INTO index_status VALUES(1,unixepoch())",
            [],
        )
        .map_err(db_err)?;
        Ok(())
    })();

    match result {
        Ok(()) => db.execute_batch("COMMIT").map_err(db_err),
        Err(e) => {
            let _ = db.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn reindex_root(db: &Connection, root: &Path) -> Result<(), String> {
    sync_index(db, root, Scan::Rebuild)
}

pub fn reindex(db: &Connection) -> Result<(), String> {
    reindex_root(db, Path::new(VAULT_DIR))
}

pub fn count(db: &Connection) -> usize {
    db.query_row("SELECT COUNT(*) FROM notes", [], |row| row.get::<_, i64>(0))
        .map(|n| n.max(0) as usize)
        .unwrap_or(0)
}

fn args_object(args: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    args.as_object()
        .ok_or_else(|| "tool arguments must be a JSON object".to_string())
}

fn arg_str<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing or invalid string argument `{key}`"))
}

fn optional_limit(obj: &serde_json::Map<String, Value>, default: usize, max: usize) -> usize {
    obj.get("limit")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).clamp(1, max))
        .unwrap_or(default)
}

fn read_existing(
    root: &Path,
    rel_path: &str,
    folder: &str,
) -> Result<(PathBuf, Vec<u8>, String), String> {
    let (full, bytes) = read_note_bytes(root, rel_path, folder)?;
    let rev = revision(&bytes);
    Ok((full, bytes, rev))
}

fn read_note_bytes(
    root: &Path,
    rel_path: &str,
    folder: &str,
) -> Result<(PathBuf, Vec<u8>), String> {
    validate_note_path(rel_path, folder)?;
    let rel = normalize_rel(rel_path)?;
    let full = checked_existing_file(root, &rel)?;
    if fs::metadata(&full).map_err(rev_err)?.len() > MAX_NOTE {
        return Err("Note exceeds 8 MiB".into());
    }
    let bytes = fs::read(&full).map_err(rev_err)?;
    Ok((full, bytes))
}

fn index_written_file(
    db: &Connection,
    root: &Path,
    rel_path: &str,
    content: &str,
) -> Result<(), String> {
    if generated(content) {
        return remove_note_row(db, rel_path);
    }
    let full = root.join(normalize_rel(rel_path)?);
    let meta = fs::metadata(&full).map_err(rev_err)?;
    let bytes = content.as_bytes();
    db.execute(
        UPSERT_NOTE,
        params![
            rel_path,
            content,
            revision(bytes),
            bytes.len() as i64,
            mtime_nanos(&meta)
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

fn list_notes(
    db: &Connection,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let folder = files::folder_filter(folder, args)?;
    let limit = optional_limit(args, 50, 200);
    let after = args.get("after").and_then(Value::as_str).unwrap_or("");
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let sql = if args.get("sort").is_some_and(|s| s == "mtime") {
        "SELECT path,size,mtime,hash FROM notes WHERE path>=?1 AND (?1='' OR path<?3)
        AND (?2='' OR (-mtime,path)>(SELECT -mtime,path FROM notes WHERE path=?2 AND path>=?1 AND (?1='' OR path<?3)))
        ORDER BY mtime DESC,path LIMIT ?4"
    } else {
        "SELECT path,size,mtime,hash FROM notes WHERE path>=?1 AND path>?2 AND (?1='' OR path<?3) ORDER BY path LIMIT ?4"
    };
    let mut stmt = db.prepare_cached(sql).map_err(db_err)?;
    let rows=stmt.query_map(params![prefix,after,format!("{folder}0"),limit as i64],|r|Ok(json!({"path":r.get::<_,String>(0)?,"size":r.get::<_,i64>(1)?,"mtime":r.get::<_,i64>(2)?,"revision":r.get::<_,String>(3)?}))).map_err(db_err)?;
    let notes = rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?;
    Ok(json!({"folder":folder,"count":notes.len(),"notes":notes}))
}

fn read_note(
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    let (full, bytes, rev) = read_existing(root, path, folder)?;
    let content = String::from_utf8(bytes).map_err(|_| "note is not valid UTF-8".to_string())?;
    let meta = fs::metadata(&full).map_err(rev_err)?;
    Ok(json!({
        "path": path,
        "content": markdown::slice(&content,args)?,
        "revision": rev,
        "size": meta.len(),
        "mtime": mtime_nanos(&meta),
    }))
}

fn create_note(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<batch_write::Applied, String> {
    let path = arg_str(args, "path")?;
    validate_note_path(path, folder)?;
    let content = match args.get("content") {
        Some(Value::String(s)) => s.as_str(),
        Some(_) => return Err("argument `content` must be a string".to_string()),
        None => "",
    };
    write_note(db, root, path, content, args, true)
}

fn write_note(
    db: &Connection,
    root: &Path,
    path: &str,
    content: &str,
    args: &Args,
    create: bool,
) -> Result<batch_write::Applied, String> {
    let return_content = match args.get("return_content") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err("return_content must be boolean".into()),
    };
    let rel = normalize_rel(path)?;
    atomic_write(root, &rel, content.as_bytes(), create)?;
    let mut result = json!({"path":path, "revision":revision(content.as_bytes())});
    result[if create { "created" } else { "updated" }] = json!(true);
    if return_content {
        if content.len() <= 64 * 1024 {
            result["content"] = json!(content);
        } else {
            result["content_omitted"] = json!(true);
        }
    }
    Ok(batch_write::Applied {
        receipt: result,
        indexed: index_written_file(db, root, path, content),
    })
}

pub fn revision_diagnostic(db: &Connection, path: &str, expected: &str) -> &'static str {
    if expected.len() != 64
        || !expected
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return "revision_malformed";
    }
    match db.query_row(
        "SELECT EXISTS(SELECT 1 FROM notes WHERE path=?1 AND hash=?2),
                EXISTS(SELECT 1 FROM changes WHERE path=?1 AND (hash=?2 OR previous=?2))",
        params![path, expected],
        |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
    ) {
        Ok((true, _)) => "revision_matches_index",
        Ok((false, true)) => "revision_stale",
        Ok((false, false)) => "revision_unrecognized",
        Err(_) => "revision_mismatch",
    }
}

fn verify_revision(
    root: &Path,
    path: &str,
    folder: &str,
    expected: &str,
) -> Result<(PathBuf, String, String), String> {
    let (full, bytes, rev) = read_existing(root, path, folder)?;
    let content = String::from_utf8(bytes).map_err(|_| "note is not valid UTF-8".to_string())?;
    if rev != expected {
        return Err(format!(
            "revision mismatch: expected {expected}, current revision is {rev}. Read the note again and reconcile changes before retrying."
        ));
    }
    Ok((full, content, rev))
}

fn edit_note(db: &Connection, root: &Path, folder: &str, args: &Args) -> Result<Value, String> {
    replace_note(db, root, folder, args)?.finish()
}

fn replace_note(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<batch_write::Applied, String> {
    let path = arg_str(args, "path")?;
    let content = arg_str(args, "content")?;
    let expected = arg_str(args, "revision")?;
    validate_note_path(path, folder)?;
    let (_full, _current, _rev) = verify_revision(root, path, folder, expected)?;
    write_note(db, root, path, content, args, false)
}

fn append_note(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    let addition = arg_str(args, "content")?;
    let expected = arg_str(args, "revision")?;
    validate_note_path(path, folder)?;
    let (_full, current, _rev) = verify_revision(root, path, folder, expected)?;
    let mut next = current;
    next.push_str(addition);
    let mut result = write_note(db, root, path, &next, args, false)?.finish()?;
    result["appended"] = json!(true);
    Ok(result)
}

fn delete_note(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<batch_write::Applied, String> {
    let path = arg_str(args, "path")?;
    let expected = arg_str(args, "revision")?;
    validate_note_path(path, folder)?;
    let (full, _current, _rev) = verify_revision(root, path, folder, expected)?;
    let trash = ensure_trash(root)?;
    let file_name = full
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "invalid note filename".to_string())?;
    let trash_name = format!("{}-{}", unique_suffix(), file_name);
    let destination = trash.join(&trash_name);
    fs::rename(&full, &destination).map_err(rev_err)?;
    Ok(batch_write::Applied {
        indexed: remove_note_row(db, path),
        receipt: json!({
            "path": path,
            "trashed": format!("{TRASH_DIR}/{trash_name}"),
            "deleted": true,
        }),
    })
}

fn call_root(
    query_vector: Option<Vec<u8>>,
    db: &Connection,
    root: &Path,
    folder: &str,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    ensure_root(root)?;
    validate_folder(folder)?;
    let empty = json!({});
    let obj = args_object(if args.is_null() { &empty } else { args })?;
    match name {
        "list_folders" | "list_attachments" | "get_vault_info" => {
            let mut result = browse::browse(root, folder, name, obj)?;
            if name == "get_vault_info" {
                let path = arg_str(obj, "path").unwrap_or(folder);
                let (status, diagnostics) = semantic::diagnostics(db, path)?;
                result["semantic_status"] = json!(status);
                result["semantic"] = diagnostics;
                result["last_index_scan"] = json!(
                    db.query_row("SELECT max(reconciled) FROM index_status", [], |r| r
                        .get::<_, Option<i64>>(0))
                        .map_err(db_err)?
                );
                result["cursor"] = json!(history::cursor(db, folder)?);
            }
            Ok(result)
        }
        "get_backlinks" | "search_by_tag" => metadata::search(db, folder, name, obj),
        "move_note" => move_note::move_note(db, root, folder, obj),
        "read_attachment" | "upload_attachment" | "create_folder" | "delete_folder"
        | "manage_bases" => files::file(root, folder, name, obj),
        "list_files" => files::list(db, root, folder, obj),
        "get_note_history" => history::history(db, folder, obj),
        "get_recent_changes" => history::recent(db, folder, obj),
        "get_outgoing_links" => metadata::outgoing(root, folder, obj),
        "write_multiple_notes" => batch_write::run(db, root, folder, obj),
        "read_multiple_notes" => operations::batch(root, folder, obj),
        "manage_tasks" if arg_str(obj, "action")? == "find" => {
            operations::find_tasks(db, folder, obj)
        }
        "patch_note" if obj.get("operation").is_some_and(|v| v == "append") => {
            append_note(db, root, folder, obj)
        }
        "patch_note" | "edit_section" | "manage_tasks" | "manage_frontmatter" => {
            operations::modify(db, root, folder, name, obj)
        }
        "get_vault_overview" => search::overview(db, folder, obj),
        "find_related_notes" => search::search(db, folder, obj, true, None),
        "list_notes" | "list" => list_notes(db, folder, obj),
        "read_note" | "read" | "read_file" | "get_note" => read_note(root, folder, obj),
        "search_notes" | "search" | "search_files" => {
            search::search(db, folder, obj, false, query_vector)
        }
        "create_note" | "create" | "create_file" | "write_note" => {
            create_note(db, root, folder, obj)?.finish()
        }
        "edit_note" | "edit" | "update_note" | "write_file" => edit_note(db, root, folder, obj),
        "append_note" | "append" | "append_to_note" => append_note(db, root, folder, obj),
        "delete_note" | "delete" | "remove_note" | "delete_file" => {
            delete_note(db, root, folder, obj)?.finish()
        }
        other => Err(format!("unknown vault tool `{other}`")),
    }
}

pub fn call(
    db: &Connection,
    folder: &str,
    name: &str,
    args: &Value,
    query_vector: Option<Vec<u8>>,
) -> Result<Value, String> {
    call_root(query_vector, db, Path::new(VAULT_DIR), folder, name, args)
}

pub struct ToolSpec {
    pub permission: &'static str,
    pub name: &'static str,
    description: &'static str,
    properties: fn() -> Value,
    required: Option<&'static [&'static str]>,
}

impl ToolSpec {
    pub fn requires_write(&self) -> bool {
        !matches!(self.permission, "read" | "search")
    }

    pub fn definition(&self) -> Value {
        let mut schema = json!({"type":"object","additionalProperties":false});
        schema["properties"] = (self.properties)();
        if let Some(required) = self.required {
            schema["required"] = json!(required);
        }
        let mut tool = json!({"name":self.name,"description":self.description});
        tool["inputSchema"] = schema;
        tool
    }
}

fn current_revision() -> Value {
    json!({"type":"string","description":"Copy the exact revision from the latest read or write for this path. After each write use its returned revision. On conflict re-read and reconcile before retrying."})
}

fn page() -> Value {
    json!({"after":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":200}})
}

fn folder_properties() -> Value {
    let mut properties = page();
    properties["path"] = json!({"type":"string","description":"Vault-relative folder. Defaults to the granted folder."});
    properties
}

pub static TOOLS: &[ToolSpec] = &[
    ToolSpec {
        permission: "read",
        name: "list_files",
        description: "List files and folders recursively by default. Sort by path or newest mtime, passing the last path as after.",
        properties: || json!({"limit":{"type":"integer","minimum":1,"maximum":200},"after":{"type":"string"},"folder":{"type":"string"},"sort":{"type":"string","enum":["path","mtime"]},"kind":{"type":"string","enum":["all","note","folder","attachment","base"]},"recursive":{"type":"boolean"}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "read",
        name: "read_attachment",
        description: "Read base64 bytes of a local attachment. Follow next_offset until null. Default 1 MiB.",
        properties: || json!({"path":{"type":"string"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":8388608}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "create",
        name: "upload_attachment",
        description: "Create a new attachment from standard base64 data, up to 8 MiB decoded.",
        properties: || json!({"path":{"type":"string"},"data":{"type":"string"}}),
        required: Some(&["path", "data"]),
    },
    ToolSpec {
        permission: "create",
        name: "create_folder",
        description: "Ensure a folder and its parents exist.",
        properties: || json!({"path":{"type":"string"}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "read",
        name: "read_multiple_notes",
        description: "Read up to 50 notes (8 MiB total) in input order, each with its revision. A section or line range applies to all notes. One error fails the batch.",
        properties: || json!({"paths":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":50},"section":{"type":"string"},"include_heading":{"type":"boolean"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}}),
        required: Some(&["paths"]),
    },
    ToolSpec {
        permission: "read",
        name: "get_recent_changes",
        description: "Return indexed note events after since. When both paths are visible, move_note pairs created (moved_from) and deleted (moved_to) events with a shared move_id. Pass the returned cursor as since to continue.",
        properties: || json!({"since":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":200}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "read",
        name: "get_note_history",
        description: "List up to 20 prior local versions or retrieve one by revision. Recover using edit_note with the current revision or create_note if deleted.",
        properties: || json!({"path":{"type":"string"},"revision":{"type":"string"}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "read",
        name: "get_outgoing_links",
        description: "List links and embeds. Broken means unresolved within the granted folder.",
        properties: || json!({"path":{"type":"string"}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "edit",
        name: "edit_section",
        description: "Replace the body beneath a unique heading, including nested sections.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"section":{"type":"string"},"content":{"type":"string"}}),
        required: Some(&["path", "revision", "section", "content"]),
    },
    ToolSpec {
        permission: "edit",
        name: "manage_frontmatter",
        description: "Set YAML properties including tags, or remove named keys. Preserves unrelated entries and rejects unsupported YAML layouts.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"set":{"type":"object"},"remove":{"type":"array","items":{"type":"string"}}}),
        required: Some(&["path", "revision"]),
    },
    ToolSpec {
        permission: "read",
        name: "manage_tasks",
        description: "Find checkboxes by folder, path or completed status. Writes need path and revision. Add with text. Complete or update using either line or a unique block_id from find (without ^). Update accepts text and/or completed and preserves the selected ID.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"action":{"type":"string","enum":["find","add","complete","update"]},"folder":{"type":"string"},"line":{"type":"integer","minimum":1},"block_id":{"type":"string","pattern":"^[A-Za-z0-9-]+$"},"text":{"type":"string"},"completed":{"type":"boolean"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":200}}),
        required: Some(&["action"]),
    },
    ToolSpec {
        permission: "read",
        name: "manage_bases",
        description: "Read a .base file, create from YAML content, or update with content and current revision.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"action":{"type":"string","enum":["read","create","update"]},"content":{"type":"string"}}),
        required: Some(&["path", "action"]),
    },
    ToolSpec {
        permission: "read",
        name: "list_folders",
        description: "List immediate child folders.",
        properties: folder_properties,
        required: Some(&[]),
    },
    ToolSpec {
        permission: "read",
        name: "list_attachments",
        description: "List non-Markdown file paths recursively.",
        properties: folder_properties,
        required: Some(&[]),
    },
    ToolSpec {
        permission: "read",
        name: "get_vault_info",
        description: "Count scoped notes, attachments and all visible subfolders, including empty and attachment-only folders. Report semantic index coverage, model readiness and available tools.",
        properties: || json!({"path":{"type":"string","description":"Optional folder within scope."}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "search",
        name: "get_backlinks",
        description: "List notes linking to a vault-relative Markdown path.",
        properties: || {
            let mut p = page();
            p["path"] = json!({"type":"string"});
            p
        },
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "search",
        name: "search_by_tag",
        description: "Find exact inline or frontmatter tags, ignoring case and optional leading #.",
        properties: || {
            let mut p = page();
            p["tag"] = json!({"type":"string"});
            p
        },
        required: Some(&["tag"]),
    },
    ToolSpec {
        permission: "edit",
        name: "patch_note",
        description: "Replace unique literal old_text with new_text or apply ordered replacements atomically. For append use operation=append and content.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"operation":{"type":"string","enum":["replace","append"]},"old_text":{"type":"string"},"new_text":{"type":"string"},"content":{"type":"string"},"replacements":{"type":"array","minItems":1,"maxItems":100,"items":{"type":"object","properties":{"old_text":{"type":"string"},"new_text":{"type":"string"}},"required":["old_text","new_text"],"additionalProperties":false}}}),
        required: Some(&["path", "revision"]),
    },
    ToolSpec {
        permission: "edit",
        name: "move_note",
        description: "Preview affected notes with preview=true or move and update scoped links.",
        properties: || json!({"path":{"type":"string"},"revision":current_revision(),"destination":{"type":"string"},"preview":{"type":"boolean"}}),
        required: Some(&["path", "revision", "destination"]),
    },
    ToolSpec {
        permission: "read",
        name: "get_vault_overview",
        description: "Summarize indexed Markdown, starting notes and recent changes. folders_with_indexed_notes (alias folder_count) counts subfolders with indexed notes at any depth. Use get_vault_info for all visible subfolders.",
        properties: || json!({"folder":{"type":"string"}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "search",
        name: "find_related_notes",
        description: "Find other notes with similar content, even without links. Supply a vault-relative note path.",
        properties: || json!({"path":{"type":"string"},"folder":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":100},"exclude_folders":{"type":"array","items":{"type":"string"}}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "read",
        name: "list_notes",
        description: "List notes under folder. Sort by path or newest mtime, passing the last path as after.",
        properties: || json!({"limit":{"type":"integer","minimum":1,"maximum":200},"after":{"type":"string"},"folder":{"type":"string"},"sort":{"type":"string","enum":["path","mtime"]}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "read",
        name: "read_note",
        description: "Read a note, section body or inclusive 1-based lines. Revision covers the entire note. For multiple paths with the same options, prefer read_multiple_notes.",
        properties: || json!({"path":{"type":"string"},"section":{"type":"string"},"include_heading":{"type":"boolean"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "search",
        name: "search_notes",
        description: "Search titles, text and meaning or filter notes. Use exact for literal codes. All tags and properties must match. Modified range is [after,before) in Unix nanoseconds. Fuzzy allows one edit per word.",
        properties: || json!({"query":{"type":"string"},"folder":{"type":"string"},"exclude_folders":{"type":"array","items":{"type":"string"}},"tags":{"type":"array","items":{"type":"string"}},"tag":{"type":"string"},"properties":{"type":"object"},"modified_after":{"type":"integer","minimum":0},"modified_before":{"type":"integer","minimum":0},"exact":{"type":"boolean"},"fuzzy":{"type":"boolean"},"limit":{"type":"integer","minimum":1,"maximum":100}}),
        required: Some(&[]),
    },
    ToolSpec {
        permission: "edit",
        name: "write_multiple_notes",
        description: "Apply 1–20 distinct Markdown paths in order (8 MiB new and 8 MiB existing content). Create takes optional content, edit requires content and revision, delete requires revision. Validation rejects the whole batch. On runtime error, results lists applied writes, including any with indexed=false. Recheck state before retrying only unapplied items.",
        properties: batch_write::schema,
        required: Some(&["operations"]),
    },
    ToolSpec {
        permission: "create",
        name: "create_note",
        description: "Create a new Markdown note atomically within scope.",
        properties: || {
            json!({
                "path": {
                    "type": "string",
                    "description": "Vault-relative path to a new .md note within scope."
                },
                "content": {
                    "type": "string",
                    "description": "Markdown content of the note."
                }
            })
        },
        required: Some(&["path", "content"]),
    },
    ToolSpec {
        permission: "edit",
        name: "edit_note",
        description: "Replace a note's content if its revision matches.",
        properties: || {
            json!({
                "path": {
                    "type": "string",
                    "description": "Vault-relative path to a .md note within scope."
                },
                "content": {
                    "type": "string",
                    "description": "New Markdown content."
                },
                "revision": current_revision()
            })
        },
        required: Some(&["path", "content", "revision"]),
    },
    ToolSpec {
        permission: "append",
        name: "append_note",
        description: "Append content to a note if its revision matches.",
        properties: || {
            json!({
                "path": {
                    "type": "string",
                    "description": "Vault-relative path to a .md note within scope."
                },
                "content": {
                    "type": "string",
                    "description": "Markdown content to append."
                },
                "revision": current_revision()
            })
        },
        required: Some(&["path", "content", "revision"]),
    },
    ToolSpec {
        permission: "delete",
        name: "delete_folder",
        description: "Permanently remove one empty folder below the granted root by vault-relative path. Hidden entries also prevent removal.",
        properties: || json!({"path":{"type":"string"}}),
        required: Some(&["path"]),
    },
    ToolSpec {
        permission: "delete",
        name: "delete_note",
        description: "Move a note to the vault trash if its revision matches.",
        properties: || {
            json!({
                "path": {
                    "type": "string",
                    "description": "Vault-relative path to a .md note within scope."
                },
                "revision": current_revision()
            })
        },
        required: Some(&["path", "revision"]),
    },
];

pub fn watch(db: Arc<Mutex<Connection>>) {
    use notify::{EventKind, RecursiveMode, Watcher};
    let root = fs::canonicalize(VAULT_DIR).unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(4096);
    let overflow = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = overflow.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if matches!(&event,Ok(e) if matches!(e.kind,EventKind::Access(_))) {
            return;
        }
        if tx.try_send(event).is_err() {
            flag.store(true, std::sync::atomic::Ordering::Release)
        }
    })
    .unwrap();
    watcher.watch(&root, RecursiveMode::Recursive).unwrap();
    sync_index(&db.lock().unwrap(), &root, Scan::Startup).unwrap();
    if let Some(path) = db.lock().unwrap().path() {
        semantic::start(path.into())
    }
    std::thread::spawn(move || {
        let _watcher = watcher;
        loop {
            let first = rx.recv_timeout(Duration::from_secs(600));
            let mut reconcile =
                first.is_err() || overflow.swap(false, std::sync::atomic::Ordering::Acquire);
            std::thread::sleep(Duration::from_millis(80));
            let mut paths = HashSet::new();
            for event in first.into_iter().chain(rx.try_iter().take(4096)) {
                let Ok(event) = event else {
                    reconcile = true;
                    continue;
                };
                if event.need_rescan() {
                    reconcile = true
                }
                for path in event.paths {
                    let Some(rel) = relative_string(&root, &path) else {
                        continue;
                    };
                    if validate_segments(&rel, "path").is_err() {
                        continue;
                    }
                    if path_is_markdown(&path) {
                        paths.insert(rel);
                    } else if path.is_dir() || !path.exists() {
                        reconcile = true;
                    }
                }
            }
            let Ok(db) = db.lock() else { break };
            if reconcile {
                if sync_index(&db, &root, Scan::Incremental).is_err() {
                    eprintln!("Index reconciliation failed")
                }
                continue;
            }
            for path in paths {
                let result = match read_existing(&root, &path, "") {
                    Ok((_, bytes, _)) => {
                        index_written_file(&db, &root, &path, &String::from_utf8_lossy(&bytes))
                    }
                    Err(_) => remove_note_row(&db, &path),
                };
                if result.is_err() {
                    eprintln!("Note indexing failed")
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_root(
        db: &Connection,
        root: &Path,
        folder: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        super::call_root(None, db, root, folder, name, args)
    }

    struct TempVault {
        root: PathBuf,
    }

    impl TempVault {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("vault-test-{}", unique_suffix()));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn failed_move_restores_files_and_index() {
        let (db, tmp) = setup();
        let root = &tmp.root;
        fs::write(root.join("A.md"), "original").unwrap();
        fs::write(root.join("B.md"), "[[A]]").unwrap();
        reindex_root(&db, root).unwrap();
        db.execute_batch(
            "CREATE TRIGGER fail_move BEFORE DELETE ON notes WHEN old.path='A.md'
            BEGIN SELECT raise(ABORT, 'simulated failure'); END;",
        )
        .unwrap();
        let err = call_root(
            &db,
            root,
            "",
            "move_note",
            &json!({"path":"A.md","destination":"C.md","revision":revision(b"original")}),
        )
        .unwrap_err();
        assert!(err.contains("simulated failure"), "{err}");
        assert_eq!(fs::read_to_string(root.join("A.md")).unwrap(), "original");
        assert_eq!(fs::read_to_string(root.join("B.md")).unwrap(), "[[A]]");
        assert!(!root.join("C.md").exists());
        assert_eq!(
            call_root(&db, root, "", "get_backlinks", &json!({"path":"A.md"})).unwrap()["notes"],
            json!(["B.md"])
        );
    }
    fn setup() -> (Connection, TempVault) {
        let tmp = TempVault::new();
        let conn = Connection::open_in_memory().unwrap();
        init_root(&conn, &tmp.root).unwrap();
        (conn, tmp)
    }

    #[test]
    fn metadata_pages_and_short_links_stay_inside_the_literal_folder() {
        let (db, tmp) = setup();
        let folder = "É_%";
        for path in [
            "É_%/A.md",
            "É_%/B.md",
            "É_%/Sub/C.md",
            "É_%0/A.md",
            "É_xy/A.md",
            "é_%/A.md",
        ] {
            db.execute(UPSERT_NOTE, params![path, "[[A]] #tag", "hash", 10, 1])
                .unwrap();
        }
        let search =
            |name, args| call_root(&db, &tmp.root, folder, name, &args).unwrap()["notes"].clone();
        let links = json!({"path":"É_%/A.md"});
        assert_eq!(
            search("get_backlinks", links.clone()),
            json!(["É_%/B.md", "É_%/Sub/C.md"])
        );
        assert_eq!(
            search("search_by_tag", json!({"tag":"tag","after":"É_%/B.md"})),
            json!(["É_%/Sub/C.md"])
        );
        db.execute(UPSERT_NOTE, params!["É_%/Sub/A.md", "", "hash", 0, 1])
            .unwrap();
        assert_eq!(search("get_backlinks", links), json!([]));
    }

    #[test]
    fn scoped_metadata_and_link_preserving_move() {
        let (db, tmp) = setup();
        let root = &tmp.root;
        fs::create_dir(root.join("Work")).unwrap();
        let original =
            "---\r\ntitle: Note\r\ntags:\r\n  - Rust\r\n  - team/docs\r\n---\r\n[other](Other.md)";
        let incoming =
            "[[Note#Heading|alias]] ![[Work/Note]] [see](Note.md#part) `[[Note]]` #rust #rusty";
        fs::write(root.join("Work/Note.md"), original).unwrap();
        fs::write(root.join("Work/Other.md"), incoming).unwrap();
        fs::write(root.join("Private.md"), incoming).unwrap();
        reindex_root(&db, root).unwrap();
        let call = |name, args| call_root(&db, root, "Work", name, &args);
        assert_eq!(
            call("search_by_tag", json!({"tag":"#RuSt"})).unwrap()["count"],
            2
        );
        assert_eq!(
            call("search_by_tag", json!({"tag":"team/docs"})).unwrap()["count"],
            1
        );
        assert_eq!(
            call("get_backlinks", json!({"path":"Work/Note.md"})).unwrap()["notes"],
            json!(["Work/Other.md"])
        );
        let args = json!({"path":"Work/Note.md","revision":revision(original.as_bytes()),"destination":"Work/Sub/New Name.md"});
        for bad in ["Work/Other.md", "Elsewhere.md", "Work/../Bad.md"] {
            let mut bad_args = args.clone();
            bad_args["destination"] = json!(bad);
            assert!(call("move_note", bad_args).is_err());
        }
        let mut stale = args.clone();
        stale["revision"] = json!("old");
        assert!(call("move_note", stale).is_err());
        let result = call("move_note", args).unwrap();
        assert_eq!(result["updated_backlinks"], 1);
        assert!(!root.join("Work/Note.md").exists());
        assert_eq!(
            fs::read_to_string(root.join("Work/Other.md")).unwrap(),
            "[[Work/Sub/New Name#Heading|alias]] ![[Work/Sub/New Name]] [see](Sub/New%20Name.md#part) `[[Note]]` #rust #rusty"
        );
        assert_eq!(
            fs::read_to_string(root.join("Private.md")).unwrap(),
            incoming
        );
        assert!(
            fs::read_to_string(root.join("Work/Sub/New Name.md"))
                .unwrap()
                .ends_with("[other](../Other.md)")
        );
        assert_eq!(
            call("get_backlinks", json!({"path":"Work/Sub/New Name.md"})).unwrap()["count"],
            1
        );
    }

    #[test]
    fn frontmatter_edits_preserve_unrelated_bytes_and_require_current_revision() {
        let (db, tmp) = setup();
        let path = tmp.root.join("A.md");
        let edit = |rev: &str, set: Value| {
            call_root(
                &db,
                &tmp.root,
                "",
                "manage_frontmatter",
                &json!({"path":"A.md", "revision":rev, "set":set, "remove":["old"]}),
            )
        };
        let original = concat!(
            "---  \r\n# Notes\r\ntitle:   '007'  # keep\r\n\r\ntags: [one, two]\r\n",
            "# Next\r\nmeta:\r\n  author: \"Zoë\"\r\nold: true\r\n",
            "summary: |-\r\n  tags: literal\r\n...\r\n# Body\n---\nno final newline"
        );
        fs::write(&path, original).unwrap();
        let rev = revision(original.as_bytes());
        let result = edit(&rev, json!({"tags":["new"]})).unwrap();
        let expected = original
            .replace("tags: [one, two]", "tags:\r\n- new")
            .replace("old: true\r\n", "");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(result["revision"], revision(expected.as_bytes()));
        assert!(edit(&rev, json!({"title":"stale"})).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        for yaml in [
            "{title: a, old: true}",
            "title: a\ntitle: b",
            "title: &a hello\ncopy: *a",
        ] {
            let text = format!("---\n{yaml}\n---\nBody");
            fs::write(&path, &text).unwrap();
            assert!(edit(&revision(text.as_bytes()), json!({"title":"new"})).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn revision_diagnostics_distinguish_index_lag_from_old_and_unknown_revisions() {
        let (db, tmp) = setup();
        let path = "A.md";
        let old = revision(b"old");
        let diagnostic = |rev: &str| revision_diagnostic(&db, path, rev);
        assert_eq!(diagnostic("short"), "revision_malformed");
        fs::write(tmp.root.join(path), "old").unwrap();
        index_written_file(&db, &tmp.root, path, "old").unwrap();
        fs::write(tmp.root.join(path), "new").unwrap();
        assert!(verify_revision(&tmp.root, path, "", &old).is_err());
        assert_eq!(diagnostic(&old), "revision_matches_index");
        let fresh = call_root(
            &db,
            &tmp.root,
            "",
            "read_multiple_notes",
            &json!({"paths":[path]}),
        )
        .unwrap();
        assert_eq!(fresh["notes"][0]["revision"], revision(b"new"));
        index_written_file(&db, &tmp.root, path, "new").unwrap();
        assert_eq!(diagnostic(&old), "revision_stale");
        assert_eq!(
            revision_diagnostic(&db, "B.md", &old),
            "revision_unrecognized"
        );
    }

    #[test]
    fn patch_requires_unique_match_and_current_revision() {
        let (db, tmp) = setup();
        let text = "aaa\n# Title\nbody";
        fs::write(tmp.root.join("A.md"), text).unwrap();
        let patch = |old, rev| {
            call_root(
                &db,
                &tmp.root,
                "",
                "patch_note",
                &json!({"path":"A.md","old_text":old,"new_text":"updated","revision":rev}),
            )
        };
        let rev = revision(text.as_bytes());
        for invalid in ["", "aa", "absent"] {
            assert!(patch(invalid, &rev).is_err());
        }
        patch("body", &rev).unwrap();
        assert!(patch("Title", &rev).is_err());
        assert_eq!(
            fs::read_to_string(tmp.root.join("A.md")).unwrap(),
            "aaa\n# Title\nupdated"
        );
    }

    #[test]
    fn delete_folder_only_removes_empty_descendants() {
        use std::os::unix::fs::symlink;

        let (db, tmp) = setup();
        let root = &tmp.root;
        let remove = |folder: &str, path: &str| {
            call_root(&db, root, folder, "delete_folder", &json!({"path":path}))
        };
        for path in ["Work", "Work2", ".obsidian"] {
            fs::create_dir(root.join(path)).unwrap();
        }
        for path in ["", "/", ".", ".trash", ".obsidian"] {
            assert!(remove("", path).is_err(), "{path}");
        }
        for path in ["Work", "Work/", "Work2", "Work/../Work2", "/Work2"] {
            assert!(remove("Work", path).is_err(), "{path}");
        }
        fs::create_dir_all(root.join("Work/Parent/Child")).unwrap();
        fs::write(root.join("Work/Parent/Child/.hidden"), "keep").unwrap();
        fs::write(root.join("Work/file"), "keep").unwrap();
        symlink("../Work2", root.join("Work/Link")).unwrap();
        fs::create_dir(root.join("Work2/Empty")).unwrap();
        for path in [
            "Work/Parent",
            "Work/Parent/Child",
            "Work/file",
            "Work/Link",
            "Work/Link/Empty",
        ] {
            assert!(remove("Work", path).is_err(), "{path}");
        }
        assert!(root.join("Work2/Empty").is_dir());
        assert!(root.join("Work/Link").is_symlink());
        assert!(root.join("Work/Parent/Child/.hidden").is_file());
        remove("", "Work2/Empty").unwrap();
        assert!(root.join("Work2").is_dir());
        assert!(!root.join("Work2/Empty").exists());
    }

    #[test]
    fn tools_have_permissions_and_schemas() {
        let mut names = HashSet::new();
        for tool in TOOLS {
            assert!(names.insert(tool.name));
            assert!(matches!(
                tool.permission,
                "read" | "search" | "edit" | "append" | "create" | "delete"
            ));
            let def = tool.definition();
            assert!(def.get("name").and_then(Value::as_str).is_some());
            assert!(def.get("description").and_then(Value::as_str).is_some());
            assert!(def.get("inputSchema").is_some());
        }
    }

    #[test]
    fn reindex_search_scope_and_safety() {
        let (conn, tmp) = setup();
        fs::create_dir_all(tmp.root.join("Project/Sub")).unwrap();
        fs::create_dir_all(tmp.root.join("Other")).unwrap();
        fs::write(tmp.root.join("Project/One.md"), "alpha beta").unwrap();
        fs::write(tmp.root.join("Project/Sub/Two.md"), "beta gamma").unwrap();
        fs::write(tmp.root.join("Other/Three.md"), "alpha delta").unwrap();
        fs::write(tmp.root.join("Project/.hidden.md"), "alpha hidden").unwrap();
        fs::write(tmp.root.join("Project/note.txt"), "alpha text").unwrap();

        reindex_root(&conn, &tmp.root).unwrap();
        assert_eq!(count(&conn), 3);

        let res = call_root(
            &conn,
            &tmp.root,
            "Project",
            "search_notes",
            &json!({"query": "beta"}),
        )
        .unwrap();
        let paths: Vec<&str> = res["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&"Project/One.md"));
        assert!(paths.contains(&"Project/Sub/Two.md"));

        let scoped = call_root(&conn, &tmp.root, "Other", "list_notes", &json!({})).unwrap();
        assert_eq!(scoped["notes"].as_array().unwrap().len(), 1);

        // Out-of-scope read and traversal are denied.
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "Other",
                "read_note",
                &json!({"path": "Project/One.md"})
            )
            .is_err()
        );
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "",
                "read_note",
                &json!({"path": "../etc/passwd.md"})
            )
            .is_err()
        );
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "",
                "read_note",
                &json!({"path": "Project/.hidden.md"})
            )
            .is_err()
        );
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "",
                "read_note",
                &json!({"path": "Project/note.txt"})
            )
            .is_err()
        );
        assert!(call_root(&conn, &tmp.root, "/Project", "list_notes", &json!({})).is_err());
    }

    #[test]
    fn batch_rejects_invalid_operations_before_writing() {
        let (db, tmp) = setup();
        let run = |operations: Value| {
            call_root(
                &db,
                &tmp.root,
                "Work",
                "write_multiple_notes",
                &json!({"operations":operations}),
            )
        };
        let create = json!({"action":"create","path":"Work/A.md","content":"a"});
        fs::create_dir(tmp.root.join("Work")).unwrap();
        fs::write(tmp.root.join("Work/B.md"), "b").unwrap();
        for bad in [
            Value::Null,
            create.clone(),
            json!({"action":"create","path":"Work/A.md/nested.md"}),
            json!({"action":"create","path":"Work/B.md"}),
            json!({"action":"create","path":"Other/C.md"}),
            json!({"action":"create","path":"Work/../C.md"}),
            json!({"action":"create","path":"Work/C.txt"}),
            json!({"action":"create","path":"Work/C.md","content":false}),
            json!({"action":"create","path":"Work/C.md","content":"x".repeat(MAX_NOTE as usize)}),
            json!({"action":"edit","path":"Work/B.md","revision":revision(b"b")}),
            json!({"action":"delete","path":"Work/B.md","revision":"old"}),
            json!({"action":"delete","path":"Work/B.md","revision":revision(b"b"),"content":""}),
            json!({"action":"append","path":"Work/B.md"}),
        ] {
            assert!(run(json!([create, bad])).is_err());
            assert!(!tmp.root.join("Work/A.md").exists());
            assert_eq!(fs::read(tmp.root.join("Work/B.md")).unwrap(), b"b");
        }
        assert!(run(json!([])).is_err());
        let mut ops: Vec<_> = (0..21)
            .map(|i| json!({"action":"create","path":format!("Work/{i}.md")}))
            .collect();
        assert!(run(json!(ops)).is_err());
        ops.pop();
        assert_eq!(
            run(json!(ops)).unwrap()["results"]
                .as_array()
                .unwrap()
                .len(),
            20
        );
    }

    #[test]
    fn batch_reports_disk_changes_even_when_indexing_fails() {
        let (db, tmp) = setup();
        db.execute_batch(
            "CREATE TRIGGER fail_index BEFORE INSERT ON notes WHEN new.path='B.md'
            BEGIN SELECT RAISE(FAIL, 'forced'); END;",
        )
        .unwrap();
        let ops = ["A.md", "B.md", "C.md"].map(|path| json!({"action":"create","path":path}));
        let result = call_root(
            &db,
            &tmp.root,
            "",
            "write_multiple_notes",
            &json!({"operations":ops}),
        )
        .unwrap();
        assert_eq!(result["failed_index"], 1);
        assert!(result["error"].as_str().unwrap().contains("forced"));
        assert_eq!(result["results"].as_array().unwrap().len(), 2);
        assert_eq!(result["results"][0]["indexed"], true);
        assert_eq!(result["results"][1]["indexed"], false);
        assert!(tmp.root.join("B.md").exists());
        assert!(!tmp.root.join("C.md").exists());
    }

    #[test]
    fn write_content_is_bounded_and_matches_the_written_revision() {
        let (db, tmp) = setup();
        let call = |name, args| call_root(&db, &tmp.root, "Work", name, &args);
        let path = "Work/A.md";
        let text = "é".repeat(32 * 1024);
        let created = call(
            "create_note",
            json!({"path":path,"content":text,"return_content":true}),
        )
        .unwrap();
        assert_eq!(created["content"], text);
        assert_eq!(created["revision"], revision(text.as_bytes()));

        let mut args = json!({"path":path,"revision":created["revision"],"content":"!","return_content":"true"});
        assert_eq!(
            call("append_note", args.clone()).unwrap_err(),
            "return_content must be boolean"
        );
        args["return_content"] = json!(true);
        let appended = call("append_note", args.clone()).unwrap();
        assert!(appended.get("content").is_none());
        assert_eq!(appended["content_omitted"], true);
        assert_eq!(
            appended["revision"],
            revision(format!("{text}!").as_bytes())
        );
        assert!(
            call("append_note", args.clone())
                .unwrap_err()
                .starts_with("revision mismatch")
        );
        args["path"] = json!("Other/A.md");
        assert_eq!(
            call("edit_note", args).unwrap_err(),
            "path is outside the allowed folder scope"
        );
    }

    #[test]
    fn revision_guarded_writes_and_trash() {
        let (conn, tmp) = setup();

        let created = call_root(
            &conn,
            &tmp.root,
            "Work",
            "create_note",
            &json!({"path": "Work/Note.md", "content": "hello"}),
        )
        .unwrap();
        let rev1 = created["revision"].as_str().unwrap().to_string();
        assert_eq!(count(&conn), 1);

        // Duplicate creation is rejected.
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "Work",
                "create_note",
                &json!({"path": "Work/Note.md", "content": "again"})
            )
            .is_err()
        );

        // Stale revision rejected.
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "Work",
                "edit_note",
                &json!({"path": "Work/Note.md", "content": "bad", "revision": "wrong"})
            )
            .is_err()
        );

        let edited = call_root(
            &conn,
            &tmp.root,
            "Work",
            "edit_note",
            &json!({"path": "Work/Note.md", "content": "hello world", "revision": rev1}),
        )
        .unwrap();
        let rev2 = edited["revision"].as_str().unwrap().to_string();

        let appended = call_root(
            &conn,
            &tmp.root,
            "Work",
            "append_note",
            &json!({"path": "Work/Note.md", "content": "!", "revision": rev2}),
        )
        .unwrap();
        let rev3 = appended["revision"].as_str().unwrap().to_string();

        let read = call_root(
            &conn,
            &tmp.root,
            "Work",
            "read_note",
            &json!({"path": "Work/Note.md"}),
        )
        .unwrap();
        assert_eq!(read["content"], "hello world!");
        assert_eq!(read["revision"], rev3);

        // Index updated immediately and searchable.
        let found = call_root(
            &conn,
            &tmp.root,
            "Work",
            "search_notes",
            &json!({"query": "world"}),
        )
        .unwrap();
        assert_eq!(found["results"].as_array().unwrap().len(), 1);

        // Delete is revision guarded and moves to trash.
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "Work",
                "delete_note",
                &json!({"path": "Work/Note.md", "revision": rev2})
            )
            .is_err()
        );
        let deleted = call_root(
            &conn,
            &tmp.root,
            "Work",
            "delete_note",
            &json!({"path": "Work/Note.md", "revision": rev3}),
        )
        .unwrap();
        let trashed = deleted["trashed"].as_str().unwrap();
        assert!(trashed.starts_with(".trash/"));
        assert!(!tmp.root.join("Work/Note.md").exists());
        assert!(tmp.root.join(trashed).exists());
        assert_eq!(count(&conn), 0);
    }

    #[test]
    fn writes_invalidate_vectors_and_marked_notes_leave_the_index() {
        let (db, tmp) = setup();
        let path = "Work/Handbook.md";
        let call = |name, args| call_root(&db, &tmp.root, "Work", name, &args).unwrap();
        let created = call("create_note", json!({"path":path,"content":"original"}));
        db.execute("UPDATE minilm_v2 SET vector=zeroblob(1536)", [])
            .unwrap();
        db.execute_batch("ALTER TABLE minilm_v2 RENAME TO minilm_v1")
            .unwrap();
        semantic::init(&db).unwrap();
        let pending = || {
            db.query_row(
                "SELECT vector IS NULL FROM minilm_v2 WHERE path=?",
                [path],
                |r| r.get::<_, bool>(0),
            )
            .unwrap()
        };
        assert!(pending());
        db.execute("UPDATE minilm_v2 SET vector=zeroblob(3072)", [])
            .unwrap();
        semantic::init(&db).unwrap();
        sync_index(&db, &tmp.root, Scan::Startup).unwrap();
        assert!(!pending());
        let changed = call(
            "edit_note",
            json!({"path":path,"revision":created["revision"],"content":"changed"}),
        );
        assert!(pending());
        let marked = "\u{feff}  <!-- obsidian-mcp:index -->\nchanged";
        call(
            "edit_note",
            json!({"path":path,"revision":changed["revision"],"content":marked}),
        );
        assert_eq!(count(&db), 0);
        assert_eq!(
            db.query_row("SELECT count(*) FROM minilm_v2", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(call("search_notes", json!({"query":"changed"}))["count"], 0);
        assert_eq!(fs::read_to_string(tmp.root.join(path)).unwrap(), marked);
    }

    #[test]
    fn move_details_require_both_paths_and_an_explicit_move() {
        let (db, tmp) = setup();
        let root = &tmp.root;
        let from = "Work/A.md";
        let to = "Work2/B.md";
        fs::create_dir(root.join("Work")).unwrap();
        fs::write(root.join(from), "same").unwrap();
        reindex_root(&db, root).unwrap();
        let recent = |folder, since| {
            call_root(
                &db,
                root,
                folder,
                "get_recent_changes",
                &json!({"since":since}),
            )
            .unwrap()
        };
        let before = history::cursor(&db, "").unwrap();
        let args = json!({"path":from,"destination":to,"revision":revision(b"same")});
        db.execute_batch("CREATE TRIGGER fail_move BEFORE DELETE ON notes BEGIN SELECT RAISE(ABORT,'failed'); END;").unwrap();
        assert!(call_root(&db, root, "", "move_note", &args).is_err());
        assert_eq!(recent("", before)["changes"], json!([]));
        db.execute_batch("DROP TRIGGER fail_move").unwrap();
        call_root(&db, root, "", "move_note", &args).unwrap();
        let moved = recent("", before);
        assert_eq!(moved["changes"][0]["moved_from"], from);
        assert_eq!(moved["changes"][1]["moved_to"], to);
        let unpaired = |event: &Value| {
            ["move_id", "moved_from", "moved_to"]
                .iter()
                .all(|field| event.get(field).is_none())
        };
        for (folder, path) in [("Work", from), ("Work2", to)] {
            let page = recent(folder, before);
            let events = page["changes"].as_array().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0]["path"], path);
            assert!(unpaired(&events[0]));
        }

        fs::rename(root.join(to), root.join(from)).unwrap();
        sync_index(&db, root, Scan::Incremental).unwrap();
        let synced = recent("", moved["cursor"].as_i64().unwrap());
        let events = synced["changes"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(unpaired));

        // Move back before the watcher sees the external rename.
        fs::rename(root.join(from), root.join(to)).unwrap();
        let back = json!({"path":to,"destination":from,"revision":revision(b"same")});
        call_root(&db, root, "", "move_note", &back).unwrap();
        let page = recent("", synced["cursor"].as_i64().unwrap());
        let events = page["changes"].as_array().unwrap();
        assert_eq!(events.len(), 4);
        assert!(events[..2].iter().all(unpaired));
        assert_eq!(events[2]["moved_from"], to);
        assert_eq!(events[3]["moved_to"], from);
    }

    #[test]
    fn incremental_sync_handles_changes_and_deletions() {
        let (conn, tmp) = setup();
        fs::write(tmp.root.join("A.md"), "first").unwrap();
        reindex_root(&conn, &tmp.root).unwrap();
        assert_eq!(count(&conn), 1);

        fs::write(tmp.root.join("A.md"), "second version").unwrap();
        fs::write(tmp.root.join("B.md"), "new note").unwrap();
        sync_index(&conn, &tmp.root, Scan::Incremental).unwrap();
        assert_eq!(count(&conn), 2);

        let read = call_root(&conn, &tmp.root, "", "read_note", &json!({"path": "A.md"})).unwrap();
        assert_eq!(read["content"], "second version");

        fs::remove_file(tmp.root.join("B.md")).unwrap();
        reindex_root(&conn, &tmp.root).unwrap();
        assert_eq!(count(&conn), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_denied_and_not_indexed() {
        use std::os::unix::fs::symlink;

        let (conn, tmp) = setup();
        let outside = TempVault::new();
        fs::write(outside.root.join("secret.md"), "secret alpha").unwrap();
        fs::write(tmp.root.join("Inside.md"), "inside alpha").unwrap();
        symlink(outside.root.join("secret.md"), tmp.root.join("Link.md")).unwrap();
        symlink(&outside.root, tmp.root.join("LinkedDir")).unwrap();

        reindex_root(&conn, &tmp.root).unwrap();
        assert_eq!(count(&conn), 1);
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "",
                "read_note",
                &json!({"path": "Link.md"})
            )
            .is_err()
        );
        assert!(
            call_root(&conn, &tmp.root, "", "list_notes", &json!({})).unwrap()["notes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|n| n["path"] != "Link.md")
        );
        assert!(
            call_root(
                &conn,
                &tmp.root,
                "",
                "create_note",
                &json!({"path": "LinkedDir/New.md", "content": "x"})
            )
            .is_err()
        );
    }
    #[test]
    fn filtered_search_limits_after_scope_metadata_and_time_filters() {
        let (db, tmp) = setup();
        for path in ["Work/Ignore/A.md", "Work/Project/B.md", "Other/B.md"] {
            let content = "---\ntags: [team]\npublished: true\n---\n#work\nsaffron";
            call_root(
                &db,
                &tmp.root,
                "",
                "create_note",
                &json!({"path":path,"content":content}),
            )
            .unwrap();
        }
        let call = |name, args: Value| call_root(&db, &tmp.root, "Work", name, &args);
        let list = call(
            "list_notes",
            json!({"folder":"Work/Project","sort":"mtime"}),
        )
        .unwrap();
        let mtime = list["notes"][0]["mtime"].as_i64().unwrap();
        let mut filter = json!({"query":"saffron","tags":["#Team","work"],"properties":{"published":true},"exclude_folders":["Work/Ignore"],"limit":1,"modified_after":mtime});
        let hit = call("search_notes", filter.clone()).unwrap();
        assert_eq!(hit["results"][0]["path"], "Work/Project/B.md");
        filter["query"] = json!("safron");
        assert_eq!(call("search_notes", filter.clone()).unwrap()["count"], 0);
        filter["fuzzy"] = json!(true);
        assert_eq!(call("search_notes", filter.clone()).unwrap()["count"], 1);
        filter["modified_before"] = json!(mtime);
        assert_eq!(call("search_notes", filter).unwrap()["count"], 0);
        assert_eq!(
            call("search_notes", json!({"tag":"#team"})).unwrap()["count"],
            2
        );
        assert!(call("search_notes", json!({"folder":"Other"})).is_err());
        assert!(call("list_files", json!({"folder":"Other"})).is_err());
        let page = call("list_files", json!({"sort":"mtime","limit":1})).unwrap();
        let next = call(
            "list_files",
            json!({"sort":"mtime","after":page["files"][0]["path"]}),
        )
        .unwrap();
        assert_eq!(next["count"], 3);
        assert_eq!(
            call("list_files", json!({"kind":"note","folder":"Work/Project"})).unwrap()["files"][0]
                ["revision"],
            list["notes"][0]["revision"]
        );
    }

    #[test]
    fn local_history_is_scoped_bounded_and_stable_through_reindex() {
        let (db, tmp) = setup();
        let path = "Work/Log.md";
        let call = |name, args: Value| call_root(&db, &tmp.root, "Work", name, &args).unwrap();
        let mut note = call("create_note", json!({"path":path,"content":"0"}));
        let cursor = call("get_vault_info", json!({}))["cursor"].clone();
        fs::write(tmp.root.join("Else.md"), "outside").unwrap();
        reindex_root(&db, &tmp.root).unwrap();
        assert_eq!(
            call("get_recent_changes", json!({"since":cursor}))["changes"],
            json!([])
        );
        for i in 1..=21 {
            note = call(
                "edit_note",
                json!({"path":path,"content":i.to_string(),"revision":note["revision"]}),
            );
        }
        let page = call("get_recent_changes", json!({"since":cursor,"limit":2}));
        assert_eq!(page["has_more"], true);
        assert_eq!(page["changes"][1]["revision"], revision(b"2"));
        call(
            "delete_note",
            json!({"path":path,"revision":note["revision"]}),
        );
        let last = call("get_recent_changes", json!({"since":page["cursor"]}));
        assert_eq!(last["changes"][19]["kind"], "deleted");
        let prior = call("get_note_history", json!({"path":path}));
        assert_eq!(prior["versions"].as_array().unwrap().len(), 20);
        let saved = call(
            "get_note_history",
            json!({"path":path,"revision":note["revision"]}),
        );
        assert_eq!(saved["content"], "21");
        call(
            "create_note",
            json!({"path":path,"content":saved["content"]}),
        );
        assert_eq!(call("read_note", json!({"path":path}))["content"], "21");
        assert!(
            call_root(
                &db,
                &tmp.root,
                "Else",
                "get_note_history",
                &json!({"path":path})
            )
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn new_file_tools_deny_symlink_traversal() {
        let (db, tmp) = setup();
        fs::create_dir_all(tmp.root.join("Work")).unwrap();
        fs::create_dir_all(tmp.root.join("Private")).unwrap();
        fs::write(tmp.root.join("Private/file.pdf"), "private").unwrap();
        std::os::unix::fs::symlink("../Private", tmp.root.join("Work/Link")).unwrap();
        for (name, args) in [
            ("read_attachment", json!({"path":"Work/Link/file.pdf"})),
            (
                "upload_attachment",
                json!({"path":"Work/Link/new.pdf","data":"YQ=="}),
            ),
            (
                "manage_bases",
                json!({"path":"Work/Link/new.base","action":"create","content":"views: []"}),
            ),
            ("list_files", json!({"folder":"Work/Link"})),
            ("create_folder", json!({"path":"Work/Link/sub"})),
        ] {
            assert!(
                call_root(&db, &tmp.root, "Work", name, &args).is_err(),
                "{name}"
            );
        }
    }
}
