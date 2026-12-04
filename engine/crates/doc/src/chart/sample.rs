//! A boilerplate with sample data, for a gallery's thumbnails and the pictures the tests keep.

use super::model::{Axes, Axis, Blanks, Chart, Gridlines, Kind, Labels, Legend, Palette, Series};

/// shadcn's chart examples' six months of desktop and mobile visitors (ui.shadcn.com/charts), the cells the Excel probe uses.
pub const MONTHS: [&str; 6] = ["January", "February", "March", "April", "May", "June"];
pub const DESKTOP: [f64; 6] = [186.0, 305.0, 237.0, 73.0, 209.0, 214.0];
pub const MOBILE: [f64; 6] = [80.0, 200.0, 120.0, 190.0, 130.0, 140.0];

fn series(name: &str, values: &[f64]) -> Series {
    Series {
        name: name.to_string(),
        values: values.iter().copied().map(Some).collect(),
        x_values: None,
        color: None,
    }
}

impl Chart {
    /// `kind` over the sample: Desktop and Mobile by month; a pie's one series is Desktop; a scatter plots Mobile against
    /// Desktop with its axes named.
    pub fn sample(kind: Kind) -> Chart {
        let (series, categories, axes) = match kind {
            Kind::Pie | Kind::Doughnut => (
                vec![series("Desktop", &DESKTOP)],
                MONTHS.map(String::from).to_vec(),
                Axes::default(),
            ),
            Kind::Scatter => {
                let mut mobile = series("Mobile", &MOBILE);
                mobile.x_values = Some(DESKTOP.iter().copied().map(Some).collect());
                let axes = Axes {
                    category: Axis {
                        title: Some("Desktop".to_string()),
                        ..Axis::default()
                    },
                    value: Axis {
                        title: Some("Mobile".to_string()),
                        ..Axis::default()
                    },
                };
                (vec![mobile], Vec::new(), axes)
            }
            _ => (
                vec![series("Desktop", &DESKTOP), series("Mobile", &MOBILE)],
                MONTHS.map(String::from).to_vec(),
                Axes::default(),
            ),
        };
        Chart {
            kind,
            series,
            categories,
            title: Some(kind.name().to_string()),
            description: Some("January to June".to_string()),
            legend: Legend::Bottom,
            axes,
            gridlines: Gridlines::default(),
            labels: Labels::Hidden,
            palette: Palette::Theme,
            blanks: Blanks::Gap,
            hidden_cells: false,
            extras: Vec::new(),
        }
    }
}
