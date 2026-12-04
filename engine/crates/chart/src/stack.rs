//! Where each value of a column, bar or area chart starts and ends along the value axis.

use ew_doc::chart::Grouping;

/// One value's extent along the value axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

/// Each series' spans, one per category (`series[i][j]` is series i's value for category j). Standard spans run from zero;
/// stacked ones go on the ones before them, the positives up from zero and the negatives down from it, as Excel stacks; a
/// percent stack divides by the category's total of magnitudes. A blank has no span.
pub fn stack(series: &[&[Option<f64>]], grouping: Grouping) -> Vec<Vec<Option<Span>>> {
    let points = series.iter().map(|s| s.len()).max().unwrap_or(0);
    let total = |j: usize| -> f64 {
        series
            .iter()
            .filter_map(|s| s.get(j).copied().flatten())
            .map(f64::abs)
            .sum()
    };
    let scale: Vec<f64> = (0..points)
        .map(|j| match grouping {
            Grouping::Percent => {
                let t = total(j);
                if t > 0.0 { 1.0 / t } else { 0.0 }
            }
            Grouping::Standard | Grouping::Stacked => 1.0,
        })
        .collect();
    let mut up = vec![0.0; points];
    let mut down = vec![0.0; points];
    series
        .iter()
        .map(|s| {
            (0..points)
                .map(|j| {
                    let v = s.get(j).copied().flatten()? * scale[j];
                    if grouping == Grouping::Standard {
                        return Some(Span { from: 0.0, to: v });
                    }
                    let base = if v < 0.0 { &mut down[j] } else { &mut up[j] };
                    let from = *base;
                    *base += v;
                    Some(Span { from, to: *base })
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(from: f64, to: f64) -> Option<Span> {
        Some(Span { from, to })
    }

    #[test]
    fn standard_spans_run_from_zero() {
        let a = [Some(186.0), Some(-20.0)];
        let b = [Some(80.0), None];
        assert_eq!(
            stack(&[&a, &b], Grouping::Standard),
            vec![
                vec![span(0.0, 186.0), span(0.0, -20.0)],
                vec![span(0.0, 80.0), None]
            ]
        );
    }

    #[test]
    fn a_stack_puts_positives_up_and_negatives_down_from_zero() {
        let a = [Some(186.0), Some(10.0)];
        let b = [Some(80.0), Some(-5.0)];
        let c = [None, Some(7.0)];
        let d = [Some(-30.0), Some(-1.0)];
        assert_eq!(
            stack(&[&a, &b, &c, &d], Grouping::Stacked),
            vec![
                vec![span(0.0, 186.0), span(0.0, 10.0)],
                vec![span(186.0, 266.0), span(0.0, -5.0)],
                vec![None, span(10.0, 17.0)],
                vec![span(0.0, -30.0), span(-5.0, -6.0)],
            ]
        );
    }

    #[test]
    fn a_percent_stack_divides_by_the_total_of_magnitudes() {
        let a = [Some(25.0), Some(0.0)];
        let b = [Some(-25.0), Some(0.0)];
        let c = [Some(50.0), None];
        assert_eq!(
            stack(&[&a, &b, &c], Grouping::Percent),
            vec![
                vec![span(0.0, 0.25), span(0.0, 0.0)],
                vec![span(0.0, -0.25), span(0.0, 0.0)],
                vec![span(0.25, 0.75), None],
            ]
        );
    }
}
