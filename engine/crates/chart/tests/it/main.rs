//! ew-chart's tests: the model and Excel's answers, the theme against the app's tokens, the layout's numbers worked out by
//! hand, and one picture of each kind and theme.

mod blanks;
mod elements;
#[cfg(feature = "super-fixtures")]
mod excel;
mod layout;
mod model;
mod render;
#[cfg(feature = "super-fixtures")]
mod theme;

use ew_chart::{Font, Measure};

/// Every character half an em wide, so a test can work a layout's numbers out by hand.
pub struct Fixed;

impl Measure for Fixed {
    fn width(&self, text: &str, font: Font) -> f64 {
        text.chars().count() as f64 * font.size / 2.0
    }
}
