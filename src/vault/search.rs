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

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

fn historical(path: &str) -> bool {
    words(path).any(|w| {
        matches!(
            w,
            "archive"
                | "archived"
                | "archives"
                | "daily"
                | "eod"
                | "journal"
                | "history"
                | "historical"
                | "yesterday"
                | "last"
        ) || (w.len() == 4 && w.parse::<u32>().is_ok_and(|n| (1900..=2100).contains(&n)))
    })
}

fn title(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

fn contains_literal(text: &str, query: &str) -> bool {
    text.match_indices(query).any(|(i, _)| {
        !text[..i].ends_with(char::is_alphanumeric)
            && !text[i + query.len()..].starts_with(char::is_alphanumeric)
    })
}

fn excerpt(content: &str, terms: &[&str]) -> String {
    let line = content
        .lines()
        .find(|line| {
            let lower = line.to_lowercase();
            terms.iter().any(|t| lower.contains(t))
        })
        .unwrap_or(content);
    line.chars().take(240).collect()
}

fn query_terms(query: &str, related: bool, natural: bool) -> Vec<&str> {
    let common = [
        "how", "do", "we", "to", "what", "the", "is", "a", "are", "i", "for", "of", "and",
    ];
    let filler = [
        "this", "that", "with", "from", "have", "your", "their", "will", "when", "https",
    ];
    let mut terms = Vec::new();
    for word in words(query) {
        if related && (word.len() < 4 || filler.contains(&word)) {
            continue;
        }
        if natural && common.contains(&word) {
            continue;
        }
        if !terms.contains(&word) {
            terms.push(word)
        }
        if terms.len() == 32 {
            break;
        }
    }
    if !related && terms.is_empty() {
        terms.extend(words(query).take(32))
    }
    terms
}

fn matched_terms(terms: &[&str], title: &str, body: &str, fuzzy: bool) -> usize {
    let words = words(title).chain(words(body));
    if !fuzzy && terms.len() > 6 {
        let shortest = terms.iter().map(|t| t.len()).min().unwrap();
        let mut missing: HashSet<_> = terms.iter().copied().collect();
        for word in words {
            if missing.is_empty() {
                break;
            }
            if word.len() >= shortest {
                missing.remove(word);
            }
        }
        return terms.len() - missing.len();
    }

    let mut missing = Vec::with_capacity(terms.len());
    for &term in terms {
        if !missing.contains(&term) {
            missing.push(term);
        }
    }
    for word in words {
        if missing.is_empty() {
            break;
        }
        if fuzzy {
            missing.retain(|t| !close_word(word, t))
        } else if let Some(i) = missing.iter().position(|&t| t == word) {
            missing.swap_remove(i);
        }
    }
    terms.len() - missing.len()
}

fn query(args: &Args) -> Result<(&str, bool), String> {
    let q = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if q.len() > 512 {
        return Err("Query too long".into());
    }
    let embed = !q.is_empty()
        && args.get("fuzzy") != Some(&Value::Bool(true))
        && args.get("exact") != Some(&Value::Bool(true));
    Ok((q, embed))
}

pub fn start_query(scope: &str, args: &Value) -> Option<semantic::PendingQuery> {
    let args = args.as_object()?;
    files::folder_filter(scope, args).ok()?;
    let (q, embed) = query(args).ok()?;
    if !embed {
        return None;
    }
    semantic::submit(q)
}

pub(super) fn search(
    db: &Connection,
    scope: &str,
    args: &Args,
    related: bool,
    query_vector: Option<Vec<u8>>,
) -> Result<Value, String> {
    let folder = files::folder_filter(scope, args)?;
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
        .map(|t| t.trim_start_matches('#').to_lowercase())
        .collect::<Vec<_>>();
    let props = args.get("properties").map(args_object).transpose()?;
    let fuzzy = args.get("fuzzy") == Some(&Value::Bool(true));
    let exact = args.get("exact") == Some(&Value::Bool(true));
    let limit = optional_limit(args, 20, 100);
    let mut status = semantic::status(db, folder);
    let mut source = None;
    let (query, vector) = if related {
        let path = arg_str(args, "path")?;
        validate_note_path(path, scope)?;
        source = Some(path);
        let (text, vector) = db
            .query_row(
                "SELECT substr(content,1,12000),vector
             FROM notes JOIN minilm_v2 USING(path) WHERE path=?",
                [path],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?)),
            )
            .map_err(|_| "Source note unavailable")?;
        if status != "lexical" && vector.is_none() {
            status = "indexing"
        }
        (text, if status == "lexical" { None } else { vector })
    } else {
        let (q, embed) = query(args)?;
        if embed && query_vector.is_none() {
            status = "lexical"
        }
        (q.to_owned(), query_vector)
    };
    let lower = query.to_lowercase();
    let terms = query_terms(&lower, related, !exact && !fuzzy);
    let filter_only = !related
        && query.is_empty()
        && args.get("query").is_none_or(Value::is_string)
        && [
            "folder",
            "tags",
            "tag",
            "properties",
            "modified_after",
            "modified_before",
        ]
        .iter()
        .any(|k| args.contains_key(*k));
    let historical_intent = (!related && historical(&lower))
        || historical(&folder.to_lowercase())
        || args.contains_key("modified_before");
    let code = !related
        && lower.chars().any(|c| c.is_ascii_digit())
        && !lower.contains(char::is_whitespace);
    let fts = terms
        .iter()
        .map(|t| format!("\"{t}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = if vector.is_some() {
        folder_sql!(
            folder,
            "SELECT n.path,v.vector,n.rowid IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?2)
             FROM notes n LEFT JOIN minilm_v2 v ON n.path=v.path",
            "AND n.mtime>=?3 AND n.mtime<?4 ORDER BY n.path"
        )
    } else {
        folder_sql!(
            folder,
            "SELECT n.path,NULL,n.rowid IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?2)
             FROM notes n",
            "AND n.mtime>=?3 AND n.mtime<?4 ORDER BY n.path"
        )
    };
    let mut stmt = db.prepare(sql).map_err(db_err)?;
    let mut rows = stmt
        .query(params![
            folder,
            if fts.is_empty() { "\"\"" } else { &fts },
            args.get("modified_after")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            args.get("modified_before")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX)
        ])
        .map_err(db_err)?;
    let mut fetch = db
        .prepare_cached("SELECT content FROM notes WHERE path=?")
        .map_err(db_err)?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        if terms.is_empty() && !filter_only && !(related && vector.is_some()) {
            break;
        }
        let path: String = row.get(0).map_err(db_err)?;
        if Some(path.as_str()) == source || excluded.iter().any(|p| path.starts_with(p)) {
            continue;
        }
        let title = title(&path);
        let title_hits = terms
            .iter()
            .filter(|t| {
                words(&title).any(|w| w == **t || (!code && t.len() >= 3 && w.starts_with(**t)))
            })
            .count();
        let sim = match (&vector, row.get_ref(1).map_err(db_err)?) {
            (Some(a), rusqlite::types::ValueRef::Blob(b)) => semantic::similarity(a, b),
            _ => 0.,
        };
        if !filter_only
            && !fuzzy
            && !exact
            && title_hits == 0
            && !row.get::<_, bool>(2).map_err(db_err)?
            && sim < 0.30
        {
            continue;
        }
        let content: String = fetch.query_row([&path], |r| r.get(0)).map_err(db_err)?;
        if !tags.iter().all(|t| metadata::has_tag(&content, t))
            || props.is_some_and(|p| !properties_match(&content, p))
        {
            continue;
        }
        let body = content.to_lowercase();
        let literal = !related
            && !lower.is_empty()
            && (contains_literal(&body, &lower) || contains_literal(&title, &lower));
        if (exact || (code && !fuzzy)) && !literal {
            continue;
        }
        let matched = matched_terms(&terms, &title, &body, fuzzy);
        if fuzzy && matched != terms.len() {
            continue;
        }
        if !filter_only && !literal && matched == 0 && title_hits == 0 && sim < 0.30 {
            continue;
        }
        let score = if related {
            sim.max(0.) + matched.min(8) as f32 * 0.04
        } else if filter_only {
            0.
        } else {
            let coverage = matched as f32 / terms.len().max(1) as f32;
            let mut s = sim.max(0.) + coverage * 0.65 + title_hits.min(3) as f32 * 0.8;
            if literal {
                s += 0.65
            }
            if title == lower {
                s += 1.0
            }
            if historical(&path.to_lowercase()) {
                if historical_intent {
                    s += 1.0
                } else if !exact && !code {
                    s *= 0.25
                }
            }
            s
        };
        let position = hits.partition_point(|(s, _, _): &(f32, String, String)| *s >= score);
        if position < limit {
            hits.insert(position, (score, path, excerpt(&content, &terms)));
            hits.truncate(limit);
        }
        if filter_only && hits.len() == limit {
            break;
        }
    }
    let results = hits
        .into_iter()
        .map(|(score, path, snippet)| json!({"path":path,"score":score,"snippet":snippet}))
        .collect::<Vec<_>>();
    let mut response =
        json!({"folder":folder,"semantic_status":status,"count":results.len(),"results":results});
    if let Some(path) = source {
        response["path"] = json!(path)
    } else {
        response["query"] = json!(query)
    }
    Ok(response)
}

