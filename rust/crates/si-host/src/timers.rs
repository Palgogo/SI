//! Pure countdown state. A time source and the visible game position are supplied
//! by the caller; this module neither advances the engine nor performs I/O.
use si_engine::QuestionId;
use std::time::{Duration, Instant};

pub const ROUND_DURATION: Duration = Duration::from_secs(120 * 60);
pub const ANSWER_DURATION: Duration = Duration::from_secs(30);
const ROUND_EXTENSION: Duration = Duration::from_secs(60);
const ANSWER_EXTENSION: Duration = Duration::from_secs(10);
const MAX_DURATION: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentTiming {
    pub question: QuestionId,
    pub revealed: bool,
    pub batch: usize,
    pub duration: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerContext {
    pub round: Option<usize>,
    /// Some only while a question is visibly accepting an answer.
    pub answering: Option<QuestionId>,
    pub answer_duration: Option<Duration>,
    /// Authored content hold is advisory; it never blocks or triggers NEXT.
    pub content: Option<ContentTiming>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerCommand {
    TogglePause,
    AddRoundTime,
    AddAnswerTime,
}

/// Read-only time values for both native windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerSnapshot {
    pub round: Option<Duration>,
    pub answer: Option<Duration>,
    pub content: Option<Duration>,
    pub paused: bool,
    pub paint_epoch: u64,
}

pub struct GameTimers {
    context: TimerContext,
    round: Option<Duration>,
    answer: Option<Duration>,
    content: Option<Duration>,
    paused: bool,
    last_tick: Instant,
    paint_epoch: u64,
}

impl GameTimers {
    pub fn new(context: TimerContext, now: Instant) -> Self {
        Self {
            context,
            round: context.round.map(|_| ROUND_DURATION),
            answer: context
                .answering
                .map(|_| context.answer_duration.unwrap_or(ANSWER_DURATION)),
            content: context.content.map(|timing| timing.duration),
            paused: false,
            last_tick: now,
            paint_epoch: 0,
        }
    }

    /// Consume real monotonic elapsed time, not one fixed decrement per GUI tick.
    /// Delayed/coalesced GUI events therefore do not accumulate drift.
    pub fn tick(&mut self, now: Instant) {
        self.advance(now);
        self.paint_epoch = self.paint_epoch.wrapping_add(1);
    }

    fn advance(&mut self, now: Instant) {
        let Some(elapsed) = now.checked_duration_since(self.last_tick) else {
            // A stale event must not rewind the anchor or consume time twice.
            return;
        };
        self.last_tick = now;
        if !self.paused {
            if let Some(remaining) = &mut self.round {
                *remaining = remaining.saturating_sub(elapsed);
            }
            if let Some(remaining) = &mut self.answer {
                *remaining = remaining.saturating_sub(elapsed);
            }
            if let Some(remaining) = &mut self.content {
                *remaining = remaining.saturating_sub(elapsed);
            }
        }
    }

    /// Apply a successful visible game transition. Round time survives questions;
    /// each new answer window starts fresh, and a reveal stops its answer clock.
    /// A pause survives changes of question/round until the host resumes.
    pub fn sync(&mut self, context: TimerContext, now: Instant) {
        self.advance(now);
        self.paint_epoch = self.paint_epoch.wrapping_add(1);
        if self.context.round != context.round {
            self.round = context.round.map(|_| ROUND_DURATION);
        }
        if self.context.answering != context.answering {
            self.answer = context
                .answering
                .map(|_| context.answer_duration.unwrap_or(ANSWER_DURATION));
        }
        if self.context.content != context.content {
            self.content = context.content.map(|timing| timing.duration);
        }
        self.context = context;
        if context.round.is_none() && context.answering.is_none() && context.content.is_none() {
            self.paused = false;
        }
    }

    pub fn apply(&mut self, command: TimerCommand, now: Instant) {
        self.advance(now);
        self.paint_epoch = self.paint_epoch.wrapping_add(1);
        match command {
            TimerCommand::TogglePause
                if self.round.is_some() || self.answer.is_some() || self.content.is_some() =>
            {
                self.paused = !self.paused;
            }
            TimerCommand::AddRoundTime => extend(&mut self.round, ROUND_EXTENSION),
            TimerCommand::AddAnswerTime => extend(&mut self.answer, ANSWER_EXTENSION),
            TimerCommand::TogglePause => {}
        }
    }

    pub fn snapshot(&self) -> TimerSnapshot {
        TimerSnapshot {
            round: self.round,
            answer: self.answer,
            content: self.content,
            paused: self.paused,
            paint_epoch: self.paint_epoch,
        }
    }

    /// The UI can unsubscribe its ticker when nothing can be counting down.
    pub fn is_ticking(&self) -> bool {
        !self.paused
            && [self.round, self.answer, self.content]
                .into_iter()
                .flatten()
                .any(|remaining| !remaining.is_zero())
    }
}

fn extend(timer: &mut Option<Duration>, addition: Duration) {
    if let Some(remaining) = timer {
        *remaining = remaining.saturating_add(addition).min(MAX_DURATION);
    }
}

/// Display the final partial second as one, never premature TIME UP.
pub fn visible_seconds(remaining: Duration) -> u64 {
    remaining
        .as_secs()
        .saturating_add(if remaining.subsec_nanos() != 0 { 1 } else { 0 })
}

pub fn countdown_label(remaining: Option<Duration>) -> String {
    match remaining {
        None => "—".into(),
        Some(remaining) if remaining.is_zero() => "TIME UP".into(),
        Some(remaining) => {
            let seconds = visible_seconds(remaining);
            format!("{:02}:{:02}", seconds / 60, seconds % 60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(round: usize, answering: Option<usize>) -> TimerContext {
        TimerContext {
            round: Some(round),
            answering: answering.map(|question| QuestionId {
                round,
                theme: 0,
                question,
            }),
            answer_duration: None,
            content: None,
        }
    }

    #[test]
    fn delayed_ticks_use_elapsed_time_and_never_rewind() {
        let start = Instant::now();
        let mut clocks = GameTimers::new(context(0, Some(0)), start);
        clocks.tick(start + Duration::from_millis(1750));
        clocks.tick(start + Duration::from_millis(1000));
        clocks.tick(start + Duration::from_secs(3));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(27)));
        assert_eq!(
            clocks.snapshot().round,
            Some(ROUND_DURATION - Duration::from_secs(3))
        );
    }

    #[test]
    fn pause_freezes_both_and_resume_does_not_count_paused_interval() {
        let start = Instant::now();
        let mut clocks = GameTimers::new(context(0, Some(0)), start);
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(5));
        assert!(clocks.snapshot().paused);
        assert!(!clocks.is_ticking());
        clocks.tick(start + Duration::from_secs(60));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(25)));
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(60));
        clocks.tick(start + Duration::from_secs(62));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(23)));
        assert_eq!(
            clocks.snapshot().round,
            Some(ROUND_DURATION - Duration::from_secs(7))
        );
    }

    #[test]
    fn final_answer_only_clock_can_pause_and_resume() {
        let start = Instant::now();
        let context = TimerContext {
            round: None,
            answering: context(1, Some(0)).answering,
            answer_duration: None,
            content: None,
        };
        let mut clocks = GameTimers::new(context, start);
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(5));
        assert!(clocks.snapshot().paused);
        assert_eq!(clocks.snapshot().round, None);
        clocks.tick(start + Duration::from_secs(20));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(25)));
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(20));
        clocks.sync(context, start + Duration::from_secs(22));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(23)));
    }

    #[test]
    fn expiry_saturates_and_extension_restarts_without_game_transition() {
        let start = Instant::now();
        let mut clocks = GameTimers::new(context(0, Some(0)), start);
        clocks.tick(start + Duration::from_secs(35));
        assert_eq!(clocks.snapshot().answer, Some(Duration::ZERO));
        assert_eq!(countdown_label(clocks.snapshot().answer), "TIME UP");
        clocks.apply(TimerCommand::AddAnswerTime, start + Duration::from_secs(35));
        clocks.apply(TimerCommand::AddRoundTime, start + Duration::from_secs(35));
        assert_eq!(clocks.snapshot().answer, Some(ANSWER_EXTENSION));
        assert_eq!(
            clocks.snapshot().round,
            Some(ROUND_DURATION - Duration::from_secs(35) + ROUND_EXTENSION)
        );
        assert_eq!(clocks.context, context(0, Some(0)));
    }

    #[test]
    fn each_question_and_round_has_an_independent_lifetime() {
        let start = Instant::now();
        let mut clocks = GameTimers::new(context(0, None), start);
        clocks.sync(context(0, Some(0)), start + Duration::from_secs(15));
        clocks.sync(context(0, None), start + Duration::from_secs(25));
        assert_eq!(clocks.snapshot().answer, None);
        clocks.apply(TimerCommand::AddAnswerTime, start + Duration::from_secs(26));
        assert_eq!(clocks.snapshot().answer, None);
        clocks.sync(context(0, Some(1)), start + Duration::from_secs(30));
        assert_eq!(clocks.snapshot().answer, Some(ANSWER_DURATION));
        assert_eq!(
            clocks.snapshot().round,
            Some(ROUND_DURATION - Duration::from_secs(30))
        );
        clocks.sync(context(1, Some(0)), start + Duration::from_secs(40));
        assert_eq!(clocks.snapshot().round, Some(ROUND_DURATION));
        assert_eq!(clocks.snapshot().answer, Some(ANSWER_DURATION));
        clocks.sync(
            TimerContext {
                round: None,
                answering: None,
                answer_duration: None,
                content: None,
            },
            start + Duration::from_secs(90),
        );
        assert_eq!(clocks.snapshot().round, None);
        assert_eq!(clocks.snapshot().answer, None);
        assert!(!clocks.is_ticking());
    }

    #[test]
    fn adding_time_while_paused_does_not_resume_or_lose_the_extension() {
        let start = Instant::now();
        let mut clocks = GameTimers::new(context(0, Some(0)), start);
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(2));
        clocks.apply(
            TimerCommand::AddAnswerTime,
            start + Duration::from_secs(100),
        );
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(38)));
        clocks.sync(context(0, Some(1)), start + Duration::from_secs(200));
        clocks.tick(start + Duration::from_secs(201));
        assert_eq!(clocks.snapshot().answer, Some(ANSWER_DURATION));
        assert!(clocks.snapshot().paused);
    }

    #[test]
    fn display_ceil_and_extension_cap_are_bounded() {
        assert_eq!(countdown_label(Some(Duration::from_millis(1))), "00:01");
        assert_eq!(countdown_label(Some(ROUND_DURATION)), "120:00");
        assert_eq!(countdown_label(None), "—");
        let mut value = Some(MAX_DURATION - Duration::from_secs(1));
        extend(&mut value, ROUND_EXTENSION);
        assert_eq!(value, Some(MAX_DURATION));
    }
    #[test]
    fn authored_answer_and_content_clocks_are_independent_and_advisory() {
        let start = Instant::now();
        let mut current = context(0, Some(0));
        current.answer_duration = Some(Duration::from_secs(15));
        current.content = Some(ContentTiming {
            question: current.answering.unwrap(),
            revealed: false,
            batch: 1,
            duration: Duration::from_secs(5),
        });
        let mut clocks = GameTimers::new(current, start);
        clocks.tick(start + Duration::from_secs(3));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(12)));
        assert_eq!(clocks.snapshot().content, Some(Duration::from_secs(2)));
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(3));
        clocks.tick(start + Duration::from_secs(30));
        assert_eq!(clocks.snapshot().content, Some(Duration::from_secs(2)));
        clocks.apply(TimerCommand::TogglePause, start + Duration::from_secs(30));
        clocks.tick(start + Duration::from_secs(33));
        assert_eq!(clocks.snapshot().content, Some(Duration::ZERO));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(9)));
        current.content = current
            .content
            .map(|timing| ContentTiming { batch: 2, ..timing });
        clocks.sync(current, start + Duration::from_secs(33));
        assert_eq!(clocks.snapshot().content, Some(Duration::from_secs(5)));
        assert_eq!(clocks.snapshot().answer, Some(Duration::from_secs(9)));
        current.content = None;
        current.answering = None;
        clocks.sync(current, start + Duration::from_secs(34));
        assert_eq!(clocks.snapshot().content, None);
        assert_eq!(clocks.snapshot().answer, None);
    }
}
