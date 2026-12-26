//! Presenter for a Classic text and embedded-image native host.
//! Every command ends at one visible state, not an intermediate engine callback.
pub mod buzzer;
mod images;

use iced::widget::image::Handle;
use rand::seq::IndexedRandom;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::Package;
use std::collections::HashMap;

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

#[derive(Debug, PartialEq, Eq)]
pub struct Cell {
    pub id: QuestionId,
    pub price: i32,
}
#[derive(Debug, PartialEq, Eq)]
pub struct ThemeRow {
    pub name: String,
    pub cells: Vec<Cell>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct BoardRound {
    pub name: String,
    pub themes: Vec<ThemeRow>,
}

/// Deliberately read-only player projection; never carries unrevealed answers.
#[derive(Debug, PartialEq, Eq)]
pub enum AudienceContent<'a> {
    Table {
        round: &'a BoardRound,
        available: Vec<QuestionId>,
    },
    Question {
        theme: &'a str,
        price: i32,
        text: &'a str,
    },
    ImageQuestion {
        theme: &'a str,
        price: i32,
        reference: &'a str,
    },
    MediaQuestion {
        theme: &'a str,
        price: i32,
        kind: &'a str,
    },
    ImageAnswer {
        theme: &'a str,
        price: i32,
        reference: &'a str,
    },
    MediaAnswer {
        theme: &'a str,
        price: i32,
        kind: &'a str,
    },
    Answer {
        theme: &'a str,
        price: i32,
        text: &'a str,
    },
    Finished,
}

pub struct Host {
    pub name: String,
    pub rounds: Vec<BoardRound>,
    engine: Engine,
    scores: ScoreBoard,
    images: HashMap<String, Handle>,
    players: Vec<String>,
    round: usize,
}

impl Host {
    pub fn new(package: Package) -> Result<Self, String> {
        Self::with_players(package, vec!["Player 1".into(), "Player 2".into()])
    }

    pub fn with_players(package: Package, players: Vec<String>) -> Result<Self, String> {
        Self::with_image_assets(package, players, HashMap::new())
    }

    /// The caller loads actual ZIP assets separately from metadata. Decode
    /// only referenced images, upfront, before any question can be played.
    pub fn with_image_assets(
        package: Package,
        players: Vec<String>,
        assets: HashMap<String, Vec<u8>>,
    ) -> Result<Self, String> {
        if players.is_empty()
            || players.len() > 10
            || players
                .iter()
                .any(|name| name.trim().is_empty() || name.chars().count() > 40)
        {
            return Err("provide 1–10 non-empty player names (up to 40 characters)".into());
        }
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
        let refs: Vec<String> = package
            .image_refs()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let engine = Engine::new(package)?;
        let images = images::decode_referenced(refs, assets)?;
        let mut host = Self {
            name,
            rounds,
            engine,
            images,
            scores: ScoreBoard::new(players.len()),
            players,
            round: 0,
        };
        host.settle()?;
        Ok(host)
    }
    pub fn players(&self) -> &[String] {
        &self.players
    }

    pub fn audience(&self) -> AudienceContent<'_> {
        match self.screen() {
            Screen::Table => AudienceContent::Table {
                round: self.round(),
                available: self.available(),
            },
            Screen::Question | Screen::Reveal => {
                let id = self
                    .current_id()
                    .expect("visible question has a selected cell");
                let theme = self.rounds[id.round].themes[id.theme].name.as_str();
                let price = self.price().expect("visible question has a price");
                if self.screen() == Screen::Reveal {
                    match self.answer_item() {
                        Some(item) if item.kind == "image" => AudienceContent::ImageAnswer {
                            theme,
                            price,
                            reference: item.value.as_str(),
                        },
                        Some(item) if matches!(item.kind.as_str(), "audio" | "video") => {
                            AudienceContent::MediaAnswer {
                                theme,
                                price,
                                kind: item.kind.as_str(),
                            }
                        }
                        Some(item) => AudienceContent::Answer {
                            theme,
                            price,
                            text: item.value.as_str(),
                        },
                        None => AudienceContent::Answer {
                            theme,
                            price,
                            text: self.answer().expect("validated answer"),
                        },
                    }
                } else if let Some(reference) = self.image_ref() {
                    AudienceContent::ImageQuestion {
                        theme,
                        price,
                        reference,
                    }
                } else if let Some((kind, _)) = self.media_ref() {
                    AudienceContent::MediaQuestion { theme, price, kind }
                } else {
                    AudienceContent::Question {
                        theme,
                        price,
                        text: self.prompt().expect("validated text question"),
                    }
                }
            }
            Screen::Finished => AudienceContent::Finished,
        }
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
        let item = self.current_item()?;
        (item.kind == "text").then_some(item.value.as_str())
    }

    fn question_item(&self) -> Option<&siq::ContentItem> {
        self.engine.current_question()?.content("question")?.first()
    }

    /// The explicit SIQ answer parameter is private until reveal.
    fn answer_item(&self) -> Option<&siq::ContentItem> {
        if self.screen() != Screen::Reveal {
            return None;
        }
        self.engine.current_question()?.content("answer")?.first()
    }

    /// Preview an explicit answer if revealed; otherwise preserve the previous
    /// question preview for compatibility with text-answer host workflows.
    fn current_item(&self) -> Option<&siq::ContentItem> {
        self.answer_item().or_else(|| self.question_item())
    }

    pub fn image_ref(&self) -> Option<&str> {
        let item = self.current_item()?;
        (item.kind == "image").then_some(item.value.as_str())
    }

    /// Active clip only. A question clip must stop on reveal, including when
    /// there is no explicit answer media. The next clip gets a fresh revision.
    pub fn media_ref(&self) -> Option<(&str, &str)> {
        let item = match self.screen() {
            Screen::Question => self.question_item()?,
            Screen::Reveal => self.answer_item()?,
            _ => return None,
        };
        (item.is_ref && matches!(item.kind.as_str(), "audio" | "video"))
            .then_some((item.kind.as_str(), item.value.as_str()))
    }

    /// Both native windows use one predecoded handle for the current image;
    /// no filename or network URL is ever given to the renderer.
    pub fn current_image(&self) -> Option<&Handle> {
        self.images.get(self.image_ref()?)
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
