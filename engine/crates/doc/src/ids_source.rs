//! Ids for live co-editing (docs/plans/collab/design.md section 2.1). A copy of a shared file makes the ids of new blocks,
//! drawings, parts, comments, slides, shapes and sheets itself, with no round trip: an id is `number * 2^18 + counter`, and the
//! server gives each copy numbers that no other copy holds, so two copies never make one id for two things.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::{NonZeroU16, NonZeroU32};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The counter's width. An id number covers `2^COUNTER_BITS` ids.
pub const COUNTER_BITS: u32 = 18;
/// The last id number a copy can be given: its ids end at [`LEASE_CAP`]. The numbers above it (8188 to 8191) are the overdraft.
pub const LAST_NUMBER: u16 = 8187;
/// Below this many ids left, the link claims another number in the background while it is online.
pub const REFILL_BELOW: u32 = 1 << 17;
/// No id of a number reaches this: Word reads comment and range ids as 32 bits, and the numbers above it are the overdraft.
pub const LEASE_CAP: u32 = (1 << 31) - (1 << 20);
/// The overdraft counts down from here, for a command that needs more ids than the numbers have left.
pub const OVERDRAFT_TOP: u32 = (1 << 31) - 1;

/// An id number, 1 to [`LAST_NUMBER`]. Number 0 is for ids made outside any session (`Ids::fill`), so no copy holds it.
/// It serialises as the bare number (the queue file's form), and reading one checks the range.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "u16", into = "u16")]
pub struct IdNumber(NonZeroU16);

impl From<IdNumber> for u16 {
    fn from(number: IdNumber) -> u16 {
        number.get()
    }
}

impl TryFrom<u16> for IdNumber {
    type Error = String;

    fn try_from(number: u16) -> Result<IdNumber, String> {
        IdNumber::new(number)
            .ok_or_else(|| format!("{number} is not an id number (1 to {LAST_NUMBER})"))
    }
}

impl IdNumber {
    /// The id number `number`, or None for 0 and for the numbers past [`LAST_NUMBER`].
    pub fn new(number: u16) -> Option<IdNumber> {
        NonZeroU16::new(number)
            .filter(|n| n.get() <= LAST_NUMBER)
            .map(IdNumber)
    }

    /// The number, 1 to [`LAST_NUMBER`].
    pub fn get(self) -> u16 {
        self.0.get()
    }

    /// Whether `id` lies in this number's span.
    pub fn covers(self, id: u32) -> bool {
        id >> COUNTER_BITS == u32::from(self.get())
    }

    /// All the ids of the number: `number << COUNTER_BITS` up to the next number's first.
    fn span(self) -> IdSpan {
        let next = u32::from(self.get()) << COUNTER_BITS;
        IdSpan {
            next,
            end: next + (1 << COUNTER_BITS),
        }
    }
}

/// What a source still holds: the ids `next..end`. A whole id number is `n << 18..(n + 1) << 18`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IdSpan {
    /// The next id to hand out.
    pub next: u32,
    /// One past the last id.
    pub end: u32,
}

struct SourceState {
    /// Spans with ids left, in the order they were added; the first holds the next id.
    spans: VecDeque<IdSpan>,
    /// Spans with no id left (`next == end`). They stay in [`IdSource::state`], so a source restored from it still knows the
    /// number was given.
    used: Vec<IdSpan>,
    /// The id numbers this source was given, so a number given twice is taken once.
    numbers: BTreeSet<u16>,
    /// The next overdraft id; the overdraft is gone once it falls to [`LEASE_CAP`].
    overdraft: u32,
}

/// The ids this copy may make. Clones share one state, so a document copied for an undo snapshot never hands out an id twice. Not
/// content: any two sources are equal, and it is never saved with the document.
#[derive(Clone, Default)]
pub struct IdSource(Option<Arc<Mutex<SourceState>>>);

