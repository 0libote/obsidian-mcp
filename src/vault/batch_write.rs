use super::*;

const LIMIT: usize = 20;
pub(super) struct Applied {
    pub receipt: Value,
    pub indexed: Result<(), String>,
}

impl Applied {
    pub fn finish(self) -> Result<Value, String> {
        self.indexed.map(|()| self.receipt)
    }
}

pub(super) fn schema() -> Value {
    json!({"operations":{"type":"array","minItems":1,"maxItems":LIMIT,"items":{
        "type":"object","additionalProperties":false,"required":["action","path"],
        "properties":{
            "action":{"type":"string","enum":["create","edit","delete"]},
            "path":{"type":"string"},"revision":current_revision(),"content":{"type":"string"}
        }
    }}})
}

fn validate(root: &Path, folder: &str, operations: &[Value]) -> Result<(), String> {
    let mut paths = Vec::new();
    let (mut incoming, mut existing) = (0, 0);
    for operation in operations {
        let args = args_object(operation)?;
        let action = arg_str(args, "action")?;
        let path = arg_str(args, "path")?;
        validate_note_path(path, folder)?;
        let rel = normalize_rel(path)?;
        if paths
            .iter()
            .any(|other: &PathBuf| rel.starts_with(other) || other.starts_with(&rel))
        {
            return Err("duplicate or conflicting note paths".into());
        }
        if args
            .keys()
            .any(|k| !matches!(k.as_str(), "action" | "path" | "content" | "revision"))
            || !matches!(action, "create" | "edit" | "delete")
            || (action == "create" && args.contains_key("revision"))
            || (action == "delete" && args.contains_key("content"))
        {
            return Err("invalid note operation".into());
        }
        if action == "edit" || args.contains_key("content") {
            incoming += arg_str(args, "content")?.len() as u64;
            if incoming > MAX_NOTE {
                return Err("batch exceeds 8 MiB".into());
            }
        }
        if action == "create" {
            check_components(root, &rel, true)?;
            if root.join(&rel).try_exists().map_err(rev_err)? {
                return Err("note already exists".into());
            }
        } else {
            let (_, content, _) = verify_revision(root, path, folder, arg_str(args, "revision")?)?;
            existing += content.len() as u64;
            if existing > MAX_NOTE {
                return Err("batch exceeds 8 MiB".into());
            }
        }
        paths.push(rel);
    }
    Ok(())
}

pub(super) fn run(
    db: &Connection,
    root: &Path,
    folder: &str,
    args: &Args,
) -> Result<Value, String> {
    let operations = args
        .get("operations")
        .and_then(Value::as_array)
        .filter(|ops| args.len() == 1 && (1..=LIMIT).contains(&ops.len()))
        .ok_or_else(|| format!("expected 1–{LIMIT} operations"))?;
    validate(root, folder, operations)?;
    let mut results = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        let args = operation.as_object().unwrap();
        let write = match operation["action"].as_str() {
            Some("create") => create_note(db, root, folder, args),
            Some("edit") => replace_note(db, root, folder, args),
            Some("delete") => delete_note(db, root, folder, args),
            _ => unreachable!(),
        };
        let error = match write {
            Ok(Applied {
                mut receipt,
                indexed,
            }) => {
                receipt["indexed"] = json!(indexed.is_ok());
                results.push(receipt);
                indexed.err()
            }
            Err(error) => Some(error),
        };
        if let Some(error) = error {
            return Ok(json!({"error":error,"failed_index":index,"results":results}));
        }
    }
    Ok(json!({"results":results}))
}
