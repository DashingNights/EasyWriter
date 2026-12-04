//! The bound on a test loop that goes on with an unsettled layout in slices ([`Session::advance_layout`]). The lib's tests
//! reach it as `crate::session::settle_bound`, and tests/it includes this file with `#[path]` (its main.rs brings `Session`
//! into scope for `super::Session`).
use super::Session;
use ew_doc::StoryRef;

/// Bounds the layout work a settle loop does, never its slices. A slice is bounded by time (`go_on` in doc-layout's
/// progress.rs stops the walk at the first block past `t0 + ms`), so a count of slices measures the machine: beside
/// ew-doc-edit's other tests on the laptop each 8 ms slice spent its time on the slice's own start and end, because the
/// Windows heap all test threads share serves large blocks 70 to 100 times slower, and one layout of the Word fixture from
/// its first page took 7,319 and 11,343 slices where 104 to 112 do alone (dx-settle-flake). The work held at every slice
/// length: 28,963 to 28,978 paragraphs laid out. So the bound is paragraph layouts looked up
/// ([`Session::paragraph_layouts`]): [`SettleBound::FACTOR`] times the body's paragraphs since the process last changed.
/// The worst measured is a layout from the first page in 0 ms slices, the least a slice can do, which looked 181,518 up for
/// the fixture's 18,280 body paragraphs (9.9 times), so 20 gives twice the room. Pages laid out are not a bound: the walk
/// counts the page being filled once per walk, so they read 29,006 at 0 ms slices and 3,548 at 8 ms for the same 959 pages.
///
/// The layout begins again whenever the dictionary or the fonts of the process change ([`ew_proof::dictionary_generation`],
/// [`ew_fonts::FontDb::generation`]), and the other tests of the process change them while a long loop runs (Add to
/// Dictionary, a font arriving), so the count starts again at each change. The restarts have a cap too:
/// [`SettleBound::TOTAL_FACTOR`] times the limit in all fails the test, so a burst of changes that never stops cannot stretch
/// the loop without end. A slice that looks up no paragraph layout and lays out no page is a stall, and
/// [`SettleBound::STALLS`] of them in a row fail the test, so a loop that stops making progress fails too.
pub struct SettleBound {
    /// The body's paragraphs, at least [`SettleBound::MIN_PARAS`].
    paras: u64,
    /// The paragraph layouts looked up when the loop began, at the last change, and at the last slice, and the pages laid
    /// out at the last slice.
    begun: u64,
    since: u64,
    last: (u64, u64),
    stalls: u32,
    seen: (u64, u64),
}

impl SettleBound {
    /// The limit is this many times the body's paragraphs.
    pub const FACTOR: u64 = 20;
    /// The overall cap is this many times the limit.
    pub const TOTAL_FACTOR: u64 = 20;
    /// A small document's limit counts this many paragraphs: each slice looks a few layouts up again to pick up the page being
    /// filled and each pass done again (page totals, footnotes) looks them all up, so the fixture's multiple says nothing for
    /// a document of a handful of paragraphs.
    pub const MIN_PARAS: u64 = 100;
    /// Slices in a row with no work fail the test.
    pub const STALLS: u32 = 1_000;
    /// The slice length [`SettleBound::pace`] gives once the loop is laying the whole document out.
    pub const LONG_MS: f64 = 1_000.0;

    pub fn new(s: &Session) -> Self {
        let paras = (s.doc.para_paths(StoryRef::Body).len() as u64).max(Self::MIN_PARAS);
        let work = (s.paragraph_layouts(), s.pages_laid_out());
        Self {
            paras,
            begun: work.0,
            since: work.0,
            last: work,
            stalls: 0,
            seen: generations(),
        }
    }

    /// Counts the slice about to run, and fails the test (naming `what`) past the limit since the process last changed, past
    /// the overall cap, or after [`SettleBound::STALLS`] slices in a row with no work.
    pub fn slice(&mut self, s: &Session, what: std::fmt::Arguments<'_>) {
        if let Err(e) = self.check(s, what) {
            panic!("{e}");
        }
    }

    /// [`SettleBound::slice`] that gives the failure back instead, for a loop that reports it with more.
    pub fn check(&mut self, s: &Session, what: std::fmt::Arguments<'_>) -> Result<(), String> {
        self.check_at(
            generations(),
            (s.paragraph_layouts(), s.pages_laid_out()),
            what,
        )
    }

    /// The slice length to go on with: `short` until the loop has looked up more paragraph layouts than half the body has
    /// paragraphs, which only a layout of the whole document does (as a dictionary or font change makes one), then
    /// [`SettleBound::LONG_MS`]. For a loop whose subject is not the slices: one whole layout takes about 1.5 s on the laptop
    /// in long slices, against 140 to 225 s in 8 ms ones beside the suite (dx-settle-flake).
    pub fn pace(&self, short: f64) -> f64 {
        if self.last.0 - self.begun > self.paras / 2 {
            Self::LONG_MS
        } else {
            short
        }
    }

