use super::*;
use percent_encoding::{CONTROLS, percent_decode_str, utf8_percent_encode};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

const LINK_CHARS: &percent_encoding::AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'#')
    .add(b'?')
    .add(b'(')
    .add(b')')
    .add(b'<')
    .add(b'>');

pub(super) fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_WIKILINKS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
    )
}

fn tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

pub(super) fn has_tag(text: &str, tag: &str) -> bool {
    // Markdown entities can decode to '#', and YAML tags need no hash.
    if !text.contains('#') && !text.contains('&') && !text.contains("---") {
        return false;
    }
    let mut code = false;
    let mut metadata = None;
    for event in parser(text) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Start(Tag::MetadataBlock(_)) => metadata = Some(String::new()),
            Event::End(TagEnd::MetadataBlock(_)) => {
                if let Some(block) = metadata.take()
                    && let Ok(yaml) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&block)
                {
                    let tags = &yaml["tags"];
                    if tags
                        .as_sequence()
                        .map(Vec::as_slice)
                        .unwrap_or(std::slice::from_ref(tags))
                        .iter()
                        .filter_map(|v| v.as_str())
                        .any(|s| s.trim_start_matches('#').to_lowercase() == tag)
                    {
                        return true;
                    }
                }
            }
            Event::Text(t) if !code => {
                if let Some(block) = &mut metadata {
                    block.push_str(&t);
                    continue;
                }
                for (i, _) in t.match_indices('#') {
                    if !t[..i].ends_with(tag_char)
                        && t[i + 1..]
                            .split(|c| !tag_char(c))
                            .next()
                            .unwrap_or("")
                            .to_lowercase()
                            == tag
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn relative(source: &str, target: &str) -> Option<String> {
    let mut parts: Vec<_> = source.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn from_new_parent(destination: &str, target: &str) -> String {
    if destination
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent)
        == target
    {
        return ".".into();
    }
    let mut dirs = destination.split('/').collect::<Vec<_>>();
    dirs.pop();
    let parts = target.split('/').collect::<Vec<_>>();
    let common = dirs.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    format!(
        "{}{}",
        "../".repeat(dirs.len() - common),
        parts[common..].join("/")
    )
}

pub(super) struct Links<'a> {
    pub path: &'a str,
    pub unique: bool,
}

impl Links<'_> {
    pub fn rewrite(&self, source: &str, text: &str, destination: &str) -> Option<String> {
        self.rewrite_tracking(source, text, destination, None)
    }
    pub fn rewrite_tracking(
        &self,
        source: &str,
        text: &str,
        destination: &str,
        mut preview: Option<&mut Vec<Value>>,
    ) -> Option<String> {
        if !text.contains('[') {
            return None;
        }
        let mut out = String::new();
        let mut cursor = 0;
        for (event, range) in parser(text).into_offset_iter() {
            let (kind, url) = match event {
                Event::Start(
                    Tag::Link {
                        link_type,
                        dest_url,
                        ..
                    }
                    | Tag::Image {
                        link_type,
                        dest_url,
                        ..
                    },
                ) => (link_type, dest_url),
                _ => continue,
            };
            let wiki = matches!(kind, LinkType::WikiLink { .. });
            if !wiki && kind != LinkType::Inline {
                continue;
            }
            let raw = url.split('#').next()?.trim();
            if raw.is_empty() || raw.contains(':') || raw.starts_with("//") {
                continue;
            }
            let decoded = percent_decode_str(raw).decode_utf8_lossy();
            let name = decoded.trim_start_matches('/');
            let absolute = decoded.starts_with('/') || (wiki && !name.starts_with('.'));
            let resolved = if absolute {
                name.to_owned()
            } else if let Some(p) = relative(source, name) {
                p
            } else {
                continue;
            };
            let stem = &self.path[..self.path.len() - 3];
            let short = wiki && !decoded.contains('/');
            let matches = if short {
                self.unique
                    && (self.path.rsplit('/').next() == Some(name)
                        || stem.rsplit('/').next() == Some(name))
            } else {
                resolved == self.path || resolved == stem
            };
            let target = if matches {
                destination
            } else if source == self.path && !absolute {
                &resolved
            } else {
                continue;
            };
            let mut next = if absolute {
                format!(
                    "{}{}",
                    if decoded.starts_with('/') { "/" } else { "" },
                    target
                )
            } else {
                from_new_parent(
                    if source == self.path {
                        destination
                    } else {
                        source
                    },
                    target,
                )
            };
            if wiki && !absolute && !next.starts_with('.') {
                next.insert_str(0, "./");
            }
            let replacement = if wiki {
                if matches && !path_is_markdown(Path::new(name)) {
                    next[..next.len() - 3].to_owned()
                } else {
                    next
                }
            } else {
                utf8_percent_encode(&next, LINK_CHARS).to_string()
            };
            let span = &text[range.clone()];
            let Some(start) = (if wiki {
                span.find("[[").map(|i| i + 2)
            } else {
                span.rfind("](").map(|i| i + 2)
            }) else {
                continue;
            };
            let Some(offset) = span[start..].find(raw) else {
                continue;
            };
            let at = range.start + start + offset;
            if at < cursor {
                continue;
            }
            if raw != replacement
                && let Some(changes) = preview.as_deref_mut()
            {
                changes.push(json!({"path":source,"from":raw,"to":replacement}));
            }
            out.push_str(&text[cursor..at]);
            out.push_str(&replacement);
            cursor = at + raw.len();
        }
        if cursor == 0 {
            return None;
        }
        out.push_str(&text[cursor..]);
        Some(out)
    }
}

