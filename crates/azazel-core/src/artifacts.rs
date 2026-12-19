//! Files the harness writes on the agent's behalf: spilled tool output, patches, screenshots.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use azazel_agent::{ArtifactSink, ToolCtx};
use azazel_ai::Block;

use crate::scheme::{Lines, Scheme};

pub struct ArtifactStore {
    dir: PathBuf,
}

impl ArtifactStore {
    pub fn new(dir: PathBuf) -> Self {
        ArtifactStore { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes `bytes` as `<dir>/<name>` and returns the path. `name` is reduced to its file name.
    pub fn save(&self, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(file_name(name));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    fn resolve(&self, id: &str) -> Option<PathBuf> {
        let name = file_name(id);
        [self.dir.join(&name), self.dir.join(format!("{name}.txt"))]
            .into_iter()
            .find(|p| p.is_file())
    }
}

/// `id` with anything outside `[A-Za-z0-9._-]` (separators included) replaced, so an id can never
/// address a file outside the artifact directory and keeps its `<session>-` prefix.
fn file_name(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.trim_matches('.').is_empty() {
        "artifact".to_string()
    } else {
        clean
    }
}

/// Whether `id` can be a session id: not empty, only `[A-Za-z0-9_-]`. Ids come from file headers,
/// so anything else (`..`, separators) must never reach a path or a prefix match.
pub fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// Whether `id` can name a session file's folder: `[A-Za-z0-9._-]`, no leading or trailing dot.
/// Migrated sub-agent transcripts carry dots (`Scout.Helper`); a dot is safe in one path
/// component as long as the id is not `.` or `..`, which the dot rule already excludes.
pub fn is_loadable_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Deletes the spilled output of session `session` from `dir` (files named `<session>-<call>.txt`).
/// Does nothing for an id that is not a plain session id.
pub fn remove_session(dir: &Path, session: &str) {
    if !is_plain_id(session) {
        return;
    }
    let prefix = format!("{}-", file_name(session));
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if file.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Deletes the `.txt` files of `dir` not written for `age` that belong to none of the `live`
/// sessions (`<session>-<call>.txt`); returns how many. Patches, screenshots and downloads stay.
pub fn sweep(dir: &Path, age: std::time::Duration, live: &[String]) -> usize {
    let mut gone = 0;
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".txt")
            || live
                .iter()
                .any(|id| name.starts_with(&format!("{}-", file_name(id))))
        {
            continue;
        }
        let old = file
            .metadata()
            .ok()
            .filter(|meta| meta.is_file())
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|elapsed| elapsed > age);
        if old && std::fs::remove_file(file.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

impl ArtifactSink for ArtifactStore {
    fn spill(&self, call_id: &str, text: &str) -> Option<String> {
        let name = file_name(call_id);
        // Written on a blocking thread when there is a runtime, so a large result does not stall it.
        let saved = match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(|| self.save(&format!("{name}.txt"), text.as_bytes()))
            }
            _ => self.save(&format!("{name}.txt"), text.as_bytes()),
        };
        match saved {
            Ok(_) => Some(format!("artifact://{name}")),
            Err(e) => {
                tracing::warn!("could not store artifact {name}: {e}");
                None
            }
        }
    }
}

/// The lines of `text` that `lines` asks for (1-based offset), joined by newlines; all of it when
/// it asks for none in particular.
fn pick_lines(text: &str, lines: Lines) -> Result<String, String> {
    if lines == Lines::default() {
        return Ok(text.to_string());
    }
    let first = lines.offset.unwrap_or(1).max(1);
    let body = text.strip_suffix('\n').unwrap_or(text);
    let total = body.split('\n').count();
    if first > total {
        return Err(format!(
            "offset {first} is past the end of the artifact ({total} lines)"
        ));
    }
    let limit = lines.limit.unwrap_or(MAX_READ_LINES);
    if limit == 0 {
        return Err("limit must be at least 1".to_string());
    }
    let picked: Vec<&str> = body
        .split('\n')
        .skip(first - 1)
        .take(limit.min(MAX_READ_LINES))
        .collect();
    let last = first + picked.len() - 1;
    let mut out = picked.join("\n");
    if last < total {
        out.push_str(&format!(
            "\n[lines {first}-{last} of {total}; continue with offset={}]",
            last + 1
        ));
    }
    Ok(out)
}

/// The most lines one read of an artifact returns, as for a file.
const MAX_READ_LINES: usize = 2000;

/// `artifact://<id>` for the `read` tool.
pub struct ArtifactScheme(pub std::sync::Arc<ArtifactStore>);

#[async_trait]
impl Scheme for ArtifactScheme {
    fn scheme(&self) -> &str {
        "artifact"
    }

    async fn read(&self, rest: &str, ctx: &ToolCtx) -> Result<Vec<Block>, String> {
        self.read_lines(rest, Lines::default(), ctx).await
    }

    /// With `offset` or `limit`, only those lines (1-based), as the truncation note names them.
    async fn read_lines(&self, rest: &str, lines: Lines, _: &ToolCtx) -> Result<Vec<Block>, String> {
        let path = self
            .0
            .resolve(rest)
            .ok_or_else(|| format!("no artifact named `{rest}`"))?;
        let text = tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(vec![Block::text(pick_lines(&text, lines)?)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_session_refuses_ids_that_are_not_plain() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a-1.txt"), "x").unwrap();
        std::fs::write(dir.path().join("..-1.txt"), "x").unwrap();
        for id in ["", "..", "a/b", "a.b"] {
            remove_session(dir.path(), id);
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        remove_session(dir.path(), "a");
        assert!(!dir.path().join("a-1.txt").exists());
    }

    #[test]
    fn spill_then_resolve_round_trips_and_ids_cannot_escape_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path().join("artifacts"));
        assert_eq!(
            store.spill("call_1", "full output").as_deref(),
            Some("artifact://call_1")
        );
        let path = store.resolve("call_1").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "full output");
        assert_eq!(path.parent(), Some(store.dir()));

        std::fs::write(dir.path().join("secret.txt"), "outside").unwrap();
        assert_eq!(store.resolve("../secret"), None);
        assert_eq!(
            store.spill("../../evil id", "x").as_deref(),
            Some("artifact://.._.._evil_id")
        );
        assert!(store.dir().join(".._.._evil_id.txt").is_file());
        assert_eq!(store.spill("s1-a/b", "x").as_deref(), Some("artifact://s1-a_b"));
        assert_eq!(file_name(".."), "artifact");
    }

    #[test]
    fn a_session_prune_removes_only_its_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path().to_path_buf());
        store.spill("s1-c1", "a");
        store.spill("s2-c1", "b");
        store.spill("s10-c1", "c");
        remove_session(dir.path(), "s1");
        assert!(store.resolve("s1-c1").is_none());
        assert!(store.resolve("s2-c1").is_some() && store.resolve("s10-c1").is_some());
    }

