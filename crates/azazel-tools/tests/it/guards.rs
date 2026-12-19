//! The done-check and the stuck guard as the event bus drives them, beside the checks on write
//! whose clean run counts as a check.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use azazel_agent::{AgentInfo, Services, Tool, ToolCtx, ToolOutput, UpdateSink};
use azazel_ai::Block;
use azazel_core::config::CheckReport;
use azazel_core::config::Config;
use azazel_core::process::Shell;
use azazel_core::runaway::Runaway;
use azazel_core::{Event, ExtCtx, LoadOptions, Outcome, Paths, PermissionState, Registry, StartSource};
use azazel_tools::CoreToolsExt;
use azazel_tools::check::ChecksExt;
use azazel_tools::guards::{GuardsExt, Verification};
use azazel_tools::loop_guard::LoopLimits;
use serde_json::json;
use tokio_util::sync::CancellationToken;

static FIXTURE: LazyLock<PathBuf> = LazyLock::new(|| crate::common::fixture_program("fake-check"));

struct Bench {
    dir: tempfile::TempDir,
    registry: Registry,
}

/// A project whose `.chk` files a stand-in checker checks (it finds what `findings.txt`
/// holds), with the guards as `guards` sets them.
fn bench(guards: GuardsExt) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let registry = Registry::new(ExtCtx {
        services: Arc::new(Services::new()),
        cwd: root.clone(),
        session_id: "s".into(),
    });
    // Where each agent works: the guards scope what an edit clears by it.
    let paths = Paths::discover(&root, Some(&root.join("home").to_string_lossy()));
    let loaded = Config::load(
        &paths,
        &LoadOptions {
            trusted: true,
            ..LoadOptions::default()
        },
    )
    .unwrap();
    registry
        .services
        .insert(Arc::new(PermissionState::new(&paths, &loaded).unwrap()));
    registry
        .load(&CoreToolsExt {
            shell: Shell::resolve(""),
            shell_timeout: Duration::from_secs(30),
            artifacts_dir: root.join(".artifacts"),
            read_guard: Default::default(),
            patch: Default::default(),
            routed: Vec::new(),
            todo_reminder: true,
        })
        .unwrap();
    let checker = format!(
        "\"{}\" --from \"{}\"",
        FIXTURE.display(),
        root.join("findings.txt").display()
    );
    registry
        .load(&ChecksExt {
            root,
            on_write: true,
            configured: BTreeMap::from([("chk".to_string(), checker)]),
            trusted: true,
            report: CheckReport::Delta,
            timeout: Duration::from_secs(30),
            limit: Duration::from_secs(30),
            gitleaks: None,
        })
        .unwrap();
    registry.load(&guards).unwrap();
    Bench { dir, registry }
}

const NO_LIMITS: LoopLimits = LoopLimits {
    same_call: 0,
    same_tool: 0,
    cycle: 0,
    web_searches: 0,
    spawns: 0,
};

fn guards() -> GuardsExt {
    GuardsExt {
        done_check: true,
        limits: LoopLimits {
            same_call: 3,
            same_tool: 5,
            cycle: 3,
            web_searches: 50,
            spawns: 50,
        },
        stop: false,
        runaway: true,
        verify: vec!["tools/ok --all".to_string()],
    }
}

fn agent(id: &str, depth: u32) -> AgentInfo {
    AgentInfo {
        id: id.into(),
        def: id.into(),
        parent: (depth > 0).then(|| "lead".to_string()),
        depth,
        session_id: "s".into(),
    }
}

impl Bench {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    async fn emit(&self, mut event: Event) -> (Event, Outcome) {
        let outcome = self.registry.bus.emit(&mut event).await;
        (event, outcome)
    }

    /// The permission state of the session, which knows where each agent works.
    fn permissions(&self) -> Arc<PermissionState> {
        self.registry
            .services
            .get::<PermissionState>()
            .expect("a permission state")
    }

    async fn prompt(&self) {
        self.emit(Event::UserPrompt {
            text: "go".into(),
            images: Vec::new(),
        })
        .await;
    }

