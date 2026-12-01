//! `search_sessions`: full-text search over the messages of the saved sessions, on an SQLite FTS5
//! index. The index lives in memory and is built from the session files for each search.
// shortcut: re-reads every session file per search; upgrade when a search takes over a second
// on a real history, then keep the index on disk beside the sessions.

use std::path::Path;

use azazel_ai::Role;
use azazel_core::{EntryKind, SessionStore};
use azazel_protocol::SessionHit;

#[cfg(feature = "remote")]
pub(crate) fn search(
    dir: &Path,
    query: &str,
    limit: usize,
    folder: Option<&str>,
) -> Result<Vec<SessionHit>, String> {
    use rusqlite::{Connection, params};
    const OPEN: char = '\u{1}';
    const CLOSE: char = '\u{2}';
    // Every word must occur; quoting keeps FTS5 operators in the text from being syntax.
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let db = Connection::open_in_memory().map_err(|e| e.to_string())?;
    db.execute_batch(
        "CREATE TABLE sessions(id INTEGER PRIMARY KEY, session_id TEXT, path TEXT, name TEXT, cwd TEXT, updated TEXT);
         CREATE VIRTUAL TABLE msgs USING fts5(text, session UNINDEXED, entry UNINDEXED, role UNINDEXED);",
    )
    .map_err(|e| e.to_string())?;
    let wanted = folder.map(azazel_core::paths::canonical);
    for (n, summary) in SessionStore::list(dir).into_iter().enumerate() {
        if wanted.as_deref().is_some_and(|folder| !summary.worked_in(folder)) {
            continue;
        }
        let Ok(entries) = SessionStore::branch_of(&summary.path) else {
            continue;
        };
        db.execute(
            "INSERT INTO sessions VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                n as i64,
                summary.id,
                summary.path.display().to_string(),
                summary.name,
                summary.cwd,
                summary.updated
            ],
        )
        .map_err(|e| e.to_string())?;
        for entry in entries {
            let EntryKind::Message { message } = &entry.kind else {
                continue;
            };
            let role = match message.role {
                Role::User => "user",
                Role::Assistant => "assistant",
                _ => continue,
            };
            let text = message.text();
            if text.trim().is_empty() {
                continue;
            }
            db.execute(
                "INSERT INTO msgs(text, session, entry, role) VALUES (?1, ?2, ?3, ?4)",
                params![text, n as i64, entry.id, role],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    let mut statement = db
        .prepare(
            "SELECT snippet(msgs, 0, char(1), char(2), '…', 24), msgs.entry, msgs.role,
                    s.session_id, s.path, s.name, s.cwd, s.updated
             FROM msgs JOIN sessions s ON s.id = msgs.session
             WHERE msgs MATCH ?1 ORDER BY rank LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![terms.join(" "), limit as i64], |row| {
            let marked: String = row.get(0)?;
            let before = marked.find(OPEN);
            let (start, end) = match before {
                Some(at) => {
                    let start = marked[..at].chars().count();
                    let len = marked[at..]
                        .find(CLOSE)
                        .map_or(0, |to| marked[at + 1..at + to].chars().count());
                    (start, start + len)
                }
                None => (0, 0),
            };
            Ok(SessionHit {
                snippet: marked.replace([OPEN, CLOSE], ""),
                start: start as u32,
                end: end as u32,
                entry_id: row.get(1)?,
                role: row.get(2)?,
                session_id: row.get(3)?,
                path: row.get(4)?,
                name: row.get(5)?,
                cwd: row.get(6)?,
                updated: row.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[cfg(not(feature = "remote"))]
pub(crate) fn search(_: &Path, _: &str, _: usize, _: Option<&str>) -> Result<Vec<SessionHit>, String> {
    Err("searching sessions is not built into this binary".to_string())
}

#[cfg(all(test, feature = "remote"))]
mod tests {
    use super::*;

    #[test]
    fn finds_messages_with_offsets_and_keeps_to_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = tmp.path().join("proj");
        std::fs::create_dir_all(&cwd).unwrap();
        let session = SessionStore::create(&dir, &cwd, None).unwrap();
        for text in ["please fix the zebra parser", "something else"] {
            session.append(EntryKind::Message {
                message: azazel_ai::Message::user(text),
            });
        }
        let hits = search(&dir, "zebra", 10, None).unwrap();
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(&hit.snippet[hit.start as usize..hit.end as usize], "zebra");
        assert!(
            search(
                &dir,
                "zebra",
                10,
                Some(tmp.path().join("other").to_str().unwrap())
            )
            .unwrap()
            .is_empty()
        );
        assert!(search(&dir, "\"", 10, None).unwrap().is_empty());
    }
}
