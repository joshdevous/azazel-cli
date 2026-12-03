//! The skill curator: marks skills nobody uses as stale and archives the unused ones an agent or a
//! review made. It reads files only; it asks no model and costs no tokens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::SkillsConfig;
use crate::skill_state::{self, SkillState, UsageEntry};
use crate::skills::{self, Skill, SkillRoot};

const DAY: i64 = 86_400;

/// When a skill was last in use: its last use, else when it was made, else its file's age.
pub fn last_active(skill: &Skill, state: &SkillState, used: &UsageEntry) -> Option<i64> {
    used.last_used.or(state.entry(&skill.name).created).or_else(|| {
        let modified = std::fs::metadata(skill.dir.join("SKILL.md"))
            .ok()?
            .modified()
            .ok()?;
        i64::try_from(modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()).ok()
    })
}

/// How a run starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// At start: skipped for a root that was curated less than a day ago, or when nothing would move.
    Daily,
    /// By hand.
    Now,
    /// By hand, changing nothing.
    DryRun,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurateReport {
    /// Unused for `stale_days`; nothing moves.
    pub stale: Vec<String>,
    /// Moved to `.archive` (with `DryRun`: what would move).
    pub archived: Vec<String>,
    /// Archiving that failed, as `name: reason`.
    pub failed: Vec<String>,
}

/// Curates the skills of every root that has a state file. `lock_of` gives the lock file of a
/// state file (see [`skill_state::lock_file`]).
pub fn curate(
    roots: &[SkillRoot],
    lock_of: impl Fn(&Path) -> PathBuf,
    usage: &BTreeMap<String, UsageEntry>,
    cfg: &SkillsConfig,
    now: i64,
    when: When,
) -> CurateReport {
    let mut report = CurateReport::default();
    if when == When::Daily && cfg.archive_days == 0 {
        return report; // stale skills are only listed, so there is nothing to do at start
    }
    for root in roots {
        let Some(path) = skill_state::path_for_root(root) else {
            continue;
        };
        let state = SkillState::load(&path);
        if when == When::Daily && state.curated().is_some_and(|at| now - at < DAY) {
            continue;
        }
        let set = skills::discover(std::slice::from_ref(root));
        if set.skills.is_empty() {
            continue;
        }
        let lock = lock_of(&path);
        for skill in set.skills.values() {
            let used = usage.get(&skill.name).cloned().unwrap_or_default();
            let Some(idle) = last_active(skill, &state, &used).map(|at| now - at) else {
                continue;
            };
            if cfg.stale_days > 0 && idle > i64::from(cfg.stale_days) * DAY {
                report.stale.push(skill.name.clone());
            }
            if cfg.archive_days > 0
                && idle > i64::from(cfg.archive_days) * DAY
                && state.lock(&skill.name, &skill.source).is_none()
            {
                match when {
                    When::DryRun => report.archived.push(skill.name.clone()),
                    _ => match skill_state::archive(root, &lock, &skill.name, now) {
                        Ok(_) => report.archived.push(skill.name.clone()),
                        Err(e) => report.failed.push(format!("{}: {e}", skill.name)),
                    },
                }
            }
        }
        if when != When::DryRun
            && let Err(e) = SkillState::update(&path, &lock, |s| s.set_curated(now))
        {
            tracing::warn!("{}: {e}", path.display());
        }
    }
    report
}