impl IdSource {
    /// A live source that holds `spans` (a project file's copy, restored from [`IdSource::state`]). A span that starts at 0,
    /// ends before it starts or ends past [`LEASE_CAP`] is ignored. A span with no id left is kept: it is a number this copy
    /// used up. `IdSource::default()` is not live and numbers new things by the old rules.
    pub fn local(spans: Vec<IdSpan>) -> IdSource {
        let source = IdSource(Some(Arc::new(Mutex::new(SourceState {
            spans: VecDeque::new(),
            used: Vec::new(),
            numbers: BTreeSet::new(),
            overdraft: OVERDRAFT_TOP,
        }))));
        for span in spans {
            source.push(span);
        }
        source
    }

    /// False for a document outside a live session, which numbers new things by the old rules.
    pub fn is_live(&self) -> bool {
        self.0.is_some()
    }

    fn lock(&self) -> Option<MutexGuard<'_, SourceState>> {
        self.0
            .as_ref()
            .map(|s| s.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn push(&self, span: IdSpan) {
        if span.next == 0 || span.next > span.end || span.end > LEASE_CAP {
            return;
        }
        if let Some(mut state) = self.lock() {
            // A span inside the ids of one number is taken as that number's: a later `add_number` of it adds nothing. The
            // number of a used-up span is its last id's, because its `next` is the next number's first.
            let last = (span.end - 1) >> COUNTER_BITS;
            let first = span.next.min(span.end - 1) >> COUNTER_BITS;
            if first == last
                && let Ok(number) = u16::try_from(first)
            {
                state.numbers.insert(number);
            }
            if span.next == span.end {
                state.used.push(span);
            } else {
                state.spans.push_back(span);
            }
        }
    }

    /// A claim landed: all the ids of `number` are this copy's from now on, after the ones it holds. The server gives a number
    /// to one copy only, and a number this source was given before adds nothing.
    pub fn add_number(&self, number: IdNumber) {
        let given = self
            .lock()
            .is_some_and(|state| state.numbers.contains(&number.get()));
        if !given {
            self.push(number.span());
        }
    }

    /// Adds the ids `start..start + len`, a range the server leased. A range that is empty, starts at 0 or ends past
    /// [`LEASE_CAP`] is ignored.
    pub fn add_range(&self, start: u32, len: u32) {
        if len > 0
            && let Some(end) = start.checked_add(len)
        {
            self.push(IdSpan { next: start, end });
        }
    }

    /// The ids left in the spans, not counting the overdraft.
    pub fn left(&self) -> u32 {
        self.lock().map_or(0, |s| {
            s.spans
                .iter()
                .map(|span| span.end - span.next)
                .fold(0, u32::saturating_add)
        })
    }

    /// What is left of each number and range, in the order they are spent: what the queue file keeps. A number used up stays as
    /// an empty span (`next == end`, so its number is `(end - 1) >> COUNTER_BITS`), because the server answers a claim again
    /// when the file does not list the number. Empty when not live.
    pub fn state(&self) -> Vec<IdSpan> {
        self.lock().map_or_else(Vec::new, |s| {
            s.used.iter().chain(&s.spans).copied().collect()
        })
    }

    /// The next id from the first span with room, or the next overdraft id once the spans are used up. None when the source is
    /// not live, or the overdraft is gone too.
    pub fn take(&self) -> Option<u32> {
        let mut state = self.lock()?;
        if let Some(span) = state.spans.front_mut() {
            let id = span.next;
            span.next += 1;
            if span.next == span.end
                && let Some(spent) = state.spans.pop_front()
            {
                state.used.push(spent);
            }
            return Some(id);
        }
        (state.overdraft > LEASE_CAP).then(|| {
            let id = state.overdraft;
            state.overdraft -= 1;
            id
        })
    }

    /// [`IdSource::take`], skipping the ids `used` holds (a remote edit can hold a number from this copy's own).
    pub fn take_free(&self, used: impl Fn(u32) -> bool) -> Option<u32> {
        std::iter::from_fn(|| self.take()).find(|id| !used(*id))
    }

    /// The overdraft ids taken since the source was made or [`IdSource::forget_overdraft`] last ran; 0 when not live.
    pub fn overdrawn(&self) -> u32 {
        self.lock().map_or(0, |s| OVERDRAFT_TOP - s.overdraft)
    }

    /// Puts the overdraft back as new. Only for a command that was refused, so no document kept its ids.
    pub fn forget_overdraft(&self) {
        if let Some(mut state) = self.lock() {
            state.overdraft = OVERDRAFT_TOP;
        }
    }
}

impl PartialEq for IdSource {
    fn eq(&self, _: &IdSource) -> bool {
        true
    }
}

impl std::fmt::Debug for IdSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdSource")
    }
}

