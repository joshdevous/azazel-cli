//! Main's kill analysis, kept verbatim as a floor: the public guard refuses whenever this does.

// shortcut: a second, older analysis kept as a floor; delete this file once the new analysis has a test
// for every refusal here and one release has passed without a floor-only refusal.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::shell::{KILL_DENIED, MASS_KILL_DENIED};

const MAX_NESTING: usize = 3;

fn unquote(word: &str) -> String {
    let inner = word
        .strip_prefix("$'")
        .and_then(|w| w.strip_suffix('\''))
        .or_else(|| {
            ['"', '\'']
                .iter()
                .find_map(|q| word.strip_prefix(*q).and_then(|w| w.strip_suffix(*q)))
        });
    inner.unwrap_or(word).to_string()
}

/// The program name without directory or `.exe`.
fn program(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// Drops leading wrappers (`sudo`, `env`, `command`, `nohup`, `time`, `xargs`) with their options
/// and, for `env`, its assignments. A wrapper with nothing after it is kept as the command.
/// With `for_kill_guard` it drops `timeout`, `nice`, `exec`, `winpty` and `start` too; rule
/// subjects do not, so `shell(timeout:*)` still matches.
fn strip_wrappers(mut words: Vec<String>, for_kill_guard: bool) -> Vec<String> {
    for _ in 0..8 {
        let Some(first) = words.first() else { break };
        let takes_value: &[&str] = match program(&unquote(first)) {
            "sudo" => &["-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U"],
            "xargs" => &["-n", "-P", "-I", "-L", "-s", "-E", "-d", "-a"],
            "env" => &["-u", "-C", "-S"],
            "time" => &["-f", "-o"],
            "command" | "nohup" => &[],
            "timeout" if for_kill_guard => &["-s", "-k", "--signal", "--kill-after"],
            "nice" if for_kill_guard => &["-n", "--adjustment"],
            "exec" | "winpty" if for_kill_guard => &[],
            // `cmd /c start /b "" program`: the options, then the title, which is empty once unquoted.
            "start" if for_kill_guard => &[],
            _ => break,
        };
        let wrapper = program(&unquote(first)).to_string();
        let is_env = wrapper == "env";
        let mut i = 1;
        while i < words.len() {
            let word = words[i].as_str();
            if word == "--" {
                i += 1;
                break;
            }
            if word.starts_with('-') || (wrapper == "start" && word.starts_with('/')) {
                i += if takes_value.contains(&word) { 2 } else { 1 };
            } else if is_env && word.contains('=') {
                i += 1;
            } else {
                break;
            }
        }
        // The duration of `timeout 5 cmd` and the empty title of `start "" cmd`.
        if (wrapper == "timeout" || (wrapper == "start" && words.get(i).is_some_and(String::is_empty)))
            && i < words.len()
        {
            i += 1;
        }
        if i >= words.len() {
            break;
        }
        words.drain(..i);
    }
    words
}

/// The script text of `sh -c <script>` (any POSIX shell) or `eval <words>`.
fn inline_script(words: &[String]) -> Option<String> {
    let (first, rest) = words.split_first()?;
    match program(first) {
        "eval" if !rest.is_empty() => Some(rest.join(" ")),
        "bash" | "sh" | "zsh" | "dash" | "ksh" => {
            let flag = rest
                .iter()
                .position(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('c'))?;
            rest.get(flag + 1).cloned()
        }
        _ => None,
    }
}

fn positionals<'a>(args: &'a [String], takes_value: &'a [&str]) -> impl Iterator<Item = &'a str> {
    let mut skip = false;
    args.iter().map(String::as_str).filter(move |arg| {
        if std::mem::take(&mut skip) {
            return false;
        }
        if arg.starts_with('-') {
            skip = takes_value.contains(arg);
            return false;
        }
        true
    })
}

const AZAZEL_NAMES: [&str; 2] = ["azazel", "azazel.exe"];

/// Whether the image or process name `pattern` (with wildcards) can be azazel.
fn wildcard_names_azazel(pattern: &str) -> bool {
    let pattern = pattern.trim_matches(['\'', '"']);
    if !pattern.contains(['*', '?', '[', '{']) {
        // No wildcard: no glob to compile.
        return AZAZEL_NAMES.iter().any(|name| name.eq_ignore_ascii_case(pattern));
    }
    globset::GlobBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .is_ok_and(|glob| {
            let glob = glob.compile_matcher();
            AZAZEL_NAMES.iter().any(|name| glob.is_match(name))
        })
}

/// Whether the regular expression `pattern` (`pkill`, `pgrep`, `grep`) matches azazel, or
/// contains its name, as a pattern for the whole command line (`pkill -f`) does.
fn regex_names_azazel(pattern: &str) -> bool {
    pattern.to_lowercase().contains("azazel")
        || Regex::new(&format!("(?i){pattern}"))
            .is_ok_and(|re| AZAZEL_NAMES.iter().any(|name| re.is_match(name)))
}

/// `IMAGENAME eq azazel.exe` as `taskkill` and `tasklist` take it in `/FI`. `ne` selects every
/// other process, azazel among them unless it is the name that is left out.
fn image_filter_selects_azazel(filter: &str) -> bool {
    let words: Vec<&str> = filter.split_whitespace().collect();
    let Some(at) = words.iter().position(|w| w.eq_ignore_ascii_case("imagename")) else {
        return false;
    };
    let value = words.get(at + 2).copied().unwrap_or_default();
    match words.get(at + 1).map(|op| op.to_ascii_lowercase()).as_deref() {
        Some("eq") => wildcard_names_azazel(value),
        Some("ne") => !wildcard_names_azazel(value),
        _ => false,
    }
}

/// Whether `arg` is the option `flag` (`im` for `/IM`, `-IM` and `//IM`) of a Windows command.
fn is_windows_flag(arg: &str, flag: &str) -> bool {
    arg.to_ascii_lowercase()
        .strip_prefix(['/', '-'])
        .is_some_and(|n| n.trim_start_matches('/') == flag)
}

/// The values of the option `flag` of a Windows command.
fn windows_option<'a>(args: &'a [String], flag: &'a str) -> impl Iterator<Item = &'a str> {
    args.windows(2)
        .filter(move |pair| is_windows_flag(&pair[0], flag))
        .map(|pair| pair[1].as_str())
}

/// The values of a PowerShell `-Name` or `-ProcessName` parameter, which may be shortened
/// (`-n`, `-Pro`), written `-Name:value` and given a comma-separated list (`-Name cargo, azazel`).
fn powershell_names(args: &[String]) -> Vec<&str> {
    let mut values = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        let Some(param) = arg.strip_prefix('-') else {
            continue;
        };
        let (key, inline) = match param.split_once(':') {
            Some((key, value)) => (key.to_ascii_lowercase(), Some(value)),
            None => (param.to_ascii_lowercase(), None),
        };
        let is_name = !key.is_empty()
            && ("name".starts_with(&key) || (key.len() >= 2 && "processname".starts_with(&key)));
        if !is_name {
            continue;
        }
        let mut at = if inline.is_some() { i } else { i + 1 };
        let mut value = inline.or_else(|| args.get(at).map(String::as_str));
        while let Some(v) = value {
            values.extend(v.split(',').filter(|v| !v.is_empty()));
            // A list goes on while a value ends in a comma or the next one starts with one.
            if !v.ends_with(',') && !args.get(at + 1).is_some_and(|next| next.starts_with(',')) {
                break;
            }
            at += 1;
            value = args.get(at).map(String::as_str);
        }
    }
    values
}

