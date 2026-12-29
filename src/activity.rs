use super::*;

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS activity(
            id INTEGER PRIMARY KEY, time TEXT NOT NULL, name TEXT, outcome TEXT, event TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS activity_settings(
            id INTEGER PRIMARY KEY CHECK(id=1), retention INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO activity_settings VALUES(1,10000);",
    )?;
    // Older builds write unstructured entries to events, including after a rollback.
    {
        let mut stmt = tx.prepare("SELECT time,event FROM events ORDER BY rowid")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let time: String = row.get(0)?;
            let event: String = row.get(1)?;
            let parts: Vec<_> = event.rsplitn(4, " · ").collect();
            let (name, outcome, detail) = match parts.as_slice() {
                [_, result, _, name] => {
                    let outcome = match *result {
                        "ok" => Some("ok"),
                        "denied" => Some("denied"),
                        s if s.starts_with("failed") => Some("failed"),
                        _ => None,
                    };
                    (Some(*name), outcome, &event[name.len() + " · ".len()..])
                }
                _ => (None, Some("ok"), event.as_str()),
            };
            tx.execute(
                "INSERT INTO activity(time,name,outcome,event) VALUES(?,?,?,?)",
                params![time, name, outcome, detail],
            )?;
        }
    }
    tx.execute("DELETE FROM events", [])?;
    prune(&tx)?;
    tx.commit()
}

fn prune(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM activity WHERE id <= (SELECT max(id) FROM activity)
        - (SELECT retention FROM activity_settings WHERE id=1)",
        [],
    )?;
    Ok(())
}

pub fn record(db: &Connection, name: &str, outcome: &str, event: &str) {
    if db
        .execute(
            "INSERT INTO activity(time,name,outcome,event) VALUES(datetime('now'),?,?,?)",
            params![name, outcome, event],
        )
        .and_then(|_| prune(db))
        .is_err()
    {
        eprintln!("Failed to record activity");
    }
}

pub fn set_retention(db: &Connection, input: &V) -> Result<V, String> {
    let Some(limit @ (500 | 1000 | 5000 | 10000 | 50000)) = input["retention"].as_i64() else {
        return Err("Invalid retention limit".into());
    };
    let save = || -> rusqlite::Result<()> {
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "UPDATE activity_settings SET retention=? WHERE id=1",
            [limit],
        )?;
        prune(&tx)?;
        tx.commit()
    };
    save().map_err(|_| "Could not change retention")?;
    Ok(json!({}))
}

pub fn retention(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row(
        "SELECT retention FROM activity_settings WHERE id=1",
        [],
        |row| row.get(0),
    )
}

pub fn recent(db: &Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT time||' UTC  '||coalesce(name||' · ','')||event FROM activity ORDER BY id DESC LIMIT 40")?
        .query_map([], |r| r.get(0))?.collect()
}

pub fn page(db: &Connection, input: &V) -> rusqlite::Result<V> {
    const SIZE: i64 = 25;
    let name = field(input, "name");
    let outcome = field(input, "outcome");
    let (latest, retained, retention): (i64, i64, i64) = db.query_row(
        "SELECT (SELECT coalesce(max(id),0) FROM activity),
                (SELECT count(*) FROM activity),
                (SELECT retention FROM activity_settings)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let anchor = input["anchor"].as_i64().unwrap_or(latest).clamp(0, latest);
    let filters = "FROM activity WHERE id<=?1 AND (?2='' OR name=?2) AND (?3='' OR outcome=?3)";
    let total = if anchor == latest && name.is_empty() && outcome.is_empty() {
        retained
    } else {
        db.query_row(
            &format!("SELECT count(*) {filters}"),
            params![anchor, name, outcome],
            |r| r.get(0),
        )?
    };
    let page = input["page"]
        .as_i64()
        .unwrap_or(0)
        .clamp(0, (total - 1) / SIZE);
    let rows = db
        .prepare(&format!(
            "SELECT time,name,outcome,event {filters} ORDER BY id DESC LIMIT ?4 OFFSET ?5"
        ))?
        .query_map(params![anchor, name, outcome, SIZE, page * SIZE], |r| {
            Ok(json!({
                "time":r.get::<_,String>(0)?, "name":r.get::<_,Option<String>>(1)?,
                "outcome":r.get::<_,Option<String>>(2)?, "event":r.get::<_,String>(3)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let names = db
        .prepare(
            "SELECT name FROM grants WHERE token IS NOT NULL
        UNION SELECT name FROM activity WHERE name IS NOT NULL ORDER BY name",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(
        json!({"rows":rows,"names":names,"total":total,"retained":retained,"retention":retention,
        "page":page,"size":SIZE,"anchor":anchor}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE events(time TEXT,event TEXT); CREATE TABLE grants(name TEXT,token TEXT);",
        )
        .unwrap();
        db
    }

    #[test]
    fn imports_legacy_entries_once_and_filters_by_exact_name() {
        let db = database();
        db.execute_batch(
            "INSERT INTO events VALUES
          ('t','A · B · read_note · failed (other) · 1.000 ms'),
          ('t','B · read_note · denied · 1.000 ms'),
          ('t','OAuth token issued')",
        )
        .unwrap();
        init(&db).unwrap();
        init(&db).unwrap();
        assert_eq!(recent(&db).unwrap().len(), 3);
        let failed = page(&db, &json!({"name":"A · B","outcome":"failed"})).unwrap();
        assert_eq!(failed["total"], 1);
        assert_eq!(
            failed["rows"][0]["event"],
            "read_note · failed (other) · 1.000 ms"
        );
        assert_eq!(
            page(&db, &json!({"name":"B","outcome":"failed"})).unwrap()["total"],
            0
        );
        assert!(page(&db, &json!({})).unwrap()["rows"][0]["name"].is_null());
    }

    #[test]
    fn retention_and_paging_survive_new_events_and_restart() {
        let db = database();
        init(&db).unwrap();
        for limit in [1000, 5000, 10000, 50000] {
            set_retention(&db, &json!({"retention":limit})).unwrap();
        }
        for i in 0..550 {
            record(&db, "T3", "ok", &i.to_string());
        }
        let first = page(&db, &json!({})).unwrap();
        assert_eq!(first["rows"][24]["event"], "525");
        record(&db, "T3", "ok", "550");
        let next = page(&db, &json!({"anchor":first["anchor"],"page":1})).unwrap();
        assert_eq!(next["rows"][0]["event"], "524");
        set_retention(&db, &json!({"retention":500})).unwrap();
        assert_eq!(page(&db, &json!({})).unwrap()["total"], 500);
        init(&db).unwrap();
        record(&db, "T3", "ok", "551");
        let last = page(&db, &json!({"page":1000})).unwrap();
        assert_eq!(last["retention"], 500);
        assert_eq!(last["total"], 500);
        assert_eq!(last["rows"][24]["event"], "52");
    }
}
