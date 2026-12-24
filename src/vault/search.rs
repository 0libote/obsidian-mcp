use super::*;

fn close_word(a: &str, b: &str) -> bool {
    let mut left = a.chars();
    let mut right = b.chars();
    loop {
        let (before_left, before_right) = (left.as_str(), right.as_str());
        let (l, r) = (left.next(), right.next());
        if l != r {
            return left.as_str() == right.as_str()
                || left.as_str() == before_right
                || right.as_str() == before_left;
        }
        if l.is_none() {
            return true;
        }
    }
}
fn properties_match(content: &str, props: &Args) -> bool {
    let Ok(Some((block, _))) = markdown::frontmatter(content) else {
        return false;
    };
    serde_yaml_ng::from_str::<Value>(block)
        .is_ok_and(|v| props.iter().all(|(key, value)| v.get(key) == Some(value)))
}
fn strings<'a>(args: &'a Args, key: &str) -> Result<Vec<&'a str>, String> {
    let Some(v) = args.get(key) else {
        return Ok(vec![]);
    };
    v.as_array()
        .ok_or("expected array")?
        .iter()
        .map(|v| v.as_str().ok_or_else(|| "expected string".into()))
        .collect()
}
pub(super) fn search(db: &Connection, folder: &str, args: &Args) -> Result<Value, String> {
    let folder = files::folder_filter(folder, args)?;
    let query = args.get("query").and_then(Value::as_str).unwrap_or("");
    if query.len() > 512 {
        return Err("Query too long".into());
    }
    let excluded = strings(args, "exclude_folders")?
        .into_iter()
        .map(|s| {
            validate_segments(s, "excluded folder")?;
            Ok(format!("{s}/"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut tags = strings(args, "tags")?;
    if args.contains_key("tag") {
        tags.push(arg_str(args, "tag")?)
    }
    let tags = tags
        .iter()
        .map(|tag| tag.trim_start_matches('#').to_lowercase())
        .collect::<Vec<_>>();
    let props = args.get("properties").map(args_object).transpose()?;
    let fuzzy = args.get("fuzzy").is_some_and(|v| v == true);
    let fts = build_fts_query(query);
    let terms = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    if fts.is_empty()
        && (args.contains_key("query")
            || ![
                "folder",
                "tags",
                "tag",
                "properties",
                "modified_after",
                "modified_before",
            ]
            .iter()
            .any(|k| args.contains_key(*k)))
    {
        return Ok(json!({"query":query,"results":[],"count":0}));
    }
    let ranked = !fuzzy && !fts.is_empty();
    let need_content = fuzzy || !tags.is_empty() || props.is_some();
    let limit = optional_limit(args, 20, 100);
    let (select, order) = if ranked {
        (
            "SELECT n.path,snippet(notes_fts,0,'[',']','...',16),bm25(notes_fts),{content} FROM notes_fts JOIN notes n ON n.rowid=notes_fts.rowid WHERE notes_fts MATCH ?1",
            "bm25(notes_fts),n.path",
        )
    } else {
        (
            "SELECT n.path,substr(n.content,1,200),0.0,{content} FROM notes n WHERE ?1 IS NOT NULL",
            "n.path",
        )
    };
    let select = select.replace("{content}", if need_content { "n.content" } else { "NULL" });
    let sql = format!(
        "{select} AND (?2='' OR (n.path>=?2||'/' AND n.path<?2||'0')) AND n.mtime>=?3 AND n.mtime<?4 ORDER BY {order} LIMIT ?5"
    );
    let mut stmt = db.prepare(&sql).map_err(db_err)?;
    let mut rows = stmt
        .query(params![
            fts,
            folder,
            args.get("modified_after")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            args.get("modified_before")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX),
            if need_content || !excluded.is_empty() {
                -1
            } else {
                limit as i64
            }
        ])
        .map_err(db_err)?;
    let mut results = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        let path: String = row.get(0).map_err(db_err)?;
        if excluded.iter().any(|p| path.starts_with(p)) {
            continue;
        }
        if need_content {
            let content: String = row.get(3).map_err(db_err)?;
            if !tags.iter().all(|t| metadata::has_tag(&content, t))
                || props.is_some_and(|p| !properties_match(&content, p))
            {
                continue;
            }
            if fuzzy {
                let lower = content.to_lowercase();
                let words = lower
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .filter(|w| !w.is_empty());
                if !terms
                    .iter()
                    .all(|t| words.clone().any(|w| close_word(w, t)))
                {
                    continue;
                }
            }
        }
        results.push(json!({"path":path,"snippet":row.get::<_,String>(1).map_err(db_err)?,"score":row.get::<_,f64>(2).map_err(db_err)?}));
        if results.len() == limit {
            break;
        }
    }
    Ok(json!({"query":query,"folder":folder,"count":results.len(),"results":results}))
}