    /// The lead writes `name` with the `write` tool, and the bus hears of the change as it
    /// does when the call went through the gate.
    async fn write(&self, name: &str, content: &str) -> String {
        let info = agent("lead", 0);
        let ctx = ToolCtx {
            agent_id: info.id.clone(),
            session_id: info.session_id.clone(),
            agent: info.clone(),
            call_id: "w".into(),
            cwd: self.dir.path().to_path_buf(),
            cancel: CancellationToken::new(),
            update: UpdateSink::default(),
            services: self.registry.services.clone(),
        };
        let tool: Arc<dyn Tool> = self.registry.tools.get(&ctx.agent, "write").unwrap();
        let output = tool.call(json!({ "path": name, "content": content }), &ctx).await;
        assert!(!output.is_error, "{}", output.text_content());
        self.changed(&info, name).await;
        output.text_content()
    }

    /// `who` changed `name`, as far as the bus is told.
    async fn changed(&self, who: &AgentInfo, name: &str) {
        self.emit(Event::FileChanged {
            agent: who.clone(),
            path: self.path(name),
            tool: "write".into(),
        })
        .await;
    }

    /// `who` runs `command` in the shell and it ends with `code`. Returns the result as the
    /// agent gets it.
    async fn shell(&self, who: &AgentInfo, call_id: &str, command: &str, code: i64) -> String {
        self.emit(Event::ToolCall {
            agent: who.clone(),
            call_id: call_id.into(),
            tool: "shell".into(),
            input: json!({ "command": command }),
            skip_prompt: false,
        })
        .await;
        let output = ToolOutput {
            content: vec![Block::text(format!("out\nexit code: {code}"))],
            is_error: false,
            details: Some(json!({ "exit_code": code, "timed_out": false })),
        };
        let (event, _) = self
            .emit(Event::ToolResult {
                agent: who.clone(),
                call_id: call_id.into(),
                tool: "shell".into(),
                output,
            })
            .await;
        match event {
            Event::ToolResult { output, .. } => output.text_content(),
            other => panic!("{other:?}"),
        }
    }

    /// What `who` is told when it stops, if anything.
    async fn stop(&self, who: AgentInfo) -> Option<String> {
        let event = Event::Stop {
            agent: who,
            stop_hook_active: false,
        };
        match self.emit(event).await.1 {
            Outcome::Block { reason } => Some(reason),
            Outcome::Continue => None,
        }
    }

    async fn lead_stops(&self) -> Option<String> {
        self.stop(agent("lead", 0)).await
    }
}

const DONE_CHECK_TAIL: &str = "</done-check>\nThis is an automatic note, not a message from the user. Prove \
                               the change: run the project's tests, its build or its linter now and say \
                               what they showed. If nothing can check it, say plainly in your answer that \
                               the change is unverified.";

fn done_check(files: &str, named: &str) -> String {
    format!(
        "<done-check>\n{files} changed in this turn and nothing has run since that shows the change \
         works: {named}\n{DONE_CHECK_TAIL}"
    )
}

#[tokio::test]
async fn the_lead_is_sent_back_once_when_it_stops_on_changes_nothing_has_checked() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    // Nothing changed: nothing to prove.
    assert_eq!(bench.lead_stops().await, None);

    bench.write("src/a.rs", "fn a() {}\n").await;
    bench.write("src/a.rs", "fn a() { }\n").await;
    bench.changed(&agent("coder-1", 1), "src/b.rs").await;
    // Prose is not something to build or test.
    bench.write("README.md", "# readme\n").await;
    // Looking around is not a check, and a check that an agent it started stops on is not the
    // lead's stop.
    bench.shell(&lead, "c1", "git status", 0).await;
    assert_eq!(bench.stop(agent("coder-1", 1)).await, None);
    assert_eq!(
        bench.lead_stops().await,
        Some(done_check("2 files", "src/a.rs, src/b.rs"))
    );
    // Once per prompt, whatever follows.
    bench.write("src/c.rs", "fn c() {}\n").await;
    assert_eq!(bench.lead_stops().await, None);

    // The next prompt starts over, and many files are named only in part.
    bench.prompt().await;
    assert_eq!(bench.lead_stops().await, None);
    for n in 0..7 {
        bench.changed(&lead, &format!("m{n}.py")).await;
    }
    assert_eq!(
        bench.lead_stops().await,
        Some(done_check(
            "7 files",
            "m0.py, m1.py, m2.py, m3.py, m4.py and 2 more"
        ))
    );
}