/// Whether a `name = 'x'` or `name like 'x%'` of a WMI or CIM query can select azazel.
fn query_selects_azazel(text: &str) -> bool {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)\bname\s*(?:=|like)\s*["']?([^"'\s)]+)"#).expect("static regex"));
    NAME.captures_iter(text)
        .any(|c| wildcard_names_azazel(&c[1].replace('%', "*").replace('_', "?")))
}

/// What the commands of one statement (a pipeline and what it holds) do about processes. Ending
/// processes by a name needs the name in the command that ends them, or a command that lists
/// them by it in the same statement.
#[derive(Default)]
struct Facts {
    /// A command lists processes by a name that can be azazel (`pgrep azazel`, `Get-Process azazel*`).
    lists: bool,
    /// A command lists processes, which a filter may narrow to azazel (`ps`, `Get-Process`).
    ps: bool,
    /// A command ends the processes it is given, and not only ones named by a literal number.
    killer: bool,
    /// The words of the other commands: a filter among them (`grep`, `awk`, a script block) may name azazel.
    others: Vec<String>,
    /// The patterns of `grep` and its kind, which are regular expressions.
    patterns: Vec<String>,
    /// Every word, to see which variables a killer reads.
    words: Vec<String>,
    /// The variables the statement sets (`$p = ...`, `p=$(...)`, `foreach ($p in ...)`).
    assigned: Vec<String>,
}

impl Facts {
    /// Whether a command that is no listing and no killer names azazel, or can match its name.
    fn filters(&self) -> bool {
        static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w*?.%-]+").expect("static regex"));
        self.patterns.iter().any(|p| regex_names_azazel(p))
            || self.others.iter().any(|word| {
                word.to_ascii_lowercase().contains("azazel")
                    || TOKEN.find_iter(word).any(|t| {
                        // A bare `%` is the alias of `ForEach-Object`, not a wildcard.
                        t.as_str() != "%" && wildcard_names_azazel(&t.as_str().replace('%', "*"))
                    })
            })
    }

    /// What an inline script run by the command (`xargs sh -c '...'`) knows of its input.
    fn inherit(&self) -> Facts {
        Facts {
            lists: self.lists,
            ps: self.ps,
            others: self.others.clone(),
            patterns: self.patterns.clone(),
            ..Facts::default()
        }
    }

    fn lists_azazel(&self) -> bool {
        self.lists || (self.ps && self.killer && self.filters())
    }
}

#[derive(Default)]
struct KillScan {
    /// A command ends processes by a name that can be azazel.
    kills: bool,
    /// A command ends every process.
    mass: bool,
    /// Variables that hold what a listing by azazel's name found.
    tainted: Vec<String>,
}

/// The words that start a statement and are not its command.
const LEADING: [&str; 8] = ["do", "then", "else", "elif", "if", "while", "until", "!"];
/// The words after which a `{ }` is a body, a statement list of its own, not a script block.
const CONTROL: [&str; 14] = [
    "if", "elseif", "else", "while", "for", "foreach", "until", "switch", "try", "catch", "finally", "do",
    "function", "filter",
];

impl KillScan {
    fn block(&mut self, statements: &[Statement], depth: usize, outer: Option<&Facts>) {
        for statement in statements {
            self.statement(statement, depth, outer);
        }
    }

    /// One pipeline: what lists processes can feed what ends them when they are in the same
    /// statement, or when a variable carries the listing from an earlier one.
    fn statement(&mut self, statement: &Statement, depth: usize, outer: Option<&Facts>) {
        let mut facts = outer.map_or_else(Facts::default, Facts::inherit);
        let mut bodies = Vec::new();
        for (index, stage) in statement.iter().enumerate() {
            self.stage(stage, index, statement.len() == 1, &mut facts, &mut bodies, depth);
        }
        self.mass |=
            ends_everything(statement) || foreach_ends_everything(statement) || kills_every_listed(statement);
        let by_name =
            facts.lists || (facts.ps && (facts.killer || !facts.assigned.is_empty()) && facts.filters());
        if facts.killer && (facts.lists_azazel() || self.reads_tainted(&facts)) {
            self.kills = true;
        }
        if by_name {
            self.tainted.append(&mut facts.assigned);
        }
        for body in bodies {
            self.block(&body.statements, depth, None);
        }
    }

