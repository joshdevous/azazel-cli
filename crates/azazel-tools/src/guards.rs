//! Guards on the quality of a turn, in every permission mode: the lead that calls its work done
//! without having run anything is sent back once (done-check), a tool call that keeps failing or
//! goes round in a cycle gets a note and then a refusal (loop guard, [`crate::loop_guard`]), and a
//! reply that loops is stopped as it is written (runaway, [`azazel_core::runaway`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use azazel_agent::{AgentInfo, ToolOutput};
use azazel_ai::Block;
use azazel_core::runaway::Runaway;
use azazel_core::{
    Attended, Event, EventHandler, EventKind, ExtCtx, ExtError, Extension, Level, Outcome, PermissionState,
    Registrar, StartSource, Ui,
};
use serde_json::Value;

use crate::check::Checks;
use crate::format::words;
use crate::loop_guard::{Kind, LoopGuard, LoopLimits, Verdict};
use crate::util::display_path;

/// Files named in the done-check message.
const MAX_NAMED: usize = 5;

/// Files that are prose: changing one leaves nothing to build or test.
const PROSE: &[&str] = &["md", "mdx", "markdown", "txt", "rst", "adoc", "org"];

/// Programs that are a check whatever their arguments: test runners, compilers, linters, type
/// checkers and build tools.
const CHECKERS: &[&str] = &[
    "actionlint",
    "ava",
    "biome",
    "cargo-clippy",
    "cargo-nextest",
    "cc",
    "clang",
    "clang++",
    "clang-tidy",
    "credo",
    "ctest",
    "cypress",
    "detekt",
    "dialyzer",
    "eslint",
    "flake8",
    "g++",
    "gcc",
    "gmake",
    "golangci-lint",
    "hadolint",
    "javac",
    "jest",
    "ktlint",
    "luacheck",
    "make",
    "mocha",
    "msbuild",
    "mypy",
    "nextest",
    "ninja",
    "nmake",
    "nox",
    "oxlint",
    "phpstan",
    "phpunit",
    "playwright",
    "psalm",
    "py.test",
    "pylint",
    "pyflakes",
    "pyright",
    "pytest",
    "rspec",
    "rubocop",
    "ruff",
    "rustc",
    "selene",
    "shellcheck",
    "staticcheck",
    "stylelint",
    "swiftlint",
    "tox",
    "tsc",
    "tsgo",
    "ty",
    "unittest",
    "vitest",
    "vue-tsc",
    "xcodebuild",
    "yamllint",
    "zizmor",
];

/// Programs that run what the project names: one of their first arguments has to say that it
/// builds, tests or checks, or runs the program.
const RUNNERS: &[&str] = &[
    "bazel", "bun", "cabal", "cargo", "composer", "dart", "deno", "dotnet", "dune", "flutter", "go",
    "gradle", "gradlew", "hatch", "invoke", "just", "lerna", "meson", "mix", "moon", "mvn", "mvnw", "npm",
    "nx", "pdm", "pnpm", "rake", "rye", "sbt", "stack", "swift", "task", "turbo", "yarn", "zig",
];

/// What an argument of a runner, or the name of a script, says when it is a check. A word is cut
/// at everything that is not a letter or a digit first: `test:unit`, `run-tests.sh`.
const KEYWORDS: &[&str] = &[
    "analyze",
    "assemble",
    "bench",
    "build",
    "check",
    "checks",
    "clippy",
    "compile",
    "e2e",
    "integration",
    "lint",
    "nextest",
    "package",
    "run",
    "runtest",
    "spec",
    "specs",
    "start",
    "test",
    "testing",
    "tests",
    "tsc",
    "typecheck",
    "unit",
    "validate",
    "verify",
    "vet",
];

/// Programs that run a script: with one, the script is being tried out.
const INTERPRETERS: &[&str] = &[
    "bash",
    "bun",
    "deno",
    "lua",
    "luau",
    "node",
    "perl",
    "php",
    "powershell",
    "pwsh",
    "py",
    "python",
    "python3",
    "ruby",
    "sh",
    "ts-node",
    "tsx",
    "zsh",
];

