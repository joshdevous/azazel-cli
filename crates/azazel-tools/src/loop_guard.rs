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

/// The thresholds. Each is a number of calls; 0 turns its rule off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopLimits {
    /// The same call failed this many times in a row: a note, and the next one is refused.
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
    /// The call changes something (its tool's access is not `Read`): when it succeeds, real
    /// progress was made and the failures before it are history.
    Write,
    Other,
}

impl Kind {
    /// The kind of a call of `tool`; `writes` is whether the tool's access for this input is not
    /// a read.
    pub fn of(tool: &str, writes: bool) -> Kind {
        match tool {
            "web_search" | "web_fetch" | "web_grep" => Kind::Web,
            "task" => Kind::Spawn,
            _ if writes => Kind::Write,
            _ => Kind::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Run the call, and tell the agent this with its result.
    Warn(String),
    /// Do not run the call; this is why.
    Block(String),
}

type Key = (String, u64);

/// The state of one agent's prompt.
pub struct LoopGuard {
    limits: LoopLimits,
    /// The calls made, newest last.
    history: VecDeque<Key>,
    /// How often each call has failed since it last succeeded.
    failures: HashMap<Key, u32>,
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
            && self
                .failures
                .get(&key)
                .is_some_and(|failed| *failed >= limits.same_call)
        {
            return Verdict::Block(format!(
                "loop guard: this exact `{tool}` call has already failed {} times in a row, so it was not \
 run again. It would fail the same way: find the cause and change the input or the \
 approach.",
                limits.same_call
            ));
        }
        match kind {
            Kind::Web if limits.web_searches > 0 && self.web >= limits.web_searches => {
                return Verdict::Block(format!(
                    "loop guard: {} web calls were made in this prompt, the most `guards.max_web_per_turn` \
 allows. Work with what was found, or ask the user to go on.",
                    self.web
                ));
            }
            Kind::Spawn if limits.spawns > 0 && self.spawns >= limits.spawns => {
                return Verdict::Block(format!(
                    "loop guard: {} sub-agents were started in this prompt, the most \
 `guards.max_spawns_per_turn` allows. Finish with the agents that exist, or ask the \
 user to go on.",
                    self.spawns
                ));
            }
            _ => {}
        }

        self.history.push_back(key);
        let verdict = self.cycle();
        if matches!(verdict, Verdict::Block(_)) {
            // The refused call did not happen: asking again meets the same cycle.
            self.history.pop_back();
            return verdict;
        }
        while self.history.len() > HISTORY.max(MAX_PERIOD * 2 * limits.cycle as usize) {
            self.history.pop_front();
        }
        match kind {
            Kind::Web => self.web += 1,
            Kind::Spawn => self.spawns += 1,
            _ => {}
        }
        verdict
    }

    /// The call ended; `failed` is whether it did not do what it was asked. Returns what the
    /// agent should be told with the result.
    pub fn after(&mut self, tool: &str, kind: Kind, input: &Value, failed: bool) -> Option<String> {
        if !failed {
            self.failures.remove(&key(tool, input));
            self.streak = None;
            if kind == Kind::Write {
                self.history.clear();
                self.failures.clear();
            }
            return None;
        }
        let mut notes = Vec::new();
        let count = self.failures.entry(key(tool, input)).or_insert(0);
        *count += 1;
        let limits = self.limits;
        if limits.same_call > 0 && *count == limits.same_call {
            notes.push(format!(
                "[stuck] this call has failed {count} times in a row in this turn. Running it again will \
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
                "[stuck] `{tool}` has failed {in_a_row} times in a row, with different input each time. \
 Step back: what do these failures have in common?"
            ));
        }
        (!notes.is_empty()).then(|| notes.join("\n"))
    }

    /// Whether the newest calls go round a cycle: a warning when it has gone round `cycle` times,
    /// a refusal at twice as many. A call made over and over is not a cycle; the failure rules
    /// cover it, and a read that succeeds every time is harmless.
    fn cycle(&self) -> Verdict {
        let rounds = self.limits.cycle as usize;
        if rounds == 0 {
            return Verdict::Go;
        }
        let calls: Vec<&Key> = self.history.iter().collect();
        let last = calls.len() - 1;
        let mut warn = None;
        for period in 2..=MAX_PERIOD {
            if calls.len() < period * rounds {
                continue;
            }
            // How many of the newest calls repeat the call `period` places before them.
            let mut length = period;
            while length <= last && calls[last - length] == calls[last - length + period] {
                length += 1;
            }
            let distinct: HashSet<&&Key> = calls[calls.len() - period..].iter().collect();
            if distinct.len() < 2 {
                continue;
            }
            if length >= period * rounds * 2 {
                return Verdict::Block(format!(
                    "loop guard: the last {length} calls went round the same {period} calls over and over without changing anything, so this one was not run. Do something different, or tell the user what is blocking you."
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
        let note = guard.after(tool, kind, input, failed);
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
            let (verdict, note) = call(&mut guard, "edit", Kind::Write, &json!({ "n": n }), true);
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
        guard.after("read", Kind::Other, &a, false);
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
    fn a_cycle_broken_by_a_write_starts_again() {
        let mut guard = LoopGuard::new(limits());
        for _ in 0..2 {
            round(&mut guard, ["a", "b"]);
        }
        call(&mut guard, "edit", Kind::Write, &json!({ "path": "a" }), false);
        let verdicts = round(&mut guard, ["a", "b"]);
        assert_eq!(verdicts, [Verdict::Go, Verdict::Go]);
        // Without the write the third round would have been the warning.
        assert_eq!(round(&mut guard, ["a", "b"]), [Verdict::Go, Verdict::Go]);
    }

    #[test]
    fn a_write_clears_the_failures_but_not_the_caps() {
        let mut guard = LoopGuard::new(LoopLimits {
            web_searches: 2,
            ..limits()
        });
        let input = json!({ "command": "make" });
        for _ in 0..3 {
            call(&mut guard, "shell", Kind::Write, &input, true);
        }
        assert!(matches!(
            guard.before("shell", Kind::Write, &input),
            Verdict::Block(_)
        ));
        call(&mut guard, "web_search", Kind::Web, &json!({ "q": 1 }), false);
        call(&mut guard, "edit", Kind::Write, &json!({ "path": "a" }), false);
        assert_eq!(guard.before("shell", Kind::Write, &input), Verdict::Go);
        call(&mut guard, "web_search", Kind::Web, &json!({ "q": 2 }), false);
        assert!(matches!(
        guard.before("web_fetch", Kind::Web, &json!({ "url": "x" })),
        Verdict::Block(reason) if reason.contains("max_web_per_turn")
               ));
    }

    #[test]
    fn web_calls_and_spawns_are_capped_per_prompt() {
        let mut guard = LoopGuard::new(LoopLimits {
            web_searches: 3,
            spawns: 2,
            ..limits()
        });
        for n in 0..3 {
            assert_eq!(
                guard.before("web_search", Kind::Web, &json!({ "q": n })),
                Verdict::Go
            );
        }
        assert!(matches!(
            guard.before("web_search", Kind::Web, &json!({ "q": 3 })),
            Verdict::Block(_)
        ));
        for n in 0..2 {
            assert_eq!(guard.before("task", Kind::Spawn, &json!({ "n": n })), Verdict::Go);
        }
        assert!(matches!(
        guard.before("task", Kind::Spawn, &json!({ "n": 2 })),
        Verdict::Block(reason) if reason.contains("max_spawns_per_turn")
               ));
        // Other tools are not capped.
        assert_eq!(guard.before("read", Kind::Other, &json!({})), Verdict::Go);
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
