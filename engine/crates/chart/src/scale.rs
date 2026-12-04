//! A value axis's range and its "nice" steps.

/// The ticks of a value axis: from `min` to `max` (both multiples of `step`) every `step`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ticks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Ticks {
    /// Every tick's value, from `min` up.
    pub fn values(&self) -> Vec<f64> {
        let n = ((self.max - self.min) / self.step).round() as usize;
        (0..=n).map(|i| self.min + self.step * i as f64).collect()
    }

    /// Where `value` falls between `min` (0) and `max` (1).
    pub fn at(&self, value: f64) -> f64 {
        (value - self.min) / (self.max - self.min)
    }
}

/// The steps a nice scale uses, times a power of ten.
const NICE: [f64; 4] = [1.0, 2.0, 2.5, 5.0];
/// One interval for each this many points of axis, from 2 to 5 (Recharts' `tickCount` 5 gives four), about two lines of the
/// axis text apart.
pub const POINTS_PER_INTERVAL: f64 = 20.0;
const FEWEST: usize = 2;
const MOST: usize = 5;

/// How many intervals an axis `length` points long has room for.
pub fn intervals_for(length: f64) -> usize {
    ((length / POINTS_PER_INTERVAL).floor() as usize).clamp(FEWEST, MOST)
}

/// The ticks for data from `low` to `high` in at most about `intervals` intervals: the smallest step of 1, 2, 2.5 or 5 times
/// a power of ten that covers the range in that many, with both ends on whole steps. An empty range (`low` equal to `high`)
/// is widened to reach zero, or to 0 to 1 when it is zero.
pub fn nice_ticks(low: f64, high: f64, intervals: usize) -> Ticks {
    let (mut low, mut high) = if low <= high {
        (low, high)
    } else {
        (high, low)
    };
    if !low.is_finite() || !high.is_finite() {
        (low, high) = (0.0, 1.0);
    }
    if high == low {
        if low > 0.0 {
            low = 0.0;
        } else if low < 0.0 {
            high = 0.0;
        } else {
            high = 1.0;
        }
    }
    let raw = (high - low) / intervals.max(1) as f64;
    let power = 10_f64.powf(raw.log10().floor());
    let step = NICE
        .iter()
        .chain(&[10.0])
        .map(|n| n * power)
        .find(|s| *s >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * power);
    // The ends are the whole steps at or past the data (the small slack keeps 0.7 / 0.2 from rounding past 4).
    let min = clean((low / step + 1e-9).floor() * step);
    let max = clean((high / step - 1e-9).ceil() * step);
    // Data too small for a step to exist (below about 1e-320) or too large for the end to be a number: an axis from 0 to 1, as for no
    // data, in place of one with no length that `Ticks::at` would divide by.
    if !(step.is_finite() && step > 0.0 && min.is_finite() && max.is_finite() && max > min) {
        return nice_ticks(0.0, 1.0, intervals);
    }
    Ticks { min, max, step }
}

/// `v` with the dust of floating point wiped (0.30000000000000004 is 0.3), and never -0: rounded to 12 significant digits, so a scale
/// of any magnitude keeps its ends (a fixed number of decimals made the axis of data below 1e-9 end at 0).
fn clean(v: f64) -> f64 {
    let r: f64 = format!("{v:.11e}").parse().unwrap_or(v);
    if r == 0.0 { 0.0 } else { r }
}