/// The interpreters that are shells: what follows their `-c` is a command line of its own.
const SHELLS: &[&str] = &["bash", "sh", "zsh", "pwsh", "powershell"];

/// Words in front of the program that do not change what is run.
const WRAPPERS: &[&str] = &[
    "sudo", "time", "env", "nice", "npx", "pnpx", "bunx", "uvx", "exec", "call", "command", "nohup",
];

/// Programs that run something else when their next word is the one given: `uv run pytest`.
const RUN_WRAPPERS: &[(&str, &str)] = &[
    ("uv", "run"),
    ("poetry", "run"),
    ("pipenv", "run"),
    ("pdm", "run"),
    ("hatch", "run"),
    ("rye", "run"),
    ("bundle", "exec"),
    ("python", "-m"),
    ("python3", "-m"),
    ("py", "-m"),
    ("cmd", "/c"),
];

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `command` with its white space collapsed and without what only shapes its output (a
/// trailing `2>&1`, a last `| tail` or `| head`), so that the same command asked for twice is
/// the same command.
pub fn normalise(command: &str) -> String {
    let mut normal = command.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = normal.len();
        let filter = normal.rfind('|').filter(|&at| {
            let shown = normal[at + 1..].trim_start();
            let program = shown.split(' ').next().unwrap_or_default();
            // Not `||`, and nothing but the filter after it.
            at > 0 && !normal[..at].ends_with('|') && matches!(program, "tail" | "head")
        });
        if let Some(at) = filter {
            normal.truncate(at);
        }
        for redirect in ["2>&1", "2>/dev/null", "2>$null"] {
            if let Some(kept) = normal.trim_end().strip_suffix(redirect).map(str::len) {
                normal.truncate(kept);
            }
        }
        normal.truncate(normal.trim_end().len());
        if normal.len() == before {
            return normal;
        }
    }
}

/// The name of a program as the tables have it: without its directory and its extension.
fn program_name(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_ascii_lowercase();
    for extension in [".exe", ".cmd", ".bat", ".ps1", ".sh"] {
        if let Some(stem) = name.strip_suffix(extension) {
            return stem.to_string();
        }
    }
    name
}

fn has_keyword(word: &str) -> bool {
    word.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|piece| KEYWORDS.contains(&piece.to_ascii_lowercase().as_str()))
}

/// Whether `word` names a program of the project itself: a path from here, `./run.sh`.
fn is_local(word: &str) -> bool {
    ["./", ".\\", "../", "..\\"]
        .iter()
        .any(|prefix| word.starts_with(prefix))
}

/// Whether one simple command (no `&&`, no pipe) builds, tests or lints, or runs the program.
fn simple_is_check(words: &[String], verify: &[String]) -> bool {
    let mut words = words
        .iter()
        .map(String::as_str)
        // `FOO=bar cmd`, and PowerShell's call operator.
        .skip_while(|word| *word == "&" || (word.contains('=') && !word.starts_with('-')))
        .peekable();
    // The program, behind whatever only passes it on: `named` when a runner was told to run
    // it, `pathed` when it was given with its directory, `local` when that is the project's.
    let (mut program, mut named, mut pathed, mut local) = (String::new(), false, false, false);
    while let Some(word) = words.next() {
        program = program_name(word);
        pathed = word.contains(['/', '\\']);
        local = is_local(word);
        let passes_on = RUN_WRAPPERS.iter().any(|(wrapper, then)| {
            program == *wrapper && words.next_if(|next| next.eq_ignore_ascii_case(then)).is_some()
        });
        if !passes_on && !WRAPPERS.contains(&program.as_str()) {
            break;
        }
        named |= passes_on;
        program.clear();
    }
    if program.is_empty() {
        return false;
    }
    if CHECKERS.contains(&program.as_str()) || local {
        return true;
    }
    let rest: Vec<&str> = words.collect();
    let arguments = || rest.iter().filter(|word| !word.starts_with('-')).take(3);
    if RUNNERS.contains(&program.as_str()) && arguments().any(|word| has_keyword(word)) {
        return true;
    }
    if INTERPRETERS.contains(&program.as_str()) {
        // The first word that is not a flag is the script. `-c` and its kind take a program
        // text instead: a shell's is a command line, anything else's is not a check.
        for (at, word) in rest.iter().enumerate() {
            let inline = ["-c", "-lc", "-e", "-p", "--eval", "--print", "-command"]
                .iter()
                .any(|flag| word.eq_ignore_ascii_case(flag));
            if inline {
                return SHELLS.contains(&program.as_str())
                    && rest.get(at + 1).is_some_and(|line| is_check(line, verify));
            }
            if !word.starts_with('-') {
                return word.contains(['.', '/', '\\']) || has_keyword(word);
            }
        }
        return false;
    }
    // A script named for what it does, given by its path or handed to a runner.
    (named || pathed) && has_keyword(&program)
}

