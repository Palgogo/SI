//! Pure state machine for the minimal Classic text and internal-image gameplay slice.
use serde_json::{Value, json};
use siq::{Package, Question};
use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
};
pub mod answers;
pub mod special;
use special::Rule;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Begin,
    GameThemes,
    Round,
    RoundThemes,
    Table,
    AwaitChoice,
    AskThemeDelete,
    AwaitThemeDelete,
    FinalThemeSelected,
    QuestionType,
    ShowQuestion,
    AskAnswer,
    AwaitAnswer,
    CloseQuestion,
    RoundEnd,
    EndGame,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuestionId {
    pub round: usize,
    pub theme: usize,
    pub question: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Correct,
    Incorrect,
}

/// Portable state machine. An input is either one advance or an explicit selection.
/// Events describe output for a desktop/web presenter; no real clock or I/O is used.
pub struct Engine {
    package: Package,
    stage: Stage,
    round: usize,
    remaining: BTreeSet<QuestionId>,
    selected: Option<QuestionId>,
    question_batch: Option<Range<usize>>,
    answer_batch: Option<Range<usize>>,
}

impl Engine {
    pub fn new(package: Package) -> Result<Self, String> {
        if package.rounds.is_empty() {
            return Err("engine needs at least one round".into());
        }
        for (round_index, round) in package.rounds.iter().enumerate() {
            if !matches!(round.kind.as_str(), "standart" | "final") {
                return Err(format!(
                    "round type {} not supported by this Classic slice",
                    round.kind
                ));
            }
            if round.themes.iter().all(|theme| theme.questions.is_empty()) {
                return Err("empty round is not supported yet".into());
            }
            let final_round = round.kind == "final";
            if final_round && round_index + 1 != package.rounds.len() {
                return Err("a Classic final must be the last round".into());
            }
            if final_round && !round.themes.iter().any(playable_final_theme) {
                return Err("final requires at least one named theme with a question".into());
            }
            // C# RemoveOtherThemesStrategy filters unnamed or empty themes
            // before elimination. Keep original IDs for the eventual question.
            for question in round
                .themes
                .iter()
                .filter(|theme| !final_round || playable_final_theme(theme))
                .flat_map(|theme| {
                    theme
                        .questions
                        .iter()
                        .take(if final_round { 1 } else { usize::MAX })
                })
            {
                validate_question(question, &package.media, final_round)?;
            }
        }
        Ok(Self {
            package,
            stage: Stage::Begin,
            round: 0,
            remaining: BTreeSet::new(),
            selected: None,
            question_batch: None,
            answer_batch: None,
        })
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn current_id(&self) -> Option<QuestionId> {
        self.selected
    }

    pub fn round_index(&self) -> usize {
        self.round
    }

    pub fn is_final_round(&self) -> bool {
        self.package
            .rounds
            .get(self.round)
            .is_some_and(|round| round.kind == "final")
    }

    /// The presenter can read the remaining table without changing it.
    pub fn available(&self) -> Vec<QuestionId> {
        self.remaining.iter().copied().collect()
    }

    pub fn current_question(&self) -> Option<&Question> {
        let id = self.selected?;
        Some(&self.package.rounds[id.round].themes[id.theme].questions[id.question])
    }

    /// Native preview has no active HTML renderer; these questions may be
    /// advanced or skipped but never scored by the native ScoreBoard.
    pub fn question_contains_html(&self) -> bool {
        self.current_question()
            .and_then(|q| q.content("question"))
            .is_some_and(|items| items.iter().any(|item| item.kind == "html"))
    }

    /// The batch actually emitted by the engine (never upcoming content).
    /// The final question batch stays available for the host's implicit answer
    /// preview; answer media is separately phase-gated.
    pub fn current_question_batch(&self) -> Option<&[siq::ContentItem]> {
        self.current_question()?
            .content("question")?
            .get(self.question_batch.clone()?)
    }

    pub fn current_answer_batch(&self) -> Option<&[siq::ContentItem]> {
        if self.stage != Stage::CloseQuestion {
            return None;
        }
        self.current_question()?
            .content("answer")?
            .get(self.answer_batch.clone()?)
    }

    /// Last already-shown static screen batch before the active standalone
    /// showman replic. Never replay a previous audio or video.
    pub fn previous_static_batch(&self, answer: bool) -> Option<&[siq::ContentItem]> {
        let q = self.current_question()?;
        let (items, active) = if answer {
            (q.content("answer")?, self.answer_batch.as_ref()?)
        } else {
            (q.content("question")?, self.question_batch.as_ref()?)
        };
        let mut start = 0;
        let mut previous = None;
        while start < active.start {
            let range = batch_range(items, start);
            start = range.end;
            let batch = items.get(range)?;
            if batch.iter().all(|item| {
                item.placement == "screen" && matches!(item.kind.as_str(), "text" | "image")
            }) {
                previous = Some(batch);
            } else if batch
                .iter()
                .any(|item| item.kind != "text" || item.placement != "replic")
            {
                previous = None;
            }
        }
        previous
    }

    pub fn has_more_answer_batches(&self) -> bool {
        self.stage == Stage::CloseQuestion
            && self.answer_batch.as_ref().is_some_and(|range| {
                self.current_question()
                    .and_then(|q| q.content("answer"))
                    .is_some_and(|items| range.end < items.len())
            })
    }

    /// One-based visible batch number and total for the current phase,
    /// counting actual WaitForFinish boundaries, including a trailing run.
    pub fn batch_position(&self) -> Option<(usize, usize)> {
        let q = self.current_question()?;
        let (items, range) = match self.stage {
            Stage::ShowQuestion | Stage::AskAnswer | Stage::AwaitAnswer => {
                (q.content("question")?, self.question_batch.as_ref()?)
            }
            Stage::CloseQuestion => (q.content("answer")?, self.answer_batch.as_ref()?),
            _ => return None,
        };
        let count = |slice: &[siq::ContentItem]| {
            slice.iter().filter(|item| item.wait_for_finish).count()
                + usize::from(slice.last().is_some_and(|item| !item.wait_for_finish))
        };
        Some((count(&items[..range.end]), count(items)))
    }

    // The C# QuestionEngine emits OnAnswerStart, OnRightAnswer(false) and
    // OnContentStart exactly once, then one OnQuestionContent per batch.
    fn show_explicit_answer(&mut self, first: bool) -> Result<(Stage, Vec<Value>), String> {
        let q = self.current_question().ok_or("no selected question")?;
        let content = q.content("answer").ok_or("no explicit answer content")?;
        let range = batch_range(content, self.answer_batch.as_ref().map_or(0, |r| r.end));
        let last = range.end == content.len();
        let waits = content[range.end - 1].wait_for_finish;
        let mut events = Vec::new();
        if first {
            events.extend([
                json!({"e":"OnAnswerStart"}),
                json!({"e":"OnRightAnswer","ret":false}),
                json!({"e":"OnContentStart","content":content}),
            ]);
        }
        events
            .push(json!({"e":"OnQuestionContent","content":&content[range.clone()],"isLast":last}));
        self.answer_batch = Some(range);
        if last && !waits {
            // A trailing no-wait batch does not suspend PlayNext in C#.
            // Close the question in this same reference step, not one later.
            self.stage = Stage::CloseQuestion;
            events.extend(self.advance()?);
            Ok((self.stage, events))
        } else {
            Ok((Stage::CloseQuestion, events))
        }
    }

    /// Moves a single reference-engine step. A selection cannot be skipped by
    /// pressing NEXT repeatedly while the engine is waiting for a choice.
    pub fn advance(&mut self) -> Result<Vec<Value>, String> {
        let (next_stage, events) = match self.stage {
            Stage::Begin => (
                Stage::GameThemes,
                vec![
                    json!({"e":"OnPackage", "name":self.package.name, "rounds":self.package.rounds.len()}),
                ],
            ),
            Stage::GameThemes => {
                let themes: BTreeSet<_> = self
                    .package
                    .rounds
                    .iter()
                    .flat_map(|r| &r.themes)
                    .filter(|t| !t.questions.is_empty())
                    .map(|t| t.name.as_str())
                    .collect();
                (
                    Stage::Round,
                    vec![json!({"e":"OnGameThemes","themes":themes})],
                )
            }
            Stage::Round => {
                let round_index = self.round;
                let round = &self.package.rounds[round_index];
                let final_round = round.kind == "final";
                self.remaining = round
                    .themes
                    .iter()
                    .enumerate()
                    .filter(|(_, theme)| !final_round || playable_final_theme(theme))
                    .flat_map(|(theme, t)| {
                        (0..if final_round { 1 } else { t.questions.len() }).map(move |question| {
                            QuestionId {
                                round: round_index,
                                theme,
                                question,
                            }
                        })
                    })
                    .collect();
                self.selected = None;
                let mut events = Vec::new();
                if final_round {
                    events.push(json!({"e":"ShouldPlayRoundWithRemovableThemes","ret":true}));
                }
                events.push(json!({"e":"OnRound","name":round.name,"strategy":if final_round {"RemoveOtherThemes"} else {"SelectByPlayer"}}));
                (Stage::RoundThemes, events)
            }
            Stage::RoundThemes => {
                let themes: Vec<_> = self.package.rounds[self.round]
                    .themes
                    .iter()
                    .filter(|theme| !self.is_final_round() || playable_final_theme(theme))
                    .map(|t| &t.name)
                    .collect();
                if self.is_final_round() {
                    (
                        if self.remaining.len() == 1 {
                            Stage::FinalThemeSelected
                        } else {
                            Stage::AskThemeDelete
                        },
                        vec![
                            json!({"e":"OnThemeList","themes":themes,"willPlayAllThemes":false,"isFirstPlay":true}),
                        ],
                    )
                } else {
                    (
                        Stage::Table,
                        vec![json!({"e":"OnRoundThemes","themes":themes})],
                    )
                }
            }
            Stage::Table => {
                let options: Vec<_> = self
                    .remaining
                    .iter()
                    .map(|q| [q.theme, q.question])
                    .collect();
                (
                    Stage::AwaitChoice,
                    vec![json!({"e":"AskForQuestionSelection","options":options})],
                )
            }
            Stage::AwaitChoice => return Err("choose an available question first".into()),
            Stage::AskThemeDelete => (
                Stage::AwaitThemeDelete,
                vec![json!({"e":"AskForThemeDelete"})],
            ),
            Stage::AwaitThemeDelete => return Err("remove an available final theme first".into()),
            Stage::FinalThemeSelected => {
                let id = self
                    .remaining
                    .first()
                    .copied()
                    .ok_or("no remaining final theme")?;
                self.remaining.clear();
                self.selected = Some(id);
                (
                    Stage::QuestionType,
                    vec![json!({"e":"OnThemeSelected","themeIndex":id.theme,"questionIndex":0})],
                )
            }
            Stage::QuestionType => {
                let rule = if self.is_final_round() {
                    Rule::StakeAll
                } else {
                    Rule::from_question(self.current_question().ok_or("no selected question")?)?
                };
                (
                    Stage::ShowQuestion,
                    vec![
                        json!({"e":"OnQuestionType","typeName":if self.is_final_round() {"stakeAll"} else {rule.type_name()},"isDefault":self.is_final_round() || rule.buttons_required()}),
                    ],
                )
            }
            Stage::ShowQuestion => {
                let first = self.question_batch.is_none();
                let q = self.current_question().ok_or("no selected question")?;
                let content = q.content("question").ok_or("no question content")?;
                let range = batch_range(content, self.question_batch.as_ref().map_or(0, |r| r.end));
                let last = range.end == content.len();
                let waits = content[range.end - 1].wait_for_finish;
                let final_round = self.is_final_round();
                let rule = if final_round {
                    Rule::StakeAll
                } else {
                    Rule::from_question(q)?
                };
                let mut events = Vec::new();
                if first {
                    events.push(json!({"e":"OnQuestionStart","buttonsRequired":!final_round && rule.buttons_required(),"rightAnswers":q.right}));
                    events.extend(answers::prelude(q)?);
                    if final_round {
                        events.push(json!({"e":"OnSetAnswerer","mode":"stake","select":"allPossible","stakeVisibility":"hidden","ret":false}));
                    } else {
                        events.extend(rule.prelude(q));
                    }
                    events.push(json!({"e":"OnContentStart","content":content}));
                }
                events.push(json!({"e":"OnQuestionContent","content":&content[range.clone()],"isLast":last}));
                self.question_batch = Some(range);
                if !last {
                    (Stage::ShowQuestion, events)
                } else if waits {
                    (Stage::AskAnswer, events)
                } else {
                    // C# continues into AskAnswer in the same PlayNext for a
                    // trailing no-wait batch.
                    self.stage = Stage::AskAnswer;
                    events.extend(self.advance()?);
                    (self.stage, events)
                }
            }
            Stage::AskAnswer => {
                let q = self.current_question().ok_or("no selected question")?;
                let mut event = if self.is_final_round() {
                    json!({"e":"OnAskAnswer","mode":"direct","duration":0,"completionMode":null})
                } else {
                    Rule::from_question(q)?.ask_answer()
                };
                event["duration"] = json!(answers::answer_duration(q)?);
                (Stage::AwaitAnswer, vec![event])
            }
            Stage::AwaitAnswer => {
                let q = self.current_question().ok_or("no selected question")?;
                if q.content("answer").is_some() {
                    self.show_explicit_answer(true)?
                } else if matches!(answers::kind(q)?, answers::AnswerKind::Select(_)) {
                    (
                        Stage::CloseQuestion,
                        vec![
                            json!({"e":"OnAnswerStart"}),
                            json!({"e":"OnRightAnswerOption","rightOptionLabel":q.right[0],"ret":false}),
                        ],
                    )
                } else if matches!(answers::kind(q)?, answers::AnswerKind::Point(_)) {
                    (
                        Stage::CloseQuestion,
                        vec![
                            json!({"e":"OnAnswerStart"}),
                            json!({"e":"OnRightAnswerPoint","rightAnswer":q.right[0],"ret":false}),
                        ],
                    )
                } else {
                    let answer = json!([{"type":"text","value":q.right[0],"isRef":false,"placement":"screen","duration":0,"waitForFinish":true}]);
                    (
                        Stage::CloseQuestion,
                        vec![
                            json!({"e":"OnAnswerStart"}),
                            json!({"e":"OnSimpleRightAnswerStart"}),
                            json!({"e":"OnContentStart","content":answer}),
                            json!({"e":"OnQuestionContent","content":answer,"isLast":true}),
                        ],
                    )
                }
            }
            Stage::CloseQuestion => {
                if self.has_more_answer_batches() {
                    self.show_explicit_answer(false)?
                } else {
                    let q = self.current_question().ok_or("no selected question")?;
                    let event = json!({"e":"OnQuestionEnd","comments":q.info.comments,"ret":false});
                    self.selected = None;
                    self.question_batch = None;
                    self.answer_batch = None;
                    let next = if self.remaining.is_empty() {
                        Stage::RoundEnd
                    } else {
                        Stage::Table
                    };
                    (next, vec![event])
                }
            }
            Stage::RoundEnd => {
                self.round += 1;
                let next = if self.round < self.package.rounds.len() {
                    Stage::Round
                } else {
                    Stage::EndGame
                };
                (next, vec![json!({"e":"OnRoundEnd","reason":"Completed"})])
            }
            Stage::EndGame => (Stage::Finished, vec![json!({"e":"OnPackageEnd"})]),
            Stage::Finished => return Err("game finished".into()),
        };
        self.stage = next_stage;
        Ok(events)
    }

    /// Eliminate exactly one original final-theme index. The survivor is
    /// selected only by the next reference engine step.
    pub fn delete_theme(&mut self, theme: usize) -> Result<Value, String> {
        if self.stage != Stage::AwaitThemeDelete || self.remaining.len() <= 1 {
            return Err("not waiting to remove a final theme".into());
        }
        if !self.remaining.remove(&QuestionId {
            round: self.round,
            theme,
            question: 0,
        }) {
            return Err("final theme is unavailable".into());
        }
        self.stage = if self.remaining.len() == 1 {
            Stage::FinalThemeSelected
        } else {
            Stage::AskThemeDelete
        };
        let visible_index = self.final_theme_index(theme);
        Ok(json!({"e":"OnThemeDeleted","themeIndex":visible_index}))
    }

    /// C# callbacks index the filtered list, but the eventual question has
    /// its original package ID. Moderator commands use that original ID.
    fn final_theme_index(&self, original: usize) -> usize {
        self.package.rounds[self.round]
            .themes
            .iter()
            .take(original)
            .filter(|theme| playable_final_theme(theme))
            .count()
    }

    /// Accept only a live, unplayed cell; selection consumes it immediately.
    pub fn select(&mut self, id: QuestionId) -> Result<Value, String> {
        if self.stage != Stage::AwaitChoice {
            return Err("not waiting for a question choice".into());
        }
        if !self.remaining.remove(&id) {
            return Err("question not available".into());
        }
        self.selected = Some(id);
        self.question_batch = None;
        self.answer_batch = None;
        self.stage = Stage::QuestionType;
        Ok(json!({"e":"OnQuestionSelected","themeIndex":id.theme,"questionIndex":id.question}))
    }
}

fn playable_final_theme(theme: &siq::Theme) -> bool {
    !theme.name.is_empty() && !theme.questions.is_empty()
}

/// C# QuestionEngine accumulates sequential items until the first item
/// with WaitForFinish=true, or the end of the parameter. Never treat a
/// default-true item as part of the following simultaneous batch.
fn batch_range(items: &[siq::ContentItem], start: usize) -> Range<usize> {
    let end = items[start..]
        .iter()
        .position(|item| item.wait_for_finish)
        .map_or(items.len(), |index| start + index + 1);
    start..end
}

fn validate_question(
    q: &Question,
    media: &siq::MediaFiles,
    final_round: bool,
) -> Result<(), String> {
    // An authored final type and price remain in the source model, but
    // Classic final play uses the default hidden individual wagers.
    if !final_round && q.price <= 0 {
        return Err("only positive-price questions are supported".into());
    }
    let rule = if final_round {
        Rule::StakeAll
    } else {
        Rule::from_question(q)?
    };
    answers::validate(q, media)?;
    if q.right.is_empty() {
        return Err("missing right answer".into());
    }
    let questions = q.parameters.iter().filter(|p| p.name == "question").count();
    let answers = q.parameters.iter().filter(|p| p.name == "answer").count();
    if questions != 1 || answers > 1 {
        return Err("requires question and optional unique answer content parameter".into());
    }
    for parameter in &q.parameters {
        if rule.accepts_parameter(&parameter.name)
            || answers::is_answer_parameter(&parameter.name)
            || (final_round
                && matches!(
                    parameter.name.as_str(),
                    "price" | "selectionMode" | "theme" | "completionMode"
                ))
        {
            continue;
        }
        if !matches!(parameter.name.as_str(), "question" | "answer") {
            return Err(format!("unsupported question parameter {}", parameter.name));
        }
        let content = parameter
            .content
            .as_deref()
            .ok_or_else(|| format!("{} requires content", parameter.name))?;
        if parameter.kind != "content" || parameter.is_ref {
            return Err(format!("unsupported {} parameter", parameter.name));
        }
        if content.is_empty() {
            return Err(format!(
                "{} requires at least one content item",
                parameter.name
            ));
        }
        let mut start = 0;
        while start < content.len() {
            let range = batch_range(content, start);
            start = range.end;
            validate_batch(&parameter.name, &content[range], media)?;
        }
    }
    Ok(())
}

/// Keep the existing single item and caption+video behavior. An expanded
/// image batch is deliberately bounded to four screen images, one caption,
/// and one independently played background audio clip. Never discard an
/// unsupported simultaneous item or silently replace one clip with another.
fn validate_batch(
    parameter: &str,
    items: &[siq::ContentItem],
    media: &siq::MediaFiles,
) -> Result<(), String> {
    if let [item] = items {
        return validate_item(item, media);
    }
    if items.iter().any(|item| item.placement == "replic") {
        return Err("simultaneous showman replic with other content is not supported yet".into());
    }
    let count = |kind: &str| items.iter().filter(|item| item.kind == kind).count();
    let (texts, images, audios, videos) = (
        count("text"),
        count("image"),
        count("audio"),
        count("video"),
    );
    let caption_video = items.len() == 2 && texts == 1 && videos == 1;
    let caption_audio = items.len() == 2 && texts == 1 && audios == 1;
    let image_group = (1..=4).contains(&images)
        && texts <= 1
        && audios <= 1
        && videos == 0
        && items.len() == texts + images + audios;
    if !(caption_video || caption_audio || image_group) {
        return Err(format!(
            "{parameter} supports one item, a caption with one video/audio, or an image batch with at most four images, one caption, and one background audio"
        ));
    }
    for item in items {
        if (item.kind == "text" && item.value.trim().is_empty())
            || (item.kind == "audio" && item.placement != "background")
        {
            return Err(format!(
                "{parameter} has unsupported caption/media placement or empty caption"
            ));
        }
        validate_item(item, media)?;
    }
    Ok(())
}

fn validate_item(item: &siq::ContentItem, media: &siq::MediaFiles) -> Result<(), String> {
    if !(item.placement == "screen"
        || (item.kind == "audio" && item.placement == "background")
        || (item.kind == "text" && item.placement == "replic"))
        || item.duration > 24 * 60 * 60 * 1000
    {
        return Err("unsupported content placement or duration".into());
    }
    match (item.kind.as_str(), item.is_ref) {
        ("text", false) => {}
        ("image", true) if media.images.contains(&item.value) => {}
        ("audio", true) if media.audio.contains(&item.value) => {}
        ("video", true) if media.video.contains(&item.value) => {}
        // The native host deliberately never opens or executes embedded HTML.
        // An internal entry is allowed only as an explicit inert placeholder.
        ("html", true) if media.html.contains(&item.value) => {}
        ("image", true) => return Err(format!("missing internal image Images/{}", item.value)),
        ("audio", true) => return Err(format!("missing internal audio Audio/{}", item.value)),
        ("video", true) => return Err(format!("missing internal video Video/{}", item.value)),
        ("html", true) => return Err("missing internal HTML entry".into()),
        _ => return Err("only text and embedded media questions are supported".into()),
    }
    Ok(())
}

/// Host-side scoring, deliberately separate from the C# engine callback
/// contract. Classic questions use one verdict; finals settle all wagers once.
pub struct ScoreBoard {
    scores: Vec<i64>,
    judged: HashSet<QuestionId>,
    judged_special: HashSet<(QuestionId, usize)>,
}

impl ScoreBoard {
    pub fn new(players: usize) -> Self {
        Self {
            scores: vec![0; players],
            judged: HashSet::new(),
            judged_special: HashSet::new(),
        }
    }