/// Whether an axis over data from `low` to `high` starts at zero: always for bars and areas (`always`), else unless the data
/// sit above five sixths of their high end (or below five sixths of a negative low end), Excel's automatic minimum.
pub fn reaches_zero(low: f64, high: f64, always: bool) -> (f64, f64) {
    if always || low <= 0.0 && high >= 0.0 {
        return (low.min(0.0), high.max(0.0));
    }
    if low > 0.0 && low < high * 5.0 / 6.0 {
        return (0.0, high);
    }
    if high < 0.0 && high > low * 5.0 / 6.0 {
        return (low, 0.0);
    }
    (low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_one_two_two_and_a_half_or_five_times_a_power_of_ten() {
        // The sample's 0 to 305 in four intervals: 76.25 a step is raised to 100.
        assert_eq!(
            nice_ticks(0.0, 305.0, 4),
            Ticks {
                min: 0.0,
                max: 400.0,
                step: 100.0
            }
        );
        // 0 to 214 in four: 53.5 is raised to 100, and 214 needs three.
        assert_eq!(nice_ticks(0.0, 214.0, 4).max, 300.0);
        // 0 to 9 in four: 2.25 is raised to 2.5, and 9 needs four (10).
        assert_eq!(
            nice_ticks(0.0, 9.0, 4),
            Ticks {
                min: 0.0,
                max: 10.0,
                step: 2.5
            }
        );
        // 0 to 1 in four: 0.25.
        assert_eq!(nice_ticks(0.0, 1.0, 4).step, 0.25);
        // -40 to 120 in four: 40 is raised to 50; ends -50 and 150.
        assert_eq!(
            nice_ticks(-40.0, 120.0, 4),
            Ticks {
                min: -50.0,
                max: 150.0,
                step: 50.0
            }
        );
        // 0.1 to 0.7 in three: 0.2 a step, 0 to 0.8.
        assert_eq!(
            nice_ticks(0.1, 0.7, 3),
            Ticks {
                min: 0.0,
                max: 0.8,
                step: 0.2
            }
        );
    }

    #[test]
    fn a_scale_of_very_small_or_very_large_data_still_has_a_length() {
        // 0 to 5e-11 in four: 1.25e-11 is raised to 2e-11, and the data need three of them. The ends were rounded to 1e-9, so the
        // axis was 0 to 0 and a value fell at 0 / 0.
        let close = |a: f64, b: f64| (a - b).abs() <= b.abs() * 1e-9;
        let t = nice_ticks(0.0, 5e-11, 4);
        assert_eq!((t.min, t.max), (0.0, 6e-11));
        assert!(close(t.step, 2e-11), "{t:?}");
        assert_eq!(t.at(3e-11), 0.5);
        assert_eq!(t.values().len(), 4);
        // The same shape at 1e300 keeps its ends.
        let t = nice_ticks(0.0, 5e300, 4);
        assert_eq!((t.min, t.max), (0.0, 6e300));
        assert!(close(t.step, 2e300), "{t:?}");
        // Past what a step can be, the axis is the unit one and never NaN.
        for (low, high) in [(0.0, 5e-324), (0.0, f64::MAX), (-f64::MAX, f64::MAX)] {
            let t = nice_ticks(low, high, 4);
            assert!(t.max > t.min && t.step > 0.0, "{low} to {high}: {t:?}");
            assert!(t.at(0.0).is_finite(), "{low} to {high}: {t:?}");
        }
    }

    #[test]
    fn an_empty_range_reaches_zero() {
        assert_eq!(nice_ticks(0.0, 0.0, 4).max, 1.0);
        assert_eq!(nice_ticks(8.0, 8.0, 4).min, 0.0);
        assert_eq!(nice_ticks(-8.0, -8.0, 4).max, 0.0);
    }

    #[test]
    fn ticks_list_every_step_and_place_a_value() {
        let t = nice_ticks(0.0, 305.0, 4);
        assert_eq!(t.values(), vec![0.0, 100.0, 200.0, 300.0, 400.0]);
        assert_eq!(t.at(100.0), 0.25);
    }

    #[test]
    fn an_axis_has_room_for_one_interval_each_twenty_points_from_two_to_five() {
        assert_eq!(intervals_for(30.0), 2);
        assert_eq!(intervals_for(70.0), 3);
        assert_eq!(intervals_for(500.0), 5);
    }

    #[test]
    fn zero_is_left_out_only_for_data_close_together_far_from_it() {
        assert_eq!(reaches_zero(50.0, 100.0, false), (0.0, 100.0));
        assert_eq!(reaches_zero(90.0, 100.0, false), (90.0, 100.0));
        assert_eq!(reaches_zero(90.0, 100.0, true), (0.0, 100.0));
        assert_eq!(reaches_zero(-100.0, -90.0, false), (-100.0, -90.0));
        assert_eq!(reaches_zero(-100.0, -10.0, false), (-100.0, 0.0));
        assert_eq!(reaches_zero(-5.0, 10.0, false), (-5.0, 10.0));
    }
}
