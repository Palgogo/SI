//! Presenter for a Classic text and embedded-image native host.
//! Every command ends at one visible state, not an intermediate engine callback.
pub mod buzzer;
mod images;
pub mod special;
use si_engine::special::Rule;
use special::SpecialSession;

use iced::widget::image::Handle;
use rand::seq::IndexedRandom;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::Package;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Table,
    SpecialSetup,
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
    SetChooser(usize),
    SpecialAdjust(i32),
    SpecialMaximum,
    SpecialMinimum,
    SpecialConfirm,
    SpecialChoose(usize),
    SpecialPass,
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
    SpecialSetup {
        title: &'static str,
        text: String,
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
    chooser: usize,
    special: Option<SpecialSession>,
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
        if players.len() == 1 && package.rounds.iter().flat_map(|r| &r.themes).flat_map(|t| &t.questions).any(|q| matches!(Rule::from_question(q), Ok(Rule::Secret { selection, .. }) if selection != Some(si_engine::special::SelectionMode::Any))) {
            return Err("secret questions excluding the chooser require at least two players".into());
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
            chooser: 0,
            special: None,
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
            Screen::SpecialSetup => {
                let special = self
                    .special
                    .as_ref()
                    .expect("special setup requires a session");
                AudienceContent::SpecialSetup {
                    title: special.title(),
                    text: special.setup_text(&self.players),
                }
            }
            Screen::Question | Screen::Reveal => {
                let id = self
                    .current_id()
                    .expect("visible question has a selected cell");
                let theme = self
                    .special
                    .as_ref()
                    .and_then(SpecialSession::active_theme)
                    .unwrap_or(self.rounds[id.round].themes[id.theme].name.as_str());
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
        if self
            .special
            .as_ref()
            .is_some_and(|special| !special.started())
        {
            return Screen::SpecialSetup;
        }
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
        self.current_items()?
            .iter()
            .find(|item| item.kind == "text")
            .map(|item| item.value.as_str())
    }

    fn question_items(&self) -> Option<&[siq::ContentItem]> {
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
        if !matches!(self.screen(), Screen::Question | Screen::Reveal) {
            return None;
        }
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
        self.special
            .as_ref()
            .map(SpecialSession::display_price)
            .or_else(|| self.engine.current_question().map(|q| q.price))
    }

    pub fn chooser(&self) -> usize {
        self.chooser
    }

    pub fn special_session(&self) -> Option<&SpecialSession> {
        self.special.as_ref()
    }

    pub fn can_judge(&self, player: usize) -> bool {
        self.engine.stage() == Stage::AwaitAnswer
            && player < self.players.len()
            && self
                .special
                .as_ref()
                .is_none_or(|special| special.can_judge(player))
    }

    pub fn question_uses_buzzer(&self) -> bool {
        self.engine.stage() == Stage::AwaitAnswer && self.special.is_none()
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
            (Screen::Table, Command::SetChooser(player)) if player < self.players.len() => {
                self.chooser = player;
                Ok(())
            }
            (Screen::SpecialSetup, Command::Next) => {
                let special = self.special.as_mut().expect("special setup");
                special.start()?;
                if let Some(winner) = special.auction_winner() {
                    self.chooser = winner;
                }
                self.settle()
            }
            (Screen::SpecialSetup, Command::SpecialAdjust(delta)) => self
                .special
                .as_mut()
                .expect("special setup")
                .adjust_stake(delta),
            (Screen::SpecialSetup, Command::SpecialMaximum | Command::SpecialMinimum) => self
                .special
                .as_mut()
                .expect("special setup")
                .set_stake_extreme(command == Command::SpecialMaximum),
            (Screen::SpecialSetup, Command::SpecialChoose(player)) => self
                .special
                .as_mut()
                .expect("special setup")
                .choose_recipient(player),
            (Screen::SpecialSetup, Command::SpecialConfirm) => {
                self.special.as_mut().expect("special setup").commit_stake()
            }
            (Screen::SpecialSetup, Command::SpecialPass) => {
                self.special.as_mut().expect("special setup").pass_stake()
            }
            (Screen::Question, Command::Next) => {
                self.engine.advance()?;
                Ok(())
            }
            (Screen::Question, Command::Judge(player, verdict)) => {
                if !self.can_judge(player) {
                    return Err("cannot judge this player now".into());
                }
                if let Some(special) = &mut self.special {
                    let (positive, negative) = special.scoring(player)?;
                    self.scores
                        .judge_special(&self.engine, player, verdict, positive, negative)?;
                    if verdict == Verdict::Correct && !special.hidden_stakes() {
                        self.chooser = player;
                    }
                    if special.record(player, verdict) {
                        self.engine.advance()?;
                    }
                } else {
                    self.scores.judge(&self.engine, player, verdict)?;
                    if verdict == Verdict::Correct {
                        self.chooser = player;
                    }
                    self.engine.advance()?;
                }
                Ok(())
            }
            (Screen::Reveal, Command::Table | Command::Next) => {
                let id = self.engine.current_id();
                self.engine.advance()?;
                if self.engine.current_id() != id {
                    self.special = None;
                }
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
        let q = self.engine.current_question().expect("selected question");
        self.special = SpecialSession::new(
            Rule::from_question(q)?,
            q,
            self.chooser,
            (0..self.players.len())
                .map(|player| self.scores.score(player).unwrap_or_default())
                .collect(),
            {
                // C# removes the selected cell before choosing round min/max.
                // Exclude invalid/played cells and use the face value as a
                // deterministic fallback if no other valid cells remain.
                let mut prices = self
                    .engine
                    .available()
                    .into_iter()
                    .filter(|remaining| *remaining != id && remaining.round == id.round)
                    .map(|remaining| {
                        self.rounds[remaining.round].themes[remaining.theme].cells
                            [remaining.question]
                            .price
                    })
                    .filter(|&p| p > 0);
                let first = prices.next().unwrap_or(q.price);
                prices.fold((first, first), |(min, max), p| (min.min(p), max.max(p)))
            },
        );
        if self.special.is_some() {
            Ok(())
        } else {
            self.settle()
        }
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
