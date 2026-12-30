//! Create local editor content without asking the agent to synthesize stable IDs.
use super::convenience::{array, id};
use super::profiles::{self, Profile};
use super::rounds::{self, Mutation};
use super::{
    Result, apply_operations, check_draft, invalid_plan, invalid_response, stable_id, success,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

const MAX_TEXT: usize = 1024 * 1024;
const MAX_LABEL: usize = 256;
const MAX_CHOICES: usize = 100;

fn label_ok(label: &str) -> bool {
    !label.is_empty()
        && label.trim() == label
        && label.encode_utf16().count() <= MAX_LABEL
        && !label.chars().any(char::is_control)
}
fn text_ok(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_TEXT
        && text.chars().all(|c| matches!(c, '\t' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
}
pub(super) fn validate_choice_fields(
    fields: &Map<String, Value>,
) -> std::result::Result<(), &'static str> {
    let options = fields
        .get("options")
        .and_then(Value::as_array)
        .ok_or("options must be an array")?;
    if !(2..=MAX_CHOICES).contains(&options.len()) {
        return Err("provide 2–100 options");
    }
    let correct = fields
        .get("correctOption")
        .and_then(Value::as_str)
        .filter(|label| label_ok(label))
        .ok_or("options require an explicit --correct-option label")?;
    let mut labels = BTreeSet::new();
    let mut texts = BTreeSet::new();
    let mut correct_found = false;
    let mut total_bytes = 0;
    for option in options {
        let obj = option
            .as_object()
            .ok_or("option must contain label and text")?;
        if obj.len() != 2 {
            return Err("option must contain only label and text");
        }
        let label = option["label"]
            .as_str()
            .filter(|label| label_ok(label))
            .ok_or("invalid option label")?;
        let text = option["text"]
            .as_str()
            .filter(|text| text_ok(text))
            .ok_or("option text must be nonempty and bounded")?;
        total_bytes += label.len() + text.len();
        if total_bytes > MAX_TEXT {
            return Err("combined option text exceeds 1 MiB");
        }
        if !labels.insert(label) || !texts.insert(text.trim().to_lowercase()) {
            return Err("duplicate option labels or texts");
        }
        correct_found |= label == correct;
    }
    if !correct_found {
        return Err("correct option label not present in the new option list");
    }
    if fields.contains_key("answer") {
        return Err("choice answer is derived from the correct option; do not specify --answer");
    }
    for key in ["alternatives", "wrong"] {
        if let Some(v) = fields.get(key) {
            let empty =
                v.as_array().is_some_and(Vec::is_empty) || v.as_str().is_some_and(str::is_empty);
            if !empty {
                return Err(
                    "choice conversion requires explicitly clearing conflicting answer lists",
                );
            }
        }
    }
    Ok(())
}

pub(super) fn add_choice_fields(
    fields: &mut Map<String, Value>,
    options: &[String],
    correct: Option<&str>,
) -> Result<()> {
    if !options.is_empty() {
        let mut wire = Vec::new();
        for option in options {
            let (label, text) = option
                .split_once('=')
                .ok_or_else(|| invalid_plan("option must have LABEL=TEXT format (quote spaces)"))?;
            wire.push(json!({"label":label,"text":text}));
        }
        fields.insert("options".into(), json!(wire));
    }
    if let Some(correct) = correct {
        if !label_ok(correct) {
            return Err(invalid_plan(
                "correct option label must be nonempty, exact and bounded",
            ));
        }
        if fields.contains_key("answer") {
            return Err(invalid_plan(
                "choice answer is derived from the correct option; do not specify --answer",
            ));
        }
        fields.insert("correctOption".into(), json!(correct));
    }
    if fields.contains_key("options") {
        validate_choice_fields(fields).map_err(invalid_plan)?;
    }
    Ok(())
}
#[derive(Args)]
pub(super) struct ThemeArgs {
    #[command(subcommand)]
    command: ThemeCommand,
}
#[derive(Subcommand)]
enum ThemeCommand {
    /// Add an empty theme to the selected round; preview by default.
    Create {
        #[command(flatten)]
        common: Mutation,
        /// Exact round name or id:<round ID>; defaults to the explicit profile.
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        name: String,
    },
}
#[derive(Args)]
pub(super) struct CreateQuestionArgs {
    #[command(flatten)]
    common: Mutation,
    /// Exact round name or id:<round ID>; defaults to the explicit profile.
    #[arg(long)]
    round: Option<String>,
    /// Exact theme name or id:<theme ID>; defaults to the explicit profile.
    #[arg(long)]
    theme: Option<String>,
    /// Price (required for standard rounds; server infers price for other round types).
    #[arg(long)]
    price: Option<u32>,
    /// Prompt text.
    #[arg(long)]
    text: String,
    /// Accepted answer for a plain text question.
    #[arg(long)]
    answer: Option<String>,
    /// Single-choice answers, repeated as LABEL=TEXT, preserving order.
    #[arg(long = "option")]
    options: Vec<String>,
    /// Exact label of the correct choice; required with options.
    #[arg(long)]
    correct_option: Option<String>,
    /// Host-only comment.
    #[arg(long)]
    comment: Option<String>,
    #[arg(long)]
    source: Option<String>,
}
pub(super) fn validate_operation(op: &Value) -> std::result::Result<(), &'static str> {
    let obj = op.as_object().ok_or("must be an object")?;
    match op["op"].as_str() {
        Some("createTheme")
            if obj.len() == 3
                && op["roundId"].as_str().is_some_and(stable_id)
                && op["name"].as_str().is_some_and(rounds::valid_name) =>
        {
            Ok(())
        }
        Some("createQuestion") => {
            let allowed = [
                "op",
                "themeId",
                "price",
                "text",
                "answer",
                "options",
                "correctOption",
                "comment",
                "source",
            ];
            if obj.keys().any(|key| !allowed.contains(&key.as_str()))
                || !op["themeId"].as_str().is_some_and(stable_id)
                || !op["text"].as_str().is_some_and(text_ok)
                || obj.contains_key("price")
                    && !op["price"].as_u64().is_some_and(|p| p <= i32::MAX as u64)
                || ["comment", "source"].iter().any(|k| {
                    obj.contains_key(*k) && !op[*k].as_str().is_some_and(|s| s.len() <= MAX_TEXT)
                })
            {
                return Err("invalid question creation fields");
            }
            if obj.contains_key("options") {
                validate_choice_fields(obj)?;
            } else if obj.contains_key("correctOption")
                || !op["answer"].as_str().is_some_and(text_ok)
            {
                return Err("provide either a nonempty answer or options plus correctOption");
            }
            Ok(())
        }
        _ => Err("invalid creation operation"),
    }
}

fn mutate(
    origin: &str,
    common: &Mutation,
    snap: &Value,
    op: Value,
    result_key: &str,
) -> Result<Value> {
    let draft = id(snap)?;
    let revision = check_draft(snap, Some(draft), true)?;
    let result = apply_operations(
        origin,
        draft,
        revision,
        std::slice::from_ref(&op),
        !common.execute,
    )?;
    let created = result["changes"][0][result_key]
        .as_str()
        .filter(|v| stable_id(v))
        .ok_or_else(|| {
            invalid_response(
                "creation response lacks created stable ID; inspect before retrying an execute",
            )
        })?;
    let mut out = json!({"id":draft,"previousRevision":revision,"revision":result["revision"],"dryRun":result["dryRun"],"changes":result["changes"],"plan":{"schema_version":1,"draft_id":draft,"revision":revision,"operations":[op]}});
    out[result_key] = json!(created);
    success(out)
}

pub(super) fn run_theme(origin: &str, args: ThemeArgs, profile: Option<&Profile>) -> Result<Value> {
    match args.command {
        ThemeCommand::Create {
            common,
            round,
            name,
        } => {
            if !rounds::valid_name(&name) {
                return Err(invalid_plan(
                    "theme name must contain 1–150 visible characters",
                ));
            }
            let snap = rounds::mutation_snapshot(origin, &common, profile)?;
            let round_selector = rounds::round_selector(round.as_deref(), profile, &snap)?;
            let round = rounds::selected_round(&snap, &round_selector)?;
            mutate(
                origin,
                &common,
                &snap,
                json!({"op":"createTheme","roundId":id(round)?,"name":name}),
                "themeId",
            )
        }
    }
}

pub(super) fn create_question(
    origin: &str,
    profile: Option<&Profile>,
    a: CreateQuestionArgs,
) -> Result<Value> {
    let mut op = json!({"op":"createQuestion","text":a.text});
    if let Some(price) = a.price {
        op["price"] = json!(price);
    }
    if let Some(answer) = a.answer {
        op["answer"] = json!(answer);
    }
    if let Some(comment) = a.comment {
        op["comment"] = json!(comment);
    }
    if let Some(source) = a.source {
        op["source"] = json!(source);
    }
    add_choice_fields(
        op.as_object_mut().expect("object"),
        &a.options,
        a.correct_option.as_deref(),
    )?;
    // Check input before network discovery; the real target ID is resolved below.
    op["themeId"] = json!("pending");
    validate_operation(&op).map_err(invalid_plan)?;
    let snap = rounds::mutation_snapshot(origin, &a.common, profile)?;
    let r = rounds::round_selector(a.round.as_deref(), profile, &snap)?;
    let round = rounds::selected_round(&snap, &r)?;
    let theme_selector = match a.theme {
        Some(value) => value,
        None => profiles::require(profile)?.theme_selector(id(&snap)?, id(round)?)?,
    };
    let theme = rounds::entity(array(round, "themes")?, &theme_selector, "theme")?;
    if a.price.is_none() && round["type"] == "standard" {
        return Err(invalid_plan("standard round question requires --price"));
    }
    op["themeId"] = json!(id(theme)?);
    mutate(origin, &a.common, &snap, op, "questionId")
}