/// A session's number in one file, 1 to 4,294,967,295. The server gives it, and no two openings of a file hold the same one. In
/// JSON it is the bare number, and reading 0 fails.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ClientNo(NonZeroU32);

impl ClientNo {
    /// The session number `number`, or None for 0.
    pub const fn new(number: u32) -> Option<ClientNo> {
        match NonZeroU32::new(number) {
            Some(number) => Some(ClientNo(number)),
            None => None,
        }
    }

    /// The number, 1 to 4,294,967,295.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// An object's id: `client * 2^32 + n`. Client 0 is made by no session: a number a file gave, one `Ids::fill` made, or one a lease
/// gave, and for those the id's value is the number itself. Ids order by session, then counter. In JSON an id is the bare number.
///
/// It has no `Display`, so `{}` and `to_string` on an id do not compile. A file's number comes from [`ObjId::file_number`], and a
/// save gives every other id its number through [`FileNumbers`].
///
/// ```
/// assert_eq!(ew_doc::ObjId::file(1).get(), 1, "a file's number is its id");
/// ```
///
/// ```compile_fail,E0599
/// let _ = ew_doc::ObjId::file(1).to_string();
/// ```
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ObjId(u64);

impl ObjId {
    /// The id of session 0 whose value is `n`.
    pub const fn file(n: u32) -> ObjId {
        ObjId(n as u64)
    }

    /// Session `client`'s id `n`.
    pub const fn made(client: ClientNo, n: u32) -> ObjId {
        ObjId(((client.get() as u64) << u32::BITS) | n as u64)
    }

    /// The number of the session that made the id, 0 for one made by no session.
    pub const fn client(self) -> u32 {
        (self.0 >> u32::BITS) as u32
    }

    /// The counter part; for an id of session 0, the number itself.
    pub const fn n(self) -> u32 {
        (self.0 & u32::MAX as u64) as u32
    }

    /// The number of an id of session 0. None for an id a session made: in a file it takes a number from [`FileNumbers`].
    pub const fn file_number(self) -> Option<u32> {
        if self.client() == 0 {
            Some(self.n())
        } else {
            None
        }
    }

    /// The whole value, `client * 2^32 + n`.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// One live session's counter. Clones share it, so a document copied for an undo snapshot never gives an id twice. Not content:
/// any two counters are equal, and it is never saved with the document.
#[derive(Clone)]
pub struct IdCounter(Arc<Mutex<(ClientNo, u32)>>);

impl IdCounter {
    /// The counter of session `client`, whose first id has n 1.
    pub fn new(client: ClientNo) -> IdCounter {
        IdCounter(Arc::new(Mutex::new((client, 1))))
    }

    /// The session's next id, or None once all 4,294,967,295 are given.
    pub fn take(&self) -> Option<ObjId> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (client, next) = *state;
        if next == 0 {
            return None;
        }
        // After u32::MAX the next n wraps to 0. No id is given n 0, so 0 marks the counter spent.
        state.1 = next.wrapping_add(1);
        Some(ObjId::made(client, next))
    }

    /// [`IdCounter::take`], skipping the ids `used` holds (a remote edit can hold one of this session's ids). `used` runs with the
    /// counter unlocked.
    pub fn take_free(&self, used: impl Fn(ObjId) -> bool) -> Option<ObjId> {
        std::iter::from_fn(|| self.take()).find(|id| !used(*id))
    }

