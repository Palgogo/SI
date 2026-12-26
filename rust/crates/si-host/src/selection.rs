//! Monotonic selection countdown and generation-scoped NEXT input handling.
//!
//! The desktop supplies the eligible ordinary-table revision, pause state, and
//! current Instant. No countdown code mutates the game or chooses final themes.
//! Expiry is consumed once and returned to the presenter, which must recheck
//! the revision/table before applying an ordinary random question choice.
use rand::{Rng, seq::IndexedRandom};
use std::time::{Duration, Instant};

pub const DEFAULT_SELECTION_SECONDS: u64 = 3;
pub const MAX_SELECTION_SECONDS: u64 = 3600;
/// Guard a newly rendered revision against the trailing events from a rapid
/// double click. This is not a game delay: the preceding NEXT already advanced.
const NEXT_GUARD: Duration = Duration::from_millis(250);

pub struct SelectionClock {
    duration: Duration,
    turn: Option<u64>,
    remaining: Option<Duration>,
    paused: bool,
    last_tick: Instant,
}

impl SelectionClock {
    pub fn new(duration: Duration, now: Instant) -> Self {
        Self {
            duration,
            turn: None,
            remaining: None,
            paused: false,
            last_tick: now,
        }
    }

    /// None means no ordinary-table choice is currently accepted. A different
    /// table revision gets its full fresh duration; repeated syncs of the same
    /// revision (e.g. clock controls) never restart the countdown.
    pub fn sync(&mut self, turn: Option<u64>, paused: bool, now: Instant) {
        self.advance(now);
        if self.turn != turn {
            self.turn = turn;
            self.remaining = if turn.is_some() && !self.duration.is_zero() {
                Some(self.duration)
            } else {
                None
            };
        }
        self.paused = paused;
    }