    pub fn score(&self, player: usize) -> Option<i64> {
        self.scores.get(player).copied()
    }

    pub fn judge(
        &mut self,
        engine: &Engine,
        player: usize,
        verdict: Verdict,
    ) -> Result<i64, String> {
        if engine.stage() != Stage::AwaitAnswer
            || engine.is_final_round()
            || engine.question_contains_html()
        {
            return Err("not waiting for an answer".into());
        }
        let id = engine.current_id().ok_or("no selected question")?;
        if self.judged.contains(&id) {
            return Err("question already scored".into());
        }
        let score = self.scores.get_mut(player).ok_or("invalid player")?;
        let q = engine.current_question().ok_or("no selected question")?;
        if Rule::from_question(q)? != Rule::Simple {
            return Err("use special scoring for this question".into());
        }
        let price = i64::from(q.price);
        let delta = match verdict {
            Verdict::Correct => price,
            Verdict::Incorrect => -price,
        };
        *score = score.checked_add(delta).ok_or("score overflow")?;
        self.judged.insert(id);
        Ok(*score)
    }

    /// Award exactly one verdict per participant in a special question. The
    /// host resolves the recipient(s) and positive/negative stakes beforehand.
    pub fn judge_special(
        &mut self,
        engine: &Engine,
        player: usize,
        verdict: Verdict,
        positive: i64,
        negative: i64,
    ) -> Result<i64, String> {
        if engine.stage() != Stage::AwaitAnswer
            || engine.is_final_round()
            || engine.question_contains_html()
            || positive < 0
            || negative < 0
        {
            return Err("not waiting for an answer or invalid scoring amount".into());
        }
        let id = engine.current_id().ok_or("no selected question")?;
        if Rule::from_question(engine.current_question().ok_or("no selected question")?)?
            == Rule::Simple
        {
            return Err("not a special question".into());
        }
        if self.judged_special.contains(&(id, player)) || self.judged.contains(&id) {
            return Err("participant already judged".into());
        }
        let score = self.scores.get_mut(player).ok_or("invalid player")?;
        let delta = if verdict == Verdict::Correct {
            positive
        } else {
            -negative
        };
        *score = score.checked_add(delta).ok_or("score overflow")?;
        self.judged_special.insert((id, player));
        Ok(*score)
    }

