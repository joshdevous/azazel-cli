//! The tool-loop guard: notices an agent that repeats a failing call, keeps failing with one tool,
//! goes round in a cycle, or calls the web or sub-agents more often than any plan needs. A pure
//! controller with no I/O: [`crate::guards`] feeds it the calls of one agent and acts on what it
//! says.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::Value;

/// Calls the cycle check looks back over, at least.
const HISTORY: usize = 64;
/// The longest cycle that is looked for: `A B C D A B C D …`.
const MAX_PERIOD: usize = 4;
/// A cycle whose results differ every round (a timestamp, a counter) is refused all the same
/// after this many times the rounds that warn.
const BACKSTOP: usize = 4;

/// The thresholds. Each is a number of calls; 0 turns its rule off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopLimits {
    /// The same call failed this many times with the same result and no success of it in between:
    /// a note, and the next one is refused until a file changes or another `shell` or `eval` call
    /// succeeds.
    pub same_call: u32,
    /// One tool failed this many times in a row, whatever its input: a note.
    pub same_tool: u32,
    /// The last calls went round a cycle this many times: a warning, and at twice as many a refusal.
    pub cycle: u32,
    /// Web calls (`web_search`, `web_fetch`, `web_grep`) allowed in a prompt.
    pub web_searches: u32,
    /// Sub-agents (`task`) allowed to start in a prompt.
    pub spawns: u32,
}

/// What a call is, as far as the guard cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Web,
    Spawn,
    Other,
}

