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
        let starts: Vec<usize> = (0..=lines.len() - wanted.len())
            .filter(|&s| wanted.iter().zip(&lines[s..]).all(|(w, h)| same(h, w)))
            .collect();
        match starts[..] {
            [] => continue,
            [s] => {
                let last = s + wanted.len() - 1;
                let mut end = offsets[last] + lines[last].len();
                if whole && end < text.len() {
                    end += 1;
                }
                let mut new = new.to_string();
                if how == "ignoring indentation"
                    && let Some(j) = wanted.iter().position(|l| !l.trim().is_empty())
                {
                    new = reindent(&new, indent(wanted[j]), indent(lines[s + j]));
                }
                return Located::One(offsets[s]..end, how, new);
            }
            _ => return Located::Many(how, starts.iter().map(|s| s + 1).collect()),
        }
    }
    Located::None
}

/// `new` moved from the indentation `old` was written with to the one the file has.
fn reindent(new: &str, wrote: &str, file: &str) -> String {
    let lines = new.split('\n');
    if let Some(extra) = file.strip_prefix(wrote) {
        lines
            .map(|l| {
                if l.is_empty() {
                    l.to_string()
                } else {
                    format!("{extra}{l}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else if let Some(less) = wrote.strip_prefix(file) {
        lines
            .map(|l| l.strip_prefix(less).unwrap_or(l))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        new.to_string()
    }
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
}
