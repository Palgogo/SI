//! Presenter for a deliberately narrow, text-only native host.
//! Every command ends at one visible state, not an intermediate engine callback.
use rand::seq::IndexedRandom;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::Package;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Table,
    Question,
    Reveal,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Next,
    Choose(QuestionId),
    Table,
    Judge(usize, Verdict),
}

pub struct Cell {
    pub id: QuestionId,
    pub price: i32,
}
pub struct ThemeRow {
    pub name: String,
    pub cells: Vec<Cell>,
}
pub struct BoardRound {
    pub name: String,
    pub themes: Vec<ThemeRow>,
}

pub struct Host {
    pub name: String,
    pub rounds: Vec<BoardRound>,
    engine: Engine,
    scores: ScoreBoard,
    round: usize,
}

impl Host {
    pub fn new(package: Package) -> Result<Self, String> {
        let name = package.name.clone();
        let rounds = package
            .rounds
            .iter()
            .enumerate()
            .map(|(round, r)| BoardRound {
                name: r.name.clone(),
                themes: r
                    .themes
                    .iter()
                    .enumerate()
                    .map(|(theme, t)| ThemeRow {
                        name: t.name.clone(),
                        cells: t
                            .questions
                            .iter()
                            .enumerate()
                            .map(|(question, q)| Cell {
                                id: QuestionId {
                                    round,
                                    theme,
                                    question,
                                },
                                price: q.price,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        let mut host = Self {
            name,
            rounds,
            engine: Engine::new(package)?,
            scores: ScoreBoard::new(2),
            round: 0,
        };
        host.settle()?;
        Ok(host)
    }
    pub fn screen(&self) -> Screen {
        match self.engine.stage() {
            Stage::AwaitChoice => Screen::Table,
            Stage::AwaitAnswer => Screen::Question,
            Stage::CloseQuestion => Screen::Reveal,
            Stage::Finished => Screen::Finished,
            _ => unreachable!("presenter left an internal engine transition visible"),
        }
    }
    pub fn current_id(&self) -> Option<QuestionId> {
        self.engine.current_id()
    }
    pub fn available(&self) -> Vec<QuestionId> {
        self.engine.available()
    }
    pub fn round(&self) -> &BoardRound {
        &self.rounds[self.round]
    }
    pub fn prompt(&self) -> Option<&str> {
        Some(
            &self.engine.current_question()?.parameters[0]
                .content
                .as_ref()?[0]
                .value,
        )
    }
    pub fn price(&self) -> Option<i32> {
        self.engine.current_question().map(|q| q.price)
    }
    pub fn answer(&self) -> Option<&str> {
        if self.screen() != Screen::Reveal {
            return None;
        }
        self.engine
            .current_question()?
            .right
            .first()
            .map(String::as_str)
    }
    pub fn score(&self, player: usize) -> Option<i64> {
        self.scores.score(player)
    }
    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        match (self.screen(), command) {
            (Screen::Table, Command::Choose(id)) => self.choose(id),
            (Screen::Table, Command::Next) => self.random_choice(),
            (Screen::Question, Command::Next) => {
                self.engine.advance()?;
                Ok(())
            }
            (Screen::Question, Command::Judge(player, verdict)) => {
                self.scores.judge(&self.engine, player, verdict)?;
                self.engine.advance()?;
                Ok(())
            }
            (Screen::Reveal, Command::Table | Command::Next) => {
                self.engine.advance()?;
                self.settle()?;
                if command == Command::Next && self.screen() == Screen::Table {
                    self.random_choice()?;
                }
                Ok(())
            }
            _ => Err("command is not available in the current screen".into()),
        }
    }
    fn choose(&mut self, id: QuestionId) -> Result<(), String> {
        self.engine.select(id)?;
        self.settle()
    }
    fn random_choice(&mut self) -> Result<(), String> {
        let id = self
            .engine
            .available()
            .choose(&mut rand::rng())
            .copied()
            .ok_or("no available question")?;
        self.choose(id)
    }
    fn settle(&mut self) -> Result<(), String> {
        // Only a bounded sequence of internal transitions can occur between screens.
        for _ in 0..16 {
            match self.engine.stage() {
                Stage::AwaitChoice
                | Stage::AwaitAnswer
                | Stage::CloseQuestion
                | Stage::Finished => {
                    if let Some(id) = self
                        .engine
                        .current_id()
                        .or_else(|| self.engine.available().first().copied())
                    {
                        self.round = id.round;
                    }
                    return Ok(());
                }
                _ => {
                    self.engine.advance()?;
                }
            }
        }
        Err("internal transition limit exceeded".into())
    }
}