    fn advance(&mut self, now: Instant) {
        let Some(elapsed) = now.checked_duration_since(self.last_tick) else {
            return;
        };
        self.last_tick = now;
        if !self.paused
            && let Some(remaining) = &mut self.remaining
        {
            *remaining = remaining.saturating_sub(elapsed);
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<u64> {
        self.advance(now);
        if !self.paused && self.remaining == Some(Duration::ZERO) {
            self.remaining = None;
            return self.turn;
        }
        None
    }

    pub fn remaining(&self) -> Option<Duration> {
        self.remaining
    }

    pub fn is_ticking(&self) -> bool {
        !self.paused && self.remaining.is_some()
    }
}

/// Only live, currently available cells are candidates. A seeded RNG is
/// injectable for tests; actual play uses the host's runtime random generator.
pub fn choose_available<T: Copy>(available: &[T], rng: &mut (impl Rng + ?Sized)) -> Option<T> {
    available.choose(rng).copied()
}

#[derive(Default)]
pub struct NextInput {
    last_transition: Option<Instant>,
    key_revision: Option<u64>,
}

impl NextInput {
    pub fn allow(&self, now: Instant) -> bool {
        self.last_transition.is_none_or(|then| {
            now.checked_duration_since(then)
                .is_some_and(|elapsed| elapsed >= NEXT_GUARD)
        })
    }

    pub fn transitioned(&mut self, now: Instant) {
        if self.last_transition.is_none_or(|previous| now >= previous) {
            self.last_transition = Some(now);
        }
    }

    pub fn key_down(&mut self, revision: u64) {
        // Repeated KeyPressed events while holding a key cannot replace the
        // revision of the initial press with the newly selected question.
        self.key_revision.get_or_insert(revision);
    }

    pub fn key_up(&mut self, revision: u64) -> bool {
        self.key_revision.take() == Some(revision)
    }

    pub fn clear_key(&mut self) {
        self.key_revision = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::StdRng};

    #[test]
    fn expiry_occurs_at_exact_three_second_boundary_only_once() {
        let start = Instant::now();
        let mut clock = SelectionClock::new(Duration::from_secs(DEFAULT_SELECTION_SECONDS), start);
        clock.sync(Some(11), false, start);
        assert_eq!(clock.remaining(), Some(Duration::from_secs(3)));
        assert_eq!(clock.tick(start + Duration::from_millis(2999)), None);
        assert_eq!(clock.remaining(), Some(Duration::from_millis(1)));
        assert_eq!(clock.tick(start + Duration::from_secs(3)), Some(11));
        assert_eq!(clock.tick(start + Duration::from_secs(60)), None);
        clock.sync(Some(11), false, start + Duration::from_secs(61));
        assert_eq!(clock.remaining(), None);
    }

    #[test]
    fn delayed_ticks_do_not_drift_and_stale_ticks_do_not_rewind() {
        let start = Instant::now();
        let mut clock = SelectionClock::new(Duration::from_secs(3), start);
        clock.sync(Some(1), false, start);
        clock.tick(start + Duration::from_millis(1800));
        clock.tick(start + Duration::from_millis(900));
        assert_eq!(clock.remaining(), Some(Duration::from_millis(1200)));
        assert_eq!(clock.tick(start + Duration::from_millis(2999)), None);
        assert_eq!(clock.tick(start + Duration::from_secs(20)), Some(1));
    }

    #[test]
    fn pause_preserves_remaining_time_and_resume_has_no_catchup() {
        let start = Instant::now();
        let mut clock = SelectionClock::new(Duration::from_secs(3), start);
        clock.sync(Some(9), false, start);
        clock.sync(Some(9), true, start + Duration::from_secs(1));
        assert!(!clock.is_ticking());
        assert_eq!(clock.tick(start + Duration::from_secs(60)), None);
        assert_eq!(clock.remaining(), Some(Duration::from_secs(2)));
        clock.sync(Some(9), false, start + Duration::from_secs(60));
        assert_eq!(clock.tick(start + Duration::from_millis(61999)), None);
        assert_eq!(clock.tick(start + Duration::from_secs(62)), Some(9));
    }

    #[test]
    fn pause_at_boundary_defers_expiry_and_manual_transition_cancels_it() {
        let start = Instant::now();
        let mut clock = SelectionClock::new(Duration::from_secs(3), start);
        clock.sync(Some(9), false, start);
        clock.sync(Some(9), true, start + Duration::from_secs(3));
        assert_eq!(clock.remaining(), Some(Duration::ZERO));
        assert_eq!(clock.tick(start + Duration::from_secs(30)), None);
        clock.sync(None, true, start + Duration::from_secs(31));
        assert_eq!(clock.remaining(), None);
        clock.sync(Some(10), true, start + Duration::from_secs(32));
        assert_eq!(clock.remaining(), Some(Duration::from_secs(3)));
        clock.sync(Some(10), false, start + Duration::from_secs(40));
        assert_eq!(clock.tick(start + Duration::from_secs(42)), None);
        assert_eq!(clock.tick(start + Duration::from_secs(43)), Some(10));
    }

    #[test]
    fn manual_mode_and_non_table_phases_never_emit_random_choice() {
        let start = Instant::now();
        let mut manual = SelectionClock::new(Duration::ZERO, start);
        manual.sync(Some(1), false, start);
        assert!(!manual.is_ticking());
        assert_eq!(manual.tick(start + Duration::from_secs(999)), None);
        let mut clock = SelectionClock::new(Duration::from_secs(3), start);
        clock.sync(None, false, start);
        assert_eq!(clock.tick(start + Duration::from_secs(999)), None);
    }

    #[test]
    fn random_is_seedable_and_only_returns_available_choices() {
        let cells = [5, 10, 80];
        let mut a = StdRng::seed_from_u64(42);
        let mut b = StdRng::seed_from_u64(42);
        for _ in 0..50 {
            let chosen = choose_available(&cells, &mut a);
            assert_eq!(chosen, choose_available(&cells, &mut b));
            assert!(cells.contains(&chosen.unwrap()));
        }
        assert_eq!(choose_available::<u32>(&[], &mut a), None);
        assert_eq!(choose_available(&[10], &mut a), Some(10));
    }

    #[test]
    fn rapid_next_and_held_key_cannot_operate_new_revision() {
        let start = Instant::now();
        let mut input = NextInput::default();
        assert!(input.allow(start));
        input.key_down(7);
        input.transitioned(start);
        assert!(!input.allow(start + Duration::from_millis(249)));
        assert!(input.allow(start + Duration::from_millis(250)));
        input.key_down(8); // repeat from the physically held key
        assert!(!input.key_up(8));
        input.key_down(8);
        assert!(input.key_up(8));
        assert!(!input.key_up(8));
        input.key_down(8);
        input.clear_key();
        assert!(!input.key_up(8));
    }
}
