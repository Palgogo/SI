//! Offline browser adapter for the deliberately small, text-only Classic slice.
//! All selection, game progression and scoring use the shared Rust Engine and
//! ScoreBoard. This boundary translates a restricted pack into safe public and
//! private snapshots; raw engine callbacks never leave the playable API.
use serde_json::{Value, json};
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict};
use siq::{Package, Question};
use std::io::Cursor;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
const MAX_QUESTIONS: usize = 1000;

#[derive(Debug)]
struct RoundView {
    name: String,
    themes: Vec<ThemeView>,
}
#[derive(Debug)]
struct ThemeView {
    name: String,
    prices: Vec<i32>,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn max_upload_bytes() -> u32 {
    MAX_UPLOAD_BYTES as u32
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct WebHost {
    engine: Engine,
    scores: ScoreBoard,
    players: Vec<String>,
    pack_name: String,
    rounds: Vec<RoundView>,
    revision: u32,
}

fn bounded_pack(bytes: &[u8]) -> Result<Package, String> {
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD_BYTES {
        return Err("Choose a nonempty SIQ file up to 8 MiB.".into());
    }
    siq::load(Cursor::new(bytes)).map_err(|error| format!("Cannot load SIQ: {error}"))
}

fn validate_text(q: &Question) -> Result<(), String> {
    if !matches!(q.type_name.as_str(), "" | "simple") || q.price <= 0 {
        return Err("Browser preview supports only positive-price simple Classic questions; special questions and finals need the native host.".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for p in &q.parameters {
        if !matches!(p.name.as_str(), "question" | "answer")
            || !seen.insert(p.name.as_str())
            || p.kind != "content"
            || p.is_ref
        {
            return Err(
                "Browser preview supports only one text question and an optional text answer."
                    .into(),
            );
        }
        let [item] = p.content.as_deref().unwrap_or_default() else {
            return Err(
                "Browser preview does not support sequential or multi-item content yet.".into(),
            );
        };
        if item.kind != "text"
            || item.is_ref
            || item.placement != "screen"
            || item.duration != 0
            || !item.wait_for_finish
            || item.value.trim().is_empty()
            || item.value.chars().count() > 4000
        {
            return Err("Browser preview accepts only single, nonempty screen text; no image, audio, video, HTML or timed batch.".into());
        }
    }
    if !seen.contains("question")
        || q.right.is_empty()
        || q.right
            .iter()
            .any(|a| a.trim().is_empty() || a.chars().count() > 1000)
    {
        return Err(
            "Question needs text and a nonempty expected answer (up to 1000 characters).".into(),
        );
    }
    Ok(())
}

fn playable_pack(package: &Package) -> Result<(), String> {
    if !package.media.images.is_empty()
        || !package.media.audio.is_empty()
        || !package.media.video.is_empty()
        || !package.media.html.is_empty()
    {
        return Err(
            "Browser preview is text-only; use the native host for SIQ media packs.".into(),
        );
    }
    if package.name.chars().count() > 150 || package.rounds.is_empty() || package.rounds.len() > 32
    {
        return Err(
            "Browser preview requires 1–32 rounds and a package name up to 150 characters.".into(),
        );
    }
    let mut count = 0;
    for r in &package.rounds {
        if r.kind != "standart" {
            return Err("Browser preview supports standard Classic rounds only; final and alternative rounds need the native host.".into());
        }
        if r.name.chars().count() > 100 || r.themes.is_empty() || r.themes.len() > 32 {
            return Err("Browser preview supports up to 32 named themes per round.".into());
        }
        for t in &r.themes {
            if t.name.trim().is_empty()
                || t.name.chars().count() > 100
                || t.questions.is_empty()
                || t.questions.len() > 32
            {
                return Err("Each browser preview theme needs a name and 1–32 questions.".into());
            }
            for q in &t.questions {
                count += 1;
                if count > MAX_QUESTIONS {
                    return Err("Browser preview supports up to 1000 questions.".into());
                }
                validate_text(q)?;
            }
        }
    }
    Ok(())
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl WebHost {
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(constructor))]
    pub fn new(bytes: &[u8], names_json: &str) -> Result<WebHost, String> {
        let players: Vec<String> = serde_json::from_str(names_json)
            .map_err(|_| "Enter player names as a JSON list of strings.")?;
        if players.is_empty()
            || players.len() > 10
            || players
                .iter()
                .any(|n| n.trim().is_empty() || n.chars().count() > 40)
        {
            return Err("Enter 1–10 nonempty player names (up to 40 characters each).".into());
        }
        let players: Vec<_> = players.into_iter().map(|n| n.trim().to_owned()).collect();
        let package = bounded_pack(bytes)?;
        playable_pack(&package)?;
        let pack_name = package.name.clone();
        let rounds = package
            .rounds
            .iter()
            .map(|r| RoundView {
                name: r.name.clone(),
                themes: r
                    .themes
                    .iter()
                    .map(|t| ThemeView {
                        name: t.name.clone(),
                        prices: t.questions.iter().map(|q| q.price).collect(),
                    })
                    .collect(),
            })
            .collect();
        let engine = Engine::new(package)?;
        let mut host = Self {
            engine,
            scores: ScoreBoard::new(players.len()),
            players,
            pack_name,
            rounds,
            revision: 0,
        };
        host.settle()?;
        Ok(host)
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// Public, phase-gated projection. No future content or raw callbacks;
    /// the player display receives only this serialized JSON object.
    pub fn audience_snapshot(&self) -> String {
        self.public_value().to_string()
    }

    /// The moderator's private projection adds the first canonical grading
    /// answer only while that question is open or revealed.
    pub fn host_snapshot(&self) -> String {
        let mut value = self.public_value();
        if matches!(
            self.engine.stage(),
            Stage::AwaitAnswer | Stage::CloseQuestion
        ) {
            value["expectedAnswer"] =
                json!(self.engine.current_question().and_then(|q| q.right.first()));
        }
        value.to_string()
    }

    pub fn choose(
        &mut self,
        revision: u32,
        round: u32,
        theme: u32,
        question: u32,
    ) -> Result<(), String> {
        self.check_revision(revision)?;
        self.choose_id(QuestionId {
            round: round as usize,
            theme: theme as usize,
            question: question as usize,
        })?;
        self.revision += 1;
        Ok(())
    }

    pub fn next(&mut self, revision: u32) -> Result<(), String> {
        self.check_revision(revision)?;
        match self.engine.stage() {
            Stage::AwaitChoice => self.choose_first()?,
            Stage::AwaitAnswer => {
                self.engine.advance()?;
            }
            Stage::CloseQuestion => {
                self.close_question()?;
                if self.engine.stage() == Stage::AwaitChoice {
                    self.choose_first()?;
                }
            }
            _ => return Err("NEXT is not available in the current phase.".into()),
        }
        self.revision += 1;
        Ok(())
    }

    pub fn table(&mut self, revision: u32) -> Result<(), String> {
        self.check_revision(revision)?;
        self.close_question()?;
        self.revision += 1;
        Ok(())
    }

    pub fn judge(&mut self, revision: u32, player: u32, correct: bool) -> Result<(), String> {
        self.check_revision(revision)?;
        self.scores.judge(
            &self.engine,
            player as usize,
            if correct {
                Verdict::Correct
            } else {
                Verdict::Incorrect
            },
        )?;
        // For the validated, single-item text slice, this step always moves
        // to the reveal. The score is awarded exactly once by ScoreBoard.
        self.engine.advance()?;
        self.revision += 1;
        Ok(())
    }
}

impl WebHost {
    fn check_revision(&self, revision: u32) -> Result<(), String> {
        if revision != self.revision {
            return Err("Stale action; use the current screen.".into());
        }
        if self.revision == u32::MAX {
            return Err("Action limit reached; reload a pack.".into());
        }
        Ok(())
    }
    fn settle(&mut self) -> Result<(), String> {
        for _ in 0..16 {
            if matches!(
                self.engine.stage(),
                Stage::AwaitChoice | Stage::AwaitAnswer | Stage::CloseQuestion | Stage::Finished
            ) {
                return Ok(());
            }
            self.engine.advance()?;
        }
        Err("Unexpected engine transition in text preview.".into())
    }
    fn choose_id(&mut self, id: QuestionId) -> Result<(), String> {
        self.engine.select(id)?;
        self.settle()
    }
    fn choose_first(&mut self) -> Result<(), String> {
        let id = self
            .engine
            .available()
            .first()
            .copied()
            .ok_or("No available question.")?;
        // Deliberately deterministic, unlike native random NEXT. Manual
        // selection remains explicit; no browser entropy needed for MVP.
        self.choose_id(id)
    }
    fn close_question(&mut self) -> Result<(), String> {
        if self.engine.stage() != Stage::CloseQuestion {
            return Err("Reveal the answer before returning to the table.".into());
        }
        self.engine.advance()?;
        self.settle()
    }
    fn public_value(&self) -> Value {
        let players:Vec<_>=self.players.iter().enumerate().map(|(index,name)|json!({"name":name,"score":self.scores.score(index).expect("valid player").to_string()})).collect();
        let mut value =
            json!({"revision":self.revision,"package":self.pack_name,"players":players});
        match self.engine.stage() {
            Stage::AwaitChoice => {
                let round_idx = self.engine.round_index();
                let round = &self.rounds[round_idx];
                let available = self.engine.available();
                let themes:Vec<_>=round.themes.iter().enumerate().map(|(theme,t)|{
                    let cells:Vec<_>=t.prices.iter().enumerate().map(|(question,price)|json!({"round":round_idx,"theme":theme,"question":question,"price":price,"available":available.contains(&QuestionId{round:round_idx,theme,question})})).collect();
                    json!({"name":t.name,"cells":cells})
                }).collect();
                value["screen"] = json!("table");
                value["round"] = json!(round.name);
                value["themes"] = json!(themes);
            }
            Stage::AwaitAnswer | Stage::CloseQuestion => {
                let id = self.engine.current_id().expect("visible question");
                let q = self.engine.current_question().expect("visible question");
                let round = &self.rounds[id.round];
                let revealed = self.engine.stage() == Stage::CloseQuestion;
                let text = if revealed {
                    self.engine
                        .current_answer_batch()
                        .and_then(|batch| batch.first())
                        .map(|item| item.value.as_str())
                        .unwrap_or(q.right[0].as_str())
                } else {
                    self.engine.current_question_batch().expect("visible text")[0]
                        .value
                        .as_str()
                };
                value["screen"] = json!(if revealed { "reveal" } else { "question" });
                value["round"] = json!(round.name);
                value["theme"] = json!(round.themes[id.theme].name);
                value["price"] = json!(q.price);
                value["text"] = json!(text);
            }
            Stage::Finished => {
                value["screen"] = json!("finished");
            }
            _ => unreachable!("settle stops only on visible text stages"),
        }
        value
    }
}

/// Test-only binding. It validates the OBSERVED pure-engine output against
/// the same native/C# golden files in a separate WASM artifact. The playable
/// browser build omits this feature/export entirely.
#[cfg(feature = "trace-test")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn fixture_traces(bytes: &[u8], pack_name: &str) -> Result<String, String> {
    let package = bounded_pack(bytes)?;
    let model = package.model_trace();
    let classic = si_engine::classic_trace(package, pack_name)?;
    Ok(json!({"model":model,"classic":classic}).to_string())
}
