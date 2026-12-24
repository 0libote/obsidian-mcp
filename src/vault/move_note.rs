use super::*;

pub(super) fn move_note(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    let dest = arg_str(args, "destination")?;
    validate_note_path(dest, folder)?;
    if dest.contains(['#', '|', '[', ']', '^', ':', '?']) {
        return Err("destination contains unsupported link characters".into());
    }
    let (full, content, rev) = verify_revision(root, path, folder, arg_str(args, "revision")?)?;
    let dest_rel = normalize_rel(dest)?;
    check_components(root, &dest_rel, true)?;
    if dest.starts_with(&format!("{path}/")) {
        return Err("destination is inside source".into());
    }
    let files = scan_markdown_files(&root.join(folder))?;
    let unique = files
        .iter()
        .filter(|(_, p)| p.file_name() == full.file_name())
        .count()
        == 1;
    let links = metadata::Links { path, unique };
    if root.join(&dest_rel).try_exists().map_err(rev_err)? {
        return Err("destination already exists".into());
    }
    let preview = args
        .get("preview")
        .map(|v| v.as_bool().ok_or("preview must be boolean"))
        .transpose()?
        .unwrap_or(false);
    let mut affected = preview.then(Vec::new);
    let moved = links
        .rewrite_tracking(path, &content, dest, affected.as_mut())
        .unwrap_or_else(|| content.clone());
    let mut changes = Vec::new();
    for (_, file) in files {
        if file == full || fs::metadata(&file).map_err(rev_err)?.len() > MAX_NOTE {
            continue;
        }
        let rel = relative_string(root, &file).ok_or("invalid note path")?;
        let (_, bytes) = read_note_bytes(root, &rel, folder)?;
        let Ok(old) = String::from_utf8(bytes) else {
            continue;
        };
        if let Some(next) = links.rewrite_tracking(&rel, &old, dest, affected.as_mut()) {
            changes.push((rel, old, next));
        }
    }
    if let Some(links) = affected {
        return Ok(
            json!({"preview":true,"links":links,"path":path,"destination":dest,"outgoing_changed":moved!=content,"affected_notes":changes.iter().map(|c|&c.0).collect::<Vec<_>>()}),
        );
    }
    let tx = db.unchecked_transaction().map_err(db_err)?;
    // The watcher may not have indexed the source or a previous destination deletion yet.
    if !tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM notes WHERE path=?1 AND hash=?2)",
            params![path, rev],
            |row| row.get::<_, bool>(0),
        )
        .map_err(db_err)?
    {
        index_written_file(&tx, root, path, &content)?;
    }
    remove_note_row(&tx, dest)?;
    let before = history::cursor(&tx, "")?;
    atomic_write(root, &dest_rel, moved.as_bytes(), true)?;
    let mut written = 0;
    let result = (|| {
        index_written_file(&tx, root, dest, &moved)?;
        for (rel, old, next) in &changes {
            verify_revision(root, rel, folder, &revision(old.as_bytes()))?;
            atomic_write(root, Path::new(rel), next.as_bytes(), false)?;
            written += 1;
            index_written_file(&tx, root, rel, next)?;
        }
        verify_revision(root, path, folder, &rev)?;
        remove_note_row(&tx, path)?;
        history::link_move(&tx, before, path, dest)?;
        fs::remove_file(full).map_err(rev_err)
    })();
    if let Err(err) = result {
        let mut failed = false;
        for (rel, old, next) in &changes[..written] {
            failed |= verify_revision(root, rel, folder, &revision(next.as_bytes()))
                .and_then(|_| atomic_write(root, Path::new(rel), old.as_bytes(), false))
                .is_err();
        }
        failed |= verify_revision(root, dest, folder, &revision(moved.as_bytes()))
            .and_then(|(p, _, _)| fs::remove_file(p).map_err(rev_err))
            .is_err();
        return Err(if failed {
            format!("{err}. Rollback incomplete, inspect the vault")
        } else {
            err
        });
    }
    tx.commit().map_err(db_err)?;
    Ok(json!({"path":dest,"revision":revision(moved.as_bytes()),"updated_backlinks":written}))
}
