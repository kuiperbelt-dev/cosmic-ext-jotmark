//! Sizes and colors of the text, from the COSMIC theme.

use cosmic::iced::{Color, Font};
use markdown_text::LineKind;

/// Height of a row of body text.
pub(crate) const ROW: f32 = BODY.1;
/// Size and row height of libcosmic's body text, and of its titles for the first heading levels.
pub(crate) const BODY: (f32, f32) = (14.0, 21.0);
const TITLES: [(f32, f32); 3] = [(29.0, 43.0), (24.0, 36.0), (20.0, 30.0)];

/// All that a shaped line depends on beside its text and width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub font: Font,
    pub mono: Font,
    pub dim: Color,
    pub accent: Color,
    /// Behind highlighted text, which stays as easy to read on it as beside it.
    pub highlight: Color,
    /// Behind inline code.
    pub code: Color,
    /// Room for a bullet or box, for each level of a list.
    pub indent: f32,
    /// Room at the sides of code.
    pub code_pad: f32,
    /// Room above and below the text of a cell of a table, and at its sides.
    pub cell: (f32, f32),
    /// The bar beside a quote.
    pub bar: f32,
}

impl Look {
    pub fn now() -> Self {
        let theme = cosmic::theme::active();
        let c = theme.cosmic();
        Look {
            font: cosmic::font::default(),
            mono: cosmic::font::mono(),
            dim: c.palette.neutral_8.into(),
            accent: c.accent_text_color().into(),
            highlight: Color {
                a: if theme.cosmic().is_dark { 0.3 } else { 0.7 },
                ..c.palette.ext_yellow.into()
            },
            code: behind_code(c),
            // Never so narrow that a check box touches its text.
            indent: f32::from(c.spacing.space_m).max(crate::parts::CLICK),
            code_pad: c.spacing.space_xs.into(),
            cell: (c.spacing.space_xxs.into(), c.spacing.space_xs.into()),
            bar: 3.0,
        }
    }
}

/// Enough of the text's color to be seen on any background of the theme, and little enough to read links on it.
fn behind_code(c: &cosmic::cosmic_theme::Theme) -> Color {
    Color {
        a: 0.1,
        ..c.palette.neutral_9.into()
    }
}

/// Text size and row height of a line.
pub(crate) fn size(kind: LineKind) -> (f32, f32) {
    match kind {
        LineKind::Heading(n) => TITLES.get(usize::from(n) - 1).copied().unwrap_or(BODY),
        _ => BODY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::Theme;

    /// The contrast of WCAG between two colors that nothing shines through.
    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.relative_luminance(), b.relative_luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn over(top: Color, under: Color) -> Color {
        let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
        let (r, g) = (mix(top.r, under.r), mix(top.g, under.g));
        Color::from_rgb(r, g, mix(top.b, under.b))
    }

    #[test]
    fn code_can_be_read_on_its_ground_and_the_ground_be_seen() {
        for theme in [Theme::dark(), Theme::light()] {
            let c = theme.cosmic();
            let back: Color = c.bg_color().into();
            let card = over(c.primary_component_color().into(), back);
            for back in [back, c.primary_container_color().into(), card] {
                let ground = over(behind_code(c), back);
                assert!(contrast(ground, back) > 1.2, "{back:?}");
                let link = c.accent_text_color();
                for text in [c.on_bg_color(), link, c.palette.neutral_8] {
                    let found = contrast(text.into(), ground);
                    assert!(found >= 4.5, "{found} for {text:?} on {back:?}");
                }
            }
        }
    }
}