#[tokio::test]
async fn a_check_that_ran_after_the_last_change_is_proof_enough() {
    let bench = bench(guards());
    let lead = agent("lead", 0);

    // A test run, passing or failing, by the lead or by an agent it started.
    for (who, command, code) in [
        (lead.clone(), "cargo test --workspace 2>&1 | tail -n 5", 0),
        (lead.clone(), "npm test", 1),
        (agent("verifier-1", 1), "cd sub && pytest -q", 0),
        // The project's own check command, which no table knows.
        (lead.clone(), "tools/ok --all", 0),
    ] {
        bench.prompt().await;
        bench.changed(&lead, "src/a.rs").await;
        bench.shell(&who, "c1", command, code).await;
        assert_eq!(bench.lead_stops().await, None, "{command}");
    }

    // A check that ran before the change proves nothing about it.
    bench.prompt().await;
    bench.changed(&lead, "src/a.rs").await;
    bench.shell(&lead, "c1", "cargo test", 0).await;
    bench.changed(&lead, "src/b.rs").await;
    assert_eq!(bench.lead_stops().await, Some(done_check("1 file", "src/b.rs")));

    // A goal that was claimed done had the project's checks run by the harness, whether they
    // passed or sent the claim back.
    for verdict in [
        ToolOutput::text("verified"),
        ToolOutput::error("not met: 1 test fails"),
    ] {
        bench.prompt().await;
        bench.changed(&lead, "src/a.rs").await;
        bench
            .emit(Event::ToolResult {
                agent: lead.clone(),
                call_id: "g".into(),
                tool: "goal_done".into(),
                output: verdict,
            })
            .await;
        assert_eq!(bench.lead_stops().await, None);
    }
}

#[tokio::test]
async fn files_their_checker_found_clean_need_no_other_check() {
    let bench = bench(guards());
    bench.prompt().await;
    std::fs::write(bench.path("findings.txt"), "").unwrap();
    assert_eq!(bench.write("a.chk", "one\n").await, "created a.chk (4 bytes)");
    assert_eq!(bench.lead_stops().await, None);

    // One clean file and one nothing checks: the second is still unproven.
    bench.prompt().await;
    bench.write("a.chk", "two\n").await;
    bench.write("b.rs", "fn b() {}\n").await;
    assert_eq!(bench.lead_stops().await, Some(done_check("1 file", "b.rs")));

    // A warning is not an error: the file counts as clean, and the report of the checks, which
    // has the first word, tells the lead of the warning.
    bench.prompt().await;
    std::fs::write(bench.path("findings.txt"), "a.chk:1:1: warning: odd\n").unwrap();
    bench.write("a.chk", "three\n").await;
    let report = bench.lead_stops().await.unwrap();
    assert!(report.starts_with("<checks>\n"), "{report}");
    assert_eq!(bench.lead_stops().await, None);

    // With an error the report comes first and the done-check at the stop after it: the file is
    // still as the checker refused it.
    bench.prompt().await;
    std::fs::write(bench.path("findings.txt"), "a.chk:1:1: error: wrong\n").unwrap();
    bench.write("a.chk", "four\n").await;
    let report = bench.lead_stops().await.unwrap();
    assert!(report.starts_with("<checks>\n"), "{report}");
    assert_eq!(bench.lead_stops().await, Some(done_check("1 file", "a.chk")));
    assert_eq!(bench.lead_stops().await, None);
}

const STUCK: &str = "times in this turn with no success in between. Running it again will fail the same way: form a new hypothesis about the cause and test that before trying this again.";

