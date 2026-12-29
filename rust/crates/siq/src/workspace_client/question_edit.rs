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
}
#[derive(Args)]
struct EditArgs {
    /// Workspace draft ID (or selected explicit profile pack).
    id: Option<String>,
    #[arg(long)]
    revision: Option<u64>,
    #[arg(long)]
    question_id: Option<String>,
    #[arg(long)]
    answer: Option<String>,
    #[arg(long)]
    price: Option<u32>,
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
    let choices: Vec<_> = super::convenience::array(q, "steps")?
        .iter()
        .take_while(|v| v["type"] != "answer")
        .filter(|v| v["type"] == "text" && step.is_none_or(|s| v["id"].as_str() == Some(s)))
        .collect();
    if choices.len() != 1 {
        return Err(err(
            if choices.is_empty() {
                "selector_not_found"
            } else {
                "ambiguous_selector"
            },
            "text edit requires exactly one existing pre-answer text step; specify --step-id when multiple",
        ));
    }
    Ok(super::convenience::id(choices[0])?.to_owned())
}
pub(super) fn run(origin: &str, args: QuestionArgs, profile: Option<&Profile>) -> Result<Value> {
    let QuestionCommand::Edit(a) = args.command;
    let (draft, revision, question) = match (a.id, a.revision, a.question_id) {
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
    let mut operations = Vec::new();
    if !fields.is_empty() {
        operations.push(json!({"op":"setQuestion","questionId":question,"fields":fields}));
    }
    if let Some(text) = a.text {
        let step = active_text_step(origin, &draft, revision, &question, a.step_id.as_deref())?;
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
