//! `cargo xtask check [--base <ref>] [--all]`: the fast check before a change is handed over.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// The directory of the package a changed file belongs to, `None` for a file outside any.
fn package_dir(file: &str) -> Option<String> {
    let mut parts = file.split('/');
    match (parts.next()?, parts.next()?, parts.next()) {
        ("crates", name, Some(_)) => Some(format!("crates/{name}")),
        ("xtask", "docs-check", Some(_)) => Some("xtask/docs-check".into()),
        ("xtask", _, _) => Some("xtask".into()),
        _ => None,
    }
}

/// The package directories to check for `files`, sorted; `None` when the whole workspace is meant
/// because the root manifest or lockfile changed.
fn changed_dirs(files: &[String]) -> Option<Vec<String>> {
    if files.iter().any(|f| f == "Cargo.toml" || f == "Cargo.lock") {
        return None;
    }
    let mut dirs: Vec<String> = files.iter().filter_map(|f| package_dir(f)).collect();
    dirs.sort();
    dirs.dedup();
    Some(dirs)
}

/// The `name` under `[package]` of the manifest in `dir`, `None` when it has none (a deleted crate).
fn package_name(root: &Path, dir: &str) -> Option<String> {
    let manifest = std::fs::read_to_string(root.join(dir).join("Cargo.toml")).ok()?;
    let package = manifest.split("[package]").nth(1)?;
    package.lines().find_map(|line| {
        let value = line.trim().strip_prefix("name")?.trim_start().strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_string())
    })
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).current_dir(root).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Files changed since the merge-base with `base`, uncommitted and new ones included; `None`
/// without a merge-base.
fn changed_files(root: &Path, base: &str) -> Option<Vec<String>> {
    let merge_base = git(root, &["merge-base", base, "HEAD"])?;
    let diff = git(root, &["diff", "--name-only", merge_base.trim()])?;
    let new = git(root, &["ls-files", "--others", "--exclude-standard"])?;
    Some(diff.lines().chain(new.lines()).map(str::to_string).collect())
}

struct Step {
    name: String,
    passed: bool,
    took: Duration,
    output: String,
}

fn step(root: &Path, name: &str, args: &[&str]) -> Step {
    eprintln!("==> {name}");
    let started = Instant::now();
    let result = Command::new(env!("CARGO")).args(args).current_dir(root).output();
    let (passed, output) = match result {
        Ok(out) => (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        ),
        Err(e) => (false, format!("could not run cargo: {e}")),
    };
    Step {
        name: name.to_string(),
        passed,
        took: started.elapsed(),
        output,
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut base = "main".to_string();
    let mut all = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--all" => all = true,
            "--base" => base = args.next().context("--base needs a ref")?.clone(),
            other => bail!("unknown flag `{other}`; usage: cargo xtask check [--base <ref>] [--all]"),
        }
    }
    let packages: Option<Vec<String>> = if all {
        None
    } else {
        changed_files(root, &base)
            .and_then(|files| changed_dirs(&files))
            .map(|dirs| dirs.iter().filter_map(|d| package_name(root, d)).collect())
    };
    let scope: Vec<&str> = match &packages {
        Some(names) => names.iter().flat_map(|n| ["-p", n.as_str()]).collect(),
        None => vec!["--workspace"],
    };
    let mut steps = vec![step(root, "fmt", &["fmt", "--all", "--", "--check"])];
    if packages.as_ref().is_some_and(Vec::is_empty) {
        println!("no package changed since {base}; skipping clippy and tests");
    } else {
        let mut clippy = vec!["clippy"];
        clippy.extend(&scope);
        clippy.extend(["--all-targets", "--", "-D", "warnings"]);
        steps.push(step(root, "clippy", &clippy));
        let mut test = vec!["test"];
        test.extend(&scope);
        steps.push(step(root, "test", &test));
    }
    steps.push(step(
        root,
        "build --no-default-features",
        &["build", "--no-default-features", "-p", "azazel-cli"],
    ));
    steps.push(step(
        root,
        "docs-check",
        &["run", "--quiet", "--package", "docs-check"],
    ));

    println!();
    for s in &steps {
        let verdict = if s.passed { "PASS" } else { "FAIL" };
        println!("{verdict}  {}  ({:.1}s)", s.name, s.took.as_secs_f64());
    }
    for s in steps.iter().filter(|s| !s.passed) {
        let lines: Vec<&str> = s.output.lines().collect();
        println!("\n--- {}: last {} lines ---", s.name, lines.len().min(60));
        println!("{}", lines[lines.len().saturating_sub(60)..].join("\n"));
    }
    if steps.iter().any(|s| !s.passed) {
        bail!("the check failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn files(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn changed_files_map_to_package_directories() {
        let dirs = changed_dirs(&files(&[
            "crates/azazel-core/src/config.rs",
            "crates/azazel-core/tests/it/a.rs",
            "xtask/src/main.rs",
            "xtask/docs-check/src/main.rs",
            "docs/tui.md",
        ]));
        assert_eq!(
            dirs,
            Some(files(&["crates/azazel-core", "xtask", "xtask/docs-check"]))
        );
    }

    #[test]
    fn a_root_manifest_change_means_the_whole_workspace() {
        assert_eq!(changed_dirs(&files(&["crates/a/src/lib.rs", "Cargo.lock"])), None);
        assert_eq!(changed_dirs(&files(&["Cargo.toml"])), None);
    }

    #[test]
    fn the_package_name_comes_from_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("crates/x")).unwrap();
        std::fs::write(
            dir.path().join("crates/x/Cargo.toml"),
            "[package]\nname = \"azazel-x\"\nversion.workspace = true\n",
        )
        .unwrap();
        assert_eq!(package_name(dir.path(), "crates/x"), Some("azazel-x".into()));
        assert_eq!(package_name(dir.path(), "crates/gone"), None);
    }
}
