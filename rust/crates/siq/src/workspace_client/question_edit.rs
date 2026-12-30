//! Compact revision-pinned editing shortcut for an explicitly selected question.
use super::profiles::{self, Profile};
use super::{
    Result, apply_operations, check_draft, checked_revision_target, err, invalid_plan,
    invalid_response, request, stable_id, success,
};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
#[derive(Args)]
pub(super) struct QuestionArgs {
    #[command(subcommand)]
    command: QuestionCommand,
}
#[derive(Subcommand)]
enum QuestionCommand {
    /// Edit specific fields of one selected question; preview by default.
    Edit(EditArgs),
    /// Create a text or single-choice question in a selected theme. Preview by default.
    Create(super::creation::CreateQuestionArgs),
    /// Append visible answer text, or edit an explicit existing reveal text step.
    RevealText(RevealTextArgs),
}
#[derive(Args)]
struct RevealTextArgs {
    id: Option<String>,
    #[arg(long)]
    revision: Option<u64>,
    #[arg(long)]
    question_id: Option<String>,
    /// Visible spectator text, separate from the accepted answer and host comment.
    #[arg(long)]
    text: String,
    /// Replace this active answer-side text step instead of appending.
    #[arg(long, conflicts_with_all = ["after_step_id", "restore_dormant"])]
    step_id: Option<String>,
    #[arg(long)]
    after_step_id: Option<String>,
    #[arg(long)]
    restore_dormant: bool,
    #[arg(long)]
    duration: Option<u32>,
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    #[arg(long)]
    execute: bool,
}
#[derive(Args)]
struct EditArgs {
    /// Workspace draft ID (or selected explicit profile pack).
    id: Option<String>,
    #[arg(long)]
    revision: Option<u64>,
    #[arg(long)]
    question_id: Option<String>,
    /// Accepted answer (not custom spectator reveal).
    #[arg(long)]
    answer: Option<String>,
    /// Replace the ordered option list; repeat LABEL=TEXT and supply --correct-option.
    #[arg(long = "option")]
    options: Vec<String>,
    /// Exact correct choice label (alone changes the existing correct option).
    #[arg(long)]
    correct_option: Option<String>,
    #[arg(long)]
    price: Option<u32>,
    /// Host-only comment, not visible to spectators.
    #[arg(long)]
    comment: Option<String>,
    #[arg(long)]
    source: Option<String>,
    /// Repeat to replace the exact alternative answer list.
    #[arg(long, conflicts_with = "clear_alternatives")]
    alternative: Vec<String>,
    #[arg(long)]
    clear_alternatives: bool,
    /// Repeat to replace the exact wrong answer list.
    #[arg(long, conflicts_with = "clear_wrong")]
    wrong: Vec<String>,
    #[arg(long)]
    clear_wrong: bool,
    /// Replace one existing pre-answer text step; multiple text steps require --step-id.
    #[arg(long)]
    text: Option<String>,
    #[arg(long, requires = "text")]
    step_id: Option<String>,
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    #[arg(long)]
    execute: bool,
}
fn active_text_step(
    origin: &str,
    draft: &str,
    revision: u64,
    question: &str,
    step: Option<&str>,
    reveal: bool,
) -> Result<String> {
    let doc = request(
        origin,
        &format!("/api/workspace/drafts/{draft}"),
        "GET",
        None,
    )?;
    let found = check_draft(&doc, Some(draft), true)?;
    if found != revision {
        let mut e = err(
            "revision_conflict",
            "question changed during discovery; re-inspect before editing",
        );
        e.revision = Some(found);
        return Err(e);
    }
    let mut matched = None;
    for round in super::convenience::array(&doc["current"], "rounds")? {
        for theme in super::convenience::array(round, "themes")? {
            for q in super::convenience::array(theme, "questions")? {
                if q["id"].as_str() == Some(question) {
                    if matched.is_some() {
                        return Err(invalid_response("duplicate selected question ID"));
                    }
                    matched = Some(q);
                }
            }
        }
    }
    let q = matched.ok_or_else(|| err("selector_not_found", "selected question ID not found"))?;
    let steps = super::convenience::array(q, "steps")?;
    let marker = steps.iter().position(|v| v["type"] == "answer");
    let side = if reveal {
        if q["revealMode"] == "standard" {
            return Err(invalid_plan("custom reveal is not active"));
        }
        &steps[marker.ok_or_else(|| invalid_plan("missing answer marker"))? + 1..]
    } else {
        &steps[..marker.unwrap_or(steps.len())]
    };
    let choices: Vec<_> = side
        .iter()
        .filter(|v| {
            v["type"] == "text"
                && step.is_none_or(|s| v["id"].as_str() == Some(s))
                && (!reveal || v["placement"] != "replic")
        })
        .collect();
    if choices.len() != 1 {
        return Err(err(
            if choices.is_empty() {
                "selector_not_found"
            } else {
                "ambiguous_selector"
            },
            if reveal {
                "step must be an active visible answer text step"
            } else {
                "text edit requires exactly one existing pre-answer text step; specify --step-id when multiple"
            },
        ));
    }
    Ok(super::convenience::id(choices[0])?.to_owned())
}
fn resolve_target(
    origin: &str,
    profile: Option<&Profile>,
    id: Option<String>,
    revision: Option<u64>,
    question_id: Option<String>,
) -> Result<(String, u64, String)> {
    let (draft, revision, question) = match (id, revision, question_id) {
        (Some(id), Some(revision), Some(question)) => (id, revision, question),
        (id, revision, question) => {
            let p = profiles::require(profile)?;
            if revision.is_none()
                && id
                    .as_deref()
                    .is_some_and(|id| p.pack.as_ref().is_none_or(|pack| pack.id != id))
            {
                return Err(err(
                    "profile_parent_mismatch",
                    "explicit draft differs from profile; provide --revision",
                ));
            }
            profiles::question_snapshot(origin, p, id.as_deref(), revision, question.as_deref())?
        }
    };
    checked_revision_target(&draft, revision)?;
    if !stable_id(&question) {
        return Err(invalid_plan("invalid question ID"));
    }
    Ok((draft, revision, question))
}
pub(super) fn run(origin: &str, args: QuestionArgs, profile: Option<&Profile>) -> Result<Value> {
    let a = match args.command {
        QuestionCommand::Edit(a) => a,
        QuestionCommand::RevealText(a) => return reveal_text(origin, profile, a),
        QuestionCommand::Create(a) => return super::creation::create_question(origin, profile, a),
    };
    let mut fields = serde_json::Map::new();
    if let Some(answer) = a.answer {
        fields.insert("answer".into(), json!(answer));
    }
    if let Some(price) = a.price {
        fields.insert("price".into(), json!(price));
    }
    if let Some(comment) = a.comment {
        fields.insert("comment".into(), json!(comment));
    }
    if let Some(source) = a.source {
        fields.insert("source".into(), json!(source));
    }
    if a.clear_alternatives || !a.alternative.is_empty() {
        fields.insert("alternatives".into(), json!(a.alternative));
    }
    if a.clear_wrong || !a.wrong.is_empty() {
        fields.insert("wrong".into(), json!(a.wrong));
    }
    super::creation::add_choice_fields(&mut fields, &a.options, a.correct_option.as_deref())?;
    let (draft, revision, question) =
        resolve_target(origin, profile, a.id, a.revision, a.question_id)?;
    let mut operations = Vec::new();
    if !fields.is_empty() {
        operations.push(json!({"op":"setQuestion","questionId":question,"fields":fields}));
    }
    if let Some(text) = a.text {
        let step = active_text_step(
            origin,
            &draft,
            revision,
            &question,
            a.step_id.as_deref(),
            false,
        )?;
        operations.push(
            json!({"op":"setStep","questionId":question,"stepId":step,"fields":{"value":text}}),
        );
    }
    if operations.is_empty() {
        return Err(invalid_plan("specify at least one field to edit"));
    }
    let result = apply_operations(origin, &draft, revision, &operations, !a.execute)?;
    success(
        json!({"id":draft,"previousRevision":revision,"revision":result["revision"],"questionId":question,"dryRun":result["dryRun"],"changes":result["changes"],"plan":{"schema_version":1,"draft_id":draft,"revision":revision,"operations":operations}}),
    )
}