    fn stage<'a>(
        &mut self,
        stage: &'a Stage,
        index: usize,
        solo: bool,
        facts: &mut Facts,
        bodies: &mut Vec<&'a Sub>,
        depth: usize,
    ) {
        let raw: Vec<String> = stage
            .iter()
            .filter_map(|item| match item {
                Item::Word(word) => Some(word.clone()),
                Item::Sub(_) => None,
            })
            .collect();
        let control = index == 0
            && raw
                .first()
                .is_some_and(|w| CONTROL.contains(&w.to_ascii_lowercase().as_str()));
        for item in stage {
            let Item::Sub(sub) = item else { continue };
            let body = match sub.kind {
                SubKind::Brace => control || (raw.is_empty() && solo),
                SubKind::Paren => raw.is_empty() && solo,
                SubKind::Expr => false,
            };
            if body {
                bodies.push(sub);
            } else {
                for statement in &sub.statements {
                    for (i, inner) in statement.iter().enumerate() {
                        self.stage(inner, i, statement.len() == 1, facts, bodies, depth);
                    }
                }
            }
        }
        facts.words.extend(raw.iter().cloned());
        facts.killer |= raw.iter().any(|w| {
            let w = w.to_ascii_lowercase();
            w.ends_with(".kill(") || w.ends_with(".terminate(")
        });
        let words = normalise(raw, facts);
        if !words.is_empty() {
            self.command(&words, facts, depth);
        }
    }

    fn command(&mut self, words: &[String], facts: &mut Facts, depth: usize) {
        let words = strip_wrappers(words.to_vec(), true);
        let Some((first, args)) = words.split_first() else {
            return;
        };
        let name = program(&first.to_ascii_lowercase()).to_string();
        let mut other = false;
        match name.as_str() {
            "taskkill" => {
                self.kills |= windows_option(args, "im").any(wildcard_names_azazel)
                    || windows_option(args, "fi")
                        .any(|f| image_filter_selects_azazel(f) || title_filter_selects_azazel(f));
                self.mass |= taskkill_ends_everything(args);
                // A PID that is not a number written out was found by something else.
                facts.killer |= args.iter().enumerate().any(|(i, a)| {
                    is_windows_flag(a, "pid") && !args.get(i + 1).is_some_and(|pid| is_number(pid))
                });
            }
            "tasklist" => {
                facts.ps = true;
                facts.lists |= windows_option(args, "fi").any(image_filter_selects_azazel);
            }
            "pkill" | "killall" => {
                let takes_value: &[&str] = if name == "pkill" {
                    &["-u", "-U", "-g", "-G", "-P", "-s", "-t", "-T", "-F", "-c"]
                } else {
                    &["-u", "-s", "-y", "-o"]
                };
                self.kills |= positionals(args, takes_value).any(regex_names_azazel);
                // Every process of a user, with no name, parent, group, terminal or session to narrow it.
                // For `killall` `-s` is the signal, so only `pkill` is narrowed.
                let narrowed = name == "pkill"
                    && args
                        .iter()
                        .any(|a| matches!(a.as_str(), "-P" | "-g" | "-G" | "-t" | "-T" | "-s" | "-F"));
                self.mass |= args.iter().any(|a| a == "-u" || a == "-U")
                    && !narrowed
                    && positionals(args, takes_value).next().is_none();
            }
            "pgrep" | "pidof" => {
                let takes_value: &[&str] =
                    &["-u", "-U", "-g", "-G", "-P", "-s", "-t", "-T", "-F", "-c", "-o"];
                facts.lists |= positionals(args, takes_value).any(regex_names_azazel);
            }
            "stop-process" | "spps" | "kill" => {
                self.kills |= powershell_names(args).into_iter().any(wildcard_names_azazel);
                // `kill -9 -1` and `kill -- -1` signal every process the user may.
                self.mass |= name == "kill" && args.iter().skip(1).any(|a| a == "-1");
                facts.killer |= !only_numbers(args);
            }
            "get-process" | "gps" | "ps" => {
                facts.ps = true;
                // `Get-Process cargo,azazel`, `ps azazel` (the PowerShell alias), `ps -C azazel`.
                let named = args
                    .iter()
                    .filter(|a| !a.starts_with('-'))
                    .flat_map(|a| a.split(','))
                    .filter(|a| !a.is_empty());
                facts.lists |= named.chain(powershell_names(args)).any(wildcard_names_azazel);
            }
            "get-ciminstance" | "get-wmiobject" | "gcim" | "gwmi" => {
                facts.ps = true;
                facts.lists |= query_selects_azazel(&args.join(" "));
            }
            "wmic" => {
                let text = args.join(" ").to_ascii_lowercase();
                if text.contains("process") {
                    let ends = text.contains("delete") || text.contains("terminate");
                    if query_selects_azazel(&text) {
                        self.kills |= ends;
                        facts.lists = true;
                    } else {
                        self.mass |= ends && !text.contains("where");
                    }
                }
            }
            "invoke-cimmethod" | "icim" | "remove-ciminstance" | "invoke-wmimethod" | "remove-wmiobject" => {
                facts.killer = true
            }
            "grep" | "egrep" | "fgrep" | "rg" | "select-string" | "sls" | "findstr" => {
                other = true;
                facts
                    .patterns
                    .extend(args.iter().filter(|a| !a.starts_with('-')).cloned());
            }
            _ => other = true,
        }
        if other {
            facts.others.extend(words.iter().cloned());
        }
        if depth < MAX_NESTING
            && let Some(script) = inline_script(&words).or_else(|| windows_script(&words))
        {
            // What the pipe fed in (`pgrep azazel | xargs sh -c 'kill $@'`) is what the script reads.
            self.block(&parse_statements(&script), depth + 1, Some(&*facts));
        }
    }

    /// Whether the statement reads a variable that an earlier listing by azazel's name filled.
    fn reads_tainted(&self, facts: &Facts) -> bool {
        // `$p`, `${p}` and `$p.Id`: the name after a `$`, ending at a character a name cannot hold.
        let reads = |word: &str, name: &str| {
            word.match_indices('$').any(|(at, _)| {
                let rest = word[at + 1..].trim_start_matches('{');
                rest.get(..name.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(name))
                    && !rest[name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            })
        };
        self.tainted
            .iter()
            .any(|name| facts.words.iter().any(|word| reads(word, name)))
    }
}