impl Kind {
    pub fn of(tool: &str) -> Kind {
        match tool {
            "web_search" | "web_fetch" | "web_grep" => Kind::Web,
            "task" => Kind::Spawn,
            _ => Kind::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Run the call, and tell the agent this with its result.
    Warn(String),
    /// Do not run the call, because it repeats a failure or goes round a cycle; this is why. An
    /// unattended run ends on this.
    Block(String),
    /// Do not run the call, because a per-prompt cap is used up; this is why. The agent carries
    /// on with something else.
    Cap(String),
}

type Key = (String, u64);

/// What one call has failed with: see [`LoopGuard::failures`].
struct Failures {
    same: u32,
    last: u64,
    any: u32,
    /// The call was refused for `same`; a successful `shell` or `eval` call lets it run once more.
    refused: bool,
}

/// One call in the history: what was asked, and what came of it once it ended.
struct Entry {
    key: Key,
    /// Whether the call reads what a job or a terminal has printed since: waiting for it is
    /// the point, so a result that differs each time says it is going somewhere.
    poll: bool,
    /// The poll found the job or terminal still running. Its result is hashed without the
    /// status line, which changes every second, so that only new output looks new.
    running: bool,
    /// A hash of the result; `None` while the call runs. A call whose result is not known yet
    /// matches any result: it is judged on what was asked.
    result: Option<u64>,
}

impl Entry {
    /// The same call with the same result. Polling something that changes is not going round in
    /// a cycle.
    fn same(&self, other: &Entry) -> bool {
        // Waiting on something that is still running is not a cycle until the backstop.
        if self.running && other.running {
            return false;
        }
        self.key == other.key
            && match (self.result, other.result) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// The state of one agent's prompt.
pub struct LoopGuard {
    limits: LoopLimits,
    /// The calls made, newest last.
    history: VecDeque<Entry>,
    /// How often each call has failed with the same result since it last succeeded, a hash of
    /// the result of its last failure, and how often it has failed whatever the result. A failure
    /// that says something new (a poll that waits for a service) is progress, not being stuck,
    /// until the last count reaches `BACKSTOP` times the limit.
    failures: HashMap<Key, Failures>,
    /// The tool that failed last and how many times in a row it has.
    streak: Option<(String, u32)>,
    web: u32,
    spawns: u32,
}

/// A hash of `value` that does not depend on the order of an object's keys. It is only compared
/// within one process.
fn hash_value(value: &Value, hasher: &mut DefaultHasher) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for key in keys {
                key.hash(hasher);
                hash_value(&map[key], hasher);
            }
        }
        Value::Array(items) => {
            items.len().hash(hasher);
            for item in items {
                hash_value(item, hasher);
            }
        }
        other => other.to_string().hash(hasher),
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// How many sub-agents a `task` call starts: the agents it lists.
fn started(input: &Value) -> u32 {
    input
        .get("agents")
        .and_then(Value::as_array)
        .map_or(1, |agents| u32::try_from(agents.len()).unwrap_or(u32::MAX).max(1))
}

/// `job output` and `pty read`.
fn is_poll(tool: &str, input: &Value) -> bool {
    let action = input.get("action").and_then(Value::as_str);
    matches!((tool, action), ("job", Some("output")) | ("pty", Some("read")))
}

/// A poll's result without its last status line while the job or terminal runs
/// (`[job-1: running for 37s]`, `[pty-1: running for 37s; screen ...]`), and whether it ran.
fn without_status(result: &str) -> (&str, bool) {
    let lines: Vec<&str> = result.split_inclusive('\n').collect();
    match lines.iter().rposition(|line| {
        line.starts_with('[') && (line.contains(": running for ") || line.contains(": waiting for "))
    }) {
        Some(at) => (
            &result[..lines[..at].iter().map(|line| line.len()).sum::<usize>()],
            true,
        ),
        None => (result, false),
    }
}

fn key(tool: &str, input: &Value) -> Key {
    let mut hasher = DefaultHasher::new();
    hash_value(input, &mut hasher);
    (tool.to_string(), hasher.finish())
}

impl LoopGuard {
    pub fn new(limits: LoopLimits) -> Self {
        LoopGuard {
            limits,
            history: VecDeque::new(),
            failures: HashMap::new(),
            streak: None,
            web: 0,
            spawns: 0,
        }
    }

    /// A call is about to be made.
    pub fn before(&mut self, tool: &str, kind: Kind, input: &Value) -> Verdict {
        let key = key(tool, input);
        let limits = self.limits;
        if limits.same_call > 0
            && let Some(failures) = self.failures.get_mut(&key)
        {
            if failures.any >= limits.same_call.saturating_mul(BACKSTOP as u32) {
                return Verdict::Block(format!(
                    "loop guard: this exact `{tool}` call has already failed {} times with no success in between, though its output differed each time (a time, a counter), so it was not run again. Find the cause and change the input or the approach. A file changed with `write` or `edit` (or another file tool) lets it run again.",
                    failures.any
                ));
            }
            if failures.same >= limits.same_call {
                failures.refused = true;
                return Verdict::Block(format!(
                    "loop guard: this exact `{tool}` call has already failed {} times with the same result and no success in between, so it was not run again. It would fail the same way: find the cause and change the input or the approach. A change to a file in this directory, or another successful `shell` or `eval` command (a fix made through the shell), lets it run again.",
                    failures.same
                ));
            }
        }
        match kind {
            Kind::Web if limits.web_searches > 0 && self.web >= limits.web_searches => {
                return Verdict::Cap(format!(
                    "loop guard: {} web calls were made in this prompt, the most `guards.max_web_per_turn` allows. Work with what was found, or ask the user to go on.",
                    self.web
                ));
            }
            Kind::Spawn
                if limits.spawns > 0 && self.spawns.saturating_add(started(input)) > limits.spawns =>
            {
                return Verdict::Cap(format!(
                    "loop guard: {} sub-agents were started in this prompt and this call would start {} more; `guards.max_spawns_per_turn` allows {}. Finish with the agents that exist, or ask the user to go on.",
                    self.spawns,
                    started(input),
                    limits.spawns
                ));
            }
            _ => {}
        }

        let poll = is_poll(tool, input);
        self.history.push_back(Entry {
            key,
            poll,
            running: false,
            result: None,
        });
        let verdict = self.cycle();
        if matches!(verdict, Verdict::Block(_)) {
            // The refused call did not happen: asking again meets the same cycle.
            self.history.pop_back();
            return verdict;
        }
        while self.history.len() > HISTORY.max(MAX_PERIOD * BACKSTOP * limits.cycle as usize) {
            self.history.pop_front();
        }
        verdict
    }

    /// A file was changed in this agent's directory: what failed before may work now. The cycle
    /// history stays, so that edits that undo each other are still a cycle.
    pub fn progress(&mut self) {
        self.failures.clear();
        self.streak = None;
    }

    /// The call ended with `result` as its text; `failed` is whether it did not do what it was
    /// asked. Returns what the agent should be told with the result.
    ///
    /// The caps count here and not in [`LoopGuard::before`]: a call the permission prompt
    /// refused never ends, and cost nothing.
    // shortcut: the calls of one batch are counted when they end, so a batch can pass a cap by
    // its size; upgrade when a model is seen to run past a cap in one batch
    pub fn after(
        &mut self,
        tool: &str,
        kind: Kind,
        input: &Value,
        failed: bool,
        result: &str,
    ) -> Option<String> {
        let key = key(tool, input);
        if let Some(entry) = self
            .history
            .iter_mut()
            .rev()
            .find(|entry| entry.key == key && entry.result.is_none())
        {
            let (text, running) = if entry.poll {
                without_status(result)
            } else {
                (result, false)
            };
            entry.running = running;
            entry.result = Some(hash_text(text));
        }
        match kind {
            Kind::Web => self.web += 1,
            Kind::Spawn if !failed => self.spawns = self.spawns.saturating_add(started(input)),
            _ => {}
        }
        if !failed {
            self.failures.remove(&key);
            self.streak = None;
            // A fix made through the shell (`npm install`, `git checkout`, a formatter) changes
            // files no event reports. Whether it helped is only known by trying the refused call
            // once more; `any` and the cycle history are kept, so a loop of fail / fix / fail
            // still ends.
            if matches!(tool, "shell" | "eval") {
                let once_more = self.limits.same_call.saturating_sub(1);
                for failures in self.failures.values_mut().filter(|f| f.refused) {
                    failures.refused = false;
                    failures.same = once_more;
                }
            }
            return None;
        }
        let mut notes = Vec::new();
        let seen = hash_text(result);
        let entry = self.failures.entry(key).or_insert(Failures {
            same: 0,
            last: seen,
            any: 0,
            refused: false,
        });
        entry.same = if entry.last == seen { entry.same + 1 } else { 1 };
        entry.last = seen;
        entry.any += 1;
        let count = entry.same;
        let limits = self.limits;
        if limits.same_call > 0 && count == limits.same_call {
            notes.push(format!(
                "[stuck] this call has failed {count} times in this turn with no success in between. Running it again will \
 fail the same way: form a new hypothesis about the cause and test that before trying \
 this again."
            ));
        }
        let in_a_row = match &mut self.streak {
            Some((last, in_a_row)) if last == tool => {
                *in_a_row += 1;
                *in_a_row
            }
            streak => {
                *streak = Some((tool.to_string(), 1));
                1
            }
        };
        if limits.same_tool > 0 && in_a_row.is_multiple_of(limits.same_tool) {
            notes.push(format!(
                "[stuck] `{tool}` has failed {in_a_row} times in a row. \
 Step back: what do these failures have in common?"
            ));
        }
        (!notes.is_empty()).then(|| notes.join("\n"))
    }

    /// Whether the newest calls go round a cycle: a warning when it has gone round `cycle` times,
    /// a refusal at twice as many, or at four times as many when the results differ every round. A call made over and over is not a cycle; the failure rules
    /// cover it, and a read that succeeds every time is harmless.
    fn cycle(&self) -> Verdict {
        let rounds = self.limits.cycle as usize;
        if rounds == 0 {
            return Verdict::Go;
        }
        let calls: Vec<&Entry> = self.history.iter().collect();
        let last = calls.len() - 1;
        let mut warn = None;
        for period in 2..=MAX_PERIOD {
            if calls.len() < period * rounds {
                continue;
            }
            // How many of the newest calls repeat the call `period` places before them.
            let mut length = period;
            while length <= last && calls[last - length].same(calls[last - length + period]) {
                length += 1;
            }
            let distinct: HashSet<&Key> = calls[calls.len() - period..]
                .iter()
                .map(|entry| &entry.key)
                .collect();
            if distinct.len() < 2 {
                continue;
            }
            // The same calls with other results each round (a timestamp, a counter) are a cycle
            // all the same, once it has gone round often enough.
            // A poll of a job or a terminal that prints something new each round (`shell sleep 30`,
            // `job output`) is waiting, and does not count.
            let mut by_key = period;
            while by_key <= last {
                let (older, newer) = (calls[last - by_key], calls[last - by_key + period]);
                let waiting = older.poll && older.result.zip(newer.result).is_some_and(|(a, b)| a != b);
                if older.key != newer.key || waiting {
                    break;
                }
                by_key += 1;
            }
            if length >= period * rounds * 2 {
                return Verdict::Block(format!(
                    "loop guard: the last {length} calls went round the same {period} calls over and over without changing anything, so this one was not run. Do something different, or tell the user what is blocking you."
                ));
            }
            if by_key >= period * rounds * BACKSTOP {
                return Verdict::Block(format!(
                    "loop guard: the last {by_key} calls went round the same {period} calls over and over, though each result differed (a time, a counter), so this one was not run. Do something different, or tell the user what is blocking you."
                ));
            }
            if by_key == period * rounds * BACKSTOP / 2 && warn.is_none() {
                warn = Some(format!(
                    "[loop] the last {by_key} calls went round the same {period} calls over and over, though each result differed. Going on this way will be refused: change your approach."
                ));
            }
            if length == period * rounds && warn.is_none() {
                warn = Some(format!(
                    "[loop] the last {length} calls went round the same {period} calls {rounds} times without changing anything. Going on this way will be refused: change your approach."
                ));
            }
        }
        warn.map_or(Verdict::Go, Verdict::Warn)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn limits() -> LoopLimits {
        LoopLimits {
            same_call: 3,
            same_tool: 5,
            cycle: 3,
            web_searches: 50,
            spawns: 50,
        }
    }

    /// Makes a call that ends as `failed` says and returns what the guard said before and after.
    fn call(
        guard: &mut LoopGuard,
        tool: &str,
        kind: Kind,
        input: &Value,
        failed: bool,
    ) -> (Verdict, Option<String>) {
        let verdict = guard.before(tool, kind, input);
        if matches!(verdict, Verdict::Block(_)) {
            return (verdict, None);
        }
        let note = guard.after(tool, kind, input, failed, "");
        (verdict, note)
    }

    #[test]
    fn the_third_identical_failure_gets_a_note_and_the_fourth_call_is_refused() {
        let mut guard = LoopGuard::new(limits());
        let input = json!({ "path": "missing.txt" });
        for _ in 0..2 {
            assert_eq!(
                call(&mut guard, "read", Kind::Other, &input, true),
                (Verdict::Go, None)
            );
        }
        let (verdict, note) = call(&mut guard, "read", Kind::Other, &input, true);
        assert_eq!(verdict, Verdict::Go);
        assert!(note.unwrap().starts_with("[stuck] this call has failed 3 times"));
        let (verdict, _) = call(&mut guard, "read", Kind::Other, &input, true);
        assert!(matches!(verdict, Verdict::Block(reason) if reason.contains("loop guard")));
        // Another input is another call.
        assert_eq!(
            call(
                &mut guard,
                "read",
                Kind::Other,
                &json!({ "path": "other.txt" }),
                true
            )
            .0,
            Verdict::Go
        );
    }

    #[test]
    fn the_order_of_keys_does_not_make_a_call_another_call() {
        let mut guard = LoopGuard::new(limits());
        let (a, b) = (
            json!({ "x": 1, "y": [1, { "p": 1, "q": 2 }] }),
            json!({ "y": [1, { "q": 2, "p": 1 }], "x": 1 }),
        );
        call(&mut guard, "t", Kind::Other, &a, true);
        call(&mut guard, "t", Kind::Other, &b, true);
        call(&mut guard, "t", Kind::Other, &a, true);
        assert!(matches!(guard.before("t", Kind::Other, &b), Verdict::Block(_)));
    }

    #[test]
    fn a_tool_that_fails_five_times_with_different_input_gets_a_note() {
        let mut guard = LoopGuard::new(limits());
        let mut notes = Vec::new();
        for n in 0..5 {
            let (verdict, note) = call(&mut guard, "edit", Kind::Other, &json!({ "n": n }), true);
            assert_eq!(verdict, Verdict::Go);
            notes.push(note);
        }
        assert!(notes[..4].iter().all(Option::is_none), "{notes:?}");
        assert!(notes[4].as_deref().unwrap().contains("`edit` has failed 5 times"));
    }

    #[test]
    fn a_success_in_between_breaks_a_run_of_failures() {
        let mut guard = LoopGuard::new(limits());
        for n in 0..4 {
            call(&mut guard, "read", Kind::Other, &json!({ "n": n }), true);
        }
        call(&mut guard, "read", Kind::Other, &json!({ "n": 9 }), false);
        let (_, note) = call(&mut guard, "read", Kind::Other, &json!({ "n": 10 }), true);
        assert_eq!(note, None);
    }

    #[test]
    fn successful_identical_reads_are_not_failures() {
        let mut guard = LoopGuard::new(limits());
        let input = json!({ "path": "a.txt" });
        for _ in 0..10 {
            assert_eq!(
                call(&mut guard, "read", Kind::Other, &input, false),
                (Verdict::Go, None)
            );
        }
    }

    fn round(guard: &mut LoopGuard, files: [&str; 2]) -> Vec<Verdict> {
        files
            .iter()
            .map(|file| call(guard, "read", Kind::Other, &json!({ "path": file }), false).0)
            .collect()
    }

    #[test]
    fn a_b_a_b_a_b_is_warned_about_once_and_twice_as_long_is_refused() {
        let mut guard = LoopGuard::new(limits());
        // The sixth call completes the third round and warns.
        let mut verdicts = Vec::new();
        for _ in 0..3 {
            verdicts.extend(round(&mut guard, ["a", "b"]));
        }
        assert!(verdicts[..5].iter().all(|v| *v == Verdict::Go), "{verdicts:?}");
        assert!(matches!(&verdicts[5], Verdict::Warn(text) if text.contains("[loop]")));
        // Rounds 4 and 5 go on with no second warning; the call that would be the twelfth of
        // the cycle is refused, and asking again meets the same refusal.
        for _ in 0..2 {
            assert_eq!(round(&mut guard, ["a", "b"]), [Verdict::Go, Verdict::Go]);
        }
        let a = json!({ "path": "a" });
        assert_eq!(guard.before("read", Kind::Other, &a), Verdict::Go);
        guard.after("read", Kind::Other, &a, false, "");
        let b = json!({ "path": "b" });
        let refused = guard.before("read", Kind::Other, &b);
        assert!(matches!(&refused, Verdict::Block(reason) if reason.contains("loop guard")));
        assert_eq!(guard.before("read", Kind::Other, &b), refused);
        assert_eq!(
            guard.before("read", Kind::Other, &json!({ "path": "c" })),
            Verdict::Go
        );
    }

    #[test]
    fn a_file_change_clears_the_failures_but_not_the_caps_or_the_cycle() {
        let mut guard = LoopGuard::new(LoopLimits {
            web_searches: 2,
            ..limits()
        });
        let input = json!({ "command": "make" });
        for _ in 0..3 {
            call(&mut guard, "shell", Kind::Other, &input, true);
        }
        assert!(matches!(
            guard.before("shell", Kind::Other, &input),
            Verdict::Block(_)
        ));
        call(&mut guard, "web_search", Kind::Web, &json!({ "q": 1 }), false);
        guard.progress();
        assert_eq!(guard.before("shell", Kind::Other, &input), Verdict::Go);
        call(&mut guard, "web_search", Kind::Web, &json!({ "q": 2 }), false);
        assert!(matches!(
            guard.before("web_fetch", Kind::Web, &json!({ "url": "x" })),
            Verdict::Cap(reason) if reason.contains("max_web_per_turn")
        ));
    }

    #[test]
    fn a_successful_call_that_may_change_things_is_not_progress() {
        // test-fail / git status / test-fail: the status ends well and clears nothing.
        let mut guard = LoopGuard::new(limits());
        let (test, status) = (
            json!({ "command": "make test" }),
            json!({ "command": "git status" }),
        );
        for _ in 0..2 {
            call(&mut guard, "shell", Kind::Other, &test, true);
            call(&mut guard, "shell", Kind::Other, &status, false);
        }
        let (_, note) = call(&mut guard, "shell", Kind::Other, &test, true);
        assert!(note.unwrap().contains("[stuck]"));
        call(&mut guard, "shell", Kind::Other, &status, false);
        assert!(matches!(
            guard.before("shell", Kind::Other, &test),
            Verdict::Block(_)
        ));
    }

    #[test]
    fn a_successful_shell_command_lets_a_refused_call_run_once_more() {
        let mut guard = LoopGuard::new(limits());
        let (test, install) = (
            json!({ "command": "make test" }),
            json!({ "command": "npm install" }),
        );
        for _ in 0..3 {
            call(&mut guard, "shell", Kind::Other, &test, true);
        }
        assert!(matches!(
            guard.before("shell", Kind::Other, &test),
            Verdict::Block(reason) if reason.contains("another successful `shell` or `eval`")
        ));
        // A failed fix does not count, and neither does a call that is not a command.
        call(&mut guard, "shell", Kind::Other, &install, true);
        call(&mut guard, "read", Kind::Other, &json!({ "path": "a" }), false);
        assert!(matches!(
            guard.before("shell", Kind::Other, &test),
            Verdict::Block(_)
        ));
        call(&mut guard, "shell", Kind::Other, &install, false);
        // Once: it fails again, and is refused again until the next fix.
        let (verdict, note) = call(&mut guard, "shell", Kind::Other, &test, true);
        assert_eq!(verdict, Verdict::Go);
        assert!(note.unwrap().contains("[stuck]"));
        assert!(matches!(
            guard.before("shell", Kind::Other, &test),
            Verdict::Block(_)
        ));
        // A call that was never refused is not given anything back.
        let other = json!({ "command": "make lint" });
        call(&mut guard, "shell", Kind::Other, &other, true);
        call(&mut guard, "shell", Kind::Other, &install, false);
        assert_eq!(guard.failures[&key("shell", &other)].same, 1);
    }

    #[test]
    fn a_fix_through_the_shell_keeps_the_backstops() {
        // fail / fix / fail / fix …, each result alike: the cycle check ends it.
        let mut guard = LoopGuard::new(limits());
        let (test, fix) = (
            json!({ "command": "make test" }),
            json!({ "command": "git status" }),
        );
        let mut refused = false;
        for _ in 0..12 {
            for (input, failed) in [(&test, true), (&fix, false)] {
                if matches!(guard.before("shell", Kind::Other, input), Verdict::Block(_)) {
                    refused = true;
                    continue;
                }
                guard.after("shell", Kind::Other, input, failed, "same");
            }
        }
        assert!(refused);
        // Results that differ every time: the count of failures ends it at 12.
        let mut guard = LoopGuard::new(limits());
        let mut ran = 0;
        for n in 0..40 {
            for (input, failed) in [(&test, true), (&fix, false)] {
                if matches!(guard.before("shell", Kind::Other, input), Verdict::Block(_)) {
                    continue;
                }
                if failed {
                    ran += 1;
                }
                guard.after("shell", Kind::Other, input, failed, &format!("{n}"));
            }
        }
        assert!(ran <= 12, "{ran}");
    }

    #[test]
    fn edits_that_undo_each_other_are_a_cycle_whatever_the_file_changes_say() {
        let mut guard = LoopGuard::new(limits());
        let (a, b) = (
            json!({ "path": "f", "new": "A" }),
            json!({ "path": "f", "new": "B" }),
        );
        let mut warned = false;
        for _ in 0..3 {
            for input in [&a, &b] {
                warned |= matches!(guard.before("edit", Kind::Other, input), Verdict::Warn(_));
                guard.after("edit", Kind::Other, input, false, "edited");
                // The change itself is progress for the failures, not for the cycle.
                guard.progress();
            }
        }
        assert!(warned);
    }

    #[test]
    fn a_cycle_whose_results_change_every_round_is_refused_in_the_end() {
        let mut guard = LoopGuard::new(limits());
        let (a, b) = (json!({ "path": "a" }), json!({ "path": "b" }));
        let mut refused_at = None;
        for n in 0..20 {
            for input in [&a, &b] {
                if matches!(guard.before("read", Kind::Other, input), Verdict::Block(_)) {
                    refused_at.get_or_insert(n);
                    continue;
                }
                guard.after("read", Kind::Other, input, false, &format!("time {n}"));
            }
        }
        // Four times the three rounds that warn: the twelfth round is refused, not the sixth.
        assert_eq!(refused_at, Some(11));
    }

    #[test]
    fn a_wait_and_poll_pair_is_never_a_cycle_but_other_calls_with_varying_results_warn_then_refuse() {
        // `shell sleep 30` always answers alike; `job output` has something new each time.
        let mut guard = LoopGuard::new(limits());
        let (sleep, poll) = (
            json!({ "command": "sleep 30" }),
            json!({ "action": "output", "id": "j1" }),
        );
        for n in 0..40 {
            assert_eq!(
                guard.before("shell", Kind::Other, &sleep),
                Verdict::Go,
                "round {n}"
            );
            guard.after("shell", Kind::Other, &sleep, false, "");
            assert_eq!(guard.before("job", Kind::Other, &poll), Verdict::Go, "round {n}");
            guard.after("job", Kind::Other, &poll, false, &format!("line {n}"));
        }
        // The same pair as `pty read`, too.
        let mut guard = LoopGuard::new(limits());
        let read = json!({ "action": "read", "id": "t1" });
        for n in 0..40 {
            assert_eq!(guard.before("shell", Kind::Other, &sleep), Verdict::Go);
            guard.after("shell", Kind::Other, &sleep, false, "");
            assert_eq!(guard.before("pty", Kind::Other, &read), Verdict::Go);
            guard.after("pty", Kind::Other, &read, false, &format!("screen {n}"));
        }
        // Two other calls that differ each round warn at half the backstop and then are refused,
        // with a message of their own.
        let mut guard = LoopGuard::new(limits());
        let (a, b) = (json!({ "path": "a" }), json!({ "path": "b" }));
        let (mut warned_at, mut refused) = (None, None);
        for n in 0..20 {
            for input in [&a, &b] {
                match guard.before("read", Kind::Other, input) {
                    Verdict::Warn(text) => {
                        assert!(text.contains("each result differed"), "{text}");
                        warned_at.get_or_insert(n);
                    }
                    Verdict::Block(reason) => {
                        refused = Some(reason);
                        break;
                    }
                    _ => {}
                }
                guard.after("read", Kind::Other, input, false, &format!("time {n}"));
            }
            if refused.is_some() {
                break;
            }
        }
        // Warning in round 6 (twelve calls, half of 24), refusal in round 12.
        assert_eq!(warned_at, Some(5));
        assert!(refused.unwrap().contains("each result differed"));
    }

    #[test]
    fn a_failure_that_says_something_new_each_time_is_not_the_same_failure() {
        let mut guard = LoopGuard::new(limits());
        let poll = json!({ "command": "curl -sf localhost/health" });
        for n in 0..10 {
            let verdict = guard.before("shell", Kind::Other, &poll);
            assert_eq!(verdict, Verdict::Go, "poll {n}");
            guard.after("shell", Kind::Other, &poll, true, &format!("waited {n}s"));
        }
        // The same failure over and over still is.
        let mut guard = LoopGuard::new(limits());
        for _ in 0..3 {
            guard.before("shell", Kind::Other, &poll);
            guard.after("shell", Kind::Other, &poll, true, "refused");
        }
        assert!(matches!(
            guard.before("shell", Kind::Other, &poll),
            Verdict::Block(_)
        ));
    }

    #[test]
    fn a_failure_whose_output_differs_only_in_a_timing_is_refused_in_the_end() {
        let mut guard = LoopGuard::new(limits());
        let build = json!({ "command": "make" });
        let mut refused_at = None;
        for n in 0..20 {
            match guard.before("shell", Kind::Other, &build) {
                Verdict::Block(reason) => {
                    assert!(reason.contains("output differed"), "{reason}");
                    refused_at = Some(n);
                    break;
                }
                _ => {
                    guard.after("shell", Kind::Other, &build, true, &format!("failed in {n}ms"));
                }
            }
        }
        // 3 * BACKSTOP failures are allowed.
        assert_eq!(refused_at, Some(12));
    }

    #[test]
    fn web_calls_and_spawns_are_capped_per_prompt_and_a_cap_is_not_a_block() {
        let mut guard = LoopGuard::new(LoopLimits {
            web_searches: 3,
            spawns: 2,
            ..limits()
        });
        for n in 0..3 {
            assert_eq!(
                call(&mut guard, "web_search", Kind::Web, &json!({ "q": n }), false).0,
                Verdict::Go
            );
        }
        assert!(matches!(
            guard.before("web_search", Kind::Web, &json!({ "q": 3 })),
            Verdict::Cap(reason) if reason.contains("max_web_per_turn")
        ));
        // One call that starts two agents uses the whole cap; the next one is over it.
        let two = json!({ "agents": [{ "agent": "a" }, { "agent": "b" }] });
        assert_eq!(call(&mut guard, "task", Kind::Spawn, &two, false).0, Verdict::Go);
        assert!(matches!(
            guard.before("task", Kind::Spawn, &json!({ "agents": [{ "agent": "c" }] })),
            Verdict::Cap(reason) if reason.contains("max_spawns_per_turn")
        ));
        // Other tools are not capped.
        assert_eq!(guard.before("read", Kind::Other, &json!({})), Verdict::Go);
    }

    #[test]
    fn one_task_call_of_ten_agents_is_ten_against_the_cap() {
        let mut guard = LoopGuard::new(LoopLimits {
            spawns: 10,
            ..limits()
        });
        let ten =
            json!({ "agents": (0..10).map(|n| json!({ "agent": format!("a{n}") })).collect::<Vec<_>>() });
        assert_eq!(call(&mut guard, "task", Kind::Spawn, &ten, false).0, Verdict::Go);
        assert!(matches!(
            guard.before("task", Kind::Spawn, &json!({ "agents": [{ "agent": "x" }] })),
            Verdict::Cap(_)
        ));
        // A call of eleven would not have started at all.
        let mut fresh = LoopGuard::new(LoopLimits {
            spawns: 10,
            ..limits()
        });
        let eleven =
            json!({ "agents": (0..11).map(|n| json!({ "agent": format!("a{n}") })).collect::<Vec<_>>() });
        assert!(matches!(
            fresh.before("task", Kind::Spawn, &eleven),
            Verdict::Cap(_)
        ));
    }

    #[test]
    fn a_call_that_never_ended_is_not_counted_against_a_cap() {
        let mut guard = LoopGuard::new(LoopLimits {
            web_searches: 1,
            ..limits()
        });
        // The permission prompt refused it: `after` never came.
        assert_eq!(
            guard.before("web_search", Kind::Web, &json!({ "q": 1 })),
            Verdict::Go
        );
        assert_eq!(
            guard.before("web_search", Kind::Web, &json!({ "q": 2 })),
            Verdict::Go
        );
    }

    #[test]
    fn a_poll_of_a_running_job_is_judged_on_its_output_and_not_on_its_status_line() {
        let (sleep, poll) = (
            json!({ "command": "sleep 30" }),
            json!({ "action": "output", "id": "job-1" }),
        );
        // New output each poll: never refused, whatever the clock in the status line says.
        let mut guard = LoopGuard::new(limits());
        for n in 0..40 {
            assert_eq!(
                guard.before("shell", Kind::Other, &sleep),
                Verdict::Go,
                "round {n}"
            );
            guard.after("shell", Kind::Other, &sleep, false, "");
            let verdict = guard.before("job", Kind::Other, &poll);
            assert!(!matches!(verdict, Verdict::Block(_)), "round {n}: {verdict:?}");
            guard.after(
                "job",
                Kind::Other,
                &poll,
                false,
                &format!("line {n}\n[job-1: running for {n}s]"),
            );
        }
        // A silent job: refused at the backstop (4 times the rounds that warn), not before.
        let mut guard = LoopGuard::new(limits());
        let mut refused_at = None;
        for n in 0..40 {
            guard.before("shell", Kind::Other, &sleep);
            guard.after("shell", Kind::Other, &sleep, false, "");
            if let Verdict::Block(reason) = guard.before("job", Kind::Other, &poll) {
                assert!(
                    reason.contains("each result differed") || reason.contains("calls went round"),
                    "{reason}"
                );
                refused_at = Some(n);
                break;
            }
            guard.after(
                "job",
                Kind::Other,
                &poll,
                false,
                &format!("(no output)\n[job-1: running for {}s]", n * 30),
            );
        }
        assert_eq!(refused_at, Some(11));
        // A terminal's status line carries more after the time.
        let (text, running) =
            without_status("screen\n[pty-1: running for 3s; screen 80x24, cursor at row 1 column 1]");
        assert_eq!((text, running), ("screen\n", true));
        // A finished job is not waiting.
        assert!(!without_status("done\n[job-1: finished]").1);
    }

    #[test]
    fn polling_whose_result_changes_is_not_a_cycle() {
        let mut guard = LoopGuard::new(limits());
        let (j1, j2) = (
            json!({ "action": "output", "id": "j1" }),
            json!({ "action": "output", "id": "j2" }),
        );
        for n in 0..8 {
            for input in [&j1, &j2] {
                let verdict = guard.before("job", Kind::Other, input);
                assert_eq!(verdict, Verdict::Go, "round {n}");
                assert_eq!(
                    guard.after("job", Kind::Other, input, false, &format!("line {n}")),
                    None
                );
            }
        }
        // The same two polls that keep returning the same thing are a cycle.
        let mut guard = LoopGuard::new(limits());
        let mut warned = false;
        for _ in 0..3 {
            for input in [&j1, &j2] {
                warned |= matches!(guard.before("job", Kind::Other, input), Verdict::Warn(_));
                guard.after("job", Kind::Other, input, false, "same");
            }
        }
        assert!(warned);
    }

    #[test]
    fn progress_forgets_failures() {
        let mut guard = LoopGuard::new(limits());
        let input = json!({ "command": "make" });
        for _ in 0..3 {
            call(&mut guard, "shell", Kind::Other, &input, true);
        }
        assert!(matches!(
            guard.before("shell", Kind::Other, &input),
            Verdict::Block(_)
        ));
        guard.progress();
        assert_eq!(guard.before("shell", Kind::Other, &input), Verdict::Go);
    }

    #[test]
    fn zero_turns_a_rule_off() {
        let mut guard = LoopGuard::new(LoopLimits {
            same_call: 0,
            same_tool: 0,
            cycle: 0,
            web_searches: 0,
            spawns: 0,
        });
        let input = json!({ "path": "gone" });
        for _ in 0..60 {
            assert_eq!(
                call(&mut guard, "read", Kind::Other, &input, true),
                (Verdict::Go, None)
            );
            assert_eq!(guard.before("web_search", Kind::Web, &input), Verdict::Go);
            assert_eq!(guard.before("task", Kind::Spawn, &input), Verdict::Go);
        }
        for _ in 0..10 {
            assert_eq!(round(&mut guard, ["a", "b"]), [Verdict::Go, Verdict::Go]);
        }
    }
}
