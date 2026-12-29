use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

fn parse(content: &str) -> Parser<'_> {
    Parser::new_ext(
        content,
        Options::ENABLE_YAML_STYLE_METADATA_BLOCKS | Options::ENABLE_TASKLISTS,
    )
}

fn newline(content: &str) -> &'static str {
    if content
        .split_once('\n')
        .is_some_and(|(line, _)| line.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

fn positive(args: &Args, key: &str) -> Result<Option<usize>, String> {
    args.get(key)
        .map(|n| {
            n.as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("expected positive integer {key}"))
        })
        .transpose()
}

fn title(raw: &str) -> String {
    raw.trim_start()
        .trim_start_matches('#')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn section(content: &str, args: &Args, include: bool) -> Result<Range<usize>, String> {
    let wanted = title(arg_str(args, "section")?);
    if wanted.is_empty() {
        return Err("empty heading".into());
    }
    let mut found = None;
    let mut end = content.len();
    for (event, range) in parse(content).into_offset_iter() {
        let Event::Start(Tag::Heading { level, .. }) = event else {
            continue;
        };
        if let Some((_, parent)) = found
            && level <= parent
            && end == content.len()
        {
            end = range.start
        }
        let raw = content[range.clone()].lines().next().unwrap_or("").trim();
        let stripped = raw.trim_end_matches('#');
        if title(if stripped.ends_with(char::is_whitespace) {
            stripped
        } else {
            raw
        }) == wanted
        {
            if found.is_some() {
                return Err("ambiguous heading".into());
            }
            found = Some((if include { range.start } else { range.end }, level));
        }
    }
    let (start, _) = found.ok_or("section not found")?;
    Ok(start..end)
}

pub(super) fn slice(content: &str, args: &Args) -> Result<String, String> {
    let start = positive(args, "start_line")?;
    let end = positive(args, "end_line")?;
    if args.contains_key("section") {
        if start.is_some() || end.is_some() {
            return Err("choose a section or line range".into());
        }
        let range = section(
            content,
            args,
            args.get("include_heading").is_some_and(|v| v == true),
        )?;
        return Ok(content[range].to_owned());
    }
    if start.is_none() && end.is_none() {
        return Ok(content.to_owned());
    }
    let first = start.unwrap_or(1);
    let last = end.unwrap_or_else(|| content.lines().count());
    if first > last || last > content.lines().count() {
        return Err("invalid line range".into());
    }
    Ok(content
        .split_inclusive('\n')
        .skip(first - 1)
        .take(last - first + 1)
        .collect())
}

fn edit_section(content: &str, args: &Args) -> Result<String, String> {
    let range = section(content, args, false)?;
    let nl = newline(content);
    let mut body = arg_str(args, "content")?
        .replace("\r\n", "\n")
        .replace('\n', nl);
    if !body.is_empty() {
        if !content[..range.start].ends_with('\n') {
            body.insert_str(0, nl)
        }
        if (range.end < content.len() || content.ends_with('\n')) && !body.ends_with('\n') {
            body.push_str(nl)
        }
    }
    Ok(format!(
        "{}{}{}",
        &content[..range.start],
        body,
        &content[range.end..]
    ))
}

pub(super) fn frontmatter(content: &str) -> Result<Option<(&str, &str)>, String> {
    let mut lines = content.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return Ok(None);
    };
    if first.trim_end() != "---" {
        return Ok(None);
    }
    let mut end = first.len();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return Ok(Some((
                &content[first.len()..end],
                &content[end + line.len()..],
            )));
        }
        end += line.len();
    }
    Err("unterminated YAML frontmatter".into())
}

