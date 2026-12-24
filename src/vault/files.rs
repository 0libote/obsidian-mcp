use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

pub(super) fn scoped(path: &str, folder: &str) -> Result<(), String> {
    validate_folder(path)?;
    if !folder.is_empty() && path != folder && !path.starts_with(&format!("{folder}/")) {
        return Err("path is outside the allowed folder scope".into());
    }
    Ok(())
}

pub(super) fn folder_filter<'a>(folder: &'a str, args: &'a Args) -> Result<&'a str, String> {
    let path = if args.contains_key("folder") {
        arg_str(args, "folder")?
    } else {
        folder
    };
    scoped(path, folder)?;
    Ok(path)
}

fn delete_folder(root: &Path, rel: &Path) -> Result<(), String> {
    use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
    use rustix::io::Errno;

    let failure = |error| match error {
        Errno::NOENT => "path does not exist".into(),
        Errno::NOTDIR => "path is not a directory".into(),
        Errno::NOTEMPTY => "folder is not empty".into(),
        _ => rev_err(error),
    };
    // Pin each parent without following links. REMOVEDIR checks emptiness at removal.
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = open(root, flags, Mode::empty()).map_err(failure)?;
    let mut parts = rel.iter();
    let leaf = parts.next_back().ok_or("missing folder name")?;
    for part in parts {
        parent = openat(&parent, part, flags, Mode::empty()).map_err(failure)?;
    }
    unlinkat(parent, leaf, AtFlags::REMOVEDIR).map_err(failure)
}

pub(super) fn file(root: &Path, folder: &str, name: &str, args: &Args) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    validate_segments(path, "path")?;
    scoped(path, folder)?;
    let rel = normalize_rel(path)?;
    if name == "create_folder" {
        ensure_parent_dirs(root, &rel.join("child"))?;
        return Ok(json!({"path":path,"exists":true}));
    }
    if name == "delete_folder" {
        if path == folder {
            return Err("cannot remove the granted folder".into());
        }
        delete_folder(root, &rel)?;
        return Ok(json!({"path":path,"deleted":true}));
    }
    if path == folder || path_is_markdown(&rel) {
        return Err("expected a non-Markdown file inside the granted folder".into());
    }
    let ext = rel
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let base = name == "manage_bases";
    if base != (ext == "base") {
        return Err("use manage_bases for .base files only".into());
    }
    let action = match name {
        "upload_attachment" => "create",
        "read_attachment" => "read",
        _ => arg_str(args, "action")?,
    };
    if action == "read" {
        let full = checked_existing_file(root, &rel)?;
        let size = fs::metadata(&full).map_err(rev_err)?.len();
        if base {
            if size > MAX_NOTE {
                return Err("Base exceeds 8 MiB".into());
            }
            let content = fs::read_to_string(full).map_err(rev_err)?;
            return Ok(
                json!({"path":path,"revision":revision(content.as_bytes()),"content":content}),
            );
        }
        use std::io::{Read, Seek, SeekFrom};
        let offset = args.get("offset").map_or(Ok(0), |v| {
            v.as_u64()
                .filter(|n| *n <= size)
                .ok_or("invalid byte offset")
        })?;
        let length = optional_limit(args, 1024 * 1024, MAX_NOTE as usize);
        let mut file = fs::File::open(full).map_err(rev_err)?;
        file.seek(SeekFrom::Start(offset)).map_err(rev_err)?;
        let mut bytes = Vec::new();
        file.take(length as u64)
            .read_to_end(&mut bytes)
            .map_err(rev_err)?;
        let end = offset + bytes.len() as u64;
        let mime = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "pdf" => "application/pdf",
            "txt" => "text/plain",
            "svg" => "image/svg+xml",
            "mp3" => "audio/mpeg",
            "mp4" => "video/mp4",
            _ => "application/octet-stream",
        };
        return Ok(
            json!({"path":path,"size":size,"mime_type":mime,"offset":offset,"next_offset":(end<size).then_some(end),"data":STANDARD.encode(bytes)}),
        );
    }
    let bytes = if base {
        let content = arg_str(args, "content")?;
        let yaml: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(content).map_err(|_| "invalid Base YAML")?;
        if !yaml.is_mapping() {
            return Err("expected a Base YAML mapping".into());
        }
        if action == "update" {
            let full = checked_existing_file(root, &rel)?;
            if fs::metadata(&full).map_err(rev_err)?.len() > MAX_NOTE
                || revision(&fs::read(full).map_err(rev_err)?) != arg_str(args, "revision")?
            {
                return Err("Base revision mismatch".into());
            }
        } else if action != "create" {
            return Err("unknown Base action".into());
        }
        content.as_bytes().to_vec()
    } else {
        STANDARD
            .decode(arg_str(args, "data")?)
            .map_err(|_| "invalid base64 data")?
    };
    atomic_write(root, &rel, &bytes, action == "create")?;
    Ok(json!({"path":path,"size":bytes.len(),"revision":revision(&bytes)}))
}