#[tokio::test]
async fn the_third_failure_of_the_same_command_carries_a_note_and_so_does_every_third_after_it() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    let plain = "out\nexit code: 1";
    let noted = |count: u32| format!("{plain}\n[stuck] this call has failed {count} {STUCK}");

    assert_eq!(bench.shell(&lead, "c1", "cargo test -p core", 1).await, plain);
    // Another command in between, and another agent failing the same one, change nothing.
    assert_eq!(bench.shell(&lead, "c2", "cargo build", 1).await, plain);
    assert_eq!(
        bench
            .shell(&agent("coder-1", 1), "c3", "cargo test -p core", 1)
            .await,
        plain
    );
    // The same command, however it is spaced and whatever shapes its output.
    assert_eq!(
        bench
            .shell(&lead, "c4", "cargo  test -p core 2>&1 | tail -n 20", 1)
            .await,
        plain
    );
    assert_eq!(bench.shell(&lead, "c5", "cargo test -p core", 1).await, noted(3));
    // The fourth try of a command that failed three times is refused, and nothing runs.
    let (_, outcome) = bench
        .emit(Event::ToolCall {
            agent: lead.clone(),
            call_id: "c6".into(),
            tool: "shell".into(),
            input: json!({ "command": "cargo test -p core" }),
            skip_prompt: false,
        })
        .await;
    assert!(
        matches!(&outcome, Outcome::Block { reason } if reason.contains("loop guard")),
        "{outcome:?}"
    );
    // Another command is still allowed, and a write lifts the refusal.
    assert_eq!(
        bench.shell(&lead, "c7", "cargo build", 0).await,
        "out
exit code: 0"
    );
    bench
        .write(
            "src/a.rs",
            "fn a() {}
",
        )
        .await;
    assert_eq!(
        bench.shell(&lead, "c9", "cargo test -p core", 0).await,
        "out
exit code: 0"
    );
    assert_eq!(bench.shell(&lead, "c10", "cargo test -p core", 1).await, plain);
    assert_eq!(bench.shell(&lead, "c11", "cargo test -p core", 1).await, plain);
    // And a new prompt forgets the failures of the last.
    bench.prompt().await;
    assert_eq!(bench.shell(&lead, "c12", "cargo test -p core", 1).await, plain);
}

#[tokio::test]
async fn each_guard_is_off_when_its_setting_is() {
    let off = bench(GuardsExt {
        done_check: false,
        limits: NO_LIMITS,
        stop: false,
        runaway: false,
        verify: Vec::new(),
    });
    let lead = agent("lead", 0);
    off.prompt().await;
    off.changed(&lead, "src/a.rs").await;
    for n in 0..4 {
        let result = off.shell(&lead, &format!("c{n}"), "false", 1).await;
        assert_eq!(result, "out\nexit code: 1");
    }
    assert_eq!(off.lead_stops().await, None);
    assert!(off.registry.services.get::<Runaway>().is_none());

    // Each alone: the stuck guard without the done-check, and the other way round.
    let stuck_only = bench(GuardsExt {
        done_check: false,
        ..guards()
    });
    stuck_only.prompt().await;
    stuck_only.changed(&lead, "src/a.rs").await;
    stuck_only.shell(&lead, "c1", "false", 1).await;
    stuck_only.shell(&lead, "c2", "false", 1).await;
    let third = stuck_only.shell(&lead, "c3", "false", 1).await;
    assert!(third.contains("[stuck] this call has failed 3 times"), "{third}");
    assert_eq!(stuck_only.lead_stops().await, None);
    assert!(stuck_only.registry.services.get::<Runaway>().is_some());

    let done_only = bench(GuardsExt {
        limits: NO_LIMITS,
        ..guards()
    });
    done_only.prompt().await;
    done_only.changed(&lead, "src/a.rs").await;
    for n in 0..3 {
        let result = done_only.shell(&lead, &format!("c{n}"), "false", 1).await;
        assert_eq!(result, "out\nexit code: 1");
    }
    assert!(done_only.lead_stops().await.is_some());
}