/// Whether `command` shows that a change works: it is, or contains, one of the project's check
/// commands (`verify`), or one of its parts builds, tests, lints or runs something.
pub fn is_check(command: &str, verify: &[String]) -> bool {
    let normal = normalise(command);
    if verify
        .iter()
        .map(|check| normalise(check))
        .any(|check| !check.is_empty() && normal.contains(&check))
    {
        return true;
    }
    command
        .split(['\n', ';', '|', '&'])
        .map(words)
        .filter(|words| !words.is_empty())
        .any(|words| {
            // `cmake --build` and `node --test` say it in a flag.
            let flagged = words.iter().any(|word| word == "--build" || word == "--test");
            flagged || simple_is_check(&words, verify)
        })
}

/// Where `agent` works: its own directory when it has one (a worktree), else the session's.
fn cwd_of(ctx: &ExtCtx, agent: &AgentInfo) -> PathBuf {
    ctx.services
        .get::<PermissionState>()
        .map_or_else(|| ctx.cwd.clone(), |permissions| permissions.cwd_of(agent))
}

/// Whether a result is a failure: the call returned an error, or it was a `shell` or `eval`
/// command that could not be run, was killed or timed out, or ended with a code other than 0.
/// Other tools report an exit code too (`pty` reads the one of a program the agent watches), and
/// for them it is data, not a failed call.
fn failed(tool: &str, is_error: bool, details: Option<&Value>) -> bool {
    let code = details
        .and_then(|details| details.get("exit_code"))
        .and_then(Value::as_i64);
    is_error || (matches!(tool, "shell" | "eval") && code.is_some_and(|code| code != 0))
}