pub(super) fn list(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &Args,
) -> Result<Value, String> {
    let folder = folder_filter(folder, args)?;
    check_components(root, Path::new(folder), false)?;
    if !root.join(folder).is_dir() {
        return Err("not a directory".into());
    }
    let kind = args.get("kind").and_then(Value::as_str).unwrap_or("all");
    let depth = if args.get("recursive") == Some(&Value::Bool(false)) {
        1
    } else {
        usize::MAX
    };
    let mut files = Vec::new();
    for e in WalkDir::new(root.join(folder))
        .min_depth(1)
        .max_depth(depth)
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_symlink()
                && e.file_name().to_str().is_some_and(|s| !s.starts_with('.'))
        })
    {
        let e = e.map_err(rev_err)?;
        let Some(path) = relative_string(root, e.path()) else {
            continue;
        };
        if validate_segments(&path, "path").is_err() {
            continue;
        }
        let ty = if e.file_type().is_dir() {
            "folder"
        } else if !e.file_type().is_file() {
            continue;
        } else if path_is_markdown(e.path()) {
            "note"
        } else if path.to_ascii_lowercase().ends_with(".base") {
            "base"
        } else {
            "attachment"
        };
        if kind != "all" && kind != ty {
            continue;
        }
        let meta = fs::symlink_metadata(e.path()).map_err(rev_err)?;
        files.push((path, ty, mtime_nanos(&meta), meta.len()));
    }
    let modified = args.get("sort").is_some_and(|v| v == "mtime");
    files.sort_by(|a, b| {
        if modified {
            b.2.cmp(&a.2).then(a.0.cmp(&b.0))
        } else {
            a.0.cmp(&b.0)
        }
    });
    let start = match args.get("after").and_then(Value::as_str) {
        Some(after) => {
            files
                .iter()
                .position(|f| f.0 == after)
                .ok_or("unknown cursor")?
                + 1
        }
        None => 0,
    };
    let mut page: Vec<_> = files
        .iter()
        .skip(start)
        .take(optional_limit(args, 50, 200))
        .map(|(path, kind, mtime, size)| json!({"path":path,"kind":kind,"mtime":mtime,"size":size}))
        .collect();
    let mut revision = db
        .prepare_cached("SELECT hash FROM notes WHERE path=?1 AND mtime=?2 AND size=?3")
        .map_err(db_err)?;
    for file in &mut page {
        if file["kind"] == "note" {
            use rusqlite::OptionalExtension;
            file["revision"] = json!(
                revision
                    .query_row(
                        params![
                            file["path"].as_str(),
                            file["mtime"].as_i64(),
                            file["size"].as_i64()
                        ],
                        |r| r.get::<_, String>(0)
                    )
                    .optional()
                    .map_err(db_err)?
            );
        }
    }
    Ok(json!({"folder":folder,"count":page.len(),"files":page}))
}
