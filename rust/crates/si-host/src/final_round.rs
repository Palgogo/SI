//! Moderator-operated Classic final. This stores only host-private wagers
//! and judgments; the audience projection never receives either before reveal.
use si_engine::{Engine, ScoreBoard, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinalPlayer {
    pub maximum: i64,
    pub wager: i64,
    pub verdict: Option<Verdict>,
}

pub(crate) struct FinalSession {
    players: Vec<Option<FinalPlayer>>,
    locked: bool,
}

impl FinalSession {
    pub(crate) fn new(scores: &ScoreBoard, count: usize) -> Self {
        let players = (0..count)
            .map(|index| {
                scores
                    .score(index)
                    .filter(|score| *score > 0)
                    .map(|score| FinalPlayer {
                        maximum: score,
                        wager: 0,
                        verdict: None,
                    })
            })
            .collect();
        Self {
            players,
            locked: false,
        }
    }

    pub(crate) fn player(&self, player: usize) -> Option<FinalPlayer> {
        self.players.get(player).copied().flatten()
    }

    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    pub(crate) fn set_wager(&mut self, player: usize, wager: i64) -> Result<(), String> {
        if self.locked {
            return Err("final wagers are locked".into());
        }
        let slot = self
            .players
            .get_mut(player)
            .and_then(Option::as_mut)
            .ok_or("player is not eligible for the final")?;
        if !(0..=slot.maximum).contains(&wager) {
            return Err(format!("wager must be between 0 and {}", slot.maximum));
        }
        slot.wager = wager;
        Ok(())
    }

    pub(crate) fn lock(&mut self) {
        self.locked = true;
    }

    pub(crate) fn judge(&mut self, player: usize, verdict: Verdict) -> Result<(), String> {
        if !self.locked {
            return Err("lock final wagers first".into());
        }
        let slot = self
            .players
            .get_mut(player)
            .and_then(Option::as_mut)
            .ok_or("player is not eligible for the final")?;
        // A moderator may correct a recorded verdict until public reveal.
        slot.verdict = Some(verdict);
        Ok(())
    }

    pub(crate) fn ready(&self) -> bool {
        self.locked
            && self
                .players
                .iter()
                .flatten()
                .all(|player| player.verdict.is_some())
    }

    pub(crate) fn settle(&self, scores: &mut ScoreBoard, engine: &Engine) -> Result<(), String> {
        if !self.ready() {
            return Err("record a verdict for each eligible final player before revealing".into());
        }
        let wagers: Vec<_> = self
            .players
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let player = slot.as_ref()?;
                Some((
                    index,
                    player.wager,
                    player.verdict.expect("checked all verdicts"),
                ))
            })
            .collect();
        scores.settle_final(engine, &wagers)
    }
}