fn reveal_text(origin: &str, profile: Option<&Profile>, a: RevealTextArgs) -> Result<Value> {
    if a.text.trim().is_empty()
        || a.text.len() > 1024 * 1024
        || a.duration.is_some_and(|d| d > 35999)
    {
        return Err(invalid_plan(
            "reveal text must be nonempty and bounded; duration 0–35999",
        ));
    }
    let (draft, revision, question) =
        resolve_target(origin, profile, a.id, a.revision, a.question_id)?;
    let op = if let Some(step_id) = a.step_id {
        let step = active_text_step(origin, &draft, revision, &question, Some(&step_id), true)?;
        let mut fields = json!({"value":a.text});
        if let Some(duration) = a.duration {
            fields["duration"] = json!(duration);
        }
        json!({"op":"setStep","questionId":question,"stepId":step,"fields":fields})
    } else {
        let mut op = json!({"op":"insertRevealText","questionId":question,"value":a.text});
        if let Some(anchor) = a.after_step_id {
            op["afterStepId"] = json!(anchor);
        }
        if let Some(duration) = a.duration {
            op["duration"] = json!(duration);
        }
        if a.restore_dormant {
            op["restoreDormant"] = json!(true);
        }
        op
    };
    let operations = vec![op];
    let result = apply_operations(origin, &draft, revision, &operations, !a.execute)?;
    success(
        json!({"id":draft,"previousRevision":revision,"revision":result["revision"],"questionId":question,"dryRun":result["dryRun"],"changes":result["changes"],"plan":{"schema_version":1,"draft_id":draft,"revision":revision,"operations":operations}}),
    )
}

pub(super) fn validate_reveal_operation(
    operation: &Value,
) -> std::result::Result<(), &'static str> {
    let keys = operation.as_object().ok_or("must be an object")?;
    let allowed = [
        "op",
        "questionId",
        "value",
        "afterStepId",
        "duration",
        "wait",
        "restoreDormant",
    ];
    if keys.keys().any(|k| !allowed.contains(&k.as_str()))
        || !operation["questionId"].as_str().is_some_and(stable_id)
        || !operation["value"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 1024 * 1024)
        || keys.contains_key("afterStepId")
            && !operation["afterStepId"].as_str().is_some_and(stable_id)
        || keys.contains_key("duration")
            && !operation["duration"].as_u64().is_some_and(|v| v <= 35999)
        || ["wait", "restoreDormant"]
            .iter()
            .any(|k| keys.contains_key(*k) && !operation[*k].is_boolean())
    {
        return Err("invalid reveal text operation fields");
    }
    Ok(())
}