pub(super) fn search(
    db: &Connection,
    folder: &str,
    name: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    // In binary path order, '0' immediately follows '/', bounding exactly the descendants.
    let scoped = !folder.is_empty();
    let mut tag = String::new();
    let mut links = None;
    if name == "get_backlinks" {
        let path = arg_str(args, "path")?;
        validate_note_path(path, folder)?;
        let basename = path.rsplit('/').next().unwrap();
        let unique = if scoped {
            db.query_row(
                "SELECT count(*)=1 AND max(path)=?2 FROM notes
                 WHERE path>=?1||'/' AND path<?1||'0' AND substr(path,-length(?3)-1)='/'||?3",
                [folder, path, basename],
                |r| r.get(0),
            )
        } else {
            db.query_row(
                "SELECT count(*)=1 AND max(path)=?1 FROM notes
                 WHERE path=?2 OR substr(path,-length(?2)-1)='/'||?2",
                [path, basename],
                |r| r.get(0),
            )
        }
        .map_err(db_err)?;
        links = Some(Links { path, unique });
    } else {
        tag = arg_str(args, "tag")?.trim_start_matches('#').to_lowercase();
        if tag.is_empty() || !tag.chars().all(tag_char) {
            return Err("invalid tag".into());
        }
    }
    let after = args.get("after").and_then(Value::as_str).unwrap_or("");
    let limit = optional_limit(args, 50, 200);
    let (mut scoped_stmt, mut root_stmt);
    let mut rows = if scoped {
        // Keep only the root query in the statement cache when grants share a connection.
        scoped_stmt = db
            .prepare(
                "SELECT path,content FROM notes
                 WHERE path>=max(?1||'/',?2) AND path<?1||'0' AND path<>?2 ORDER BY path",
            )
            .map_err(db_err)?;
        scoped_stmt.query([folder, after])
    } else {
        root_stmt = db
            .prepare_cached("SELECT path,content FROM notes WHERE path>?1 ORDER BY path")
            .map_err(db_err)?;
        root_stmt.query([after])
    }
    .map_err(db_err)?;
    let mut notes = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        let path: String = row.get(0).map_err(db_err)?;
        let content: String = row.get(1).map_err(db_err)?;
        if match &links {
            Some(l) => path != l.path && l.rewrite(&path, &content, l.path).is_some(),
            None => has_tag(&content, &tag),
        } {
            notes.push(path);
            if notes.len() == limit {
                break;
            }
        }
    }
    Ok(json!({"notes":notes,"count":notes.len()}))
}

pub(super) fn outgoing(root: &Path, folder: &str, args: &Args) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    let (_, bytes, _) = read_existing(root, path, folder)?;
    let text = String::from_utf8(bytes).map_err(|_| "invalid UTF-8")?;
    let mut paths = HashSet::new();
    let mut short = HashMap::<String, Vec<String>>::new();
    for e in WalkDir::new(root.join(folder))
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_symlink()
                && e.file_name().to_str().is_some_and(|s| !s.starts_with('.'))
        })
        .flatten()
    {
        if !e.file_type().is_file() {
            continue;
        }
        if let Some(p) = relative_string(root, e.path())
            && validate_segments(&p, "path").is_ok()
        {
            short
                .entry(p.rsplit('/').next().unwrap().to_owned())
                .or_default()
                .push(p.clone());
            paths.insert(p);
        }
    }
    let mut links = Vec::new();
    for event in parser(&text) {
        let (kind, url, embed) = match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => (link_type, dest_url, false),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                ..
            }) => (link_type, dest_url, true),
            _ => continue,
        };
        let wiki = matches!(kind, LinkType::WikiLink { .. });
        let raw = url.split('#').next().unwrap().trim();
        let decoded = percent_decode_str(raw).decode_utf8_lossy();
        let mut link = json!({"target":url.as_ref(),"embed":embed});
        if raw.contains(':') || raw.starts_with("//") {
            link["external"] = json!(true);
        } else {
            let resolved = if raw.is_empty() {
                Some(path.to_string())
            } else if wiki && !decoded.contains('/') {
                let candidates = short
                    .get(decoded.as_ref())
                    .or_else(|| short.get(&format!("{decoded}.md")));
                if candidates.is_some_and(|v| v.len() > 1) {
                    link["ambiguous"] = json!(true)
                }
                candidates.filter(|v| v.len() == 1).map(|v| v[0].clone())
            } else {
                let p = if decoded.starts_with('/') || (wiki && !decoded.starts_with('.')) {
                    Some(decoded.trim_start_matches('/').to_owned())
                } else {
                    relative(path, &decoded)
                };
                p.and_then(|p| {
                    paths
                        .get(&p)
                        .or_else(|| paths.get(&format!("{p}.md")))
                        .cloned()
                })
            };
            link["broken"] = json!(resolved.is_none() && link["ambiguous"] != true);
            link["path"] = json!(resolved);
        }
        links.push(link);
    }
    Ok(json!({"path":path,"links":links}))
}