    #[test]
    fn the_sweep_removes_only_old_spills_of_sessions_that_are_gone() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path().to_path_buf());
        store.spill("s1-c1", "a");
        store.spill("s2-c1", "b");
        store.save("agent.patch", b"p").unwrap();
        let live = vec!["s1".to_string()];
        assert_eq!(sweep(dir.path(), std::time::Duration::from_secs(3600), &live), 0);
        assert_eq!(sweep(dir.path(), std::time::Duration::ZERO, &live), 1);
        assert!(store.resolve("s1-c1").is_some() && store.resolve("s2-c1").is_none());
        assert!(dir.path().join("agent.patch").is_file());
    }

    #[test]
    fn offset_and_limit_pick_exactly_those_lines() {
        let text: String = (1..=5000).map(|i| format!("line {i}\n")).collect();
        let lines = Lines {
            offset: Some(101),
            limit: Some(3),
        };
        let want = "line 101\nline 102\nline 103\n[lines 101-103 of 5000; continue with offset=104]";
        assert_eq!(pick_lines(&text, lines).unwrap(), want);
        assert_eq!(pick_lines(&text, Lines::default()).unwrap(), text);
        let past = Lines {
            offset: Some(6000),
            limit: None,
        };
        assert!(pick_lines(&text, past).is_err());
        let none = Lines {
            offset: None,
            limit: Some(0),
        };
        assert!(pick_lines(&text, none).is_err());
        let big = Lines {
            offset: Some(1),
            limit: Some(100_000),
        };
        assert!(
            pick_lines(&text, big)
                .unwrap()
                .contains("[lines 1-2000 of 5000; continue with offset=2001]")
        );
    }
}