/// Drops what leads a command without being it: `do`, `then`, `if`; `$p =`, `p=` and `$p in`,
/// which are noted as set variables; a `for p in` list.
fn normalise(mut words: Vec<String>, facts: &mut Facts) -> Vec<String> {
    let name = |word: &str| {
        word.trim_start_matches('$')
            .trim_end_matches('+')
            .to_ascii_lowercase()
    };
    // `skip` counts the words to drop, and they go in one `drain`, so a long run costs no quadratic moves.
    let skip = words
        .iter()
        .take_while(|w| LEADING.contains(&w.to_ascii_lowercase().as_str()))
        .count();
    words.drain(..skip);
    // `export P=...`, `local P=...`, `declare -x P=...` are assignments.
    if words.first().is_some_and(|w| {
        matches!(
            w.as_str(),
            "export" | "local" | "declare" | "typeset" | "readonly"
        )
    }) {
        let flags = 1 + words[1..].iter().take_while(|w| w.starts_with('-')).count();
        words.drain(..flags);
    }
    if words.first().is_some_and(|w| w.eq_ignore_ascii_case("for")) && words.get(2).is_some_and(|w| w == "in")
    {
        facts.assigned.push(name(&words[1]));
        words.clear();
    }
    let mut at = 0;
    while let Some(first) = words.get(at).cloned() {
        let dollar = first.starts_with('$');
        let variable = |text: &str| {
            let n = name(text);
            !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':'))
        };
        if let Some((var, rest)) = first.split_once('=')
            && variable(var)
        {
            facts.assigned.push(name(var));
            // `$p=Get-Process x` runs what follows; `A=1 cmd` has a value in front of the command.
            if dollar && !rest.is_empty() {
                words[at] = rest.to_string();
                break;
            }
            at += 1;
        } else if dollar
            && matches!(words.get(at + 1).map(String::as_str), Some("=" | "+=" | "in"))
            && variable(&first)
        {
            facts.assigned.push(name(&first));
            at += 2;
        } else {
            break;
        }
    }
    words.drain(..at);
    // `read p q` (also behind `IFS=`) sets the names it is given (`REPLY` with none) from what is piped into it.
    if words.first().is_some_and(|w| w == "read") {
        let mut names: Vec<String> = words[1..]
            .iter()
            .filter(|w| !w.starts_with('-'))
            .map(|w| name(w))
            .collect();
        if names.is_empty() {
            names.push("reply".to_string());
        }
        facts.assigned.extend(names);
        words.clear();
    }
    words
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Whether every process `kill` and `Stop-Process` are given is a number written out
/// (`kill 1234`, `Stop-Process -Id 42,43`). None given means the pipe feeds them.
fn only_numbers(args: &[String]) -> bool {
    let mut targets = Vec::new();
    for arg in args {
        match arg.strip_prefix('-') {
            None => targets.extend(arg.split(',')),
            Some(param) => {
                if let Some((key, value)) = param.split_once(':')
                    && key.eq_ignore_ascii_case("id")
                {
                    targets.extend(value.split(','));
                }
            }
        }
    }
    targets.retain(|t| !t.is_empty());
    !targets.is_empty() && targets.into_iter().all(is_number)
}

/// `taskkill` with a filter and no image name or PID: it ends everything the filter selects,
/// which is every process unless the filter names an image.
fn taskkill_ends_everything(args: &[String]) -> bool {
    let has = |flag: &str| args.iter().any(|a| is_windows_flag(a, flag));
    if has("pid") || has("im") {
        return false;
    }
    let mut filters = windows_option(args, "fi").peekable();
    filters.peek().is_some() && !filters.any(filter_picks_few)
}

/// A `/FI` filter that names one image, one PID (`eq`) or a window title, and so does not select every process.
fn filter_picks_few(filter: &str) -> bool {
    let words: Vec<String> = filter.split_whitespace().map(str::to_ascii_lowercase).collect();
    match words.as_slice() {
        [field, op, ..] if op == "eq" => match field.as_str() {
            "imagename" | "windowtitle" => true,
            // `PID eq $pid` names one process, as `kill $pid` does.
            "pid" => true,
            _ => false,
        },
        _ => false,
    }
}

/// `WINDOWTITLE eq azazel*`: a title pattern that can be one of azazel's windows.
fn title_filter_selects_azazel(filter: &str) -> bool {
    let words: Vec<&str> = filter.split_whitespace().collect();
    match words.as_slice() {
        [field, op, value @ ..]
            if field.eq_ignore_ascii_case("windowtitle") && op.eq_ignore_ascii_case("eq") =>
        {
            let title = value.join(" ");
            title.to_ascii_lowercase().contains("azazel") || wildcard_names_azazel(&title)
        }
        _ => false,
    }
}