    /// All hidden wagers are settled together when the moderator reveals the
    /// final answer. Validate every participant and sum before any mutation.
    pub fn settle_final(
        &mut self,
        engine: &Engine,
        wagers: &[(usize, i64, Verdict)],
    ) -> Result<(), String> {
        if engine.stage() != Stage::AwaitAnswer
            || !engine.is_final_round()
            || engine.question_contains_html()
        {
            return Err("not waiting for the final answers".into());
        }
        let id = engine.current_id().ok_or("no final question selected")?;
        if self.judged.contains(&id) {
            return Err("final already scored".into());
        }
        let mut next = self.scores.clone();
        let mut seen = HashSet::new();
        for &(player, wager, verdict) in wagers {
            let score = next.get_mut(player).ok_or("invalid final player")?;
            if !seen.insert(player) || *score <= 0 || !(0..=*score).contains(&wager) {
                return Err("invalid or duplicate final wager".into());
            }
            let delta = if verdict == Verdict::Correct {
                wager
            } else {
                -wager
            };
            *score = score.checked_add(delta).ok_or("score overflow")?;
        }
        if self
            .scores
            .iter()
            .enumerate()
            .any(|(index, score)| *score > 0 && !seen.contains(&index))
        {
            return Err("every eligible final player requires a verdict".into());
        }
        self.scores = next;
        self.judged.insert(id);
        Ok(())
    }
}

/// Run the existing deterministic Classic/Pass policy against Rust-produced
/// events. The reference trace is not read by this function.
pub fn classic_trace(package: Package, pack_name: &str) -> Result<String, String> {
    const MAX_STEPS: usize = 200_000;
    let mut game = Engine::new(package)?;
    let mut events = vec![json!({"e":"driver.start","pack":pack_name,"rules":"Classic"})];
    let mut steps = 0;
    while game.stage() != Stage::Finished {
        if game.stage() == Stage::AwaitChoice {
            let id = game
                .available()
                .first()
                .copied()
                .ok_or("empty selection table")?;
            events.push(
                json!({"e":"driver.select","themeIndex":id.theme,"questionIndex":id.question}),
            );
            events.push(game.select(id)?);
        } else if game.stage() == Stage::AwaitThemeDelete {
            let theme = game
                .available()
                .first()
                .ok_or("empty final theme list")?
                .theme;
            events
                .push(json!({"e":"driver.deleteTheme","themeIndex":game.final_theme_index(theme)}));
            events.push(game.delete_theme(theme)?);
        } else {
            if steps >= MAX_STEPS {
                return Err("game progress limit exceeded".into());
            }
            events.extend(game.advance()?);
            steps += 1;
        }
    }
    events.push(json!({"e":"driver.end","steps":steps,"stage":"None"}));
    Ok(events
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n")
}
