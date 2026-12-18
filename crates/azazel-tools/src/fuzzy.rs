//! Looser ways to find the text of an edit when the exact text is not in the file, and the hint
//! that says where the nearest text is when nothing matches.

use std::ops::Range;

/// `text` with typographic quotes, dashes and spaces replaced by their ASCII forms.
pub(crate) fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2018}'..='\u{201b}' => '\'',
            '\u{201c}'..='\u{201f}' => '"',
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{a0}' | '\u{2002}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => ' ',
            c => c,
        })
        .collect()
}

/// Space and tab only: a stray carriage return of a mixed-ending file must still stop a match.
fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn same_normalized(a: &str, b: &str) -> bool {
    normalize(a).trim_end_matches(blank) == normalize(b).trim_end_matches(blank)
}

/// Where the lines of an `old` text are in a text, when it is not there exactly.
pub(crate) enum Located {
    /// One place: its bytes, how it matched, and `new` re-indented to fit it.
    One(Range<usize>, &'static str, String),
    /// One place by indentation, but the lines of `new` cannot be placed in it.
    Unplaceable,
    /// Several places, as line numbers, when ignoring what `how` says.
    Many(&'static str, Vec<usize>),
    None,
}

type Same = fn(&str, &str) -> bool;

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// Looks for the lines of `old` in `text`, first ignoring trailing whitespace, then indentation,
/// then typographic characters. The first way that finds anything decides; it must find one place.
pub(crate) fn locate(text: &str, old: &str, new: &str) -> Located {
    let mut offsets = Vec::new();
    let mut lines = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        offsets.push(at);
        lines.push(line);
        at += line.len() + 1;
    }
    let whole = old.ends_with('\n');
    let wanted: Vec<&str> = old.strip_suffix('\n').unwrap_or(old).split('\n').collect();
    if wanted.len() > lines.len() {
        return Located::None;
    }
    let ways: [(&str, Same); 3] = [
        ("ignoring trailing whitespace", |a, b| {
            a.trim_end_matches(blank) == b.trim_end_matches(blank)
        }),
        ("ignoring indentation", |a, b| {
            a.trim_matches(blank) == b.trim_matches(blank)
        }),
        ("ignoring typographic characters", same_normalized),
    ];
    for (how, same) in ways {
        let fits = |s: usize| {
            // Uniqueness is judged on the indentation alone; `new` is placed once there is one place.
            how != "ignoring indentation" || reindent(&wanted, &lines[s..s + wanted.len()], "").is_some()
        };
        let starts: Vec<usize> = (0..=lines.len() - wanted.len())
            .filter(|&s| wanted.iter().zip(&lines[s..]).all(|(w, h)| same(h, w)) && fits(s))
            .collect();
        match starts[..] {
            [] => continue,
            [s] => {
                let last = s + wanted.len() - 1;
                let mut end = offsets[last] + lines[last].len();
                if whole && end < text.len() {
                    end += 1;
                }
                let found = &lines[s..=last];
                let mut how = how;
                let new = match how {
                    "ignoring indentation" => match reindent(&wanted, found, new) {
                        Some(placed) => placed,
                        None => return Located::Unplaceable,
                    },
                    "ignoring typographic characters" => {
                        let (kept, lost) = keep_originals(new, found);
                        if lost {
                            how = "ignoring typographic characters, and normalised the typographic characters it replaced";
                        }
                        kept
                    }
                    _ => new.to_string(),
                };
                return Located::One(offsets[s]..end, how, new);
            }
            _ => return Located::Many(how, starts.iter().map(|s| s + 1).collect()),
        }
    }
    Located::None
}

/// `new` with each line that is the same as a matched original line, but for typographic
/// characters, replaced by that original line; and whether an original line with typographic
/// characters is gone from the result.
fn keep_originals(new: &str, found: &[&str]) -> (String, bool) {
    let kept: Vec<&str> = new
        .split('\n')
        .map(|l| {
            if l.trim().is_empty() {
                return l;
            }
            found.iter().find(|o| same_normalized(l, o)).copied().unwrap_or(l)
        })
        .collect();
    let lost = found.iter().any(|o| normalize(o) != *o && !kept.contains(o));
    (kept.join("\n"), lost)
}

/// `new` moved from the indentation `wanted` was written with to the one `found` has, line by
/// line. `None` when the indentation of `found` is not the one of `wanted` moved as a whole
/// (or, between tabs and spaces, one to one), so the lines of `new` cannot be placed.
fn reindent(wanted: &[&str], found: &[&str], new: &str) -> Option<String> {
    let pairs: Vec<(&str, &str)> = wanted
        .iter()
        .zip(found)
        .filter(|(w, _)| !w.trim().is_empty())
        .map(|(w, h)| (indent(w), indent(h)))
        .collect();
    let more = pairs.first().and_then(|(w, h)| h.strip_prefix(w));
    let less = pairs.first().and_then(|(w, h)| w.strip_prefix(h));
    let place = |f: &dyn Fn(&str) -> Option<String>| {
        new.split('\n')
            .map(|l| {
                if l.trim().is_empty() {
                    Some(l.to_string())
                } else {
                    f(l)
                }
            })
            .collect::<Option<Vec<_>>>()
            .map(|v| v.join("\n"))
    };
    if let Some(extra) = more.filter(|e| pairs.iter().all(|(w, h)| h.strip_prefix(w) == Some(e))) {
        return place(&|l| Some(format!("{extra}{l}")));
    }
    if let Some(less) = less.filter(|e| pairs.iter().all(|(w, h)| w.strip_prefix(h) == Some(e))) {
        return place(&|l| l.strip_prefix(less).map(str::to_string));
    }
    // Tabs against spaces: each indentation the model wrote stands for one the file has.
    // An unindented line on both sides says nothing about tabs and spaces.
    let tabs = |i: &str| i.contains('\t');
    let indented: Vec<&(&str, &str)> = pairs
        .iter()
        .filter(|(w, h)| !(w.is_empty() && h.is_empty()))
        .collect();
    if indented.iter().any(|(w, h)| tabs(w) == tabs(h)) {
        return None;
    }
    let mut map: Vec<(&str, &str)> = Vec::new();
    for &&(w, h) in &indented {
        match map.iter().find(|(mw, mh)| *mw == w || *mh == h) {
            Some(&(mw, mh)) if mw != w || mh != h => return None,
            Some(_) => {}
            None => map.push((w, h)),
        }
    }
    place(&|l| {
        if !l.starts_with(blank) {
            return Some(l.to_string());
        }
        let (w, h) = map
            .iter()
            .filter(|(w, _)| l.starts_with(w))
            .max_by_key(|(w, _)| w.len())?;
        let rest = &l[w.len()..];
        // Indentation left over has no counterpart in the file.
        (!rest.starts_with(blank)).then(|| format!("{h}{rest}"))
    })
}

/// How alike two lines are, from 0 to 1: what they share at the start and the end.
fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.trim().chars().collect(), b.trim().chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (prefix + suffix) as f32 / longest as f32
}