/// Whether the command ends the processes it is given: `Stop-Process`, `kill`, `Invoke-CimMethod
/// -MethodName Terminate`, `$_.Kill()`.
fn ends_given_processes(words: &[String]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    let first = first.to_ascii_lowercase();
    match program(&first) {
        "stop-process" | "spps" | "kill" | "remove-ciminstance" | "remove-wmiobject" => true,
        "invoke-cimmethod" | "icim" | "invoke-wmimethod" => {
            args.join(" ").to_ascii_lowercase().contains("terminate")
        }
        _ => first.ends_with(".kill(") || first.ends_with(".terminate("),
    }
}

fn stage_words(stage: &Stage) -> Vec<String> {
    stage
        .iter()
        .filter_map(|item| match item {
            Item::Word(word) => Some(word.clone()),
            Item::Sub(_) => None,
        })
        .collect()
}

/// A pipeline that lists every process (`Get-Process`, `Get-CimInstance Win32_Process`, with
/// nothing to narrow it) and ends what comes out of it, in `Stop-Process`, `ForEach-Object
/// { $_.Kill() }` or a CIM method. Anything between that picks (`Where-Object`) is a filter.
fn ends_everything(statement: &Statement) -> bool {
    let Some((head, rest)) = statement.split_first() else {
        return false;
    };
    let mut words = stage_words(head);
    if words.is_empty()
        && let [Item::Sub(sub)] = head.as_slice()
        && sub.kind == SubKind::Paren
        && let [statement] = sub.statements.as_slice()
        && let [inner] = statement.as_slice()
    {
        // `(Get-Process) | Stop-Process`
        words = stage_words(inner);
    }
    if !lists_every(&words) {
        return false;
    }
    let mut ends = false;
    for stage in rest {
        let words = stage_words(stage);
        let first = words.first().map(|w| w.to_ascii_lowercase()).unwrap_or_default();
        if ends_given_processes(&words) {
            ends = true;
        } else if matches!(first.as_str(), "%" | "foreach" | "foreach-object") {
            // The block ends each process, with nothing that picks.
            let subs: Vec<&Sub> = stage
                .iter()
                .filter_map(|item| match item {
                    Item::Sub(sub) => Some(sub),
                    Item::Word(_) => None,
                })
                .collect();
            let pure = !subs.is_empty()
                && subs
                    .iter()
                    .flat_map(|sub| &sub.statements)
                    .all(|s| s.iter().all(|stage| ends_given_processes(&stage_words(stage))));
            if !pure {
                return false;
            }
            ends = true;
        } else if !matches!(
            first.as_str(),
            "sort" | "sort-object" | "select" | "select-object"
        ) {
            return false;
        }
    }
    ends
}

/// Whether the command lists every process, with nothing to narrow it: `Get-Process`, `gps`, `ps`
/// (PowerShell's alias) with no name, `Get-CimInstance Win32_Process` with no filter.
fn lists_every(words: &[String]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    match program(&first.to_ascii_lowercase()) {
        "get-process" | "gps" => {
            powershell_names(args).is_empty()
                && args.iter().enumerate().all(|(i, a)| {
                    a.starts_with('-')
                        || (i > 0
                            && matches!(args[i - 1].to_ascii_lowercase().as_str(), "-erroraction" | "-ea"))
                })
        }
        "ps" => args.is_empty(),
        "get-ciminstance" | "get-wmiobject" | "gcim" | "gwmi" => {
            args.iter().any(|a| a.eq_ignore_ascii_case("win32_process"))
                && !args.iter().any(|a| {
                    let a = a.to_ascii_lowercase();
                    a.starts_with("-f") || a.starts_with("-q")
                })
        }
        _ => false,
    }
}

/// `foreach ($p in Get-Process) { $p.Kill() }`: a loop over every process whose body only ends it.
fn foreach_ends_everything(statement: &Statement) -> bool {
    let [stage] = statement.as_slice() else {
        return false;
    };
    if !stage_words(stage)
        .first()
        .is_some_and(|w| w.eq_ignore_ascii_case("foreach"))
    {
        return false;
    }
    let mut subs = stage.iter().filter_map(|item| match item {
        Item::Sub(sub) => Some(sub),
        Item::Word(_) => None,
    });
    let (Some(list), Some(body)) = (subs.next(), subs.next()) else {
        return false;
    };
    let inner = list
        .statements
        .first()
        .and_then(|s| s.first())
        .map(stage_words)
        .unwrap_or_default();
    let [_, keyword, listed @ ..] = inner.as_slice() else {
        return false;
    };
    keyword == "in"
        && lists_every(listed)
        && !body.statements.is_empty()
        && body
            .statements
            .iter()
            .all(|s| s.iter().all(|stage| ends_given_processes(&stage_words(stage))))
}

/// `ps` with options only, or the BSD `aux` forms: no PID, command name or user to narrow it.
fn ps_lists_every(words: &[String]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    if program(first) != "ps" {
        return false;
    }
    let mut every = true;
    let mut value = false;
    for a in args {
        if std::mem::take(&mut value) {
            continue;
        }
        if a.starts_with('-') {
            // `-o pid=` and `-eo pid=` take the format as a value.
            value = a.ends_with('o');
            every &= !(a.starts_with("-p")
                || a.starts_with("-C")
                || a.starts_with("--")
                || a == "-s"
                || a == "-g");
        } else {
            every &= a.chars().all(|c| "auxwfe".contains(c));
        }
    }
    every
}

