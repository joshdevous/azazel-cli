//! The images attached to the draft, as one row above the input:
//!
//! ```text
//!   Image #1 PNG 640x480 12 KB │ Image #2 JPEG 1920x1080 310 KB
//! ```

use crate::glyphs::Glyph;
use crate::render::Line;
use crate::text;
use crate::theme::{Role, Theme};

/// Columns the row is indented, to stand under the text of the prompt.
const INDENT: usize = 2;

/// One attached image: its label in the draft and what is known about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub label: String,
    pub detail: String,
}

impl Card {
    fn width(&self, with_detail: bool) -> usize {
        text::width(&self.label)
            + if with_detail && !self.detail.is_empty() {
                1 + text::width(&self.detail)
            } else {
                0
            }
    }

    fn paint(&self, with_detail: bool, theme: &Theme) -> String {
        let mut out = theme.paint(Role::Accent, &self.label);
        if with_detail && !self.detail.is_empty() {
            out.push(' ');
            out.push_str(&theme.paint(Role::Muted, &self.detail));
        }
        out
    }
}

/// One row with as many cards as `width` columns hold and `+N more` for the rest; a first card
/// that does not fit whole shows its label only. `None` when there are no cards or no room.
pub fn render(cards: &[Card], width: usize, theme: &Theme) -> Option<Line> {
    let room = width.checked_sub(INDENT).filter(|room| *room > 0)?;
    if cards.is_empty() {
        return None;
    }
    let gap = theme.glyph(Glyph::SeparatorBar);
    let gap_width = text::width(gap);
    let more = |hidden: usize| format!("+{hidden} more");
    // Cards from the first while they fit with the mark for those left out.
    let fit = |detail: bool| {
        let mut used = 0;
        let mut shown = 0;
        for (at, card) in cards.iter().enumerate() {
            let next = used + if at > 0 { gap_width } else { 0 } + card.width(detail);
            let hidden = cards.len() - at - 1;
            let mark = if hidden > 0 {
                gap_width + text::width(&more(hidden))
            } else {
                0
            };
            if next + mark > room {
                break;
            }
            used = next;
            shown += 1;
        }
        shown
    };
    let (detail, shown) = match fit(true) {
        0 => (false, fit(false).max(1)),
        n => (true, n),
    };
    let mut parts: Vec<String> = cards[..shown]
        .iter()
        .map(|card| card.paint(detail, theme))
        .collect();
    if shown < cards.len() {
        parts.push(theme.paint(Role::Muted, &more(cards.len() - shown)));
    }
    let line = format!(
        "{}{}",
        " ".repeat(INDENT),
        parts.join(&theme.paint(Role::Muted, gap))
    );
    // Only a lone card wider than the row can still overflow.
    Some(text::truncate(&line, width, theme.glyph(Glyph::Ellipsis)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glyphs::GlyphLevel;

    fn cards(n: usize) -> Vec<Card> {
        (1..=n)
            .map(|i| Card {
                label: format!("Image #{i}"),
                detail: "PNG 640x480 12 KB".into(),
            })
            .collect()
    }

    fn plain(cards: &[Card], width: usize, level: GlyphLevel) -> String {
        let theme = Theme::dark().with_glyphs(level);
        text::strip_ansi(&render(cards, width, &theme).unwrap())
    }

    #[test]
    fn two_cards_stand_in_one_row_above_the_input() {
        let theme = Theme::dark();
        let lines = [
            render(&cards(2), 80, &theme).unwrap(),
            "> look [Image #1] [Image #2]".to_string(),
        ];
        let mut parser = vt100::Parser::new(
            std::num::NonZero::new(3).unwrap(),
            std::num::NonZero::new(80).unwrap(),
            0,
        );
        parser.process(lines.join("\r\n").as_bytes());
        let screen: Vec<String> = parser.screen().contents().lines().map(str::to_string).collect();
        assert_eq!(
            screen,
            [
                "  Image #1 PNG 640x480 12 KB │ Image #2 PNG 640x480 12 KB",
                "> look [Image #1] [Image #2]"
            ]
        );
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        assert_eq!(
            plain(&cards(3), 70, GlyphLevel::Unicode),
            "  Image #1 PNG 640x480 12 KB │ Image #2 PNG 640x480 12 KB │ +1 more"
        );
        assert_eq!(plain(&cards(3), 30, GlyphLevel::Unicode), "  Image #1 │ +2 more");
        assert_eq!(
            plain(&cards(1), 30, GlyphLevel::Unicode),
            "  Image #1 PNG 640x480 12 KB"
        );
    }

    #[test]
    fn the_ascii_set_uses_ascii_and_every_width_fits() {
        assert_eq!(plain(&cards(3), 30, GlyphLevel::Ascii), "  Image #1 | +2 more");
        for level in GlyphLevel::ALL {
            for width in 0..100 {
                if let Some(line) = render(&cards(4), width, &Theme::dark().with_glyphs(level)) {
                    assert!(text::width(&line) <= width, "{level} {width}");
                }
            }
        }
        assert_eq!(render(&[], 80, &Theme::dark()), None);
    }
}