    /// [`SettleBound::check`] with the generations and the work given, so a test can set them.
    fn check_at(
        &mut self,
        now: (u64, u64),
        work: (u64, u64),
        what: std::fmt::Arguments<'_>,
    ) -> Result<(), String> {
        if now != self.seen {
            (self.seen, self.since) = (now, work.0);
        }
        self.stalls = if work == self.last {
            self.stalls + 1
        } else {
            0
        };
        self.last = work;
        let limit = self.paras * Self::FACTOR;
        let (done, all) = (work.0 - self.since, work.0 - self.begun);
        if done > limit {
            return Err(format!(
                "{what}: the layout did not settle in {done} paragraph layouts looked up since the dictionary or fonts last changed, past the ceiling of {limit} ({} times {} body paragraphs)",
                Self::FACTOR,
                self.paras
            ));
        }
        if all > limit * Self::TOTAL_FACTOR {
            return Err(format!(
                "{what}: the layout did not settle in {all} paragraph layouts looked up in all, past the ceiling of {}, though it began again after each change",
                limit * Self::TOTAL_FACTOR
            ));
        }
        if self.stalls >= Self::STALLS {
            return Err(format!(
                "{what}: {} slices in a row looked up no paragraph layout and laid out no page",
                self.stalls
            ));
        }
        Ok(())
    }
}

/// The process's dictionary and font generations, which other tests of the process change.
pub fn generations() -> (u64, u64) {
    (
        ew_proof::dictionary_generation(),
        ew_fonts::FontDb::global().generation(),
    )
}

#[cfg(test)]
mod tests {
    use super::SettleBound;

    /// A bound for a document of `paras` body paragraphs that begins with no work done.
    fn bound(paras: u64) -> SettleBound {
        SettleBound {
            paras,
            begun: 0,
            since: 0,
            last: (0, 0),
            stalls: 0,
            seen: (0, 0),
        }
    }

    /// Many slices that each do a little work pass: 100,000 slices (20 times the old bound of 5,000) of one lookup each, for a
    /// document of 10,000 paragraphs. The old bound counted slices and failed here.
    #[test]
    fn many_slices_with_a_little_work_each_pass() {
        let mut b = bound(10_000);
        for i in 1..=100_000u64 {
            b.check_at((0, 0), (i, 0), format_args!("slice {i}"))
                .expect("within the work");
        }
    }

    /// Work past 20 times the paragraphs since the last change fails with the work and the ceiling in the message.
    #[test]
    fn work_past_the_limit_fails() {
        let mut b = bound(100);
        b.check_at((0, 0), (2_000, 1), format_args!("at the limit"))
            .expect("exactly the limit");
        let e = b
            .check_at((0, 0), (2_001, 2), format_args!("past it"))
            .expect_err("past the limit");
        assert!(
            e.contains("2001 paragraph layouts") && e.contains("ceiling of 2000"),
            "{e}"
        );
    }

    /// A change restarts the count since the last change, and the overall cap still stops a loop that keeps restarting.
    #[test]
    fn a_loop_that_keeps_restarting_stops_at_the_overall_cap() {
        let mut b = bound(100);
        let mut failed = None;
        for i in 1..=50u64 {
            // 1,500 lookups between changes: under the limit of 2,000 each time.
            if let Err(e) = b.check_at((i, 0), (i * 1_500, i), format_args!("change {i}")) {
                failed = Some((i, e));
                break;
            }
        }
        let (i, e) = failed.expect("the overall cap");
        // 2,000 times 20 is 40,000: the 27th change is the first past it.
        assert_eq!(i, 27, "{e}");
        assert!(e.contains("in all"), "{e}");
    }

    /// Slices with no work in a row fail; one with work in between starts the run again.
    #[test]
    fn a_run_of_stalls_fails() {
        let mut b = bound(100);
        for i in 1..SettleBound::STALLS {
            b.check_at((0, 0), (0, 0), format_args!("stall {i}"))
                .expect("short of the run");
        }
        b.check_at((0, 0), (1, 0), format_args!("work"))
            .expect("work ends the run");
        for i in 1..SettleBound::STALLS {
            b.check_at((0, 0), (1, 0), format_args!("stall {i}"))
                .expect("a new run");
        }
        let e = b
            .check_at((0, 0), (1, 0), format_args!("the last stall"))
            .expect_err("the run");
        assert!(e.contains("1000 slices in a row"), "{e}");
    }

    /// Short slices until the loop has looked up half the body's paragraphs, then long ones.
    #[test]
    fn pace_goes_long_for_a_whole_layout() {
        let mut b = bound(1_000);
        b.check_at((0, 0), (500, 1), format_args!("half")).unwrap();
        assert_eq!(b.pace(8.0), 8.0);
        b.check_at((0, 0), (501, 2), format_args!("past half"))
            .unwrap();
        assert_eq!(b.pace(8.0), SettleBound::LONG_MS);
    }
}
