use super::*;

fn target_path(
    root: &Path,
    folder: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<(String, PathBuf), String> {
    ensure_root(root)?;
    validate_folder(folder)?;
    let path = match args.get("path") {
        None => folder.to_string(),
        Some(Value::String(value)) => value.clone(),
        Some(_) => return Err("argument `path` must be a string".to_string()),
    };
    validate_folder(&path)?;
    if !folder.is_empty() && path != folder && !path.starts_with(&format!("{folder}/")) {
        return Err("path is outside the allowed folder scope".to_string());
    }
    let full = if path.is_empty() {
        root.to_path_buf()
    } else {
        let rel = normalize_rel(&path)?;
        check_components(root, &rel, false)?;
        root.join(rel)
    };
    let meta = fs::symlink_metadata(&full).map_err(|_| "path does not exist".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("symlinks are not allowed in the vault".to_string());
    }
    if !meta.is_dir() {
        return Err("path is not a directory".to_string());
    }
    let canon_root = fs::canonicalize(root).map_err(rev_err)?;
    let canon_full = fs::canonicalize(&full).map_err(rev_err)?;
    if !canon_full.starts_with(&canon_root) {
        return Err("path escapes the vault".to_string());
    }
    Ok((path, full))
}

fn paginate(mut items: Vec<String>, args: &serde_json::Map<String, Value>) -> Vec<String> {
    items.sort();
    let after = args.get("after").and_then(Value::as_str).unwrap_or("");
    let limit = optional_limit(args, 50, 200);
    items
        .into_iter()
        .filter(|item| item.as_str() > after)
        .take(limit)
        .collect()
}

pub(super) fn browse(
    root: &Path,
    folder: &str,
    name: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let (path, full) = target_path(root, folder, args)?;
    let mut items = Vec::new();
    let (mut folders, mut notes, mut attachments) = (0, 0, 0);
    let depth = if name == "list_folders" {
        1
    } else {
        usize::MAX
    };
    for entry in WalkDir::new(full)
        .min_depth(1)
        .max_depth(depth)
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_symlink()
                && e.file_name().to_str().is_some_and(|s| !s.starts_with('.'))
        })
        .flatten()
    {
        let Some(rel) = relative_string(root, entry.path()) else {
            continue;
        };
        if validate_segments(&rel, "path").is_err() {
            continue;
        }
        if entry.file_type().is_dir() {
            folders += 1;
            if name == "list_folders" {
                items.push(rel)
            }
        } else if entry.file_type().is_file() {
            if path_is_markdown(entry.path()) {
                notes += 1
            } else {
                attachments += 1;
                if name == "list_attachments" {
                    items.push(rel)
                }
            }
        }
    }
    if name == "get_vault_info" {
        return Ok(json!({"path":path,"folders":folders,"notes":notes,"attachments":attachments}));
    }
    let items = paginate(items, args);
    let key = if name == "list_folders" {
        "folders"
    } else {
        "attachments"
    };
    Ok(json!({"path":path,"count":items.len(),(key):items}))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempRoot {
        root: PathBuf,
    }

    impl TempRoot {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("vault-browse-test-{}", unique_suffix()));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn args(value: Value) -> serde_json::Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn list_folders_is_scoped_sorted_and_paginated() {
        let tmp = TempRoot::new();
        for dir in [
            "Work/Beta",
            "Work/Alpha",
            "Work/Alpha/Deep",
            "Work/.hidden",
            "Other",
        ] {
            fs::create_dir_all(tmp.root.join(dir)).unwrap();
        }
        fs::write(tmp.root.join("Work/file.txt"), "x").unwrap();

        let all = browse(&tmp.root, "Work", "list_folders", &args(json!({}))).unwrap();
        let folders: Vec<&str> = all["folders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(folders, vec!["Work/Alpha", "Work/Beta"]);

        let page = browse(
            &tmp.root,
            "Work",
            "list_folders",
            &args(json!({"after": "Work/Alpha", "limit": 1})),
        )
        .unwrap();
        assert_eq!(page["folders"], json!(["Work/Beta"]));
        assert!(
            browse(
                &tmp.root,
                "Work",
                "list_folders",
                &args(json!({"path": "Other"}))
            )
            .is_err()
        );
        assert!(
            browse(
                &tmp.root,
                "Work",
                "list_folders",
                &args(json!({"path": "Work/.hidden"}))
            )
            .is_err()
        );
        assert!(
            browse(
                &tmp.root,
                "Work",
                "list_folders",
                &args(json!({"path": "../Other"}))
            )
            .is_err()
        );
    }

    #[test]
    fn list_attachments_recurses_and_excludes_md_hidden_and_symlinks() {
        let tmp = TempRoot::new();
        fs::create_dir_all(tmp.root.join("Work/Sub")).unwrap();
        fs::create_dir_all(tmp.root.join("Work/.hidden")).unwrap();
        fs::write(tmp.root.join("Work/note.md"), "md").unwrap();
        fs::write(tmp.root.join("Work/a.pdf"), "pdf").unwrap();
        fs::write(tmp.root.join("Work/Sub/b.png"), "png").unwrap();
        fs::write(tmp.root.join("Work/Sub/c.MD"), "md").unwrap();
        fs::write(tmp.root.join("Work/.secret.txt"), "hidden").unwrap();
        fs::write(tmp.root.join("Work/.hidden/d.txt"), "hidden").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = TempRoot::new();
            fs::write(outside.root.join("out.bin"), "out").unwrap();
            symlink(outside.root.join("out.bin"), tmp.root.join("Work/link.bin")).unwrap();
            symlink(&outside.root, tmp.root.join("Work/linkdir")).unwrap();
        }

        let all = browse(&tmp.root, "Work", "list_attachments", &args(json!({}))).unwrap();
        let items: Vec<&str> = all["attachments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(items, vec!["Work/Sub/b.png", "Work/a.pdf"]);

        let page = browse(
            &tmp.root,
            "Work",
            "list_attachments",
            &args(json!({"path": "Work/Sub", "after": "Work/Sub/a", "limit": 1})),
        )
        .unwrap();
        assert_eq!(page["attachments"], json!(["Work/Sub/b.png"]));

        assert!(
            browse(
                &tmp.root,
                "Work",
                "list_attachments",
                &args(json!({"path": "Other"}))
            )
            .is_err()
        );
    }

    #[test]
    fn get_vault_info_counts_within_scope() {
        let tmp = TempRoot::new();
        fs::create_dir_all(tmp.root.join("Work/Sub/Deep")).unwrap();
        fs::create_dir_all(tmp.root.join("Work/.hidden")).unwrap();
        fs::create_dir_all(tmp.root.join("Other")).unwrap();
        fs::write(tmp.root.join("Work/one.md"), "1").unwrap();
        fs::write(tmp.root.join("Work/Sub/two.MD"), "2").unwrap();
        fs::write(tmp.root.join("Work/Sub/pic.png"), "3").unwrap();
        fs::write(tmp.root.join("Work/.hidden/x.txt"), "4").unwrap();
        fs::write(tmp.root.join("Other/three.md"), "5").unwrap();

        let info = browse(&tmp.root, "Work", "get_vault_info", &args(json!({}))).unwrap();
        assert_eq!(info["folders"], 2);
        assert_eq!(info["notes"], 2);
        assert_eq!(info["attachments"], 1);

        let sub = browse(
            &tmp.root,
            "Work",
            "get_vault_info",
            &args(json!({"path": "Work/Sub"})),
        )
        .unwrap();
        assert_eq!(sub["folders"], 1);
        assert_eq!(sub["notes"], 1);
        assert_eq!(sub["attachments"], 1);

        assert!(
            browse(
                &tmp.root,
                "Work",
                "get_vault_info",
                &args(json!({"path": "Other"}))
            )
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_roots_and_components_are_rejected() {
        use std::os::unix::fs::symlink;

        let tmp = TempRoot::new();
        let outside = TempRoot::new();
        fs::create_dir_all(outside.root.join("Real")).unwrap();
        symlink(&outside.root, tmp.root.join("Work")).unwrap();

        assert!(
            browse(
                &tmp.root,
                "",
                "list_folders",
                &args(json!({"path": "Work/Real"}))
            )
            .is_err()
        );
        assert!(
            browse(
                &tmp.root,
                "",
                "list_attachments",
                &args(json!({"path": "Work"}))
            )
            .is_err()
        );

        let linked_root = tmp.root.join("RootLink");
        symlink(&outside.root, &linked_root).unwrap();
        assert!(browse(&linked_root, "", "list_folders", &args(json!({}))).is_err());
        assert!(browse(&linked_root, "", "get_vault_info", &args(json!({}))).is_err());
    }
}