fn clip(line: &str) -> String {
    format!("{:?}", line.chars().take(200).collect::<String>())
}

/// A sentence for the end of a "not found" error: where the block of `lines` most like `wanted`
/// starts and the first line that differs. Empty when nothing is alike.
pub(crate) fn nearest(lines: &[&str], wanted: &[&str]) -> String {
    let mut wanted = wanted;
    while wanted.last().is_some_and(|l| l.trim().is_empty()) {
        wanted = &wanted[..wanted.len() - 1];
    }
    let size = wanted.len().min(lines.len());
    if size == 0 || lines.len() * size > 1_000_000 {
        return String::new();
    }
    let counted = wanted[..size].iter().filter(|l| !l.trim().is_empty()).count();
    if counted == 0 {
        return String::new();
    }
    let score = |start: usize| -> f32 {
        wanted[..size]
            .iter()
            .zip(&lines[start..])
            .filter(|(w, _)| !w.trim().is_empty())
            .map(|(w, h)| similarity(h, w))
            .sum()
    };
    let (mut best, mut best_score) = (0, -1.0);
    for start in 0..=lines.len() - size {
        let s = score(start);
        if s > best_score {
            (best, best_score) = (start, s);
        }
    }
    if best_score / (counted as f32) < 0.3 {
        return String::new();
    }
    let Some(i) = (0..size).find(|&i| lines[best + i].trim_end() != wanted[i].trim_end()) else {
        return String::new();
    };
    format!(
        "; the closest block starts at line {}, and its first difference is at line {}: the file has {}, old text has {}",
        best + 1,
        best + i + 1,
        clip(lines[best + i]),
        clip(wanted[i]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_names_line_and_difference() {
        let lines = ["fn a() {", "    let x = 1;", "    x + 2", "}"];
        let hint = nearest(&lines, &["    let x = 1;", "    x + 3"]);
        assert!(hint.contains("starts at line 2"), "{hint}");
        assert!(hint.contains("line 3"), "{hint}");
        assert!(hint.contains("x + 2") && hint.contains("x + 3"), "{hint}");
        assert_eq!(nearest(&["a"], &["zzz"]), "");
    }

    fn found(text: &str, old: &str, new: &str) -> Option<(String, &'static str)> {
        match locate(text, old, new) {
            Located::One(r, how, new) => {
                let mut out = text.to_string();
                out.replace_range(r, &new);
                Some((out, how))
            }
            _ => None,
        }
    }

    #[test]
    fn indentation_must_move_as_a_whole() {
        let file = "if a:
    b()
        c()
";
        // The model flattened the relative indentation of `c()`.
        assert!(
            found(
                file, "b()
c()", "x"
            )
            .is_none()
        );
        assert!(
            found(
                file,
                "if a:
  b()
  c()",
                "x"
            )
            .is_none()
        );
        let (out, _) = found(
            file,
            "b()
    c()",
            "b()
    d()",
        )
        .unwrap();
        assert_eq!(
            out,
            "if a:
    b()
        d()
"
        );
    }

    #[test]
    fn tabs_in_the_file_spaces_in_the_edit() {
        let file = "fn f() {
	if a {
		b();
	}
}
";
        let (out, how) = found(
            file,
            "    if a {
        b();
    }",
            "    if a {
        b();
        c();
    }",
        )
        .unwrap();
        assert_eq!(how, "ignoring indentation");
        assert_eq!(
            out,
            "fn f() {
	if a {
		b();
		c();
	}
}
"
        );
        // A line indented deeper than anything in `old` cannot be placed.
        assert!(
            found(
                file,
                "    if a {
        b();",
                "    if a {
            z();"
            )
            .is_none()
        );
    }

    #[test]
    fn untouched_typographic_lines_stay() {
        let file = "say “hi” – ok
next “q”
";
        let (out, how) = found(
            file,
            "say \"hi\" - ok
next \"q\"",
            "say \"hi\" - ok
last",
        )
        .unwrap();
        assert_eq!(
            out,
            "say “hi” – ok
last
"
        );
        assert!(how.contains("normalised"), "{how}");
        let (out, how) = found(
            file,
            "say \"hi\" - ok",
            "say \"hi\" - ok
more",
        )
        .unwrap();
        assert_eq!(
            out,
            "say “hi” – ok
more
next “q”
"
        );
        assert_eq!(how, "ignoring typographic characters");
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    #[test]
    fn unindented_lines_do_not_block_the_tabs_fallback() {
        let file = "fn f() {
	b();
}
";
        let Located::One(r, how, new) = locate(
            file,
            "fn f() {
    b();
}",
            "fn f() {
    c();
}",
        ) else {
            panic!("not found");
        };
        let mut out = file.to_string();
        out.replace_range(r, &new);
        assert_eq!(
            (out.as_str(), how),
            (
                "fn f() {
	c();
}
",
                "ignoring indentation"
            )
        );
    }

    #[test]
    fn two_places_are_two_even_when_new_fits_only_one() {
        // Both places match `old` by indentation; `new` has a line neither can take, which must not make it one place.
        let block = "	if a {
		b();
	}
";
        let file = format!(
            "{block}x
{block}"
        );
        let old = "    if a {
        b();
    }";
        assert!(matches!(
            locate(
                &file,
                old,
                "    if a {
            z();
    }"
            ),
            Located::Many(..)
        ));
        let one = "	if a {
		b();
	}
";
        assert!(matches!(
            locate(
                one,
                old,
                "    if a {
            z();
    }"
            ),
            Located::Unplaceable
        ));
    }
}