fn is_prose(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| PROSE.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Whether the code the session changed has been checked since: `None` until a file other than
/// prose is changed, then `Some(false)` until a check runs, and `Some(true)` after it, until the
/// next change. Registered as a service for the status line and the RPC state; unlike the
/// done-check it spans prompts, and it counts the changes and checks of every agent.
#[derive(Default)]
pub struct Verification(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    /// `None` while nothing has been changed, else whether a check ran after the last change.
    checked: Option<bool>,
    /// How many changes were made, to tell a check that ran over all of them from one that
    /// another agent's change overtook.
    edits: u64,
}

impl Verification {
    /// `None` while nothing has been changed, else whether a check ran after the last change.
    pub fn state(&self) -> Option<bool> {
        locked(&self.0).checked
    }

    /// A file was changed.
    fn edited(&self) {
        let mut checks = locked(&self.0);
        checks.checked = Some(false);
        checks.edits += 1;
    }

    /// The number of changes so far: taken when a check starts, for [`Verification::checked`].
    fn edits(&self) -> u64 {
        locked(&self.0).edits
    }

    /// A check ran. It says nothing about code that was never changed, nor about a change made
    /// after the check began (`since` is [`Verification::edits`] when it did): another agent may
    /// have edited meanwhile, and the check did not see that. Returns whether it counted.
    fn checked(&self, since: u64) -> bool {
        let mut checks = locked(&self.0);
        if checks.edits != since {
            return false;
        }
        if checks.checked.is_some() {
            checks.checked = Some(true);
        }
        true
    }

    /// A session starts: nothing has been changed in it.
    fn reset(&self) {
        let mut checks = locked(&self.0);
        checks.checked = None;
        checks.edits += 1;
    }
}

/// What the guards know of the prompt being worked on.
#[derive(Default)]
struct Prompt {
    /// The `shell` commands being run, normalised: `(agent id, call id)`.
    /// With the number of changes made when the call began.
    calls: HashMap<(String, String), (String, u64)>,
    /// The files changed since a check last ran, in the order they were first changed.
    unverified: Vec<PathBuf>,
    /// What each agent has called this prompt, for the loop guard: by agent id, with the
    /// directory the agent works in.
    loops: HashMap<String, (PathBuf, LoopGuard)>,
    /// The calls the loop guard let through and has not seen end: `(agent id, call id)`.
    running: HashMap<(String, String), Running>,
    /// In how many turns the loop guard refused an agent a call where nobody was attached to see
    /// it, and whether it has in the current one. An unattended run gives the model one more
    /// turn after the first, however many calls of one reply were refused.
    refused: HashMap<String, Refusals>,
    /// Agents the loop guard refused twice, and why; an unattended run ends at their next turn.
    tripped: HashMap<String, String>,
    /// The lead has been sent back by the done-check.
    asked: bool,
}

#[derive(Default)]
struct Refusals {
    turns: u32,
    this_turn: bool,
}

/// A call the loop guard let through.
struct Running {
    kind: Kind,
    /// What the guard compares: the call's input, or for `shell` its normalised command.
    input: Value,
    /// What [`Verdict::Warn`] said, for the result.
    warning: Option<String>,
}

struct Guards {
    done_check: bool,
    limits: LoopLimits,
    stop: bool,
    verify: Vec<String>,
    prompt: Mutex<Prompt>,
    verified: Arc<Verification>,
}

impl Guards {
    /// A `shell` call ended: when it was a check, the changes before it have been checked.
    fn shell_ended(&self, agent: &str, call_id: &str) {
        let mut prompt = locked(&self.prompt);
        let Some((command, edits)) = prompt.calls.remove(&(agent.to_string(), call_id.to_string())) else {
            return;
        };
        // A failed check still counts: it looked at the code. One that another agent's edit
        // overtook did not look at that edit, which stays open.
        if is_check(&command, &self.verify) && self.verified.checked(edits) {
            prompt.unverified.clear();
        }
    }

    /// A call is about to run. The loop guard may refuse it; with `stop`, an unattended run then
    /// ends at the agent's next turn.
    fn call_starts(
        &self,
        agent: &AgentInfo,
        call_id: &str,
        tool: &str,
        input: &Value,
        ctx: &ExtCtx,
    ) -> Outcome {
        let kind = Kind::of(tool);
        // The same command is the same call, however it is spaced and whatever shapes its output.
        // What changes what runs (the directory, the time allowed, running it in the background)
        // is part of the call; only the description is not.
        let mut input = input.clone();
        if tool == "shell"
            && let Some(fields) = input.as_object_mut()
        {
            fields.remove("description");
            if let Some(command) = fields.get("command").and_then(Value::as_str).map(normalise) {
                fields.insert("command".into(), Value::String(command));
            }
        }
        let mut prompt = locked(&self.prompt);
        let (_, guard) = prompt
            .loops
            .entry(agent.id.clone())
            .or_insert_with(|| (cwd_of(ctx, agent), LoopGuard::new(self.limits)));
        let warning = match guard.before(tool, kind, &input) {
            Verdict::Go => None,
            Verdict::Warn(warning) => Some(warning),
            Verdict::Block(mut reason) => {
                // Decided now, not when the run started: a session a schedule started is a
                // person's as soon as one is attached to it.
                let attended = ctx
                    .services
                    .get::<Attended>()
                    .is_some_and(|attended| attended.count() > 0);
                if self.stop && !attended {
                    let refused = prompt.refused.entry(agent.id.clone()).or_default();
                    if !refused.this_turn {
                        refused.this_turn = true;
                        refused.turns += 1;
                    }
                    if refused.turns == 1 {
                        reason.push_str(" Nobody is watching this run: the next refusal ends it.");
                    } else {
                        prompt
                            .tripped
                            .entry(agent.id.clone())
                            .or_insert_with(|| reason.clone());
                    }
                }
                return Outcome::Block { reason };
            }
            // A cap is no sign of being stuck: the agent is told and carries on without it.
            Verdict::Cap(reason) => return Outcome::Block { reason },
        };
        prompt.running.insert(
            (agent.id.clone(), call_id.to_string()),
            Running { kind, input, warning },
        );
        Outcome::Continue
    }

    /// A call ended: puts what the loop guard has to say at the end of its result.
    fn call_ended(&self, agent: &str, call_id: &str, tool: &str, output: &mut ToolOutput) {
        let mut prompt = locked(&self.prompt);
        let Some(running) = prompt.running.remove(&(agent.to_string(), call_id.to_string())) else {
            return;
        };
        let failed = failed(tool, output.is_error, output.details.as_ref());
        let result = output.text_content();
        let note = prompt
            .loops
            .get_mut(agent)
            .and_then(|(_, guard)| guard.after(tool, running.kind, &running.input, failed, &result));
        for text in running.warning.into_iter().chain(note) {
            output.content.push(Block::text(text));
        }
    }

    /// What the lead is told when it stops with changes nothing has checked, once per prompt.
    fn done_check(&self, ctx: &ExtCtx) -> Option<(String, String)> {
        if !self.done_check {
            return None;
        }
        let checks = ctx.services.get::<Checks>();
        let mut prompt = locked(&self.prompt);
        if prompt.asked {
            return None;
        }
        let open: Vec<String> = prompt
            .unverified
            .iter()
            .filter(|file| !checks.as_ref().is_some_and(|checks| checks.ran_clean(file)))
            .map(|file| display_path(&ctx.cwd, file))
            .collect();
        if open.is_empty() {
            return None;
        }
        prompt.asked = true;
        let mut named = open[..open.len().min(MAX_NAMED)].join(", ");
        if open.len() > MAX_NAMED {
            named.push_str(&format!(" and {} more", open.len() - MAX_NAMED));
        }
        let files = match open.len() {
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        };
        Some((
            format!(
                "<done-check>\n{files} changed in this turn and nothing has run since that shows the \
                 change works: {named}\n</done-check>\nThis is an automatic note, not a message from the \
                 user. Prove the change: run the project's tests, its build or its linter now and say what \
                 they showed. If nothing can check it, say plainly in your answer that the change is \
                 unverified."
            ),
            format!("done-check: {files} changed and nothing run since; the agent was asked to verify"),
        ))
    }
}

#[async_trait]
impl EventHandler for Guards {
    async fn handle(&self, event: &mut Event, ctx: &ExtCtx) -> Outcome {
        match event {
            Event::UserPrompt { .. } => *locked(&self.prompt) = Prompt::default(),
            // A new or cleared session has changed nothing. A resume (a fork, a move in the tree)
            // keeps the edits of this process, which still have to be checked.
            Event::SessionStart {
                source: StartSource::Startup | StartSource::Clear,
            } => {
                self.verified.reset();
            }
            Event::ToolCall {
                agent,
                call_id,
                tool,
                input,
                ..
            } => {
                let outcome = self.call_starts(agent, call_id, tool, input, ctx);
                // A refused call never ends, so nothing would take its entry out again.
                if matches!(outcome, Outcome::Continue)
                    && tool == "shell"
                    && let Some(command) = input.get("command").and_then(Value::as_str)
                {
                    let edits = self.verified.edits();
                    locked(&self.prompt)
                        .calls
                        .insert((agent.id.clone(), call_id.clone()), (normalise(command), edits));
                }
                return outcome;
            }
            Event::ToolResult {
                agent,
                call_id,
                tool,
                output,
            } => {
                if tool == "shell" {
                    self.shell_ended(&agent.id, call_id);
                }
                // A goal that was claimed done has had the project's checks and the verifier run
                // on it, whatever they said.
                if tool == "goal_done" {
                    let mut prompt = locked(&self.prompt);
                    prompt.unverified.clear();
                    let edits = self.verified.edits();
                    self.verified.checked(edits);
                }
                self.call_ended(&agent.id, call_id, tool, output);
            }
            // An unattended run whose loop guard refused a call ends here, as it does for a
            // spending limit: the run fails with the reason. Somebody who attached since is
            // the judge of the refusals instead.
            Event::TurnStart { agent } => {
                let mut prompt = locked(&self.prompt);
                if let Some(refused) = prompt.refused.get_mut(&agent.id) {
                    refused.this_turn = false;
                }
                if let Some(reason) = prompt.tripped.remove(&agent.id) {
                    let attended = ctx
                        .services
                        .get::<Attended>()
                        .is_some_and(|attended| attended.count() > 0);
                    if !attended {
                        return Outcome::Block {
                            reason: format!("Stopped: {reason}"),
                        };
                    }
                }
            }
            Event::FileChanged { agent, path, .. } => {
                let mut prompt = locked(&self.prompt);
                // An edit is progress for the agents that work in the same directory: what
                // failed before may work now, whoever made the change. An agent in a worktree of
                // its own changes nothing for the others.
                let dir = cwd_of(ctx, agent);
                for (_, guard) in prompt.loops.values_mut().filter(|(cwd, _)| *cwd == dir) {
                    guard.progress();
                }
                if !is_prose(path) {
                    self.verified.edited();
                    if !prompt.unverified.contains(path) {
                        prompt.unverified.push(path.clone());
                    }
                }
            }
            Event::Stop { agent, .. } if agent.depth == 0 => {
                if let Some((reason, summary)) = self.done_check(ctx) {
                    if let Some(ui) = ctx.services.get::<Ui>() {
                        ui.0.notify(Level::Info, &summary);
                    }
                    return Outcome::Block { reason };
                }
            }
            _ => {}
        }
        Outcome::Continue
    }
}

/// Registers the guards of `[guards]`. Load it after the checks on write, whose report comes
/// first when the lead stops, and before the goal.
pub struct GuardsExt {
    /// `guards.done_check`. Leave it off when the application runs the project's checks itself
    /// at every stop (`verify.on_stop`).
    pub done_check: bool,
    /// `guards.stuck_after`, `tool_fail_after`, `cycle_after`, `max_web_per_turn` and
    /// `max_spawns_per_turn`.
    pub limits: LoopLimits,
    /// A refusal for a repeated failure or a cycle ends the run: `guards.stop_unattended` in a
    /// run nobody watches (print mode, a schedule or trigger run), never in one a person answers.
    pub stop: bool,
    /// `guards.runaway`.
    pub runaway: bool,
    /// `verify.commands`: running one of them is a check, whatever it is called.
    pub verify: Vec<String>,
}

impl Extension for GuardsExt {
    fn id(&self) -> &str {
        "guards"
    }

    fn register(&self, r: &mut Registrar) -> Result<(), ExtError> {
        if self.runaway {
            r.service(Arc::new(Runaway));
        }
        // The handler always runs: the [`Verification`] it keeps is wanted whichever guards are on.
        let verified = Arc::new(Verification::default());
        r.service(verified.clone());
        let guards = Arc::new(Guards {
            done_check: self.done_check,
            limits: self.limits,
            stop: self.stop,
            verify: self.verify.clone(),
            prompt: Mutex::default(),
            verified,
        });
        for kind in [
            EventKind::SessionStart,
            EventKind::TurnStart,
            EventKind::UserPrompt,
            EventKind::ToolCall,
            EventKind::ToolResult,
            EventKind::FileChanged,
        ] {
            r.on(kind, guards.clone());
        }
        // The done check asks once per prompt.
        r.on_stop_bounded(guards.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_the_same_command_whatever_shapes_its_output() {
        assert_eq!(normalise("  cargo   test\t-p core "), "cargo test -p core");
        assert_eq!(normalise("cargo test 2>&1 | tail -n 20"), "cargo test");
        assert_eq!(normalise("cargo test 2>&1 | tail -20 | head -5"), "cargo test");
        assert_eq!(normalise("npm test 2>/dev/null"), "npm test");
        // What a filter in the middle does is part of the command.
        assert_eq!(
            normalise("cat log.txt | grep error | wc -l"),
            "cat log.txt | grep error | wc -l"
        );
        assert_eq!(normalise("ls || tail x"), "ls || tail x");
        assert_eq!(normalise(""), "");
    }

    #[test]
    fn builds_tests_linters_and_runs_of_the_program_are_checks() {
        let checks = [
            "cargo test",
            "cargo test --workspace 2>&1 | tail -n 30",
            "cd crates/core && cargo clippy --all-targets -- -D warnings",
            "cargo +nightly build --release",
            "cargo run -- --help",
            "RUSTFLAGS=-Dwarnings cargo check",
            "npm test",
            "npm run test:unit",
            "pnpm lint",
            "yarn typecheck",
            "npx tsc --noEmit",
            "npx vitest run",
            "pytest -q tests/test_api.py",
            "python -m pytest",
            "python3 -m unittest discover",
            "uv run pytest -x",
            "poetry run mypy src",
            "bundle exec rspec",
            "go test ./...",
            "go vet ./...",
            "make",
            "make -j8 all",
            "just check",
            "./gradlew build",
            "mvn -q verify",
            "dotnet test",
            "cmake --build build",
            "node --test",
            "ruff check .",
            "eslint src",
            "C:\\tools\\shellcheck.exe run.sh",
            "./scripts/run-tests.sh",
            "pwsh ./build.ps1",
            "python script.py",
            "node dist/index.js",
            "git status; cargo nextest run",
            "& .\\gradlew.bat assemble",
            "bash -c \"cargo test --quiet\"",
            "cmd /c npm test",
            "./a.out",
            "..\\target\\debug\\app.exe --version",
            "hatch run test",
        ];
        for command in checks {
            assert!(is_check(command, &[]), "{command}");
        }
        let others = [
            "ls -la",
            "git status",
            "git checkout -b test-branch",
            "cat tests/test_api.py",
            "rg build src",
            "cargo fmt",
            "cargo add serde",
            "npm install",
            "pip install pytest",
            "echo done",
            "cd build",
            "mkdir tests",
            "python -c \"print(1)\"",
            "python --version",
            "python -c \"import os.path\"",
            "bash -c \"ls -la\"",
            "test -f Cargo.toml",
            "npm ci",
            "cmake -S . -B build",
            "rm -rf target",
            "sed -i s/test/spec/ a.txt",
            "",
        ];
        for command in others {
            assert!(!is_check(command, &[]), "{command}");
        }
    }

    #[test]
    fn the_projects_own_check_commands_count_whatever_they_are_called() {
        let verify = ["tools/ok --all".to_string(), "  ".to_string()];
        assert!(is_check("tools/ok  --all", &verify));
        assert!(is_check("cd sub && tools/ok --all 2>&1 | tail -5", &verify));
        assert!(!is_check("tools/ok", &verify));
        assert!(!is_check("tools/ok --all", &[]));
        assert!(!is_check("ls", &verify));
    }

    #[test]
    fn a_shell_result_fails_by_its_exit_code_or_when_the_command_did_not_end() {
        let details = |code: Value| serde_json::json!({ "exit_code": code, "timed_out": false });
        assert!(!failed("shell", false, Some(&details(0.into()))));
        assert!(failed("shell", false, Some(&details(1.into()))));
        assert!(failed("eval", false, Some(&details((-1).into()))));
        // Killed or timed out: no code, and the tool says so.
        assert!(failed("shell", true, Some(&details(Value::Null))));
        // Moved to the background: still running.
        assert!(!failed(
            "shell",
            false,
            Some(&serde_json::json!({ "job_id": "job-1" }))
        ));
        assert!(!failed("shell", false, None));
        // A program a `pty` read watched ended with a code: that is its result, not a failed read.
        assert!(!failed("pty", false, Some(&details(3.into()))));
    }
}
