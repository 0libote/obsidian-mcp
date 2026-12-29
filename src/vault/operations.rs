use super::*;

pub(super) fn batch(root: &Path, folder: &str, args: &Args) -> Result<Value, String> {
    let paths = args
        .get("paths")
        .and_then(Value::as_array)
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or("expected 1–50 paths")?;
    let mut remaining = MAX_NOTE;
    let mut notes = Vec::new();
    for path in paths {
        let mut read = args.clone();
        read.insert("path".into(), path.clone());
        let note = read_note(root, folder, &read)?;
        remaining = remaining
            .checked_sub(note["content"].as_str().unwrap().len() as u64)
            .ok_or("batch exceeds 8 MiB")?;
        notes.push(note);
    }
    Ok(json!({"notes":notes}))
}

pub(super) fn find_tasks(db: &Connection, folder: &str, args: &Args) -> Result<Value, String> {
    let folder = files::folder_filter(folder, args)?;
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let (sql, filter) = if path.is_empty() {
        (
            folder_sql!(
                folder,
                "SELECT path,hash,content FROM notes n",
                "ORDER BY path"
            ),
            folder,
        )
    } else {
        validate_note_path(path, folder)?;
        ("SELECT path,hash,content FROM notes WHERE path=?1", path)
    };
    let mut stmt = db.prepare(sql).map_err(db_err)?;
    let mut rows = stmt.query([filter]).map_err(db_err)?;
    let mut tasks = Vec::new();
    let limit = optional_limit(args, 50, 200);
    let mut skip = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    while let Some(row) = rows.next().map_err(db_err)? {
        let path: String = row.get(0).map_err(db_err)?;
        let rev: String = row.get(1).map_err(db_err)?;
        for mut task in markdown::tasks(&row.get::<_, String>(2).map_err(db_err)?) {
            if args
                .get("completed")
                .is_some_and(|c| *c != task["completed"])
            {
                continue;
            }
            if skip > 0 {
                skip -= 1;
                continue;
            }
            task["path"] = json!(path);
            task["revision"] = json!(rev);
            tasks.push(task);
            if tasks.len() == limit {
                return Ok(json!({"tasks":tasks}));
            }
        }
    }
    Ok(json!({"tasks":tasks}))
}

fn patch(mut text: String, args: &Args) -> Result<String, String> {
    if args.get("operation").is_some_and(|v| v != "replace") {
        return Err("invalid patch operation".into());
    }
    let mut replace = |pair: &Args| -> Result<(), String> {
        let old = arg_str(pair, "old_text")?;
        let new = arg_str(pair, "new_text")?;
        if old.is_empty() || !text.contains(old) || text.find(old) != text.rfind(old) {
            return Err("old_text must match exactly once".into());
        }
        text = text.replacen(old, new, 1);
        if text.len() as u64 > MAX_NOTE {
            return Err("Note exceeds 8 MiB".into());
        }
        Ok(())
    };
    if let Some(list) = args.get("replacements") {
        for pair in list
            .as_array()
            .filter(|a| (1..=100).contains(&a.len()))
            .ok_or("expected 1–100 replacements")?
        {
            replace(args_object(pair)?)?;
        }
    } else {
        replace(args)?
    }
    Ok(text)
}

pub(super) fn modify(
    db: &Connection,
    root: &Path,
    folder: &str,
    name: &str,
    args: &Args,
) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    let (_, current, _) = verify_revision(root, path, folder, arg_str(args, "revision")?)?;
    let next = if name == "patch_note" {
        patch(current, args)?
    } else {
        markdown::transform(&current, name, args)?
    };
    let mut edit = args.clone();
    edit.insert("content".into(), Value::String(next));
    edit_note(db, root, folder, &edit)
}
