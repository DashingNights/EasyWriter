//! The chart theme is the app's tokens (app/ui-kit/styles/tokens.css): a token that changes fails this until the theme follows.

use ew_chart::ChartTheme;

const TOKENS: &str = include_str!("../../../../../app/ui-kit/styles/tokens.css");
const LIGHT: &str = ":root {";
const DARK: &str = ":root:has(.dark), .dark {";

/// The value of custom property `name` in the block of tokens.css that starts with `block`.
fn token(block: &str, name: &str) -> String {
    let start = TOKENS
        .find(block)
        .unwrap_or_else(|| panic!("tokens.css has no block {block:?}"));
    let body = &TOKENS[start..];
    let body = &body[..body.find('}').expect("the block closes")];
    body.lines()
        .find_map(|l| l.trim().strip_prefix(&format!("{name}: ")))
        .unwrap_or_else(|| panic!("{block:?} has no {name}"))
        .trim_end_matches(';')
        .to_string()
}

/// `#rrggbb` as its three bytes.
fn hex(v: &str) -> (u8, u8, u8) {
    let n = u32::from_str_radix(
        v.strip_prefix('#')
            .unwrap_or_else(|| panic!("{v} is not hex")),
        16,
    )
    .expect("hex");
    let [_, r, g, b] = n.to_be_bytes();
    (r, g, b)
}

/// `#rrggbb` at full strength, or `rgb(r g b / a%)`.
fn tint(v: &str) -> ((u8, u8, u8), f32) {
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let (rgb, alpha) = inner.split_once('/').expect("an alpha");
        let parts: Vec<u8> = rgb
            .split_whitespace()
            .map(|p| p.parse().expect("a byte"))
            .collect();
        let alpha: f32 = alpha
            .trim()
            .trim_end_matches('%')
            .parse::<f32>()
            .expect("a percent")
            / 100.0;
        ((parts[0], parts[1], parts[2]), alpha)
    } else {
        (hex(v), 1.0)
    }
}

fn rgb(c: ew_doc::props::Rgb) -> (u8, u8, u8) {
    (c.0, c.1, c.2)
}

#[test]
fn each_theme_is_made_of_its_tokens() {
    for (block, theme) in [(LIGHT, ChartTheme::LIGHT), (DARK, ChartTheme::DARK)] {
        for (i, c) in theme.colors.iter().enumerate() {
            assert_eq!(
                rgb(*c),
                hex(&token(block, &format!("--chart-{}", i + 1))),
                "--chart-{} in {block}",
                i + 1
            );
        }
        assert_eq!(
            rgb(theme.card),
            hex(&token(block, "--card")),
            "card in {block}"
        );
        assert_eq!(
            rgb(theme.text),
            hex(&token(block, "--card-foreground")),
            "text in {block}"
        );
        assert_eq!(
            rgb(theme.muted),
            hex(&token(block, "--muted-foreground")),
            "muted in {block}"
        );
        let (border, alpha) = tint(&token(block, "--border"));
        assert_eq!(
            (rgb(theme.border.rgb), theme.border.alpha),
            (border, alpha),
            "border in {block}"
        );
        if block == LIGHT {
            // shadcn's grid is the border at half its strength (chart.tsx, `stroke-border/50`).
            assert_eq!(
                (rgb(theme.grid.rgb), theme.grid.alpha),
                (border, alpha / 2.0),
                "grid in {block}"
            );
        } else {
            // In the dark the border's colour, strong enough to read on the card (`dark_gridlines_read_on_the_card`).
            assert_eq!(rgb(theme.grid.rgb), border, "grid in {block}");
        }
    }
}

/// WCAG 2's relative luminance of an sRGB colour.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG 2's contrast ratio of two colours, the lighter's over the darker's.
fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The dark chart's gridlines read on its plot (F9's pictures showed them too faint): the grid's tint laid over the card stands at
/// least 1.5 to 1 against it, as the sheet's dark grid stands against its paper (super-sheet palette.rs: #383838 on #1a1a1a, 1.49
/// to 1). The light grid is shadcn's and stays.
#[test]
fn dark_gridlines_read_on_the_card() {
    let theme = ChartTheme::DARK;
    let card = rgb(theme.card);
    let over = |c: u8, under: u8| {
        (f32::from(under) + (f32::from(c) - f32::from(under)) * theme.grid.alpha).round() as u8
    };
    let (r, g, b) = rgb(theme.grid.rgb);
    let line = (over(r, card.0), over(g, card.1), over(b, card.2));
    let ratio = contrast(line, card);
    assert!(
        ratio >= 1.5,
        "a gridline {line:?} stands {ratio:.2} to 1 against the card {card:?}"
    );
}
