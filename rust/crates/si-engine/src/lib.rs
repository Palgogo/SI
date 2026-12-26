//! Pure state machine for the minimal Classic text and internal-image gameplay slice.
use serde_json::{Value, json};
use siq::{Package, Question};
use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Begin,
    GameThemes,
    Round,
    RoundThemes,
    Table,
    AwaitChoice,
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
            return Err("engine needs at least one standard round".into());
        }
        for round in &package.rounds {
            if round.kind != "standart" {
                return Err(format!(
                    "round type {} not supported by this Classic slice",
                    round.kind
                ));
            }
            if round.themes.iter().all(|theme| theme.questions.is_empty()) {
                return Err("empty round is not supported yet".into());
            }
            for question in round.themes.iter().flat_map(|theme| &theme.questions) {
                validate_question(question, &package.media)?;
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

    /// The presenter can read the remaining table without changing it.
    pub fn available(&self) -> Vec<QuestionId> {
        self.remaining.iter().copied().collect()
    }

    pub fn current_question(&self) -> Option<&Question> {
        let id = self.selected?;
        Some(&self.package.rounds[id.round].themes[id.theme].questions[id.question])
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
                self.remaining = round
                    .themes
                    .iter()
                    .enumerate()
                    .flat_map(|(theme, t)| {
                        (0..t.questions.len()).map(move |question| QuestionId {
                            round: round_index,
                            theme,
                            question,
                        })
                    })
                    .collect();
                self.selected = None;
                (
                    Stage::RoundThemes,
                    vec![json!({"e":"OnRound","name":round.name,"strategy":"SelectByPlayer"})],
                )
            }
            Stage::RoundThemes => {
                let themes: Vec<_> = self.package.rounds[self.round]
                    .themes
                    .iter()
                    .map(|t| &t.name)
                    .collect();
                (
                    Stage::Table,
                    vec![json!({"e":"OnRoundThemes","themes":themes})],
                )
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
            Stage::QuestionType => (
                Stage::ShowQuestion,
                vec![json!({"e":"OnQuestionType","typeName":"simple","isDefault":true})],
            ),
            Stage::ShowQuestion => {
                let first = self.question_batch.is_none();
                let q = self.current_question().ok_or("no selected question")?;
                let content = q.content("question").ok_or("no question content")?;
                let range = batch_range(content, self.question_batch.as_ref().map_or(0, |r| r.end));
                let last = range.end == content.len();
                let waits = content[range.end - 1].wait_for_finish;
                let mut events = Vec::new();
                if first {
                    events.extend([
                        json!({"e":"OnQuestionStart","buttonsRequired":true,"rightAnswers":q.right}),
                        json!({"e":"OnContentStart","content":content}),
                    ]);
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
            Stage::AskAnswer => (
                Stage::AwaitAnswer,
                vec![json!({"e":"OnAskAnswer","mode":"button","duration":0,"completionMode":null})],
            ),
            Stage::AwaitAnswer => {
                let q = self.current_question().ok_or("no selected question")?;
                if q.content("answer").is_some() {
                    self.show_explicit_answer(true)?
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

fn validate_question(q: &Question, media: &siq::MediaFiles) -> Result<(), String> {
    if q.price <= 0 || !matches!(q.type_name.as_str(), "" | "simple") {
        return Err("only positive-price simple questions are supported".into());
    }
    if q.right.is_empty() {
        return Err("missing right answer".into());
    }
    let questions = q.parameters.iter().filter(|p| p.name == "question").count();
    let answers = q.parameters.iter().filter(|p| p.name == "answer").count();
    if questions != 1 || answers > 1 || q.parameters.len() != questions + answers {
        return Err(
            "only a question and optional unique answer content parameter are supported".into(),
        );
    }
    for parameter in &q.parameters {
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
            match &content[range] {
                [item] => validate_item(item, media)?,
                [first, last] => {
                    let (caption, asset) = match (first.kind.as_str(), last.kind.as_str()) {
                        ("text", "image" | "audio" | "video") => (first, last),
                        ("image" | "audio" | "video", "text") => (last, first),
                        _ => {
                            return Err(format!(
                                "{} supports only one text caption and one embedded media item per batch",
                                parameter.name
                            ));
                        }
                    };
                    if caption.value.trim().is_empty()
                        || caption.placement != "screen"
                        || (asset.kind == "audio" && asset.placement != "background")
                    {
                        return Err("unsupported caption/media placement or empty caption".into());
                    }
                    validate_item(first, media)?;
                    validate_item(last, media)?;
                }
                _ => {
                    return Err(format!(
                        "{} supports one item or one simultaneous caption/media batch",
                        parameter.name
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_item(item: &siq::ContentItem, media: &siq::MediaFiles) -> Result<(), String> {
    if !(item.placement == "screen" || (item.kind == "audio" && item.placement == "background"))
        || item.duration != 0
    {
        return Err("unsupported content placement or timing".into());
    }
    match (item.kind.as_str(), item.is_ref) {
        ("text", false) => {}
        ("image", true) if media.images.contains(&item.value) => {}
        ("audio", true) if media.audio.contains(&item.value) => {}
        ("video", true) if media.video.contains(&item.value) => {}
        ("image", true) => return Err(format!("missing internal image Images/{}", item.value)),
        ("audio", true) => return Err(format!("missing internal audio Audio/{}", item.value)),
        ("video", true) => return Err(format!("missing internal video Video/{}", item.value)),
        _ => return Err("only text and embedded media questions are supported".into()),
    }
    Ok(())
}

/// Minimal host-side scoring, deliberately separate from the C# engine callback
/// contract. One verdict per selected question; multiple buzzes/stakes later.
pub struct ScoreBoard {
    scores: Vec<i64>,
    judged: HashSet<QuestionId>,
}

impl ScoreBoard {
    pub fn new(players: usize) -> Self {
        Self {
            scores: vec![0; players],
            judged: HashSet::new(),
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
        if engine.stage() != Stage::AwaitAnswer {
            return Err("not waiting for an answer".into());
        }
        let id = engine.current_id().ok_or("no selected question")?;
        if self.judged.contains(&id) {
            return Err("question already scored".into());
        }
        let score = self.scores.get_mut(player).ok_or("invalid player")?;
        let price = i64::from(
            engine
                .current_question()
                .ok_or("no selected question")?
                .price,
        );
        let delta = match verdict {
            Verdict::Correct => price,
            Verdict::Incorrect => -price,
        };
        *score = score.checked_add(delta).ok_or("score overflow")?;
        self.judged.insert(id);
        Ok(*score)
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
