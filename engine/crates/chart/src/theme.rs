//! The colours a chart is drawn in: the app's theme tokens (app/ui-kit/styles/tokens.css), light and dark. tests/it/theme.rs
//! reads tokens.css and fails when a token and this file part ways.

use ew_doc::props::Rgb;

use ew_doc::chart::Palette;

/// A colour at an opacity (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub rgb: Rgb,
    pub alpha: f32,
}

/// The colours of one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartTheme {
    /// `--chart-1` to `--chart-5`.
    pub colors: [Rgb; 5],
    /// `--card`: the chart's own paper.
    pub card: Rgb,
    /// `--border`: the card's edge.
    pub border: Tint,
    /// The grid: `--border` at half its strength in the light (shadcn's chart.tsx, `stroke-border/50`); in the dark, `--border`'s white
    /// strong enough to stand 1.5 to 1 against the card, as the sheet's dark grid does against its paper (super-sheet palette.rs).
    pub grid: Tint,
    /// `--card-foreground`: the title and the data labels.
    pub text: Rgb,
    /// `--muted-foreground`: the description, the axes' text and the legend's names.
    pub muted: Rgb,
}

/// How far toward the card each round of five series moves a colour, and the most it moves.
const ROUND_STEP: f32 = 0.25;
const MOST_STEP: f32 = 0.75;

impl ChartTheme {
    pub const LIGHT: ChartTheme = ChartTheme {
        colors: [
            Rgb(0xf5, 0x49, 0x00),
            Rgb(0x00, 0x96, 0x89),
            Rgb(0x10, 0x4e, 0x64),
            Rgb(0xff, 0xb9, 0x00),
            Rgb(0xfe, 0x9a, 0x00),
        ],
        card: Rgb(0xff, 0xff, 0xff),
        border: Tint {
            rgb: Rgb(0xda, 0xda, 0xda),
            alpha: 1.0,
        },
        grid: Tint {
            rgb: Rgb(0xda, 0xda, 0xda),
            alpha: 0.5,
        },
        text: Rgb(0x00, 0x00, 0x00),
        muted: Rgb(0x29, 0x29, 0x29),
    };

    /// The user's own dark greys (`.dark` in tokens.css).
    pub const DARK: ChartTheme = ChartTheme {
        colors: [
            Rgb(0x14, 0x47, 0xe6),
            Rgb(0x00, 0xbc, 0x7d),
            Rgb(0xfe, 0x9a, 0x00),
            Rgb(0xad, 0x46, 0xff),
            Rgb(0xff, 0x20, 0x56),
        ],
        card: Rgb(0x26, 0x26, 0x26),
        border: Tint {
            rgb: Rgb(0xff, 0xff, 0xff),
            alpha: 0.1,
        },
        // White at 13 % over the card is #424242, 1.51 to 1 against #262626; half the border's 10 % (shadcn's) was #313131, 1.16 to 1,
        // which F9's pictures showed too faint to see.
        grid: Tint {
            rgb: Rgb(0xff, 0xff, 0xff),
            alpha: 0.13,
        },
        text: Rgb(0xcf, 0xcf, 0xcf),
        muted: Rgb(0x94, 0x94, 0x94),
    };

    /// The colour of palette entry `index` of `count` in use. The theme's colours cycle, each round of five a quarter further
    /// toward the card (at most three quarters); a monochrome set runs from its colour for the first entry to three quarters
    /// toward the card for the last.
    pub fn color(&self, palette: Palette, index: usize, count: usize) -> Rgb {
        let (base, toward) = match palette {
            Palette::Theme => {
                let round = (index / self.colors.len()) as f32;
                (
                    self.colors[index % self.colors.len()],
                    (round * ROUND_STEP).min(MOST_STEP),
                )
            }
            Palette::Monochrome(at) => {
                let last = count.saturating_sub(1).max(1) as f32;
                (
                    self.colors[at % self.colors.len()],
                    MOST_STEP * (index as f32 / last).min(1.0),
                )
            }
        };
        mix(base, self.card, toward)
    }
}

/// `a` moved `t` (0 to 1) of the way to `b`.
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_five_series_take_the_five_colours_as_they_are() {
        let t = ChartTheme::LIGHT;
        for (i, c) in t.colors.iter().enumerate() {
            assert_eq!(t.color(Palette::Theme, i, 5), *c, "series {i}");
        }
    }

    #[test]
    fn the_sixth_series_is_the_first_colour_a_quarter_of_the_way_to_the_card() {
        let t = ChartTheme::LIGHT;
        // #f54900 a quarter to white: f5 + (ff - f5) / 4 = 247.5, 49 + (ff - 49) / 4 = 118.5, 0 + ff / 4 = 63.75.
        assert_eq!(t.color(Palette::Theme, 5, 6), Rgb(248, 119, 64));
        // The fourth round and later stop at three quarters.
        assert_eq!(
            t.color(Palette::Theme, 15, 16),
            t.color(Palette::Theme, 30, 31)
        );
        // In the dark the step goes toward the dark card.
        // #1447e6 a quarter to #262626: 20 + 18 / 4 = 24.5, 71 - 33 / 4 = 62.75, 230 - 192 / 4 = 182.
        assert_eq!(
            ChartTheme::DARK.color(Palette::Theme, 5, 6),
            Rgb(25, 63, 182)
        );
    }

    #[test]
    fn a_monochrome_set_runs_from_its_colour_to_three_quarters_toward_the_card() {
        let t = ChartTheme::LIGHT;
        assert_eq!(t.color(Palette::Monochrome(1), 0, 4), t.colors[1]);
        // #009689 three quarters to white: 0 + 255 * 0.75 = 191.25, 0x96 + (0xff - 0x96) * 0.75 = 228.75, 0x89 + 0x76 * 0.75 = 225.5.
        assert_eq!(t.color(Palette::Monochrome(1), 3, 4), Rgb(191, 229, 226));
        // One series is the colour itself; an index past the five wraps.
        assert_eq!(t.color(Palette::Monochrome(6), 0, 1), t.colors[1]);
    }
}