    /// The session's number and the next n, which is 0 once the counter is spent.
    pub fn state(&self) -> (ClientNo, u32) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PartialEq for IdCounter {
    fn eq(&self, _: &IdCounter) -> bool {
        true
    }
}

impl std::fmt::Debug for IdCounter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdCounter")
    }
}

/// The numbers one save gives the ids of one kind in one scope, inside the range the file format allows. An id of session 0 whose
/// number lies in the range keeps it. Every other id, in ascending order, takes the smallest number of the range that is neither
/// kept nor named.
#[derive(Debug)]
pub struct FileNumbers {
    numbers: BTreeMap<ObjId, u32>,
    top: u32,
}

impl FileNumbers {
    /// `ids`: every id of this kind in this scope, an id passed twice counted once. `named`: the numbers kept XML of the scope
    /// holds. The work grows with the ids and the named numbers, never with the size of the range.
    pub fn new(
        range: RangeInclusive<u32>,
        ids: impl Iterator<Item = ObjId>,
        named: &BTreeSet<u32>,
    ) -> FileNumbers {
        let ids: BTreeSet<ObjId> = ids.collect();
        let kept: BTreeSet<u32> = ids
            .iter()
            .filter_map(|id| id.file_number())
            .filter(|n| range.contains(n))
            .collect();
        let mut free = range
            .clone()
            .filter(|n| !kept.contains(n) && !named.contains(n));
        let numbers: BTreeMap<ObjId, u32> = ids
            .iter()
            .filter_map(|id| match id.file_number() {
                Some(n) if range.contains(&n) => Some((*id, n)),
                _ => free.next().map(|n| (*id, n)),
            })
            .collect();
        let top = numbers
            .values()
            .chain(named.last())
            .copied()
            .max()
            .unwrap_or(0);
        FileNumbers { numbers, top }
    }

    /// The id's number in this file. None for an id the range had no room for, and for one that was not passed to
    /// [`FileNumbers::new`].
    pub fn of(&self, id: ObjId) -> Option<u32> {
        self.numbers.get(&id).copied()
    }

