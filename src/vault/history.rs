use super::*;

pub(super) fn init(db: &Connection) -> Result<(), String> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS changes(
        id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, kind TEXT NOT NULL,
        observed INTEGER DEFAULT (unixepoch()), hash TEXT, previous TEXT, content TEXT
    );
    CREATE INDEX IF NOT EXISTS change_path ON changes(path,id);
    CREATE TABLE IF NOT EXISTS move_links(change_id INTEGER PRIMARY KEY, peer_id INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS index_status(id INTEGER PRIMARY KEY, reconciled INTEGER);
    CREATE TRIGGER IF NOT EXISTS track_create AFTER INSERT ON notes BEGIN
        INSERT INTO changes(path,kind,hash) VALUES(new.path,'created',new.hash);
    END;
    CREATE TRIGGER IF NOT EXISTS track_edit AFTER UPDATE OF hash ON notes WHEN new.hash!=old.hash BEGIN
        INSERT INTO changes(path,kind,hash,previous,content) VALUES(new.path,'updated',new.hash,old.hash,old.content);
    END;
    CREATE TRIGGER IF NOT EXISTS track_delete AFTER DELETE ON notes BEGIN
        INSERT INTO changes(path,kind,previous,content) VALUES(old.path,'deleted',old.hash,old.content);
    END;
    CREATE TRIGGER IF NOT EXISTS trim_history AFTER INSERT ON changes WHEN new.previous IS NOT NULL BEGIN
        UPDATE changes SET content=NULL WHERE path=new.path AND id=(
            SELECT id FROM changes WHERE path=new.path AND content IS NOT NULL ORDER BY id DESC LIMIT 1 OFFSET 20);
    END;
    ").map_err(db_err)
}

pub(super) fn link_move(db: &Connection, since: i64, from: &str, to: &str) -> Result<(), String> {
    db.execute(
        "WITH pair AS (
            SELECT c.id AS created, d.id AS deleted FROM changes c, changes d
            WHERE c.path=?1 AND c.kind='created' AND c.id>?3
              AND d.path=?2 AND d.kind='deleted' AND d.id>?3
        )
        INSERT INTO move_links(change_id,peer_id)
        SELECT created,deleted FROM pair UNION ALL SELECT deleted,created FROM pair",
        params![to, from, since],
    )
    .map_err(db_err)?;
    Ok(())
}

pub(super) fn cursor(db: &Connection, folder: &str) -> Result<i64, String> {
    db.query_row(
        "SELECT coalesce(max(id),0) FROM changes WHERE ?1='' OR (path>=?1||'/' AND path<?1||'0')",
        [folder],
        |r| r.get(0),
    )
    .map_err(db_err)
}
pub(super) fn since(args: &Args) -> Result<i64, String> {
    args.get("since").map_or(Ok(0), |v| {
        v.as_i64()
            .filter(|i| *i >= 0)
            .ok_or_else(|| "expected a nonnegative change cursor".into())
    })
}
pub(super) fn recent(db: &Connection, folder: &str, args: &Args) -> Result<Value, String> {
    let since = since(args)?;
    let limit = optional_limit(args, 50, 200);
    let mut stmt = db
        .prepare(
            "SELECT c.id,c.path,c.kind,c.observed,c.hash,p.id,p.path FROM changes c
         LEFT JOIN move_links m ON m.change_id=c.id
         LEFT JOIN changes p ON p.id=m.peer_id AND (?2='' OR (p.path>=?2||'/' AND p.path<?2||'0'))
         WHERE c.id>?1 AND (?2='' OR (c.path>=?2||'/' AND c.path<?2||'0'))
         ORDER BY c.id LIMIT ?3",
        )
        .map_err(db_err)?;
    let mut changes = stmt
        .query_map(params![since, folder, limit as i64 + 1], |r| {
            let id = r.get::<_, i64>(0)?;
            let kind = r.get::<_, String>(2)?;
            let mut event = json!({"id":id,"path":r.get::<_,String>(1)?,"kind":kind,
            "observed":r.get::<_,i64>(3)?,"revision":r.get::<_,Option<String>>(4)?});
            if let Some(peer) = r.get::<_, Option<i64>>(5)? {
                event["move_id"] = json!(id.min(peer));
                let field = if kind == "created" {
                    "moved_from"
                } else {
                    "moved_to"
                };
                event[field] = json!(r.get::<_, String>(6)?);
            }
            Ok(event)
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    let more = changes.len() > limit;
    changes.truncate(limit);
    let cursor = changes.last().map_or(json!(since), |c| c["id"].clone());
    Ok(json!({"changes":changes,"cursor":cursor,"has_more":more}))
}

pub(super) fn history(db: &Connection, folder: &str, args: &Args) -> Result<Value, String> {
    let path = arg_str(args, "path")?;
    validate_note_path(path, folder)?;
    if args.contains_key("revision") {
        let rev = arg_str(args, "revision")?;
        return db.query_row("SELECT content FROM changes WHERE path=?1 AND previous=?2 AND content IS NOT NULL ORDER BY id DESC LIMIT 1",[path,rev],|r|Ok(json!({"path":path,"revision":rev,"content":r.get::<_,String>(0)?}))).map_err(|_|"version unavailable".into());
    }
    let mut stmt=db.prepare("SELECT previous,observed FROM changes WHERE path=? AND content IS NOT NULL ORDER BY id DESC").map_err(db_err)?;
    let versions = stmt
        .query_map([path], |r| {
            Ok(json!({"revision":r.get::<_,String>(0)?,"replaced_at":r.get::<_,i64>(1)?}))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(json!({"path":path,"versions":versions}))
}