impl CurateReport {
    pub fn text(&self, dry_run: bool) -> String {
        let list = |names: &[String]| names.join(", ");
        let mut out = Vec::new();
        if !self.stale.is_empty() {
            out.push(format!("stale: {}", list(&self.stale)));
        }
        if !self.archived.is_empty() {
            let verb = if dry_run { "would archive" } else { "archived" };
            out.push(format!("{verb}: {}", list(&self.archived)));
        }
        for failed in &self.failed {
            out.push(format!("could not archive {failed}"));
        }
        match out.is_empty() {
            true => "nothing to curate".to_string(),
            false => out.join("\n"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_state::CreatedBy;
    use crate::skills::SkillSource;

    const NOW: i64 = 1_000 * DAY;

    fn make(tmp: &Path, name: &str) {
        let dir = tmp.join("skills").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: d\n---\nbody\n"),
        )
        .unwrap();
    }

    /// Skills `mine` (user), `made` (agent), `kept` (agent, pinned), all last used `idle` days ago.
    fn setup(tmp: &Path, idle: i64) -> (SkillRoot, BTreeMap<String, UsageEntry>) {
        for n in ["mine", "made", "kept"] {
            make(tmp, n);
        }
        let state = tmp.join(skill_state::FILE);
        SkillState::update(&state, &tmp.join("lock"), |s| {
            s.set_created("made", CreatedBy::Agent, 0);
            s.set_created("kept", CreatedBy::Agent, 0);
            s.pin("kept", true);
        })
        .unwrap();
        // `made` has no seal, so it counts as changed by hand; seal it as `skill_write` would.
        let text = std::fs::read_to_string(tmp.join("skills/made/SKILL.md")).unwrap();
        SkillState::update(&state, &tmp.join("lock"), |s| s.seal("made", &text)).unwrap();
        let root = SkillRoot {
            path: tmp.join("skills"),
            source: SkillSource::Project,
            model_invocable: None,
            single: false,
            hooks: false,
        };
        let at = Some(NOW - idle * DAY);
        let usage = ["mine", "made", "kept"]
            .map(|n| {
                (
                    n.to_string(),
                    UsageEntry {
                        uses: 1,
                        last_used: at,
                    },
                )
            })
            .into();
        (root, usage)
    }

    fn cfg(stale: u32, archive: u32) -> SkillsConfig {
        SkillsConfig {
            stale_days: stale,
            archive_days: archive,
            ..Default::default()
        }
    }

    fn run(
        root: &SkillRoot,
        usage: &BTreeMap<String, UsageEntry>,
        c: &SkillsConfig,
        now: i64,
        when: When,
    ) -> CurateReport {
        let lock = root.path.join("lock");
        curate(std::slice::from_ref(root), |_| lock.clone(), usage, c, now, when)
    }

    #[test]
    fn stale_skills_are_marked_and_nothing_moves() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, usage) = setup(tmp.path(), 70);
        let report = run(&root, &usage, &cfg(60, 0), NOW, When::Now);
        assert_eq!(report.stale, ["kept", "made", "mine"]);
        assert!(report.archived.is_empty());
        assert!(tmp.path().join("skills/made").is_dir());
        assert!(run(&root, &usage, &cfg(100, 0), NOW, When::Now).stale.is_empty());
    }

    #[test]
    fn only_unpinned_agent_skills_are_archived() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, usage) = setup(tmp.path(), 100);
        let dry = run(&root, &usage, &cfg(60, 90), NOW, When::DryRun);
        assert_eq!(dry.archived, ["made"]);
        assert!(tmp.path().join("skills/made").is_dir());
        let report = run(&root, &usage, &cfg(60, 90), NOW, When::Now);
        assert_eq!(report.archived, ["made"]);
        assert!(!tmp.path().join("skills/made").exists());
        assert!(tmp.path().join("skills/mine").is_dir() && tmp.path().join("skills/kept").is_dir());
    }

    #[test]
    fn the_start_run_happens_once_a_day() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, usage) = setup(tmp.path(), 100);
        let c = cfg(60, 90);
        assert_eq!(run(&root, &usage, &c, NOW, When::Daily).archived, ["made"]);
        assert_eq!(
            SkillState::load(&tmp.path().join(skill_state::FILE)).curated(),
            Some(NOW)
        );
        make(tmp.path(), "later");
        let text = std::fs::read_to_string(tmp.path().join("skills/later/SKILL.md")).unwrap();
        SkillState::update(
            &tmp.path().join(skill_state::FILE),
            &root.path.join("lock"),
            |s| {
                s.set_created("later", CreatedBy::Agent, 0);
                s.seal("later", &text);
            },
        )
        .unwrap();
        let usage: BTreeMap<String, UsageEntry> = [(
            "later".to_string(),
            UsageEntry {
                uses: 1,
                last_used: Some(0),
            },
        )]
        .into();
        assert!(
            run(&root, &usage, &c, NOW + DAY - 1, When::Daily)
                .archived
                .is_empty()
        );
        assert_eq!(run(&root, &usage, &c, NOW + DAY, When::Daily).archived, ["later"]);
    }
}