#[tokio::test]
async fn the_session_knows_whether_its_changes_were_checked_whichever_guards_are_on() {
    for options in [
        guards(),
        GuardsExt {
            done_check: false,
            limits: NO_LIMITS,
            stop: false,
            runaway: false,
            verify: vec!["tools/ok --all".to_string()],
        },
    ] {
        let bench = bench(options);
        let lead = agent("lead", 0);
        let state = || bench.registry.services.get::<Verification>().unwrap().state();
        bench.prompt().await;
        // Nothing is said until code is changed; a check of nothing changed, or prose, adds none.
        assert_eq!(state(), None);
        bench.shell(&lead, "c0", "cargo test", 0).await;
        bench.write("README.md", "# readme\n").await;
        assert_eq!(state(), None);

        bench.write("src/a.rs", "fn a() {}\n").await;
        assert_eq!(state(), Some(false));
        // Looking around is not a check.
        bench.shell(&lead, "c1", "git status", 0).await;
        assert_eq!(state(), Some(false));
        // A test run counts, passing or failing, and so does the project's own command.
        bench.shell(&lead, "c2", "cargo test", 1).await;
        assert_eq!(state(), Some(true));
        bench.write("src/a.rs", "fn a() { }\n").await;
        assert_eq!(state(), Some(false));
        bench.shell(&lead, "c3", "tools/ok --all", 0).await;
        assert_eq!(state(), Some(true));

        // What an agent the lead started changes or checks is the session's.
        let coder = agent("coder-1", 1);
        bench.changed(&coder, "src/b.rs").await;
        assert_eq!(state(), Some(false));
        bench.shell(&coder, "c4", "pytest -q", 0).await;
        assert_eq!(state(), Some(true));

        // It lasts across prompts, and a claimed goal counts as checked.
        bench.prompt().await;
        assert_eq!(state(), Some(true));
        bench.changed(&lead, "src/c.rs").await;
        bench.prompt().await;
        assert_eq!(state(), Some(false));
        bench
            .emit(Event::ToolResult {
                agent: lead.clone(),
                call_id: "g".into(),
                tool: "goal_done".into(),
                output: ToolOutput::text("verified"),
            })
            .await;
        assert_eq!(state(), Some(true));

        // A session that starts has changed nothing.
        bench
            .emit(Event::SessionStart {
                source: StartSource::Startup,
            })
            .await;
        assert_eq!(state(), None);
    }
}

#[tokio::test]
async fn a_resume_keeps_the_open_edits_and_a_clear_forgets_them() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    let state = || bench.registry.services.get::<Verification>().unwrap().state();
    bench.prompt().await;
    bench.changed(&lead, "src/a.rs").await;
    assert_eq!(state(), Some(false));
    bench
        .emit(Event::SessionStart {
            source: StartSource::Resume,
        })
        .await;
    assert_eq!(state(), Some(false));
    bench
        .emit(Event::SessionStart {
            source: StartSource::Clear,
        })
        .await;
    assert_eq!(state(), None);
}

#[tokio::test]
async fn a_check_that_an_edit_by_another_agent_overtook_does_not_clear_that_edit() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    let coder = agent("coder-1", 1);
    let state = || bench.registry.services.get::<Verification>().unwrap().state();
    bench.prompt().await;
    bench.changed(&lead, "src/a.rs").await;

    // The lead's check starts, the coder edits another file, then the check ends.
    bench
        .emit(Event::ToolCall {
            agent: lead.clone(),
            call_id: "c1".into(),
            tool: "shell".into(),
            input: json!({ "command": "cargo test" }),
            skip_prompt: false,
        })
        .await;
    bench.changed(&coder, "src/b.rs").await;
    bench
        .emit(Event::ToolResult {
            agent: lead.clone(),
            call_id: "c1".into(),
            tool: "shell".into(),
            output: ToolOutput {
                content: vec![Block::text(
                    "out
exit code: 0",
                )],
                is_error: false,
                details: Some(json!({ "exit_code": 0, "timed_out": false })),
            },
        })
        .await;
    // The check never ran over `b.rs`: the change is still open, and the lead is asked.
    assert_eq!(state(), Some(false));
    let asked = bench.lead_stops().await.expect("b.rs was never checked");
    assert!(asked.contains("b.rs"), "{asked}");

    // A check that starts after the edit counts, failing or not.
    bench.shell(&lead, "c2", "cargo test", 1).await;
    assert_eq!(state(), Some(true));
}
/// What the bus says of a call of `tool` by `who`; when it lets it through, the call ends with
/// `output` and the result is what the agent is told.
async fn run_call(
    bench: &Bench,
    who: &AgentInfo,
    call_id: &str,
    tool: &str,
    input: serde_json::Value,
    output: ToolOutput,
) -> Result<String, String> {
    let (_, outcome) = bench
        .emit(Event::ToolCall {
            agent: who.clone(),
            call_id: call_id.into(),
            tool: tool.into(),
            input,
            skip_prompt: false,
        })
        .await;
    if let Outcome::Block { reason } = outcome {
        return Err(reason);
    }
    let (event, _) = bench
        .emit(Event::ToolResult {
            agent: who.clone(),
            call_id: call_id.into(),
            tool: tool.into(),
            output,
        })
        .await;
    match event {
        Event::ToolResult { output, .. } => Ok(output.text_content()),
        other => panic!("{other:?}"),
    }
}