    /// The largest number kept, given or named, a named number outside the range included, and 0 when there is none. A writer's
    /// own counter for objects with no id starts past it.
    pub fn top(&self) -> u32 {
        self.top
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn number(n: u16) -> IdNumber {
        IdNumber::new(n).expect("a valid id number")
    }

    /// Every id the source gives until its spans are gone, not counting the overdraft.
    fn drain(source: &IdSource) -> Vec<u32> {
        let mut ids = Vec::new();
        while source.left() > 0 {
            ids.extend(source.take());
        }
        ids
    }

    #[test]
    fn spans_are_spent_in_order_then_the_overdraft_counts_down() {
        let source = IdSource::local(Vec::new());
        source.add_range(100, 4);
        assert_eq!(source.left(), 4);
        let taken: Vec<_> = (0..6).filter_map(|_| source.take()).collect();
        assert_eq!(taken, [100, 101, 102, 103, 2_147_483_647, 2_147_483_646]);
        assert_eq!(source.left(), 0);
    }

    #[test]
    fn a_range_that_cannot_be_added_adds_nothing() {
        let source = IdSource::local(Vec::new());
        source.add_range(0, 4);
        source.add_range(LEASE_CAP - 2, 4);
        source.add_range(100, 0);
        source.add_range(u32::MAX, 2);
        assert_eq!(source.left(), 0);
        source.add_range(LEASE_CAP - 4, 4);
        assert_eq!(source.left(), 4, "a range that ends at the cap fits");
    }

    #[test]
    fn clones_share_one_state_and_a_source_that_is_not_live_gives_nothing() {
        let a = IdSource::local(Vec::new());
        a.add_range(100, 4);
        let b = a.clone();
        assert_eq!((a.take(), b.take()), (Some(100), Some(101)));
        assert_eq!(a.left(), 2);
        let off = IdSource::default();
        off.add_range(100, 4);
        off.add_number(number(1));
        assert_eq!(
            (off.is_live(), off.take(), off.left(), off.state()),
            (false, None, 0, Vec::new())
        );
        assert_eq!(a, off, "a source is not content");
    }

    /// Collab 2.1: a command that is refused for want of ids hands its overdraft back, so no window ever runs the overdraft dry.
    #[test]
    fn a_refused_commands_overdraft_is_forgotten() {
        let source = IdSource::local(Vec::new());
        source.add_range(100, 4);
        let taken: Vec<_> = (0..6).filter_map(|_| source.take()).collect();
        assert_eq!(taken, [100, 101, 102, 103, 2_147_483_647, 2_147_483_646]);
        assert_eq!(source.overdrawn(), 2, "two ids past the spans");
        source.forget_overdraft();
        assert_eq!(source.overdrawn(), 0);
        assert_eq!(
            source.take(),
            Some(2_147_483_647),
            "the overdraft starts at the top again"
        );
        assert_eq!(
            IdSource::default().overdrawn(),
            0,
            "a source that is not live overdraws nothing"
        );
    }

    #[test]
    fn take_free_skips_what_is_used_and_runs_the_overdraft_dry_to_none() {
        let source = IdSource::local(Vec::new());
        source.add_range(10, 3);
        assert_eq!(source.take_free(|id| id == 10 || id == 11), Some(12));
        assert_eq!(
            source.take_free(|_| false),
            Some(OVERDRAFT_TOP),
            "the spans are used up"
        );
        assert_eq!(
            source.take_free(|_| true),
            None,
            "the overdraft is skipped to its end"
        );
    }

    /// Design 2.1, the layout: number n is the ids `n * 2^18` up to the next number's first, and the numbers run 1 to 8187.
    #[test]
    fn a_number_is_two_to_the_eighteenth_ids_and_every_id_is_below_two_to_the_thirty_first() {
        assert_eq!(
            IdNumber::new(0),
            None,
            "number 0 is for ids made outside a session"
        );
        assert_eq!(IdNumber::new(8188), None, "8188 to 8191 are the overdraft");
        let first = IdSource::local(Vec::new());
        first.add_number(number(1));
        assert_eq!(
            first.state(),
            [IdSpan {
                next: 262_144,
                end: 524_288
            }]
        );
        assert_eq!(first.left(), 262_144);
        let last = IdSource::local(Vec::new());
        last.add_number(number(8187));
        assert_eq!(
            last.state(),
            [IdSpan {
                next: 2_146_172_928,
                end: 2_146_435_072
            }]
        );
        assert_eq!(
            2_146_435_072, LEASE_CAP,
            "the last number ends where the overdraft starts"
        );
        assert_eq!(last.take(), Some(2_146_172_928));
    }

    /// Design 2.1: two copies with numbers 1 and 2 each hand out 262,144 ids and never one id twice.
    #[test]
    fn two_sources_hand_out_a_whole_number_each_and_never_one_id_twice() {
        let (a, b) = (IdSource::local(Vec::new()), IdSource::local(Vec::new()));
        a.add_number(number(1));
        b.add_number(number(2));
        let (ids_a, ids_b) = (drain(&a), drain(&b));
        assert_eq!((ids_a.len(), ids_b.len()), (262_144, 262_144));
        assert_eq!((ids_a[0], ids_a[262_143]), (262_144, 524_287));
        assert_eq!((ids_b[0], ids_b[262_143]), (524_288, 786_431));
        assert!(ids_a.iter().chain(&ids_b).all(|id| *id < 1 << 31));
        let mut all: Vec<u32> = ids_a.into_iter().chain(ids_b).collect();
        all.sort_unstable();
        assert!(all.windows(2).all(|w| w[0] < w[1]), "no id twice");
    }

    #[test]
    fn numbers_are_spent_in_the_order_they_were_added_then_the_overdraft() {
        let source = IdSource::local(Vec::new());
        source.add_number(number(2));
        source.add_number(number(1));
        assert_eq!(source.take(), Some(524_288), "number 2 was added first");
        let rest = drain(&source);
        assert_eq!(rest.last(), Some(&524_287), "then number 1, to its last id");
        assert_eq!(
            (source.take(), source.take()),
            (Some(2_147_483_647), Some(2_147_483_646)),
            "past every number: the overdraft, from the top"
        );
    }

    /// The queue file keeps `state()`: a source made from it gives none that the first gave, and goes on where it stopped.
    #[test]
    fn a_source_restored_from_its_state_gives_none_it_gave_before() {
        let first = IdSource::local(Vec::new());
        first.add_number(number(1));
        first.add_number(number(3));
        let gave: HashSet<u32> = (0..262_150).filter_map(|_| first.take()).collect();
        let restored = IdSource::local(first.state());
        assert_eq!(
            restored.state(),
            [
                IdSpan {
                    next: 524_288,
                    end: 524_288
                },
                IdSpan {
                    next: 786_438,
                    end: 1_048_576
                }
            ],
            "number 1 is used up and stays as an empty span, number 3 keeps what is left"
        );
        let more = drain(&restored);
        assert_eq!(
            more[0], 786_438,
            "number 3 went on past the six ids it gave"
        );
        assert_eq!(more.len(), 262_138);
        assert!(more.iter().all(|id| !gave.contains(id)));
    }

    #[test]
    fn a_number_given_twice_is_taken_once() {
        let source = IdSource::local(Vec::new());
        source.add_number(number(1));
        source.add_number(number(1));
        assert_eq!(source.left(), 262_144, "the retry's number adds nothing");
        source.take();
        let restored = IdSource::local(source.state());
        restored.add_number(number(1));
        assert_eq!(
            restored.left(),
            262_143,
            "also for a source restored from its state"
        );
    }

    /// Design 3.1: the server answers a claim again when the queue file does not list the number, so a copy that used a number
    /// up and restarted must still know it was given. Adding it again would hand out its ids a second time.
    #[test]
    fn a_number_used_up_before_a_restart_is_still_given_once() {
        let source = IdSource::local(Vec::new());
        source.add_number(number(1));
        let gave: HashSet<u32> = drain(&source).into_iter().collect();
        assert_eq!(gave.len(), 262_144);
        assert_eq!(
            source.state(),
            [IdSpan {
                next: 524_288,
                end: 524_288
            }],
            "the used-up number stays, with nothing left"
        );
        let restored = IdSource::local(source.state());
        assert_eq!(restored.state(), source.state());
        restored.add_number(number(1));
        assert_eq!(restored.left(), 0, "the claim's answer adds nothing");
        let next = restored.take().expect("the overdraft");
        assert_eq!(next, OVERDRAFT_TOP);
        assert!(!gave.contains(&next));
        restored.add_number(number(2));
        assert_eq!(restored.left(), 262_144, "another number is still added");
    }

    fn client(n: u32) -> ClientNo {
        ClientNo::new(n).expect("a session number is not 0")
    }

    fn numbers(range: RangeInclusive<u32>, ids: &[ObjId], named: &[u32]) -> FileNumbers {
        FileNumbers::new(range, ids.iter().copied(), &named.iter().copied().collect())
    }

    #[test]
    fn a_file_number_is_its_own_id_and_a_made_id_has_no_file_number() {
        for n in [0, 1, u32::MAX] {
            let id = ObjId::file(n);
            assert_eq!(
                (id.get(), id.client(), id.n(), id.file_number()),
                (u64::from(n), 0, n, Some(n)),
                "session 0's id {n} is the number itself"
            );
        }
        let id = ObjId::made(client(7), 9);
        assert_eq!(
            (id.client(), id.n(), id.file_number(), id.get()),
            (7, 9, None, 30_064_771_081),
            "a session's id is client * 2^32 + n"
        );
        assert_eq!(ClientNo::new(0), None, "no session has the number 0");
    }

    #[test]
    fn ids_and_session_numbers_are_bare_json_numbers() {
        let write = |id: ObjId| serde_json::to_string(&id).expect("an id writes");
        let read = |text: &str| -> ObjId { serde_json::from_str(text).expect("an id reads") };
        assert_eq!(write(ObjId::file(7)), "7", "(0, n) writes as n");
        assert_eq!(read("7"), ObjId::file(7), "and reads back");
        for (c, text) in [(1, "4294967297"), (u32::MAX, "18446744069414584321")] {
            let id = ObjId::made(client(c), 1);
            assert_eq!(
                (write(id), read(text)),
                (text.to_owned(), id),
                "session {c}'s first id round-trips exactly"
            );
        }
        let five: Result<ClientNo, _> = serde_json::from_str("5");
        let zero: Result<ClientNo, _> = serde_json::from_str("0");
        assert_eq!(
            serde_json::to_string(&client(5)).expect("a session number writes"),
            "5",
            "a session number is the bare number"
        );
        assert_eq!(five.ok(), Some(client(5)), "and reads back");
        assert!(zero.is_err(), "no session has the number 0");
    }

    #[test]
    fn ids_order_by_session_then_counter() {
        let mut ids = vec![
            ObjId::made(client(2), 1),
            ObjId::made(client(1), u32::MAX),
            ObjId::file(u32::MAX),
            ObjId::made(client(1), 1),
        ];
        ids.sort();
        assert_eq!(
            ids,
            [
                ObjId::file(u32::MAX),
                ObjId::made(client(1), 1),
                ObjId::made(client(1), u32::MAX),
                ObjId::made(client(2), 1),
            ],
            "file numbers first, then every id of session 1, then session 2's"
        );
    }

    #[test]
    fn two_counters_never_give_one_id_and_a_clone_shares_its_counter() {
        let (a, b) = (IdCounter::new(client(1)), IdCounter::new(client(2)));
        let ids: HashSet<ObjId> = (0..10_000)
            .flat_map(|_| [a.take(), b.take()])
            .flatten()
            .collect();
        assert_eq!(ids.len(), 20_000, "10,000 ids each and no id twice");
        let shared = a.clone();
        assert_eq!(
            (a.take(), shared.take(), a.state()),
            (
                Some(ObjId::made(client(1), 10_001)),
                Some(ObjId::made(client(1), 10_002)),
                (client(1), 10_003)
            ),
            "the clone goes on from the same counter"
        );
    }

    #[test]
    fn a_counter_gives_its_last_id_then_none_for_good() {
        let counter = IdCounter(Arc::new(Mutex::new((client(3), u32::MAX))));
        assert_eq!(
            counter.take(),
            Some(ObjId::made(client(3), u32::MAX)),
            "the last n is given"
        );
        assert_eq!(
            (counter.take(), counter.take()),
            (None, None),
            "then none, every time"
        );
        assert_eq!(
            counter.state(),
            (client(3), 0),
            "the state says it is spent"
        );
        assert_eq!(
            counter.take_free(|_| false),
            None,
            "a spent counter has no free id"
        );
    }

    #[test]
    fn take_free_skips_the_ids_in_use() {
        let counter = IdCounter::new(client(4));
        let used = [ObjId::made(client(4), 1), ObjId::made(client(4), 2)];
        assert_eq!(
            counter.take_free(|id| used.contains(&id)),
            Some(ObjId::made(client(4), 3)),
            "ids 1 and 2 are in use"
        );
        assert_eq!(
            counter.take(),
            Some(ObjId::made(client(4), 4)),
            "the skipped ids are spent"
        );
    }

    #[test]
    fn a_counter_is_not_content() {
        let (a, b) = (IdCounter::new(client(1)), IdCounter::new(client(2)));
        assert_eq!(a, b, "any two counters are equal");
        assert_eq!(format!("{a:?}"), "IdCounter", "Debug shows no state");
    }

    #[test]
    fn a_session_0_number_in_the_range_is_kept_and_one_past_it_takes_the_smallest_free() {
        let file = numbers(
            1..=65_534,
            &[ObjId::file(9), ObjId::file(262_145), ObjId::file(4)],
            &[],
        );
        assert_eq!(
            [ObjId::file(4), ObjId::file(9), ObjId::file(262_145)].map(|id| file.of(id)),
            [Some(4), Some(9), Some(1)],
            "4 and 9 keep their numbers, and 262,145 is past the range"
        );
        assert_eq!(file.top(), 9, "the largest number kept");
    }

    #[test]
    fn other_ids_take_free_numbers_in_ascending_id_order() {
        let (one, two) = (client(1), client(2));
        let file = numbers(
            1..=65_534,
            &[
                ObjId::made(two, 1),
                ObjId::file(2),
                ObjId::made(one, 5),
                ObjId::made(one, 2),
            ],
            &[],
        );
        assert_eq!(
            [
                ObjId::made(one, 2),
                ObjId::made(one, 5),
                ObjId::made(two, 1),
                ObjId::file(2),
            ]
            .map(|id| file.of(id)),
            [Some(1), Some(3), Some(4), Some(2)],
            "whatever the document order, around the kept 2"
        );
        assert_eq!(file.top(), 4, "the largest number given");
    }

    #[test]
    fn a_named_number_is_never_given_and_counts_in_top() {
        let id = ObjId::made(client(1), 1);
        let file = numbers(1..=65_534, &[id], &[1]);
        assert_eq!((file.of(id), file.top()), (Some(2), 2), "1 is named");
        assert_eq!(
            numbers(1..=65_534, &[], &[1]).top(),
            1,
            "a named number alone is the top"
        );
        assert_eq!(
            numbers(1..=65_534, &[id], &[70_000]).top(),
            70_000,
            "a named number outside the range counts too"
        );
    }

    #[test]
    fn a_session_0_id_keeps_a_named_number_and_other_ids_skip_it() {
        let session = client(1);
        let (first, second) = (ObjId::made(session, 1), ObjId::made(session, 2));
        let file = numbers(1..=65_534, &[first, ObjId::file(2), second], &[2]);
        assert_eq!(
            [first, ObjId::file(2), second].map(|id| file.of(id)),
            [Some(1), Some(2), Some(3)],
            "kept XML names shape 2, which keeps its number"
        );
    }

    #[test]
    fn an_id_passed_twice_takes_one_number() {
        let (a, b) = (ObjId::made(client(1), 1), ObjId::made(client(1), 2));
        let file = numbers(1..=65_534, &[a, a, b], &[]);
        assert_eq!(
            (file.of(a), file.of(b), file.top()),
            (Some(1), Some(2), 2),
            "the repeat took no number"
        );
    }

    #[test]
    fn an_id_has_no_number_when_the_range_is_full_or_it_was_not_passed() {
        let session = client(1);
        let file = numbers(1..=3, &[4, 2, 3, 1].map(|n| ObjId::made(session, n)), &[]);
        assert_eq!(
            [1, 2, 3, 4].map(|n| file.of(ObjId::made(session, n))),
            [Some(1), Some(2), Some(3), None],
            "three numbers for four ids: the last in id order has none"
        );
        assert_eq!(
            file.of(ObjId::made(session, 5)),
            None,
            "an id not passed has no number"
        );
        assert_eq!(numbers(1..=65_534, &[], &[]).top(), 0, "nothing at all");
    }

    #[test]
    fn a_range_of_billions_gives_the_first_numbers() {
        let ids = [1, 2, 3].map(|n| ObjId::made(client(1), n));
        let file = numbers(1..=u32::MAX, &ids, &[]);
        assert_eq!(
            ids.map(|id| file.of(id)),
            [Some(1), Some(2), Some(3)],
            "the smallest free numbers"
        );
    }
}