fn edit_yaml(
    yaml: &str,
    original: &serde_yaml_ng::Mapping,
    updated: &serde_yaml_ng::Mapping,
    nl: &str,
) -> Result<String, String> {
    use serde_yaml_ng::Mapping;

    const UNSUPPORTED: &str = "cannot safely edit this YAML frontmatter layout";
    let render = |map: &Mapping| {
        serde_yaml_ng::to_string(map)
            .map(|text| text.replace('\n', nl))
            .map_err(rev_err)
    };
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut offset = 0;
    for line in yaml.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        // YAML allows sequence items at the same indentation as their parent key.
        if line.starts_with([' ', '\t'])
            || line.trim_end() == "-"
            || line.starts_with("- ")
            || line.starts_with("-\t")
        {
            ranges.last_mut().ok_or(UNSUPPORTED)?.end = offset;
        } else {
            ranges.push(start..offset);
        }
    }

    let mut result = String::new();
    let mut cursor = 0;
    if original.is_empty()
        && let [range] = ranges.as_slice()
        && yaml[range.clone()].trim() == "{}"
    {
        result.push_str(&yaml[..range.start]);
        cursor = range.end;
        ranges.clear();
    }
    if ranges.len() != original.len() {
        return Err(UNSUPPORTED.into());
    }
    for ((key, value), range) in original.iter().zip(ranges) {
        let next = updated.get(key);
        if next == Some(value) {
            continue;
        }
        let entry = &yaml[range.clone()];
        let parsed: Mapping = serde_yaml_ng::from_str(entry).map_err(|_| UNSUPPORTED)?;
        if entry.starts_with('{') || parsed.len() != 1 || parsed.get(key) != Some(value) {
            return Err(UNSUPPORTED.into());
        }
        result.push_str(&yaml[cursor..range.start]);
        if let Some(next) = next {
            result.push_str(&render(&Mapping::from_iter([(key.clone(), next.clone())]))?);
        }
        cursor = range.end;
    }
    result.push_str(&yaml[cursor..]);
    let added = updated
        .iter()
        .filter(|(key, _)| !original.contains_key(*key))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Mapping>();
    if !added.is_empty() || updated.is_empty() {
        result.push_str(&render(&added)?);
    }
    if serde_yaml_ng::from_str::<Mapping>(&result).as_ref().ok() != Some(updated) {
        return Err(UNSUPPORTED.into());
    }
    Ok(result)
}

fn manage_frontmatter(content: &str, args: &Args) -> Result<String, String> {
    let set = args.get("set").map(args_object).transpose()?;
    let remove = args
        .get("remove")
        .map(|v| v.as_array().ok_or("expected keys to remove"))
        .transpose()?;
    if set.is_none() && remove.is_none_or(Vec::is_empty) {
        return Err("provide set or remove".into());
    }
    let header = frontmatter(content)?;
    let (yaml, body) = header.unwrap_or(("", content));
    let original: serde_yaml_ng::Mapping = if yaml
        .lines()
        .all(|line| line.trim().is_empty() || line.trim_start().starts_with('#'))
    {
        Default::default()
    } else {
        serde_yaml_ng::from_str(yaml).map_err(|_| "expected a YAML mapping")?
    };
    let mut map = original.clone();
    for key in remove.into_iter().flatten() {
        map.remove(key.as_str().ok_or("expected string key")?);
    }
    for (key, v) in set.into_iter().flatten() {
        map.insert(
            key.as_str().into(),
            serde_yaml_ng::to_value(v).map_err(rev_err)?,
        );
    }
    let nl = newline(content);
    if map == original {
        return Ok(content.to_owned());
    }
    let edited = edit_yaml(yaml, &original, &map, nl)?;
    if header.is_none() {
        return Ok(format!("---{nl}{edited}---{nl}{body}"));
    }
    let start = content.find('\n').unwrap() + 1;
    Ok(format!(
        "{}{}{}",
        &content[..start],
        edited,
        &content[start + yaml.len()..]
    ))
}

fn markers(content: &str) -> impl Iterator<Item = (usize, usize, bool)> + '_ {
    let mut line = 1;
    let mut last = 0;
    parse(content)
        .into_offset_iter()
        .filter_map(move |(event, range)| {
            let Event::TaskListMarker(done) = event else {
                return None;
            };
            line += content[last..range.start]
                .bytes()
                .filter(|b| *b == b'\n')
                .count();
            last = range.start;
            Some((line, last, done))
        })
}

fn block_id(line: &str) -> Option<&str> {
    let id = line.split_whitespace().next_back()?.strip_prefix('^')?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(id)
}

fn block_lines(content: &str) -> HashMap<&str, Option<usize>> {
    let mut lines = HashMap::new();
    // Count even non-task lines so a duplicate never becomes unique through filtering.
    if content.contains('^') {
        for (index, line) in content.lines().enumerate() {
            if let Some(id) = block_id(line) {
                lines
                    .entry(id)
                    .and_modify(|line| *line = None)
                    .or_insert(Some(index + 1));
            }
        }
    }
    lines
}

pub(super) fn tasks(content: &str) -> Vec<Value> {
    // pulldown-cmark consumes one byte between the brackets, including tabs.
    if !content
        .match_indices('[')
        .any(|(i, _)| content.as_bytes().get(i + 2) == Some(&b']'))
    {
        return Vec::new();
    }
    // A task's block ID can only be duplicated if the note has a second caret.
    let ids = content.matches('^').nth(1).map(|_| block_lines(content));
    markers(content)
        .map(|(line, pos, completed)| {
            let text = content[pos + 3..].lines().next().unwrap_or("").trim();
            let mut task = json!({"line":line,"text":text,"completed":completed});
            if let Some(id) = block_id(text)
                && ids
                    .as_ref()
                    .is_none_or(|ids| ids.get(id) == Some(&Some(line)))
            {
                task["block_id"] = json!(id);
            }
            task
        })
        .collect()
}