fn exited(code: i64) -> ToolOutput {
    ToolOutput {
        content: vec![Block::text(format!("out\nexit code: {code}"))],
        is_error: false,
        details: Some(json!({ "exit_code": code, "timed_out": false })),
    }
}

/// A turn of `who` starts: `Some(reason)` when the run ends there.
async fn turn_starts(bench: &Bench, who: &AgentInfo) -> Option<String> {
    match bench.emit(Event::TurnStart { agent: who.clone() }).await.1 {
        Outcome::Block { reason } => Some(reason),
        Outcome::Continue => None,
    }
}

fn shell_call(command: &str) -> serde_json::Value {
    json!({ "command": command })
}

#[tokio::test]
async fn only_a_repeated_failure_or_a_cycle_ends_an_unattended_run_and_a_cap_does_not() {
    let bench = bench(GuardsExt {
        stop: true,
        done_check: false,
        limits: LoopLimits {
            web_searches: 1,
            spawns: 1,
            ..guards().limits
        },
        ..guards()
    });
    let lead = agent("lead", 0);
    bench.prompt().await;
    let ok = || ToolOutput::text("found");
    run_call(&bench, &lead, "w1", "web_search", json!({ "q": 1 }), ok())
        .await
        .unwrap();
    let refused = run_call(&bench, &lead, "w2", "web_search", json!({ "q": 2 }), ok()).await;
    assert!(refused.unwrap_err().contains("max_web_per_turn"));
    let two = json!({ "agents": [{ "agent": "a", "prompt": "p" }, { "agent": "b", "prompt": "p" }] });
    let refused = run_call(&bench, &lead, "t1", "task", two, ok()).await;
    assert!(refused.unwrap_err().contains("max_spawns_per_turn"));
    // Two caps were hit and the run goes on.
    assert_eq!(turn_starts(&bench, &lead).await, None);

    // The same failing call refused is what ends it.
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    let refused = run_call(&bench, &lead, "f3", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.unwrap_err().contains("the next refusal ends it"));
    // The model gets one more turn to change course.
    assert_eq!(turn_starts(&bench, &lead).await, None);
    let refused = run_call(&bench, &lead, "f4", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.is_err());
    let reason = turn_starts(&bench, &lead).await.expect("the run ends");
    assert!(reason.starts_with("Stopped: loop guard:"), "{reason}");
}

#[tokio::test]
async fn two_refusals_in_one_reply_still_give_the_model_its_extra_turn() {
    let bench = bench(GuardsExt {
        stop: true,
        ..guards()
    });
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("a{n}"), "cargo test", 1).await;
        bench.shell(&lead, &format!("b{n}"), "cargo build", 1).await;
    }
    // One reply with two calls, both refused.
    for (id, command) in [("a3", "cargo test"), ("b3", "cargo build")] {
        run_call(&bench, &lead, id, "shell", shell_call(command), exited(1))
            .await
            .unwrap_err();
    }
    assert_eq!(turn_starts(&bench, &lead).await, None);
    // The next reply is refused too: now the run ends.
    run_call(&bench, &lead, "a4", "shell", shell_call("cargo test"), exited(1))
        .await
        .unwrap_err();
    assert!(turn_starts(&bench, &lead).await.is_some());
}

#[tokio::test]
async fn a_client_that_attaches_after_the_second_refusal_keeps_the_run_going() {
    let bench = bench(GuardsExt {
        stop: true,
        ..guards()
    });
    let attended = Arc::new(azazel_core::Attended::default());
    bench.registry.services.insert(attended.clone());
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    for n in 3..5 {
        run_call(
            &bench,
            &lead,
            &format!("f{n}"),
            "shell",
            shell_call("cargo test"),
            exited(1),
        )
        .await
        .unwrap_err();
        if n == 3 {
            assert_eq!(turn_starts(&bench, &lead).await, None);
        }
    }
    // Somebody attached while the model was answering: the run is theirs now.
    attended.set(1);
    assert_eq!(turn_starts(&bench, &lead).await, None);
}