pub(super) fn overview(db: &Connection, scope: &str, args: &Args) -> Result<Value, String> {
    let folder = files::folder_filter(scope, args)?;
    let mut folders = std::collections::BTreeMap::new();
    let mut important = Vec::new();
    let mut notes = 0;
    let sql = folder_sql!(folder, "SELECT path,size FROM notes n", "ORDER BY path");
    let mut stmt = db.prepare(sql).map_err(db_err)?;
    let mut rows = stmt.query([folder]).map_err(db_err)?;
    while let Some(row) = rows.next().map_err(db_err)? {
        let path: String = row.get(0).map_err(db_err)?;
        notes += 1;
        let mut parent = Path::new(&path).parent();
        while let Some(p) = parent {
            if p == Path::new(folder) {
                break;
            }
            *folders.entry(p.to_string_lossy().into_owned()).or_insert(0) += 1;
            parent = p.parent();
        }
        if historical(&path.to_lowercase()) {
            continue;
        }
        let hub = words(&title(&path)).any(|w| {
            matches!(
                w,
                "overview" | "home" | "readme" | "index" | "guide" | "moc" | "handbook"
            )
        });
        let size: i64 = row.get(1).map_err(db_err)?;
        important.push((hub, size, path));
        important.sort_by_key(|a| std::cmp::Reverse((a.0, a.1)));
        important.truncate(8);
    }
    let mut stmt = db
        .prepare(
            "SELECT path,kind,observed FROM changes WHERE ?1='' OR (path>=?1||'/' AND path<?1||'0')
         ORDER BY id DESC LIMIT 8",
        )
        .map_err(db_err)?;
    let recent = stmt
        .query_map([folder], |r| {
            Ok(json!({
                "path":r.get::<_,String>(0)?,
                "kind":r.get::<_,String>(1)?,
                "observed":r.get::<_,i64>(2)?
            }))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    let folder_count = folders.len();
    let folders = folders
        .into_iter()
        .take(40)
        .map(|(path, notes)| json!({"path":path,"notes":notes}))
        .collect::<Vec<_>>();
    Ok(json!({
        "folder":folder,"notes":notes,"folder_count":folder_count,
        "folders_with_indexed_notes":folder_count,"folders":folders,
        "important_notes":important.into_iter().map(|(_,_,p)|p).collect::<Vec<_>>(),
        "recent_changes":recent,"semantic_status":semantic::status(db,folder)
    }))
}