fn manage_tasks(content: &str, args: &Args) -> Result<String, String> {
    let action = arg_str(args, "action")?;
    let text = args
        .get("text")
        .map(|v| {
            v.as_str()
                .filter(|s| !s.contains(['\r', '\n']))
                .ok_or("expected a single line")
        })
        .transpose()?;
    let done = args
        .get("completed")
        .map(|v| v.as_bool().ok_or("expected completed boolean"))
        .transpose()?;
    let line = positive(args, "line")?;
    let id = args
        .get("block_id")
        .map(|v| v.as_str().ok_or("expected block_id string"))
        .transpose()?;
    if id.is_some() && (line.is_some() || action == "add") {
        return Err("use block_id only for complete or update without line".into());
    }
    let mut out = content.to_owned();
    if action == "add" {
        let text = text.ok_or("missing task text")?;
        let mark = if done.unwrap_or(false) { "x" } else { " " };
        let nl = newline(content);
        let pos = if let Some(n) = line {
            if n > content.lines().count() + 1 {
                return Err("invalid line".into());
            }
            content
                .split_inclusive('\n')
                .take(n - 1)
                .map(str::len)
                .sum()
        } else {
            content.len()
        };
        let before = if pos > 0 && !content[..pos].ends_with('\n') {
            nl
        } else {
            ""
        };
        let after = if pos < content.len() || content.ends_with('\n') {
            nl
        } else {
            ""
        };
        out.insert_str(pos, &format!("{before}- [{mark}] {text}{after}"));
        return Ok(out);
    }
    let line = match id {
        Some(id) => block_lines(content)
            .get(id)
            .copied()
            .flatten()
            .ok_or("missing or duplicate block_id")?,
        None => line.ok_or("missing task line or block_id")?,
    };
    let (_, pos, current) = markers(content)
        .find(|(n, _, _)| *n == line)
        .ok_or("no task at line")?;
    let completed = match action {
        "complete" => true,
        "update" if done.is_some() || text.is_some() => done.unwrap_or(current),
        _ => return Err("expected complete or update with text or completed".into()),
    };
    out.replace_range(pos + 1..pos + 2, if completed { "x" } else { " " });
    if action == "update"
        && let Some(text) = text
    {
        let len = content[pos + 3..].lines().next().unwrap_or("").len();
        let mut replacement = format!(" {text}");
        if let Some(id) = id {
            match block_id(text) {
                Some(other) if other != id => return Err("cannot change block_id".into()),
                Some(_) => (),
                None => replacement.push_str(&format!(" ^{id}")),
            }
        }
        out.replace_range(pos + 3..pos + 3 + len, &replacement);
    }
    Ok(out)
}