#[tokio::test]
async fn a_client_attached_to_the_session_is_never_stopped() {
    let bench = bench(GuardsExt {
        stop: true,
        ..guards()
    });
    let attended = Arc::new(azazel_core::Attended::default());
    bench.registry.services.insert(attended.clone());
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    // Somebody attaches to the session a schedule started: the refusals are theirs to judge.
    attended.set(1);
    for n in 3..6 {
        let refused = run_call(
            &bench,
            &lead,
            &format!("f{n}"),
            "shell",
            shell_call("cargo test"),
            exited(1),
        )
        .await;
        assert!(!refused.unwrap_err().contains("the next refusal"));
        assert_eq!(turn_starts(&bench, &lead).await, None);
    }
    // They leave; the run is unattended again, from its next refusal.
    attended.set(0);
    for n in 6..8 {
        run_call(
            &bench,
            &lead,
            &format!("f{n}"),
            "shell",
            shell_call("cargo test"),
            exited(1),
        )
        .await
        .unwrap_err();
        // Each refusal is in a turn of its own.
        if n == 6 {
            assert_eq!(turn_starts(&bench, &lead).await, None);
        }
    }
    assert!(turn_starts(&bench, &lead).await.is_some());
}

#[tokio::test]
async fn a_shell_poll_that_fails_with_new_output_each_time_is_not_stuck() {
    let bench = bench(GuardsExt {
        stop: true,
        ..guards()
    });
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..12 {
        let output = ToolOutput {
            content: vec![Block::text(format!("not up yet, {n}s"))],
            is_error: false,
            details: Some(json!({ "exit_code": 22 })),
        };
        run_call(
            &bench,
            &lead,
            &format!("p{n}"),
            "shell",
            shell_call("curl -sf localhost:8080/health"),
            output,
        )
        .await
        .unwrap();
        assert_eq!(turn_starts(&bench, &lead).await, None);
    }
}

#[tokio::test]
async fn a_successful_shell_call_does_not_hide_a_failing_one_that_repeats() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("t{n}"), "cargo test", 1).await;
        bench.shell(&lead, &format!("s{n}"), "git status", 0).await;
    }
    let refused = run_call(&bench, &lead, "t3", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.unwrap_err().contains("loop guard"));
}

#[tokio::test]
async fn edits_that_undo_each_other_are_caught_as_a_cycle() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    let edit = |new: &str| json!({ "path": "a.txt", "old": "x", "new": new });
    let mut warned = false;
    for round in 0..3 {
        for (n, new) in ["A", "B"].into_iter().enumerate() {
            let told = run_call(
                &bench,
                &lead,
                &format!("e{round}{n}"),
                "edit",
                edit(new),
                ToolOutput::text("edited"),
            )
            .await
            .unwrap();
            warned |= told.contains("[loop]");
            bench.changed(&lead, "a.txt").await;
        }
    }
    assert!(warned);
}

#[tokio::test]
async fn an_edit_resets_the_agents_in_its_directory_and_not_those_in_another_worktree() {
    let bench = bench(guards());
    let (lead, same_dir, in_tree) = (agent("lead", 0), agent("coder-1", 1), agent("coder-2", 1));
    let permissions = bench.permissions();
    permissions.set_agent_cwd("coder-2", bench.path("tree"));
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    let refused = run_call(&bench, &lead, "f3", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.is_err());
    // An agent in a worktree of its own: the lead's test is no nearer to passing.
    bench.changed(&in_tree, "tree/a.rs").await;
    let refused = run_call(&bench, &lead, "f4", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.is_err());
    // One in the same directory may have fixed it.
    bench.changed(&same_dir, "src/fix.rs").await;
    let run = run_call(&bench, &lead, "f5", "shell", shell_call("cargo test"), exited(1)).await;
    assert_eq!(
        run.unwrap(),
        "out
exit code: 1"
    );
}

#[tokio::test]
async fn a_refusal_in_a_run_that_is_not_unattended_only_refuses_the_call() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    let refused = run_call(&bench, &lead, "f3", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.unwrap_err().contains("loop guard"));
    assert_eq!(turn_starts(&bench, &lead).await, None);
}