/// A stage that only reshapes the text of a listing and picks nothing: `cut`, `tr`, `sort`,
/// `awk '{print $2}'` and `sed 's/ .*//'` (a pattern or an address would pick).
fn reshapes_listing(words: &[String]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    let program_text = || args.iter().find(|a| !a.starts_with('-'));
    match program(&first.to_ascii_lowercase()) {
        "cut" | "tr" | "sort" => true,
        "awk" => program_text().is_some_and(|a| a.trim_start().starts_with('{')),
        "sed" => program_text().is_some_and(|a| a.starts_with('s')),
        _ => false,
    }
}

/// A listing of every process (`ps aux`) that only reshapes (`awk '{print $2}'`, `cut`, `tr`) on
/// its way to the end of the statement.
fn lists_every_reshaped(statement: &[Stage]) -> bool {
    match statement.split_first() {
        Some((head, rest)) => {
            ps_lists_every(&stage_words(head)) && rest.iter().all(|s| reshapes_listing(&stage_words(s)))
        }
        None => false,
    }
}

/// `ps -eo pid= | xargs kill -9`, `ps aux | awk '{print $2}' | xargs kill`: the ids of every
/// process piped into a killer.
fn pipes_every_to_killer(statement: &Statement) -> bool {
    match statement.split_last() {
        Some((last, init)) if !init.is_empty() => {
            ends_given_processes(&strip_wrappers(stage_words(last), true)) && lists_every_reshaped(init)
        }
        _ => false,
    }
}

/// `kill -9 $(ps -eo pid=)`, `kill -9 $(ps aux | awk '{print $2}')`: a killer handed the ids of every process.
fn kills_every_listed(statement: &Statement) -> bool {
    pipes_every_to_killer(statement)
        || statement.iter().any(|stage| {
            ends_given_processes(&stage_words(stage))
                && stage.iter().any(|item| match item {
                    Item::Sub(sub) if sub.kind == SubKind::Expr => {
                        sub.statements.iter().any(|s| lists_every_reshaped(s))
                    }
                    _ => false,
                })
        })
}

