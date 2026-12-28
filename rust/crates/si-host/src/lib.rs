//! Presenter for a Classic text and embedded-image native host.
//! Every command ends at one visible state, not an intermediate engine callback.
pub mod buzzer;
mod final_round;
pub use final_round::FinalPlayer;
use final_round::FinalSession;
mod images;
mod point;
pub mod special;
use si_engine::{
    answers::{self, AnswerKind},
    special::Rule,
};
use special::SpecialSession;
pub mod selection;

use iced::widget::image::Handle;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::Package;
use std::{
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Table,
    SpecialSetup,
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
    SetChooser(usize),
    SelectOption(usize),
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

/// Authored screen ordering for bounded simultaneous image groups. Background
/// audio is selected independently, so it never consumes an image grid slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenVisual<'a> {
    Text(&'a str),
    Image(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionState {
    Normal,
    Active,
    Wrong,
    Correct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionCard<'a> {
    pub label: &'a str,
    pub content: ScreenVisual<'a>,
    pub state: OptionState,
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
    ImageGroup {
        theme: &'a str,
        price: i32,
        items: Vec<ScreenVisual<'a>>,
        background_audio: bool,
        revealed: bool,
    },
    ShowmanReplic {
        theme: &'a str,
        price: i32,
        text: &'a str,
        revealed: bool,
    },
    UnsupportedHtml {
        theme: &'a str,
        price: i32,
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
    images: images::ImageStore,
    players: Vec<String>,
    round: usize,
    chooser: usize,
    special: Option<SpecialSession>,
    final_session: Option<FinalSession>,
    selected_option: Option<usize>,
    wrong_options: BTreeSet<usize>,
    point_image: OnceCell<Handle>,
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
        if players.len() == 1 && package.rounds.iter().filter(|r| r.kind != "final").flat_map(|r| &r.themes).flat_map(|t| &t.questions).any(|q| matches!(Rule::from_question(q), Ok(Rule::Secret { selection, .. }) if selection != Some(si_engine::special::SelectionMode::Any))) {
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
            final_session: None,
            selected_option: None,
            wrong_options: BTreeSet::new(),
            point_image: OnceCell::new(),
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
                let theme = self
                    .special
                    .as_ref()
                    .and_then(SpecialSession::active_theme)
                    .unwrap_or(self.rounds[id.round].themes[id.theme].name.as_str());
                let price = self.price().expect("visible question has a price");
                let revealed = self.screen() == Screen::Reveal;
                let implicit_typed_reveal = revealed
                    && self.answer_items().is_none()
                    && matches!(
                        self.answer_kind(),
                        Some(AnswerKind::Select(_) | AnswerKind::Point(_))
                    );
                if let Some(items) = self.display_items(revealed, implicit_typed_reveal) {
                    if items.iter().all(|item| item.placement == "replic") {
                        return AudienceContent::ShowmanReplic {
                            theme,
                            price,
                            text: items[0].value.as_str(),
                            revealed,
                        };
                    }
                    if let Some(visuals) = Self::image_group(items) {
                        return AudienceContent::ImageGroup {
                            theme,
                            price,
                            items: visuals,
                            background_audio: items.iter().any(|item| item.kind == "audio"),
                            revealed,
                        };
                    }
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
                        (_, "html") => AudienceContent::UnsupportedHtml {
                            theme,
                            price,
                            revealed,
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
            Stage::ShowQuestion if self.engine.current_question_batch().is_some() => {
                Screen::Question
            }
            Stage::AwaitAnswer => Screen::Question,
            Stage::CloseQuestion => Screen::Reveal,
            Stage::Finished => Screen::Finished,
            _ => unreachable!("presenter left an internal engine transition visible"),
        }
    }
    /// The final displayed question batch is ready for scoring, timers and
    /// the opt-in player buttons. Earlier batches are preview-only.
    pub fn answering(&self) -> bool {
        self.engine.stage() == Stage::AwaitAnswer
    }

    pub fn batch_position(&self) -> Option<(usize, usize)> {
        self.engine.batch_position()
    }

    pub fn can_return_to_table(&self) -> bool {
        self.screen() == Screen::Reveal && !self.engine.has_more_answer_batches()
    }

    pub fn is_final_round(&self) -> bool {
        self.engine.is_final_round()
    }
    pub fn uses_buttons(&self) -> bool {
        self.question_uses_buzzer()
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
    /// Only the ordinary table's real engine choice phase may auto-select.
    /// A final-theme or special-decision screen is never a random question table.
    pub fn accepts_random_question(&self) -> bool {
        self.engine.stage() == Stage::AwaitChoice
            && self.screen() == Screen::Table
            && self.engine.current_id().is_none()
            && !self.engine.available().is_empty()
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
        self.engine.current_question_batch()
    }

    /// The explicit SIQ answer parameter is private until reveal; only its
    /// current batch, not a future answer slide or clip, is visible.
    fn answer_items(&self) -> Option<&[siq::ContentItem]> {
        if self.screen() != Screen::Reveal {
            return None;
        }
        self.engine.current_answer_batch()
    }

    fn raw_current_items(&self) -> Option<&[siq::ContentItem]> {
        match self.screen() {
            Screen::Question => self.question_items(),
            Screen::Reveal => self.answer_items(),
            _ => None,
        }
    }

    fn display_items(&self, revealed: bool, keep_question: bool) -> Option<&[siq::ContentItem]> {
        let items = if revealed {
            self.answer_items()
                .or_else(|| keep_question.then(|| self.question_items()).flatten())
        } else {
            self.question_items()
        }?;
        if items.iter().all(|item| item.placement == "replic") {
            self.engine
                .previous_static_batch(revealed && self.answer_items().is_some())
                .or(Some(items))
        } else {
            Some(items)
        }
    }

    /// The moderator retains the prior question preview for implicit answer
    /// workflows; the audience receives it only for typed reveals.
    fn current_items(&self) -> Option<&[siq::ContentItem]> {
        if !matches!(self.screen(), Screen::Question | Screen::Reveal) {
            return None;
        }
        self.display_items(self.screen() == Screen::Reveal, true)
    }

    pub fn replic_text(&self) -> Option<&str> {
        self.raw_current_items()?
            .iter()
            .find(|item| item.placement == "replic")
            .map(|item| item.value.as_str())
    }

    /// A replic following a static image/text keeps that content on screen
    /// and adds an explicit showman message. The first replic has its own stage.
    pub fn replic_overlay(&self) -> Option<&str> {
        self.replic_text().filter(|_| {
            self.engine
                .previous_static_batch(self.screen() == Screen::Reveal)
                .is_some()
        })
    }

    pub fn authored_content_duration(&self) -> Option<Duration> {
        self.raw_current_items()?
            .iter()
            .map(|item| item.duration)
            .max()
            .filter(|duration| *duration > 0)
            .map(Duration::from_millis)
    }

    pub fn authored_answer_duration(&self) -> Option<Duration> {
        answers::answer_duration(self.engine.current_question()?)
            .ok()
            .filter(|seconds| *seconds > 0)
            .map(Duration::from_secs)
    }

    fn answer_kind(&self) -> Option<AnswerKind<'_>> {
        answers::kind(self.engine.current_question()?).ok()
    }

    pub fn answer_options(&self) -> Option<Vec<OptionCard<'_>>> {
        let revealed = self.screen() == Screen::Reveal;
        if !(self.answering() || (revealed && self.answer_items().is_none())) {
            return None;
        }
        let AnswerKind::Select(options) = self.answer_kind()? else {
            return None;
        };
        let q = self.engine.current_question()?;
        Some(
            options
                .iter()
                .enumerate()
                .map(|(index, option)| OptionCard {
                    label: option.label,
                    content: match option.content.kind.as_str() {
                        "image" => ScreenVisual::Image(option.content.value.as_str()),
                        _ => ScreenVisual::Text(option.content.value.as_str()),
                    },
                    state: if revealed && q.right.iter().any(|right| right == option.label) {
                        OptionState::Correct
                    } else if self.wrong_options.contains(&index) {
                        OptionState::Wrong
                    } else if self.selected_option == Some(index) {
                        OptionState::Active
                    } else {
                        OptionState::Normal
                    },
                })
                .collect(),
        )
    }

    /// Public host selection is deliberately disabled in hidden-stake/final
    /// answers; the moderator collects those answers privately.
    pub fn can_select_option(&self) -> bool {
        self.answering()
            && !self.question_contains_html()
            && !self.is_final_round()
            && self
                .special
                .as_ref()
                .is_none_or(|session| !session.hidden_stakes())
            && matches!(self.answer_kind(), Some(AnswerKind::Select(_)))
    }

    fn select_option(&mut self, index: usize) -> Result<(), String> {
        if !self.can_select_option() {
            return Err("select options are not publicly answerable now".into());
        }
        if self
            .answer_options()
            .is_none_or(|options| index >= options.len())
            || self.wrong_options.contains(&index)
        {
            return Err("option is unavailable".into());
        }
        self.selected_option = (self.selected_option != Some(index)).then_some(index);
        Ok(())
    }

    fn record_option_verdict(&mut self, verdict: Verdict) {
        if verdict == Verdict::Incorrect
            && let Some(index) = self.selected_option.take()
        {
            self.wrong_options.insert(index);
        }
    }

    fn clear_answer_selection(&mut self) {
        self.selected_option = None;
        self.wrong_options.clear();
        self.point_image = OnceCell::new();
    }

    pub fn is_point_question(&self) -> bool {
        matches!(self.answer_kind(), Some(AnswerKind::Point(_)))
    }

    /// Public audience projection of the marked image is available only
    /// after an implicit point reveal.
    pub fn point_reveal_image(&self) -> Option<&Handle> {
        if self.screen() != Screen::Reveal || self.answer_items().is_some() {
            return None;
        }
        self.moderator_point_target()
    }

    /// Private moderator preview. The public board uses current_image() for
    /// the unmarked image throughout the question, and point_reveal_image()
    /// only after the moderator's explicit reveal.
    pub fn moderator_point_target(&self) -> Option<&Handle> {
        if !(self.answering() || (self.screen() == Screen::Reveal && self.answer_items().is_none()))
        {
            return None;
        }
        let AnswerKind::Point(target) = self.answer_kind()? else {
            return None;
        };
        if self.point_image.get().is_none() {
            let marked = point::marked(self.current_image()?, target)?;
            let _ = self.point_image.set(marked);
        }
        self.point_image.get()
    }

    fn asset_item(items: &[siq::ContentItem]) -> Option<&siq::ContentItem> {
        items
            .iter()
            .find(|item| item.is_ref && matches!(item.kind.as_str(), "image" | "audio" | "video"))
    }

    fn image_group(items: &[siq::ContentItem]) -> Option<Vec<ScreenVisual<'_>>> {
        let images = items.iter().filter(|item| item.kind == "image").count();
        let audio = items.iter().any(|item| item.kind == "audio");
        // Preserve the established single image and caption+image projections.
        if images < 2 && !(images == 1 && audio) {
            return None;
        }
        Some(
            items
                .iter()
                .filter_map(|item| match item.kind.as_str() {
                    "text" => Some(ScreenVisual::Text(item.value.as_str())),
                    "image" => Some(ScreenVisual::Image(item.value.as_str())),
                    _ => None,
                })
                .collect(),
        )
    }

    /// The moderator's current visible image group, independently of audio.
    /// On implicit answer reveal the question image preview may remain only
    /// on the host; media_ref() still never carries its old question audio.
    pub fn current_image_group(&self) -> Option<Vec<ScreenVisual<'_>>> {
        Self::image_group(self.current_items()?)
    }

    pub fn image_handle(&self, reference: &str) -> Option<&Handle> {
        self.images.get(reference)
    }

    /// Release decoded pixels of pictures that are no longer on screen.
    pub fn release_images(&mut self) {
        let mut keep: Vec<String> = Vec::new();
        if let Some(reference) = self.image_ref() {
            keep.push(reference.to_owned());
        }
        if let Some(group) = self.current_image_group() {
            for item in group {
                if let ScreenVisual::Image(reference) = item {
                    keep.push(reference.to_owned());
                }
            }
        }
        if let Some(options) = self.answer_options() {
            for option in options {
                if let ScreenVisual::Image(reference) = option.content {
                    keep.push(reference.to_owned());
                }
            }
        }
        let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
        self.images.retain_decoded(&keep);
    }

    pub fn decoded_images(&self) -> usize {
        self.images.decoded_count()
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
        self.current_items()?
            .iter()
            .find(|item| item.kind == "image" && item.is_ref)
            .map(|item| item.value.as_str())
    }

    /// Active clip only. A question clip must stop on reveal, including when
    /// there is no explicit answer media. The next clip gets a fresh revision.
    pub fn media_ref(&self) -> Option<(&str, &str)> {
        let items = match self.screen() {
            Screen::Question => self.question_items()?,
            Screen::Reveal => self.answer_items()?,
            _ => return None,
        };
        let item = items
            .iter()
            .find(|item| item.is_ref && matches!(item.kind.as_str(), "audio" | "video"))?;
        Some((item.kind.as_str(), item.value.as_str()))
    }

    /// Both native windows use one predecoded handle for the current image;
    /// no filename or network URL is ever given to the renderer.
    pub fn current_image(&self) -> Option<&Handle> {
        self.images.get(self.image_ref()?)
    }

    pub fn price(&self) -> Option<i32> {
        if self.is_final_round() {
            return self.engine.current_question().map(|_| 0);
        }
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

    /// A question containing HTML cannot be graded by a preview that
    /// deliberately does not render active content. NEXT is still available.
    pub fn question_contains_html(&self) -> bool {
        self.engine.question_contains_html()
    }

    pub fn current_html_placeholder(&self) -> bool {
        self.raw_current_items()
            .is_some_and(|items| items.iter().any(|item| item.kind == "html"))
    }

    pub fn can_judge(&self, player: usize) -> bool {
        !self.question_contains_html()
            && self.engine.stage() == Stage::AwaitAnswer
            && !self.is_final_round()
            && player < self.players.len()
            && self
                .special
                .as_ref()
                .is_none_or(|special| special.can_judge(player))
    }

    pub fn question_uses_buzzer(&self) -> bool {
        !self.question_contains_html()
            && self.engine.stage() == Stage::AwaitAnswer
            && !self.is_final_round()
            && self.special.is_none()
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
            (Screen::FinalThemes, Command::DeleteFinalTheme(theme)) => {
                self.delete_final_theme(theme)
            }
            (Screen::FinalThemes, Command::Next) => {
                let theme = selection::choose_available(&self.available(), &mut rand::rng())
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
            (Screen::Question, Command::FinalJudge(player, verdict))
                if self.is_final_round() && self.answering() && !self.question_contains_html() =>
            {
                self.final_session
                    .as_mut()
                    .expect("final session")
                    .judge(player, verdict)
            }
            (Screen::Question, Command::Next)
                if self.is_final_round() && self.answering() && self.question_contains_html() =>
            {
                // Inert HTML is not an answerable question; no wager settles.
                self.engine.advance()?;
                self.settle()
            }
            (Screen::Question, Command::Next) if self.is_final_round() && self.answering() => {
                self.final_session
                    .as_ref()
                    .expect("final session")
                    .settle(&mut self.scores, &self.engine)?;
                self.engine.advance()?;
                self.settle()
            }
            (Screen::Question, Command::Next) => {
                self.engine.advance()?;
                self.settle()
            }
            (Screen::Question, Command::SelectOption(index)) => self.select_option(index),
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
                    let complete = special.record(player, verdict);
                    self.record_option_verdict(verdict);
                    if complete {
                        self.engine.advance()?;
                    }
                } else {
                    self.scores.judge(&self.engine, player, verdict)?;
                    if verdict == Verdict::Correct {
                        self.chooser = player;
                    }
                    self.record_option_verdict(verdict);
                    self.engine.advance()?;
                }
                self.settle()
            }
            (Screen::Reveal, Command::Table) if !self.can_return_to_table() => {
                Err("advance through the answer content before returning to the table".into())
            }
            (Screen::Reveal, Command::Table | Command::Next) => {
                let id = self.engine.current_id();
                self.engine.advance()?;
                if self.engine.current_id() != id {
                    self.special = None;
                    self.clear_answer_selection();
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
    fn delete_final_theme(&mut self, theme: usize) -> Result<(), String> {
        self.engine.delete_theme(theme)?;
        self.settle()
    }
    fn choose(&mut self, id: QuestionId) -> Result<(), String> {
        self.engine.select(id)?;
        self.clear_answer_selection();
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
        let id = selection::choose_available(&self.engine.available(), &mut rand::rng())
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
                stage
                    if matches!(
                        stage,
                        Stage::AwaitChoice
                            | Stage::AwaitThemeDelete
                            | Stage::AwaitAnswer
                            | Stage::CloseQuestion
                            | Stage::Finished
                    ) || (stage == Stage::ShowQuestion
                        && self.engine.current_question_batch().is_some()) =>
                {
                    if stage != Stage::Finished {
                        self.round = self.engine.round_index();
                    }
                    if !self.is_final_round() {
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
