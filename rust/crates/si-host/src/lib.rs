//! Presenter for a Classic text and embedded-image native host.
//! Every command ends at one visible state, not an intermediate engine callback.
pub mod buzzer;
mod final_round;
pub use final_round::FinalPlayer;
use final_round::FinalSession;
mod images;

use iced::widget::image::Handle;
use rand::seq::IndexedRandom;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::Package;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Table,
    FinalThemes,
    FinalWagers,
    Question,
    Reveal,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Next,
    Choose(QuestionId),
    DeleteFinalTheme(usize),
    FinalWager(usize, i64),
    FinalJudge(usize, Verdict),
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
    FinalThemes {
        round: &'a BoardRound,
        remaining: Vec<QuestionId>,
    },
    FinalWagers {
        theme: &'a str,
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
    CaptionImage {
        theme: &'a str,
        price: i32,
        caption: &'a str,
        reference: &'a str,
        caption_first: bool,
        revealed: bool,
    },
    CaptionMedia {
        theme: &'a str,
        price: i32,
        caption: &'a str,
        kind: &'a str,
        caption_first: bool,
        revealed: bool,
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
    final_session: Option<FinalSession>,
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
            final_session: None,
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
            Screen::FinalThemes => AudienceContent::FinalThemes {
                round: self.round(),
                remaining: self.available(),
            },
            Screen::FinalWagers => AudienceContent::FinalWagers {
                theme: &self.round().themes[self.current_id().expect("final selected").theme].name,
            },
            Screen::Question | Screen::Reveal => {
                let id = self
                    .current_id()
                    .expect("visible question has a selected cell");
                let theme = self.rounds[id.round].themes[id.theme].name.as_str();
                let price = self.price().expect("visible question has a price");
                let revealed = self.screen() == Screen::Reveal;
                if let Some(items) = if revealed {
                    self.answer_items()
                } else {
                    self.question_items()
                } {
                    if let Some((caption, caption_first)) = Self::batch_caption(items) {
                        let asset = Self::asset_item(items).expect("validated caption asset");
                        if asset.kind == "image" {
                            return AudienceContent::CaptionImage {
                                theme,
                                price,
                                caption,
                                reference: asset.value.as_str(),
                                caption_first,
                                revealed,
                            };
                        }
                        return AudienceContent::CaptionMedia {
                            theme,
                            price,
                            caption,
                            kind: asset.kind.as_str(),
                            caption_first,
                            revealed,
                        };
                    }
                    let item = &items[0];
                    match (revealed, item.kind.as_str()) {
                        (true, "image") => AudienceContent::ImageAnswer {
                            theme,
                            price,
                            reference: item.value.as_str(),
                        },
                        (true, "audio" | "video") => AudienceContent::MediaAnswer {
                            theme,
                            price,
                            kind: item.kind.as_str(),
                        },
                        (true, _) => AudienceContent::Answer {
                            theme,
                            price,
                            text: item.value.as_str(),
                        },
                        (false, "image") => AudienceContent::ImageQuestion {
                            theme,
                            price,
                            reference: item.value.as_str(),
                        },
                        (false, "audio" | "video") => AudienceContent::MediaQuestion {
                            theme,
                            price,
                            kind: item.kind.as_str(),
                        },
                        (false, _) => AudienceContent::Question {
                            theme,
                            price,
                            text: item.value.as_str(),
                        },
                    }
                } else {
                    AudienceContent::Answer {
                        theme,
                        price,
                        text: self.answer().expect("validated implicit answer"),
                    }
                }
            }
            Screen::Finished => AudienceContent::Finished,
        }
    }

    pub fn screen(&self) -> Screen {
        match self.engine.stage() {
            Stage::AwaitChoice => Screen::Table,
            Stage::AwaitThemeDelete => Screen::FinalThemes,
            Stage::ShowQuestion
                if self.is_final_round()
                    && self
                        .final_session
                        .as_ref()
                        .is_some_and(|session| !session.locked()) =>
            {
                Screen::FinalWagers
            }
            Stage::AwaitAnswer => Screen::Question,
            Stage::CloseQuestion => Screen::Reveal,
            Stage::Finished => Screen::Finished,
            _ => unreachable!("presenter left an internal engine transition visible"),
        }
    }
    pub fn is_final_round(&self) -> bool {
        self.engine.is_final_round()
    }
    pub fn uses_buttons(&self) -> bool {
        self.screen() == Screen::Question && !self.is_final_round()
    }
    /// Host-only information; not included in the audience projection.
    pub fn final_player(&self, player: usize) -> Option<FinalPlayer> {
        self.final_session.as_ref()?.player(player)
    }
    pub fn final_ready(&self) -> bool {
        self.final_session.as_ref().is_some_and(FinalSession::ready)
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
        self.current_items()?
            .iter()
            .find(|item| item.kind == "text")
            .map(|item| item.value.as_str())
    }

    fn question_items(&self) -> Option<&[siq::ContentItem]> {
        if !matches!(self.screen(), Screen::Question | Screen::Reveal) {
            return None;
        }
        self.engine.current_question()?.content("question")
    }

    /// The explicit SIQ answer parameter is private until reveal.
    fn answer_items(&self) -> Option<&[siq::ContentItem]> {
        if self.screen() != Screen::Reveal {
            return None;
        }
        self.engine.current_question()?.content("answer")
    }

    /// Preserve the prior question preview for implicit text-answer workflows.
    fn current_items(&self) -> Option<&[siq::ContentItem]> {
        self.answer_items().or_else(|| self.question_items())
    }

    fn asset_item(items: &[siq::ContentItem]) -> Option<&siq::ContentItem> {
        items
            .iter()
            .find(|item| item.is_ref && matches!(item.kind.as_str(), "image" | "audio" | "video"))
    }

    fn batch_caption(items: &[siq::ContentItem]) -> Option<(&str, bool)> {
        if items.len() != 2 {
            return None;
        }
        let (index, item) = items
            .iter()
            .enumerate()
            .find(|(_, item)| item.kind == "text")?;
        Some((item.value.as_str(), index == 0))
    }

    /// Caption and its order in the visible/preview batch. Never returns an
    /// unrevealed explicit answer.
    pub fn caption(&self) -> Option<(&str, bool)> {
        Self::batch_caption(self.current_items()?)
    }

    pub fn image_ref(&self) -> Option<&str> {
        let item = Self::asset_item(self.current_items()?)?;
        (item.kind == "image").then_some(item.value.as_str())
    }

    /// Active clip only. A question clip must stop on reveal, including when
    /// there is no explicit answer media. The next clip gets a fresh revision.
    pub fn media_ref(&self) -> Option<(&str, &str)> {
        let items = match self.screen() {
            Screen::Question => self.question_items()?,
            Screen::Reveal => self.answer_items()?,
            _ => return None,
        };
        let item = Self::asset_item(items)?;
        matches!(item.kind.as_str(), "audio" | "video")
            .then_some((item.kind.as_str(), item.value.as_str()))
    }

    /// Both native windows use one predecoded handle for the current image;
    /// no filename or network URL is ever given to the renderer.
    pub fn current_image(&self) -> Option<&Handle> {
        self.images.get(self.image_ref()?)
    }

    pub fn price(&self) -> Option<i32> {
        self.engine
            .current_question()
            .map(|q| if self.is_final_round() { 0 } else { q.price })
    }
    /// The moderator's canonical grading answer. This is separate from the
    /// audience projection and from the explicit answer content/clip, which
    /// remain phase-gated by `answer()` and `answer_items()`.
    pub fn expected_answer(&self) -> Option<&str> {
        if !matches!(self.screen(), Screen::Question | Screen::Reveal) {
            return None;
        }
        self.engine
            .current_question()?
            .right
            .first()
            .map(String::as_str)
    }
    /// Audience-visible implicit answer; do not expose it before reveal.
    pub fn answer(&self) -> Option<&str> {
        if self.screen() != Screen::Reveal {
            return None;
        }
        self.expected_answer()
    }
    pub fn score(&self, player: usize) -> Option<i64> {
        self.scores.score(player)
    }
    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        match (self.screen(), command) {
            (Screen::Table, Command::Choose(id)) => self.choose(id),
            (Screen::Table, Command::Next) => self.random_choice(),
            (Screen::FinalThemes, Command::DeleteFinalTheme(theme)) => {
                self.delete_final_theme(theme)
            }
            (Screen::FinalThemes, Command::Next) => {
                let theme = self
                    .available()
                    .choose(&mut rand::rng())
                    .ok_or("no final themes")?
                    .theme;
                self.delete_final_theme(theme)
            }
            (Screen::FinalWagers, Command::FinalWager(player, wager)) => self
                .final_session
                .as_mut()
                .expect("final session")
                .set_wager(player, wager),
            (Screen::FinalWagers, Command::Next) => {
                self.final_session.as_mut().expect("final session").lock();
                self.settle()
            }
            (Screen::Question, Command::FinalJudge(player, verdict)) if self.is_final_round() => {
                self.final_session
                    .as_mut()
                    .expect("final session")
                    .judge(player, verdict)
            }
            (Screen::Question, Command::Next) if self.is_final_round() => {
                self.final_session
                    .as_ref()
                    .expect("final session")
                    .settle(&mut self.scores, &self.engine)?;
                self.engine.advance()?;
                Ok(())
            }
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
    fn delete_final_theme(&mut self, theme: usize) -> Result<(), String> {
        self.engine.delete_theme(theme)?;
        self.settle()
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
                Stage::ShowQuestion
                    if self.is_final_round()
                        && self
                            .final_session
                            .as_ref()
                            .is_none_or(|session| !session.locked()) =>
                {
                    if self.final_session.is_none() {
                        self.final_session =
                            Some(FinalSession::new(&self.scores, self.players.len()));
                    }
                    self.round = self.engine.round_index();
                    return Ok(());
                }
                Stage::AwaitChoice
                | Stage::AwaitThemeDelete
                | Stage::AwaitAnswer
                | Stage::CloseQuestion
                | Stage::Finished => {
                    if self.engine.stage() != Stage::Finished {
                        self.round = self.engine.round_index();
                    }
                    if !self.engine.is_final_round() {
                        self.final_session = None;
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