pub(super) fn transform(content: &str, name: &str, args: &Args) -> Result<String, String> {
    match name {
        "manage_tasks" => manage_tasks(content, args),
        "edit_section" => edit_section(content, args),
        "manage_frontmatter" => manage_frontmatter(content, args),
        _ => Err("unknown operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> serde_json::Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn slice_by_lines_and_crlf() {
        let content = "# Title\r\nfirst\r\nsecond\r\nthird";
        assert_eq!(
            slice(content, &args(json!({"start_line": 2, "end_line": 3}))).unwrap(),
            "first\r\nsecond\r\n"
        );
        assert_eq!(
            slice(content, &args(json!({"start_line": 4}))).unwrap(),
            "third"
        );
        assert!(slice(content, &args(json!({"start_line": 0, "end_line": 2}))).is_err());
        assert!(slice(content, &args(json!({"start_line": 2, "end_line": 9}))).is_err());
        assert!(slice(content, &args(json!({"start_line": 3, "end_line": 2}))).is_err());
    }

    #[test]
    fn slice_by_heading_respects_levels_fences_and_frontmatter() {
        let content = concat!(
            "---\n",
            "title: Doc\n",
            "---\n",
            "# Root\n",
            "intro\n",
            "## Child\n",
            "child body\n",
            "```md\n",
            "# Not a heading\n",
            "## Also not\n",
            "```\n",
            "## Sibling\n",
            "sibling body\n",
            "# Next\n",
            "end\n",
        );
        assert_eq!(
            slice(content, &args(json!({"section": "Root"}))).unwrap(),
            "intro\n## Child\nchild body\n```md\n# Not a heading\n## Also not\n```\n## Sibling\nsibling body\n"
        );
        assert_eq!(
            slice(
                content,
                &args(json!({"section": "child", "include_heading": true}))
            )
            .unwrap(),
            "## Child\nchild body\n```md\n# Not a heading\n## Also not\n```\n"
        );
        assert_eq!(
            slice(content, &args(json!({"section": "Sibling"}))).unwrap(),
            "sibling body\n"
        );
        assert!(slice(content, &args(json!({"section": "Not a heading"}))).is_err());
        assert!(slice(content, &args(json!({"section": "Root", "start_line": 1}))).is_err());
        assert_eq!(slice(content, &args(json!({}))).unwrap(), content);
    }

    #[test]
    fn edit_section_replaces_body_and_preserves_crlf() {
        let content = "# Title\r\nold\r\n## Keep\r\nkeep\r\n# Other\r\nend\r\n";
        let updated = transform(
            content,
            "edit_section",
            &args(json!({"section": "Title", "content": "new\n\nmore"})),
        )
        .unwrap();
        assert_eq!(updated, "# Title\r\nnew\r\n\r\nmore\r\n# Other\r\nend\r\n");

        let nested_source =
            "# A\r\nold\r\n## B\r\nold body\r\n### C\r\nc\r\n## D\r\nd\r\n# E\r\ne\r\n";
        let nested = transform(
            nested_source,
            "edit_section",
            &args(json!({"section": "B", "content": "changed"})),
        )
        .unwrap();
        assert_eq!(
            nested,
            "# A\r\nold\r\n## B\r\nchanged\r\n## D\r\nd\r\n# E\r\ne\r\n"
        );

        let cleared = transform(
            &updated,
            "edit_section",
            &args(json!({"section": "Other", "content": ""})),
        )
        .unwrap();
        assert_eq!(cleared, "# Title\r\nnew\r\n\r\nmore\r\n# Other\r\n");

        let no_newline = transform(
            "# H\nold\n# Next\nbody",
            "edit_section",
            &args(json!({"section": "H", "content": "fresh"})),
        )
        .unwrap();
        assert_eq!(no_newline, "# H\nfresh\n# Next\nbody");
        assert!(
            transform(
                "# H\nold\n",
                "edit_section",
                &args(json!({"section": "Nope", "content": "x"}))
            )
            .is_err()
        );
    }

    #[test]
    fn frontmatter_edits_block_sequences_and_preserves_no_ops() {
        let note =
            "---\n# Intro\n'project name':  \"Demo\"\n\ntags:\n  - old\n  - older\n\n# End\n---";
        let edit = |content, change| manage_frontmatter(content, &args(change)).unwrap();
        assert_eq!(
            edit(
                note,
                json!({"set":{"tags":["old","older"]},"remove":["absent"]})
            ),
            note
        );
        let changed = edit(note, json!({"set":{"tags":["new"],"count":2}}));
        assert_eq!(
            changed,
            "---\n# Intro\n'project name':  \"Demo\"\n\ntags:\n- new\n\n# End\ncount: 2\n---"
        );
        assert_eq!(
            edit(&changed, json!({"remove":["tags","count"]})),
            "---\n# Intro\n'project name':  \"Demo\"\n\n\n# End\n---"
        );
        let empty = edit("---\n# Keep\na: 1\n---", json!({"remove":["a"]}));
        assert_eq!(
            edit(&empty, json!({"set":{"b":2}})),
            "---\n# Keep\nb: 2\n---"
        );
    }

    #[test]
    fn manage_frontmatter_sets_and_removes_values() {
        let created = transform(
            "Body\n",
            "manage_frontmatter",
            &args(json!({"set": {"title": "Hello", "published": true, "tags": ["a", "b"]}})),
        )
        .unwrap();
        assert!(created.starts_with("---\n"));
        assert!(created.ends_with("\n---\nBody\n"));
        let yaml = &created[4..created.find("\n---\n").unwrap()];
        let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(parsed["title"].as_str(), Some("Hello"));
        assert_eq!(parsed["published"].as_bool(), Some(true));
        assert_eq!(parsed["tags"].as_sequence().unwrap().len(), 2);

        let updated = transform(
            &created,
            "manage_frontmatter",
            &args(json!({"set": {"title": "Changed", "count": 2}, "remove": ["published"]})),
        )
        .unwrap();
        let yaml = &updated[4..updated.find("\n---\n").unwrap()];
        let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(parsed["title"].as_str(), Some("Changed"));
        assert_eq!(parsed["count"].as_i64(), Some(2));
        assert!(parsed["published"].is_null());
        assert!(updated.ends_with("\n---\nBody\n"));

        let crlf = transform(
            "---\r\na: 1\r\n---\r\nbody",
            "manage_frontmatter",
            &args(json!({"remove": ["a"]})),
        )
        .unwrap();
        assert_eq!(crlf, "---\r\n{}\r\n---\r\nbody");

        let invalid = "---\n- not\n- mapping\n---\nbody";
        assert!(
            transform(
                invalid,
                "manage_frontmatter",
                &args(json!({"set": {"a": 1}}))
            )
            .is_err()
        );
        assert!(transform("body", "manage_frontmatter", &args(json!({"set": "bad"}))).is_err());
        assert!(transform("body", "manage_frontmatter", &args(json!({"remove": [1]}))).is_err());
        assert!(transform("body", "manage_frontmatter", &args(json!({}))).is_err());
        assert_eq!(
            transform(
                "body",
                "manage_frontmatter",
                &args(json!({"remove": ["missing"]}))
            )
            .unwrap(),
            "body"
        );
    }

    #[test]
    fn manage_tasks_add_complete_and_update() {
        let content =
            "# Work\r\n- [ ] first\r\n* [x] second\r\n```\n- [ ] fenced\n```\n1. [ ] third";

        let found = tasks(content);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0]["line"], 2);
        assert_eq!(found[0]["text"], "first");
        assert_eq!(found[0]["completed"], false);
        assert_eq!(found[1]["line"], 3);
        assert_eq!(found[1]["completed"], true);
        assert_eq!(found[2]["line"], 7);

        let added = transform(
            content,
            "manage_tasks",
            &args(json!({"action": "add", "text": "fourth"})),
        )
        .unwrap();
        assert!(added.ends_with("\r\n- [ ] fourth"));
        assert!(added.contains("1. [ ] third\r\n- [ ] fourth"));
        assert!(added.contains("- [ ] fenced"));

        let completed = transform(
            &added,
            "manage_tasks",
            &args(json!({"action": "complete", "line": 2})),
        )
        .unwrap();
        assert!(completed.contains("- [x] first\r\n"));
        assert!(completed.contains("* [x] second\r\n"));

        let updated = transform(
            &completed,
            "manage_tasks",
            &args(json!({"action": "update", "line": 3, "text": "revised", "completed": false})),
        )
        .unwrap();
        assert!(updated.contains("* [ ] revised\r\n"));
        assert!(
            transform(
                &updated,
                "manage_tasks",
                &args(json!({"action": "complete", "line": 5}))
            )
            .is_err()
        );
        assert!(
            transform(
                &updated,
                "manage_tasks",
                &args(json!({"action": "complete", "line": 2.0}))
            )
            .is_err()
        );
        assert!(
            transform(
                &updated,
                "manage_tasks",
                &args(json!({"action": "add", "text": "a\nb"}))
            )
            .is_err()
        );
        assert!(
            transform(
                &updated,
                "manage_tasks",
                &args(json!({"action": "update", "line": 2}))
            )
            .is_err()
        );
    }

    #[test]
    fn task_ids_require_a_unique_trailing_token() {
        let content =
            "- [ ] one ^A-1\r\n- [ ] two ^dup\r\nparagraph ^dup\r\n- [ ] x^y\r\n- [ ] ^bad_id";
        let found = tasks(content);
        assert_eq!(found[0]["block_id"], "A-1");
        assert!(found[1..].iter().all(|task| task.get("block_id").is_none()));
        for id in ["dup", "missing", "y", "bad_id", "", "^A-1"] {
            assert!(
                manage_tasks(content, &args(json!({"action":"complete","block_id":id}))).is_err()
            );
        }
        let update = |text| {
            manage_tasks(
                content,
                &args(json!({"action":"update","block_id":"A-1","text":text})),
            )
        };
        assert_eq!(update("new ^A-1").unwrap(), content.replace("one", "new"));
        assert!(update("new ^other").is_err());
    }

    #[test]
    fn tasks_ignores_frontmatter_and_indented_nested_tasks_work() {
        let content = "---\ntitle: '- [ ] nope'\n---\n  - [ ] nested\n> - [X] quoted\n- [ ]\n";
        let found = tasks(content);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0]["line"], 4);
        assert_eq!(found[0]["text"], "nested");
        assert_eq!(found[1]["line"], 5);
        assert_eq!(found[1]["completed"], true);
        assert_eq!(found[2]["text"], "");
    }

    #[test]
    fn transform_rejects_unknown_operations() {
        assert!(transform("x", "delete_everything", &args(json!({}))).is_err());
    }
}