/// The script of `cmd /c <script>`, `powershell -Command <script>` and `Invoke-Expression`.
fn windows_script(words: &[String]) -> Option<String> {
    let (first, args) = words.split_first()?;
    match program(&first.to_ascii_lowercase()) {
        "cmd" => {
            let at = args.iter().position(|a| {
                matches!(
                    a.to_ascii_lowercase().as_str(),
                    "/c" | "//c" | "/k" | "//k" | "/r" | "//r"
                )
            })?;
            Some(args[at + 1..].join(" "))
        }
        "powershell" | "pwsh" => {
            let command = args.iter().position(|a| {
                let a = a.to_ascii_lowercase();
                a.len() >= 2 && "-command".starts_with(&a)
            });
            Some(match command {
                Some(at) => args[at + 1..].join(" "),
                None => {
                    // The script is what is left once the options and their values are gone.
                    let mut script = Vec::new();
                    let mut skip = false;
                    for arg in args {
                        let option = arg.to_ascii_lowercase();
                        if std::mem::take(&mut skip) {
                            continue;
                        }
                        if option.starts_with('-') {
                            skip = matches!(
                                option.as_str(),
                                "-executionpolicy"
                                    | "-ep"
                                    | "-windowstyle"
                                    | "-w"
                                    | "-inputformat"
                                    | "-outputformat"
                                    | "-configurationname"
                                    | "-workingdirectory"
                                    | "-wd"
                                    | "-version"
                                    | "-v"
                            );
                        } else {
                            script.push(arg.as_str());
                        }
                    }
                    script.join(" ")
                }
            })
        }
        "invoke-expression" | "iex" => Some(args.join(" ")),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SubKind {
    /// `$( )`, backticks and the arguments of a method: part of the command they stand in.
    Expr,
    /// `( )`.
    Paren,
    /// `{ }`.
    Brace,
}

struct Sub {
    kind: SubKind,
    statements: Vec<Statement>,
}

enum Item {
    Word(String),
    Sub(Sub),
}

/// The words of one command of a pipeline, with the groups inside it.
type Stage = Vec<Item>;
/// The commands of a pipeline, cut at `|`.
type Statement = Vec<Stage>;

/// How deep groups may nest before their brackets are read as plain characters.
const MAX_GROUPS: usize = 32;

#[derive(Default)]
struct Builder {
    out: Vec<Statement>,
    statement: Statement,
    stage: Stage,
    word: String,
    in_word: bool,
    quoted: bool,
    /// The last thing read was `|`, `|&`, `&&` or `||`: a line end after it does not end the statement.
    continues: bool,
    /// Heredocs opened on this line, as their delimiter and whether `<<-` strips leading tabs.
    heredocs: Vec<(Vec<char>, bool)>,
    /// A word of this line is a shell, which would run a heredoc body.
    line_shell: bool,
}

/// Whether `word` names a shell or an interpreter of command lines.
fn runs_script(word: &str) -> bool {
    matches!(
        program(&word.to_ascii_lowercase()),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "pwsh" | "powershell" | "cmd"
    )
}

/// The lines of a command, keyed by their text, to find where a heredoc body ends without
/// reading the rest of the command again for every heredoc.
struct HeredocLines<'a> {
    /// Lines with a trailing carriage return removed, as their start and end.
    plain: HashMap<&'a [char], Vec<(usize, usize)>>,
    /// The same with leading tabs removed too, for `<<-`.
    untabbed: HashMap<&'a [char], Vec<(usize, usize)>>,
}

impl<'a> HeredocLines<'a> {
    fn new(chars: &'a [char]) -> Self {
        let mut lines = HeredocLines {
            plain: HashMap::new(),
            untabbed: HashMap::new(),
        };
        let mut start = 0;
        while start < chars.len() {
            let end = chars[start..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(chars.len(), |p| start + p);
            let mut text = &chars[start..end];
            if text.last() == Some(&'\r') {
                text = &text[..text.len() - 1];
            }
            lines.plain.entry(text).or_default().push((start, end));
            let tabs = text.iter().take_while(|&&c| c == '\t').count();
            lines
                .untabbed
                .entry(&text[tabs..])
                .or_default()
                .push((start, end));
            start = end + 1;
        }
        lines
    }

    /// The end of the heredoc body that starts at `start`: where the first line from there that is only `delimiter` ends.
    fn end(&self, start: usize, delimiter: &[char], strip_tabs: bool) -> Option<usize> {
        let lines = if strip_tabs { &self.untabbed } else { &self.plain };
        let found = lines.get(delimiter)?;
        found
            .get(found.partition_point(|&(s, _)| s < start))
            .map(|&(_, e)| e)
    }
}

/// The next `target` at or after `from`. `cache` keeps the last answer, so that asking again from
/// a later position (positions only grow) does not read the same text again.
fn find_cached(
    chars: &[char],
    from: usize,
    target: char,
    cache: &mut Option<Option<usize>>,
) -> Option<usize> {
    match *cache {
        Some(None) => return None,
        Some(Some(at)) if at >= from => return Some(at),
        _ => {}
    }
    let found = chars
        .get(from..)
        .and_then(|rest| rest.iter().position(|&c| c == target))
        .map(|p| from + p);
    *cache = Some(found);
    found
}

impl Builder {
    fn flush(&mut self) {
        if !std::mem::take(&mut self.in_word) {
            return;
        }
        let word = std::mem::take(&mut self.word);
        self.line_shell |= runs_script(&word);
        if std::mem::take(&mut self.quoted) && word.contains("$(") {
            // A command inside a string: read it too.
            let inner = parse_statements(&word);
            self.stage.push(Item::Word(word));
            self.stage.push(Item::Sub(Sub {
                kind: SubKind::Expr,
                statements: inner,
            }));
        } else {
            self.stage.push(Item::Word(word));
        }
    }

    fn end_stage(&mut self) {
        self.flush();
        if !self.stage.is_empty() {
            self.statement.push(std::mem::take(&mut self.stage));
        }
    }

    fn end_statement(&mut self) {
        self.end_stage();
        if !self.statement.is_empty() {
            self.out.push(std::mem::take(&mut self.statement));
        }
    }

    fn group(&mut self, kind: SubKind, statements: Vec<Statement>) {
        self.flush();
        self.stage.push(Item::Sub(Sub { kind, statements }));
    }

    fn push(&mut self, c: char) {
        self.word.push(c);
        self.in_word = true;
    }
}

/// A command line cut into statements (at `; & && || ` and line ends), pipelines (at `|`), the
/// words of each command with their quotes removed, and the groups inside them. POSIX shells,
/// PowerShell and `cmd` read alike for what the kill guard needs.
fn parse_statements(text: &str) -> Vec<Statement> {
    let chars: Vec<char> = text.chars().collect();
    parse_group(&chars, &mut 0, None, 0)
}

fn parse_group(chars: &[char], at: &mut usize, close: Option<char>, depth: usize) -> Vec<Statement> {
    let mut b = Builder::default();
    let mut quote: Option<(char, usize)> = None;
    // After a `#` that starts a word, quotes are plain characters to the end of the line. The
    // text is still read, as `cmd` has no comments.
    let mut comment = false;
    // Built when the first heredoc ends a line.
    let mut lines: Option<HeredocLines<'_>> = None;
    // Where the next `}` is, for `${`.
    let mut close_brace = None;
    while *at < chars.len() {
        let c = chars[*at];
        *at += 1;
        if let Some((q, _)) = quote {
            if c == q {
                quote = None;
            } else {
                b.word.push(c);
            }
            continue;
        }
        let next = chars.get(*at).copied();
        if c == '\n' {
            comment = false;
            // The body of a heredoc is text, unless a shell reads it.
            b.flush();
            let shell = std::mem::take(&mut b.line_shell);
            for (delimiter, strip_tabs) in std::mem::take(&mut b.heredocs) {
                match lines
                    .get_or_insert_with(|| HeredocLines::new(chars))
                    .end(*at, &delimiter, strip_tabs)
                {
                    Some(end) if !shell => *at = end,
                    _ => break,
                }
            }
        }
        let continued = std::mem::take(&mut b.continues);
        // The length of the line end at `i`: `\n` or `\r\n`.
        let line_end = |i: usize| match chars.get(i) {
            Some('\n') => 1,
            Some('\r') if chars.get(i + 1) == Some(&'\n') => 2,
            _ => 0,
        };
        match c {
            // A `\` (POSIX shells) or a backtick (PowerShell) before a line end joins the next line: white space.
            '\\' | '`' if line_end(*at) > 0 => {
                *at += line_end(*at);
                b.flush();
                b.continues = continued;
            }
            // `<<< word` is a here-string: the word is input, not a body.
            '<' if next == Some('<') && chars.get(*at + 1) == Some(&'<') => {
                *at += 2;
                b.flush();
            }
            // `<<EOF`, `<<-'EOF'`; `1<<2` has no line that ends it, so it is no heredoc.
            '<' if next == Some('<') && chars.get(*at + 1) != Some(&'<') => {
                *at += 1;
                b.flush();
                let strip_tabs = chars.get(*at) == Some(&'-');
                *at += usize::from(strip_tabs);
                while chars.get(*at).is_some_and(|c| matches!(c, ' ' | '\t')) {
                    *at += 1;
                }
                let mut delimiter = Vec::new();
                let mut quoted_by = None;
                while let Some(&d) = chars.get(*at) {
                    match quoted_by {
                        Some(q) if d == q => quoted_by = None,
                        Some(_) => delimiter.push(d),
                        None if d == '\'' || d == '"' => quoted_by = Some(d),
                        None if d == '\\' => {}
                        None if d.is_whitespace() || ";|&()<>".contains(d) => break,
                        None => delimiter.push(d),
                    }
                    *at += 1;
                }
                if !delimiter.is_empty() {
                    b.heredocs.push((delimiter, strip_tabs));
                }
            }
            '#' if !b.in_word => {
                comment = true;
                b.push(c);
            }
            '\'' | '"' if comment => b.push(c),
            '\'' | '"' => {
                quote = Some((c, *at));
                b.in_word = true;
                // Only a double-quoted string runs a `$(...)`; a single-quoted one is text.
                b.quoted |= c == '"';
            }
            '$' if next == Some('(') && depth < MAX_GROUPS => {
                *at += 1;
                let inner = parse_group(chars, at, Some(')'), depth + 1);
                b.group(SubKind::Expr, inner);
            }
            '$' if next == Some('{') && find_cached(chars, *at, '}', &mut close_brace).is_none() => b.push(c),
            '$' if next == Some('{') => {
                // `${name}` is a word; an unclosed `${` swallows nothing.
                b.push(c);
                while *at < chars.len() {
                    let d = chars[*at];
                    *at += 1;
                    b.word.push(d);
                    if d == '}' {
                        break;
                    }
                }
            }
            '`' if depth < MAX_GROUPS => {
                let closing = chars[*at..].iter().position(|&d| d == '`');
                if let Some(p) = closing {
                    let end = *at + p;
                    let inner = parse_group(&chars[*at..end], &mut 0, None, depth + 1);
                    *at = end + 1;
                    b.group(SubKind::Expr, inner);
                } else if let Some(&escaped) = next.as_ref() {
                    // PowerShell's escape: the next character is part of the word.
                    *at += 1;
                    b.push(escaped);
                }
            }
            '(' if depth < MAX_GROUPS => {
                // `foreach(`, `if(` and the like are the keyword and its condition, not a call.
                let keyword = CONTROL.contains(&b.word.to_ascii_lowercase().as_str());
                if b.in_word && !b.word.is_empty() && !keyword {
                    // A method call: `$_.Kill()`.
                    b.word.push('(');
                    let inner = parse_group(chars, at, Some(')'), depth + 1);
                    b.group(SubKind::Expr, inner);
                } else {
                    let inner = parse_group(chars, at, Some(')'), depth + 1);
                    b.group(SubKind::Paren, inner);
                }
            }
            // `-I{}` and `{}` are words (an `xargs` placeholder), not blocks. A `{` glued to a word
            // (`?{ }`, `%{ }`, `try{ }`) opens a block.
            '{' if next == Some('}') => {
                b.push(c);
                // Only up to a `}` on the same word; an unclosed `{` swallows nothing.
                let close = chars[*at..]
                    .iter()
                    .take_while(|d| !d.is_whitespace())
                    .position(|&d| d == '}');
                if let Some(p) = close {
                    b.word.extend(&chars[*at..=*at + p]);
                    *at += p + 1;
                }
            }
            '{' if depth < MAX_GROUPS => {
                let inner = parse_group(chars, at, Some('}'), depth + 1);
                b.group(SubKind::Brace, inner);
            }
            ')' | '}' => {
                b.end_statement();
                if Some(c) == close {
                    return b.out;
                }
            }
            '|' if next == Some('|') => {
                *at += 1;
                b.end_statement();
                b.continues = true;
            }
            '|' => {
                // `|&` pipes standard error too.
                if next == Some('&') {
                    *at += 1;
                }
                b.end_stage();
                b.continues = true;
            }
            // `2>&1` and `&>` are redirections, not the end of a command.
            '&' if next == Some('>') || (*at >= 2 && chars[*at - 2] == '>') => b.push(c),
            '&' if next == Some('&') => {
                *at += 1;
                b.end_statement();
                b.continues = true;
            }
            '\n' if continued => {
                b.flush();
                b.continues = true;
            }
            ';' | '&' | '\n' => b.end_statement(),
            c if c.is_whitespace() => {
                b.flush();
                b.continues = continued;
            }
            _ => b.push(c),
        }
    }
    b.end_statement();
    // A quote that never closes may hide a command the shell would run: read what follows it too.
    if let Some((_, start)) = quote {
        let rest = parse_group(&chars[start..], &mut 0, None, depth + 1);
        b.out.extend(rest);
    }
    b.out
}

/// What a command line is refused for, if it would end processes by a name that can match
/// azazel (`taskkill /IM azazel.exe`, `pkill azazel`, `Stop-Process -Name azazel*`, `kill $(pgrep
/// azazel)`, `Get-Process azazel | Stop-Process`, `wmic process where name='azazel.exe' delete`)
/// or every process (`Get-Process | Stop-Process`, `kill -9 -1`, `taskkill /F /FI "STATUS eq
/// running"`). The listing and the killer have to be in one statement, or a variable carries the
/// listing over. Ending a process by its id, written out, is not matched; nor is what the guard
/// cannot read (a script file, an encoded command, a name built at run time).
pub(super) fn kill_guard_floor(command: &str) -> Option<&'static str> {
    let mut scan = KillScan::default();
    scan.block(&parse_statements(command), 0, None);
    if scan.kills {
        Some(KILL_DENIED)
    } else if scan.mass {
        Some(MASS_KILL_DENIED)
    } else {
        None
    }
}
