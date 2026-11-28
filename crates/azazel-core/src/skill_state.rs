//! Who made each skill and how it has been used, kept in a sidecar file so the skill files the
//! user wrote are never rewritten. Project skills use `<project>/.azazel/skills-state.json`, user
//! skills `<home>/skills-state.json`; both sit beside the `skills` directory they describe.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::skills::{Skill, SkillRoot, SkillSource};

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
    pub uses: u64,
    /// Seconds since the Unix epoch.
    pub last_used: Option<i64>,
    pub created: Option<i64>,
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

/// Counts one use of `skill` in its state file. Skills that are not the user's own (built-in,
/// package) have none. A failure is logged: counting never stops a skill from loading.
pub fn record_use(skill: &Skill) {
    if let Some(path) = path_for_skill(skill)
        && let Err(e) = SkillState::update(&path, |state| state.record_use(&skill.name, now()))
    {
        tracing::warn!("{}: {e}", path.display());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillState {
    path: PathBuf,
    skills: BTreeMap<String, SkillEntry>,
    /// The file exists but is not valid; saving would destroy what it holds.
    unreadable: bool,
}

/// Programs and sub-agents of one process share these files; every change reads the file again
/// under this lock, so two of them never overwrite each other's counts.
static UPDATE: Mutex<()> = Mutex::new(());

impl SkillState {
    /// A missing file is an empty state.
    pub fn load(path: &Path) -> SkillState {
        let mut state = SkillState {
            path: path.to_path_buf(),
            ..SkillState::default()
        };
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(skills) => state.skills = skills,
                Err(e) => {
                    tracing::warn!("{}: {e}; skill usage is not recorded", path.display());
                    state.unreadable = true;
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!("{}: {e}; skill usage is not recorded", path.display());
                state.unreadable = true;
            }
        }
        state
    }

    /// Loads `path`, applies `change` and saves, holding the process-wide lock.
    pub fn update<R>(path: &Path, change: impl FnOnce(&mut SkillState) -> R) -> io::Result<R> {
        let _held = UPDATE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = SkillState::load(path);
        let out = change(&mut state);
        state.save()?;
        Ok(out)
    }

    /// What is known of `name`; a skill the file does not list is the user's.
    pub fn entry(&self, name: &str) -> SkillEntry {
        self.skills.get(name).cloned().unwrap_or_default()
    }

    pub fn record_use(&mut self, name: &str, now: i64) {
        let entry = self.skills.entry(name.to_string()).or_default();
        entry.uses += 1;
        entry.last_used = Some(now);
    }

    pub fn pin(&mut self, name: &str, pinned: bool) {
        self.skills.entry(name.to_string()).or_default().pinned = pinned;
    }

    pub fn set_created(&mut self, name: &str, by: CreatedBy, now: i64) {
        let entry = self.skills.entry(name.to_string()).or_default();
        entry.created_by = by;
        entry.created = Some(now);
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

    /// Written to a temporary file in the same directory, then renamed into place.
    pub fn save(&self) -> io::Result<()> {
        if self.unreadable {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not valid; fix or delete it", self.path.display()),
            ));
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = self.path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(&self.skills).map_err(io::Error::other)?;
        std::fs::write(&temp, text)
            .and_then(|()| std::fs::rename(&temp, &self.path))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips_through_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(FILE);
        SkillState::update(&path, |s| {
            s.set_created("deploy", CreatedBy::Agent, 100);
            s.record_use("deploy", 200);
            s.record_use("deploy", 300);
            s.pin("deploy", true);
        })
        .unwrap();
        let entry = SkillState::load(&path).entry("deploy");
        assert_eq!(
            entry,
            SkillEntry {
                created_by: CreatedBy::Agent,
                pinned: true,
                uses: 2,
                last_used: Some(300),
                created: Some(100),
            }
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""created_by": "agent""#), "{text}");
        assert!(!tmp.path().join("skills-state.json.tmp").exists());
    }

    #[test]
    fn a_skill_the_file_does_not_list_is_the_users_and_locked() {
        let tmp = tempfile::tempdir().unwrap();
        let state = SkillState::load(&tmp.path().join(FILE));
        assert_eq!(state.entry("anything").created_by, CreatedBy::User);
        assert!(state.lock("anything", &SkillSource::Project).is_some());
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
    fn a_broken_file_is_never_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(FILE);
        std::fs::write(&path, "{not json").unwrap();
        assert!(SkillState::update(&path, |s| s.record_use("x", 1)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
    }
}