#[tokio::test]
async fn a_retry_of_a_shell_command_with_another_timeout_or_directory_is_a_new_call() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    let shell = |timeout: i64, cwd: &str, description: &str| json!({ "command": "cargo test", "timeout_secs": timeout, "cwd": cwd, "description": description });
    for n in 0..3 {
        let described = format!("try {n}");
        run_call(
            &bench,
            &lead,
            &format!("a{n}"),
            "shell",
            shell(10, "a", &described),
            exited(1),
        )
        .await
        .unwrap();
    }
    // The description is only a label: still the same call, and refused.
    let same = run_call(
        &bench,
        &lead,
        "a3",
        "shell",
        shell(10, "a", "another label"),
        exited(1),
    )
    .await;
    assert!(same.unwrap_err().contains("loop guard"));
    // A longer time allowed, or another directory, may well end differently.
    run_call(&bench, &lead, "b1", "shell", shell(60, "a", "x"), exited(1))
        .await
        .unwrap();
    run_call(&bench, &lead, "b2", "shell", shell(10, "b", "x"), exited(1))
        .await
        .unwrap();
}

#[tokio::test]
async fn another_agents_edit_is_progress_for_every_agent() {
    let bench = bench(guards());
    let (lead, coder) = (agent("lead", 0), agent("coder-1", 1));
    bench.prompt().await;
    for n in 0..3 {
        bench.shell(&lead, &format!("f{n}"), "cargo test", 1).await;
    }
    let refused = run_call(&bench, &lead, "f3", "shell", shell_call("cargo test"), exited(1)).await;
    assert!(refused.is_err());
    // A sub-agent changes a file: the lead's test may pass now.
    bench.changed(&coder, "src/fix.rs").await;
    let run = run_call(&bench, &lead, "f4", "shell", shell_call("cargo test"), exited(1)).await;
    assert_eq!(run.unwrap(), "out\nexit code: 1");
}

#[tokio::test]
async fn polling_that_returns_something_new_is_no_cycle_and_a_pty_exit_code_is_no_failure() {
    let bench = bench(guards());
    let lead = agent("lead", 0);
    bench.prompt().await;
    for round in 0..8 {
        for id in ["j1", "j2"] {
            let polled = run_call(
                &bench,
                &lead,
                &format!("{id}-{round}"),
                "job",
                json!({ "action": "output", "id": id }),
                ToolOutput::text(format!("{id} printed line {round}")),
            )
            .await
            .unwrap();
            assert!(!polled.contains("[loop]"), "{polled}");
        }
    }
    // Reading a program that ended with a code reports that code; the read itself worked.
    let pty_read = || ToolOutput {
        content: vec![Block::text("done")],
        is_error: false,
        details: Some(json!({ "pty_id": "p1", "state": "exited", "exit_code": 3 })),
    };
    let same = json!({ "action": "read", "id": "p1" });
    for n in 0..5 {
        let read = run_call(&bench, &lead, &format!("q{n}"), "pty", same.clone(), pty_read()).await;
        assert_eq!(read.unwrap(), "done", "read {n}");
    }
}

#[tokio::test]
async fn one_task_call_counts_as_many_spawns_as_agents_and_a_denied_call_counts_as_none() {
    let bench = bench(GuardsExt {
        limits: LoopLimits {
            web_searches: 1,
            spawns: 10,
            ..guards().limits
        },
        ..guards()
    });
    let lead = agent("lead", 0);
    bench.prompt().await;
    // Web calls the permission prompt denied never end: the cap is still unused.
    for n in 0..3 {
        let (_, outcome) = bench
            .emit(Event::ToolCall {
                agent: lead.clone(),
                call_id: format!("d{n}"),
                tool: "web_search".into(),
                input: json!({ "q": n }),
                skip_prompt: false,
            })
            .await;
        assert_eq!(outcome, Outcome::Continue);
    }
    let agents = |count: usize| json!({ "agents": (0..count).map(|n| json!({ "agent": format!("a{n}"), "prompt": "p" })).collect::<Vec<_>>() });
    run_call(
        &bench,
        &lead,
        "t1",
        "task",
        agents(10),
        ToolOutput::text("started"),
    )
    .await
    .unwrap();
    let more = run_call(
        &bench,
        &lead,
        "t2",
        "task",
        agents(1),
        ToolOutput::text("started"),
    )
    .await;
    assert!(more.unwrap_err().contains("max_spawns_per_turn"));
}
