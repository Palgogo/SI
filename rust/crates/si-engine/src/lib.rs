//! Pure state machine for the minimal Classic text and internal-image gameplay slice.
use serde_json::{Value, json};
use siq::{Package, Question};
use std::collections::{BTreeSet, HashSet};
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
            Stage::QuestionType => {
                let rule =
                    Rule::from_question(self.current_question().ok_or("no selected question")?)?;
                (
                    Stage::ShowQuestion,
                    vec![
                        json!({"e":"OnQuestionType","typeName":rule.type_name(),"isDefault":rule.buttons_required()}),
                    ],
                )
            }
            Stage::ShowQuestion => {
                let q = self.current_question().ok_or("no selected question")?;
                let content = q.content("question").ok_or("no question content")?;
                let rule = Rule::from_question(q)?;
                let mut events = vec![
                    json!({"e":"OnQuestionStart","buttonsRequired":rule.buttons_required(),"rightAnswers":q.right}),
                ];
                events.extend(rule.prelude(q));
                events.extend([
                    json!({"e":"OnContentStart","content":content}),
                    json!({"e":"OnQuestionContent","content":content,"isLast":true}),
                ]);
                (Stage::AskAnswer, events)
            }
            Stage::AskAnswer => (
                Stage::AwaitAnswer,
                vec![
                    Rule::from_question(self.current_question().ok_or("no selected question")?)?
                        .ask_answer(),
                ],
            ),
            Stage::AwaitAnswer => {
                let q = self.current_question().ok_or("no selected question")?;
                let (answer_start, answer) = if let Some(content) = q.content("answer") {
                    (json!({"e":"OnRightAnswer","ret":false}), json!(content))
                } else {
                    (
                        json!({"e":"OnSimpleRightAnswerStart"}),
                        json!([{"type":"text","value":q.right[0],"isRef":false,"placement":"screen","duration":0,"waitForFinish":true}]),
                    )
                };
                (
                    Stage::CloseQuestion,
                    vec![
                        json!({"e":"OnAnswerStart"}),
                        answer_start,
                        json!({"e":"OnContentStart","content":answer}),
                        json!({"e":"OnQuestionContent","content":answer,"isLast":true}),
                    ],
                )
            }
            Stage::CloseQuestion => {
                let q = self.current_question().ok_or("no selected question")?;
                let event = json!({"e":"OnQuestionEnd","comments":q.info.comments,"ret":false});
                self.selected = None;
                let next = if self.remaining.is_empty() {
                    Stage::RoundEnd
                } else {
                    Stage::Table
                };
                (next, vec![event])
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
        self.stage = Stage::QuestionType;
        Ok(json!({"e":"OnQuestionSelected","themeIndex":id.theme,"questionIndex":id.question}))
    }
}

fn validate_question(q: &Question, media: &siq::MediaFiles) -> Result<(), String> {
    if q.price <= 0 {
        return Err("only positive-price questions are supported".into());
    }
    let rule = Rule::from_question(q)?;
    if q.right.is_empty() {
        return Err("missing right answer".into());
    }
    let questions = q.parameters.iter().filter(|p| p.name == "question").count();
    let answers = q.parameters.iter().filter(|p| p.name == "answer").count();
    if questions != 1 || answers > 1 {
        return Err("requires question and optional unique answer content parameter".into());
    }
    for parameter in &q.parameters {
        if rule.accepts_parameter(&parameter.name) {
            continue;
        }
        if !matches!(parameter.name.as_str(), "question" | "answer") {
            return Err(format!(
                "unsupported {} parameter for {}",
                parameter.name,
                rule.type_name()
            ));
        }
        let content = parameter
            .content
            .as_deref()
            .ok_or_else(|| format!("{} requires content", parameter.name))?;
        if parameter.kind != "content" || parameter.is_ref {
            return Err(format!("unsupported {} parameter", parameter.name));
        }
        // The C# engine emits a batch up to and including the first item
        // with WaitForFinish=true. We support a single item or one batch
        // of a single caption and a single embedded asset, not a sequence.
        match content {
            [item] if item.wait_for_finish => validate_item(item, media)?,
            [first, last] => {
                if first.wait_for_finish || !last.wait_for_finish {
                    return Err(format!(
                        "sequential or unfinished {} content is unsupported: a caption/media batch requires waitForFinish=false on the first item and true on the last",
                        parameter.name
                    ));
                }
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
        if engine.stage() != Stage::AwaitAnswer {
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
        if engine.stage() != Stage::AwaitAnswer || positive < 0 || negative < 0 {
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
