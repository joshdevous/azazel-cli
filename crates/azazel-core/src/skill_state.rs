//! Who made each skill, kept in a sidecar file so the skill files the user wrote are never
//! rewritten. Project skills use `<project>/.azazel/skills-state.json`, user skills
//! `<home>/skills-state.json`; both sit beside the `skills` directory they describe. How often a
//! skill was used is kept apart, in the user's home (`Paths::skill_usage_file`), so that reading
//! a skill changes no file of the project.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::skills::{self, Skill, SkillRoot, SkillSource};

pub const FILE: &str = "skills-state.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CreatedBy {
    /// Written by a person. What the file does not know about counts as this.
    #[default]
    User,
    Agent,
    Review,
}

impl CreatedBy {
    pub fn label(self) -> &'static str {
        match self {
            CreatedBy::User => "user",
            CreatedBy::Agent => "agent",
            CreatedBy::Review => "review",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillEntry {
    pub created_by: CreatedBy,
    pub pinned: bool,
    /// Seconds since the Unix epoch.
    pub created: Option<i64>,
}

/// What was known of a skill that is in `.archive`, kept until it is restored so that a skill a
/// person writes under the same name later does not inherit it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Parked {
    name: String,
    entry: SkillEntry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    skills: BTreeMap<String, SkillEntry>,
    /// By the name of the archived folder.
    parked: BTreeMap<String, Parked>,
}

/// How often a skill was used.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageEntry {
    pub uses: u64,
    /// Seconds since the Unix epoch.
    pub last_used: Option<i64>,
}

/// The state file next to the skills directory of `root`; `None` for roots that are not the
/// user's own (built-in, package, compat, command line).
pub fn path_for_root(root: &SkillRoot) -> Option<PathBuf> {
    match root.source {
        SkillSource::Project | SkillSource::Home if !root.single => root.path.parent().map(|p| p.join(FILE)),
        _ => None,
    }
}

/// The state file of the root `skill` was found in.
pub fn path_for_skill(skill: &Skill) -> Option<PathBuf> {
    match skill.source {
        SkillSource::Project | SkillSource::Home => skill.dir.parent()?.parent().map(|p| p.join(FILE)),
        _ => None,
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Programs and sub-agents of one process share these files; every change reads the file again
/// under this lock and a lock file, so no two of them overwrite each other's changes.
static UPDATE: Mutex<()> = Mutex::new(());

/// Runs `run` holding the process-wide lock and the advisory lock of `path`
/// (`<name>.json.lock` beside it), as the credential file does.
fn locked<R>(path: &Path, run: impl FnOnce() -> io::Result<R>) -> io::Result<R> {
    let _held = UPDATE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let out = run();
    let _ = lock.unlock();
    out
}

/// The JSON in `path`; a missing file is the default. The flag says the file exists but is not
/// valid, which makes saving refuse to destroy what it holds.
fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> (T, bool) {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(value) => (value, false),
            Err(e) => {
                tracing::warn!("{}: {e}; it is not used", path.display());
                (T::default(), true)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => (T::default(), false),
        Err(e) => {
            tracing::warn!("{}: {e}; it is not used", path.display());
            (T::default(), true)
        }
    }
}

fn not_valid(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} is not valid; fix or delete it", path.display()),
    )
}

/// Written to a temporary file of this process in the same directory, then renamed into place.
fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    std::fs::write(&temp, text)
        .and_then(|()| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

/// Counts one use of `skill` in `usage_file`. Skills that are not the user's own (built-in,
/// package) are not counted. A failure is logged: counting never stops a skill from loading.
pub fn record_use(usage_file: &Path, skill: &Skill) {
    if path_for_skill(skill).is_none() {
        return;
    }
    let done = locked(usage_file, || {
        let (mut uses, unreadable): (BTreeMap<String, UsageEntry>, bool) = read_json(usage_file);
        if unreadable {
            return Err(not_valid(usage_file));
        }
        let entry = uses.entry(skill.name.clone()).or_default();
        entry.uses += 1;
        entry.last_used = Some(now());
        write_json(usage_file, &uses)
    });
    if let Err(e) = done {
        tracing::warn!("{}: {e}", usage_file.display());
    }
}

/// The use counts in `usage_file`; a missing or invalid file counts nothing.
pub fn usage(usage_file: &Path) -> BTreeMap<String, UsageEntry> {
    read_json(usage_file).0
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillState {
    path: PathBuf,
    stored: Stored,
    /// The file exists but is not valid; saving would destroy what it holds.
    unreadable: bool,
    changed: bool,
}

impl SkillState {
    /// A missing file is an empty state.
    pub fn load(path: &Path) -> SkillState {
        let (stored, unreadable) = read_json(path);
        SkillState {
            path: path.to_path_buf(),
            stored,
            unreadable,
            changed: false,
        }
    }

    /// Loads `path`, applies `change` and saves, holding the locks. Nothing is written when
    /// `change` altered nothing, and a file that is not valid is left as it is.
    pub fn update<R>(path: &Path, change: impl FnOnce(&mut SkillState) -> R) -> io::Result<R> {
        locked(path, || {
            let mut state = SkillState::load(path);
            if state.unreadable {
                return Err(not_valid(&state.path));
            }
            let out = change(&mut state);
            if state.changed {
                write_json(path, &state.stored)?;
            }
            Ok(out)
        })
    }

    /// What is known of `name`; a skill the file does not list is the user's.
    pub fn entry(&self, name: &str) -> SkillEntry {
        self.stored.skills.get(name).cloned().unwrap_or_default()
    }

    /// Whether an agent or a review made the skill `name`, or the file that says who made it
    /// cannot be read. What such a skill's own frontmatter asks for (`allowed-tools`, `hooks`) is
    /// not honoured: an agent must not be able to write itself permissions.
    pub fn agent_made(&self, name: &str) -> bool {
        self.unreadable || self.entry(name).created_by != CreatedBy::User
    }

    pub fn pin(&mut self, name: &str, pinned: bool) {
        self.stored.skills.entry(name.to_string()).or_default().pinned = pinned;
        self.changed = true;
    }

    /// Records that `by` made the skill `name` now, whatever the file said of that name before.
    pub fn set_created(&mut self, name: &str, by: CreatedBy, now: i64) {
        self.stored.skills.insert(
            name.to_string(),
            SkillEntry {
                created_by: by,
                pinned: false,
                created: Some(now),
            },
        );
        self.changed = true;
    }

    /// Forgets the entry of `name`, which makes it the user's again.
    pub fn forget(&mut self, name: &str) {
        if self.stored.skills.remove(name).is_some() {
            self.changed = true;
        }
    }

    /// Why an agent may not change the skill `name` found in a root of `source`; `None` when it
    /// may. Pinned skills, skills a person wrote (every skill the file does not list) and every
    /// source but the project's and the user's own are locked.
    pub fn lock(&self, name: &str, source: &SkillSource) -> Option<&'static str> {
        if !matches!(source, SkillSource::Project | SkillSource::Home) {
            return Some("it is built in, from a package or from another tool's folder");
        }
        let entry = self.entry(name);
        if entry.pinned {
            return Some("it is pinned");
        }
        (entry.created_by == CreatedBy::User).then_some("it was written by the user")
    }
}

/// Moves the skill `name` of `root` to its archive (see [`skills::archive`]). What the state
/// file knows of it is set aside with the archived folder, so that a skill written later under
/// the same name does not inherit the entry.
pub fn archive(root: &SkillRoot, name: &str, now: i64) -> io::Result<PathBuf> {
    let Some(path) = path_for_root(root) else {
        return skills::archive(root, name, now);
    };
    SkillState::update(&path, |state| {
        let moved = skills::archive(root, name, now)?;
        let folder = moved.file_name().map(|n| n.to_string_lossy().into_owned());
        if let (Some(entry), Some(folder)) = (state.stored.skills.remove(name), folder) {
            state.stored.parked.insert(
                folder,
                Parked {
                    name: name.to_string(),
                    entry,
                },
            );
            state.changed = true;
        }
        Ok(moved)
    })?
}

/// Moves the archived skill directory `archived` back into `root` (see [`skills::restore`]) and
/// gives the skill the entry it had when it was archived. Refuses when a skill of that name is
/// in use now.
pub fn restore(root: &SkillRoot, archived: &Path) -> io::Result<PathBuf> {
    let Some(path) = path_for_root(root) else {
        return skills::restore(root, archived);
    };
    let folder = archived
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    SkillState::update(&path, |state| {
        if let Some(parked) = state.stored.parked.get(&folder)
            && skills::discover(std::slice::from_ref(root))
                .skills
                .contains_key(&parked.name)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("a skill named `{}` exists already", parked.name),
            ));
        }
        let back = skills::restore(root, archived)?;
        if let Some(parked) = state.stored.parked.remove(&folder) {
            state.stored.skills.insert(parked.name, parked.entry);
            state.changed = true;
        }
        Ok(back)
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips_through_the_file_and_leaves_no_temporary_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(FILE);
        SkillState::update(&path, |s| {
            s.set_created("deploy", CreatedBy::Agent, 100);
            s.pin("deploy", true);
        })
        .unwrap();
        assert_eq!(
            SkillState::load(&path).entry("deploy"),
            SkillEntry {
                created_by: CreatedBy::Agent,
                pinned: true,
                created: Some(100),
            }
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""created_by": "agent""#), "{text}");
        let names: Vec<String> = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!names.iter().any(|n| n.ends_with(".tmp")), "{names:?}");
    }

    #[test]
    fn a_skill_the_file_does_not_list_is_the_users_and_locked() {
        let tmp = tempfile::tempdir().unwrap();
        let state = SkillState::load(&tmp.path().join(FILE));
        assert_eq!(state.entry("anything").created_by, CreatedBy::User);
        assert!(state.lock("anything", &SkillSource::Project).is_some());
        assert!(!state.agent_made("anything"));
    }

    #[test]
    fn only_unpinned_agent_skills_of_the_users_own_roots_are_unlocked() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = SkillState::load(&tmp.path().join(FILE));
        state.set_created("mine", CreatedBy::Agent, 1);
        state.set_created("reviewed", CreatedBy::Review, 1);
        assert_eq!(state.lock("mine", &SkillSource::Project), None);
        assert_eq!(state.lock("reviewed", &SkillSource::Home), None);
        state.pin("mine", true);
        assert_eq!(state.lock("mine", &SkillSource::Project), Some("it is pinned"));
        state.pin("mine", false);
        for source in [
            SkillSource::Builtin,
            SkillSource::Compat,
            SkillSource::Package("p".into()),
            SkillSource::CommandLine,
        ] {
            assert!(state.lock("mine", &source).is_some(), "{source:?}");
        }
    }

    #[test]
    fn a_broken_file_is_never_overwritten_and_nothing_made_of_it_is_trusted() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(FILE);
        std::fs::write(&path, "{not json").unwrap();
        assert!(SkillState::update(&path, |s| s.pin("x", true)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
        assert!(SkillState::load(&path).agent_made("x"));
    }

    fn make(root: &SkillRoot, folder: &str, name: &str) {
        let dir = root.path.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: d\n---\nbody\n"),
        )
        .unwrap();
    }

    #[test]
    fn archiving_sets_the_entry_aside_so_a_skill_written_later_under_the_name_is_the_users() {
        let tmp = tempfile::tempdir().unwrap();
        let root = SkillRoot::new(tmp.path().join(".azazel").join("skills"), SkillSource::Project);
        let state_file = path_for_root(&root).unwrap();
        make(&root, "deploy", "deploy");
        SkillState::update(&state_file, |s| s.set_created("deploy", CreatedBy::Agent, 1)).unwrap();

        archive(&root, "deploy", 1_795_824_000).unwrap();
        assert_eq!(
            SkillState::load(&state_file).entry("deploy").created_by,
            CreatedBy::User
        );

        // The user writes their own `deploy`: locked, not the agent's.
        make(&root, "deploy", "deploy");
        let state = SkillState::load(&state_file);
        assert_eq!(
            state.lock("deploy", &SkillSource::Project),
            Some("it was written by the user")
        );
        // Restoring would put the agent's entry on the user's skill: refused.
        let archived = skills::find_archived(&root, "deploy").unwrap();
        let err = restore(&root, &archived).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");

        // Without the user's skill the entry comes back with the folder.
        std::fs::remove_dir_all(root.path.join("deploy")).unwrap();
        restore(&root, &archived).unwrap();
        assert_eq!(
            SkillState::load(&state_file).entry("deploy").created_by,
            CreatedBy::Agent
        );
    }

    #[test]
    fn use_counts_go_to_their_own_file_and_never_into_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let root = SkillRoot::new(
            tmp.path().join("p").join(".azazel").join("skills"),
            SkillSource::Project,
        );
        make(&root, "a", "a");
        let skill = skills::discover(std::slice::from_ref(&root))
            .skills
            .remove("a")
            .unwrap();
        let file = tmp.path().join("home").join("skill-usage.json");
        record_use(&file, &skill);
        record_use(&file, &skill);
        assert_eq!(usage(&file)["a"].uses, 2);
        assert!(usage(&file)["a"].last_used.is_some());
        assert!(!tmp.path().join("p").join(".azazel").join(FILE).exists());
    }
}
