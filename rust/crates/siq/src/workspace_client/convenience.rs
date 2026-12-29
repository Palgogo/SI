//! Single-command workspace discovery and cross-pack copy. Resolve exact names
//! to stable IDs and pin both snapshots before issuing one atomic apply.
use super::profiles::{self, Profile};
use super::{
    MAX_REVISION, Result, SCHEMA_VERSION, apply_operations, check_context, check_draft, draft_id,
    err, invalid_plan, invalid_response, request, stable_id, success,
};
use clap::Args;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Args)]
struct CopyCommon {
    /// Source draft name (exact) or id:<stable draft ID>.
    #[arg(long)]
    from_pack: String,
    /// Destination draft name (exact) or id:<stable draft ID>.
    #[arg(long, conflicts_with = "session")]
    to_pack: Option<String>,
    /// Use the exact current location of this explicit editor session, never implicit global context.
    #[arg(long, conflicts_with = "to_pack")]
    session: Option<String>,
    /// Optional source revision from an earlier preview; required together with expect-target-revision.
    #[arg(long, requires = "expect_target_revision")]
    expect_source_revision: Option<u64>,
    /// Optional target revision from an earlier preview; required together with expect-source-revision.
    #[arg(long, requires = "expect_source_revision")]
    expect_target_revision: Option<u64>,
    /// Preview only (default).
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    /// Explicitly commit once after resolving and pinning the two snapshots.
    #[arg(long)]
    execute: bool,
}
#[derive(Args)]
pub(super) struct CopyThemeArgs {
    #[command(flatten)]
    common: CopyCommon,
    /// Narrow source by exact round name or id:<stable round ID>.
    #[arg(long)]
    from_round: Option<String>,
    /// Exact theme name or id:<stable theme ID>; repeat to copy several themes atomically.
    #[arg(long, required = true)]
    theme: Vec<String>,
    /// Exact destination round name or id:<stable round ID>; omit only with --session.
    #[arg(long, conflicts_with = "session")]
    to_round: Option<String>,
}
#[derive(Args)]
pub(super) struct CopyQuestionArgs {
    #[command(flatten)]
    common: CopyCommon,
    #[arg(long)]
    from_round: Option<String>,
    #[arg(long)]
    from_theme: Option<String>,
    /// Exact first question text, price:<integer> or id:<stable question ID>; repeat for batch.
    #[arg(long, required = true)]
    question: Vec<String>,
    #[arg(long, conflicts_with = "session")]
    to_round: Option<String>,
    /// Exact destination theme name or id:<stable theme ID>; omit only with --session.
    #[arg(long, conflicts_with = "session")]
    to_theme: Option<String>,
}
#[derive(Args)]
pub(super) struct CopyRoundArgs {
    #[command(flatten)]
    common: CopyCommon,
    /// Exact source round name or id:<stable round ID>; repeat for batch.
    #[arg(long, required = true)]
    round: Vec<String>,
}
#[derive(Args)]
pub(super) struct ScopeArgs {
    /// Exact pack display name or id:<stable draft ID>.
    #[arg(long)]
    pack: Option<String>,
    /// Optional exact round name or id:<stable round ID>.
    #[arg(long)]
    round: Option<String>,
    /// Optional exact theme name or id:<stable theme ID>.
    #[arg(long)]
    theme: Option<String>,
    /// Include question IDs, prices and limited clue previews, not answers.
    #[arg(long)]
    questions: bool,
}

pub(super) fn select<'a>(
    candidates: impl IntoIterator<Item = &'a Value>,
    selector: &str,
    kind: &str,
) -> Result<&'a Value> {
    if !stable_id(selector) {
        return Err(invalid_plan(
            "selector must be nonempty, <=256 characters and contain no control characters",
        ));
    }
    let id = selector.strip_prefix("id:");
    if id.is_some_and(|id| !stable_id(id)) {
        return Err(invalid_plan("invalid id: selector"));
    }
    let price = if kind == "question" {
        selector
            .strip_prefix("price:")
            .map(|v| {
                v.parse::<i32>()
                    .ok()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| invalid_plan("price: selector requires nonnegative integer"))
            })
            .transpose()?
    } else {
        None
    };
    let label = selector.strip_prefix("name:").unwrap_or(selector);
    let mut matched = None;
    for v in candidates {
        let yes = if let Some(id) = id {
            v["id"].as_str() == Some(id)
        } else if let Some(price) = price {
            v["price"].as_i64() == Some(i64::from(price))
        } else if kind == "question" {
            first_prompt(v) == Some(label)
        } else {
            v["name"].as_str() == Some(label)
        };
        if yes {
            if matched.is_some() {
                return Err(err(
                    "ambiguous_selector",
                    format!(
                        "multiple exact {kind} matches; narrow by parent or use id:<stable ID>"
                    ),
                ));
            }
            matched = Some(v);
        }
    }
    matched.ok_or_else(|| {
        err(
            "selector_not_found",
            format!("no exact {kind} match; use scope/list to resolve or id:<stable ID>"),
        )
    })
}
pub(super) fn first_prompt(q: &Value) -> Option<&str> {
    q["steps"].as_array()?.iter().take_while(|s|s["type"]!="answer")
        .find(|s|s["type"]=="text" && s["value"].as_str().is_some_and(|v|!v.is_empty()))?
        ["value"].as_str()
}
pub(super) fn catalog(origin: &str) -> Result<Value> {
    let v = request(origin, "/api/workspace", "GET", None)?;
    if v["schema_version"] != SCHEMA_VERSION {
        return Err(invalid_response("unsupported workspace catalog schema"));
    }
    if v["migrated"] == false {
        return Err(err(
            "migration_required",
            "activate the editor workspace explicitly before using convenience commands",
        ));
    }
    let drafts = v["drafts"]
        .as_array()
        .ok_or_else(|| invalid_response("missing workspace draft list"))?;
    let mut ids = BTreeSet::new();
    for d in drafts {
        check_draft(d, None, false)?;
        if !ids.insert(d["id"].as_str().expect("checked")) {
            return Err(invalid_response("duplicate draft IDs in catalog"));
        }
    }
    Ok(v)
}
pub(super) fn selected_pack<'a>(catalog: &'a Value, selector: &str) -> Result<&'a Value> {
    select(
        catalog["drafts"].as_array().expect("checked").iter(),
        selector,
        "pack",
    )
}
pub(super) fn get_snapshot(origin: &str, entry: &Value, expected: Option<u64>) -> Result<Value> {
    let id = entry["id"]
        .as_str()
        .filter(|id| draft_id(id))
        .ok_or_else(|| invalid_response("invalid catalog draft ID"))?;
    let rev = check_draft(entry, Some(id), false)?;
    if let Some(expected) = expected {
        if !(1..=MAX_REVISION).contains(&expected) {
            return Err(invalid_plan(
                "expected revision must be positive safe integer",
            ));
        }
        if expected != rev {
            return Err(conflict(
                "catalog revision differs from earlier preview",
                rev,
            ));
        }
    }
    let detail = request(origin, &format!("/api/workspace/drafts/{id}"), "GET", None)?;
    let found = check_draft(&detail, Some(id), true)?;
    if found != rev || detail["name"] != entry["name"] {
        return Err(conflict(
            "draft changed during discovery; re-run a fresh preview",
            found,
        ));
    }
    // A merger-only draft has no editable round hierarchy.
    validate_hierarchy(&detail)?;
    Ok(detail)
}
pub(super) fn conflict(message: &str, rev: u64) -> super::WorkspaceError {
    let mut e = err("revision_conflict", message);
    e.revision = Some(rev);
    e
}
pub(super) fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value]> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            invalid_response("selected draft has no valid current round/theme/question hierarchy")
        })
}
pub(super) fn id(v: &Value) -> Result<&str> {
    v["id"]
        .as_str()
        .filter(|v| stable_id(v))
        .ok_or_else(|| invalid_response("selected entity lacks a valid stable ID"))
}
fn validate_hierarchy(snapshot: &Value) -> Result<()> {
    let list = array(&snapshot["current"], "rounds")?;
    let mut ids = BTreeSet::new();
    for r in list {
        if !ids.insert(id(r)?) {
            return Err(invalid_response("duplicate entity ID in round hierarchy"));
        }
        for t in array(r, "themes")? {
            if !ids.insert(id(t)?) {
                return Err(invalid_response("duplicate entity ID in theme hierarchy"));
            }
            for q in array(t, "questions")? {
                if !ids.insert(id(q)?) {
                    return Err(invalid_response(
                        "duplicate entity ID in question hierarchy",
                    ));
                }
            }
        }
    }
    Ok(())
}
fn all_themes<'a>(rounds: &[&'a Value]) -> Result<Vec<&'a Value>> {
    let mut themes = Vec::new();
    for r in rounds {
        themes.extend(array(r, "themes")?);
    }
    Ok(themes)
}
fn all_questions<'a>(themes: &[&'a Value]) -> Result<Vec<&'a Value>> {
    let mut questions = Vec::new();
    for t in themes {
        questions.extend(array(t, "questions")?);
    }
    Ok(questions)
}
fn rounds<'a>(snapshot: &'a Value, selector: Option<&str>) -> Result<Vec<&'a Value>> {
    let list = array(&snapshot["current"], "rounds")?;
    if let Some(selector) = selector {
        Ok(vec![select(list, selector, "round")?])
    } else {
        Ok(list.iter().collect())
    }
}
fn themes<'a>(rounds: &[&'a Value], selector: Option<&str>) -> Result<Vec<&'a Value>> {
    let list = all_themes(rounds)?;
    if let Some(selector) = selector {
        Ok(vec![select(list, selector, "theme")?])
    } else {
        Ok(list)
    }
}
fn session_context(origin: &str, session: &str) -> Result<Value> {
    if !stable_id(session) {
        return Err(invalid_plan("invalid editor session"));
    }
    let path = format!(
        "/api/workspace/context?session={}",
        percent_encoding::utf8_percent_encode(session, percent_encoding::NON_ALPHANUMERIC)
    );
    let context = request(origin, &path, "GET", None)?;
    check_context(&context)?;
    if context.is_null()
        || context["session"].as_str() != Some(session)
        || context["draftId"].is_null()
    {
        return Err(err(
            "focus_unavailable",
            "explicit session has no focused draft; specify destination pack/round/theme instead",
        ));
    }
    Ok(context)
}
struct Pair {
    source: Value,
    target: Value,
    context: Option<Value>,
}
fn pair(origin: &str, common: &CopyCommon, profile: Option<&Profile>) -> Result<Pair> {
    if common.session.is_none() && common.to_pack.is_none() && profile.is_none() {
        return Err(invalid_plan(
            "explicit target pack, session, or matching-origin profile is required",
        ));
    }
    let context = common
        .session
        .as_deref()
        .map(|s| session_context(origin, s))
        .transpose()?;
    let c = catalog(origin)?;
    let source = selected_pack(&c, &common.from_pack)?;
    let target = if let Some(context) = &context {
        let draft = context["draftId"]
            .as_str()
            .ok_or_else(|| invalid_response("missing session draft"))?;
        selected_pack(&c, &format!("id:{draft}"))?
    } else {
        let selector = match &common.to_pack {
            Some(v) => v.clone(),
            None => profiles::require(profile)?.pack_selector()?,
        };
        selected_pack(&c, &selector)?
    };
    if source["id"] == target["id"] {
        return Err(invalid_plan(
            "cross-pack copy requires distinct source and target drafts",
        ));
    }
    Ok(Pair {
        source: get_snapshot(origin, source, common.expect_source_revision)?,
        target: get_snapshot(origin, target, common.expect_target_revision)?,
        context,
    })
}
fn context_id(context: &Value, key: &str) -> Result<String> {
    let value = context[key]
        .as_str()
        .filter(|s| stable_id(s))
        .ok_or_else(|| {
            err(
                "focus_unavailable",
                format!("explicit session lacks {key}; specify destination selectors"),
            )
        })?;
    Ok(format!("id:{value}"))
}
fn check_batch(items: &[String]) -> Result<()> {
    if items.is_empty() || items.len() > 128 {
        return Err(invalid_plan("copy batch requires 1–128 selectors"));
    }
    Ok(())
}
fn pricing_summary(value: &Value) -> Value {
    if !value.is_object() {
        return Value::Null;
    }
    let p = &value["pricing"];
    json!({"multiplier":value["multiplier"].as_u64(),"basePrice":p["basePrice"].as_u64(),"priceStep":p["priceStep"].as_u64(),"questions":p["questions"].as_u64(),"multiplyPrices":p["multiplyPrices"].as_bool()})
}
fn apply_copies(origin: &str, common: &CopyCommon, pair: &Pair, ops: &[Value]) -> Result<Value> {
    let draft = id(&pair.target)?;
    let src = id(&pair.source)?;
    let revision = check_draft(&pair.target, Some(draft), true)?;
    let source_revision = check_draft(&pair.source, Some(src), true)?;
    if let (Some(session), Some(original)) = (&common.session, &pair.context)
        && session_context(origin, session)? != *original
    {
        return Err(err(
            "focus_changed",
            "explicit editor focus changed during discovery; no operation submitted",
        ));
    }
    let response = apply_operations(origin, draft, revision, ops, !common.execute)?;
    let mut changes = Vec::new();
    for (i, c) in response["changes"]
        .as_array()
        .expect("apply response checked")
        .iter()
        .enumerate()
    {
        let op = &ops[i];
        let key = match op["op"].as_str().expect("validated") {
            "copyTheme" => "themeId",
            "copyRound" => "roundId",
            _ => "questionId",
        };
        if c["sourceDraftId"] != src
            || c["sourceRevision"] != source_revision
            || c["sourceId"] != op[key]
            || !c["targetId"].as_str().is_some_and(stable_id)
        {
            return Err(invalid_response(
                "copy result identity mismatch; inspect before retrying an execute",
            ));
        }
        let entity_count = c["ids"].as_array().map(Vec::len);
        let media_count = c["media"].as_array().map(Vec::len);
        let question_count = c["ids"]
            .as_array()
            .map(|v| v.iter().filter(|v| v["kind"] == "question").count());
        changes.push(json!({"operationIndex":i,"op":c["op"],"sourceId":c["sourceId"],"targetId":c["targetId"],
            "destinationId":c["destinationId"],"entityCount":entity_count,"questionCount":question_count,"mediaCount":media_count,
            "pricingPolicy":c["pricing"]["policy"],"sourcePricing":pricing_summary(&c["pricing"]["source"]),"targetPricing":pricing_summary(&c["pricing"]["target"]),"sourceOriginalImportId":c["sourceOriginalImportId"]}));
    }
    // The pinned plan is small and can be replayed via apply --plan - without
    // rediscovering names, or retained only in private agent output.
    success(
        json!({"dryRun":!common.execute,"source":{"id":src,"revision":source_revision},
        "target":{"id":draft,"previousRevision":revision,"revision":response["revision"]},"operationCount":ops.len(),"changes":changes,
        "plan":{"schema_version":SCHEMA_VERSION,"draft_id":draft,"revision":revision,"operations":ops}}),
    )
}
fn make_ops(
    items: Vec<&Value>,
    kind: &str,
    src: &Value,
    destination: Option<&str>,
) -> Result<Vec<Value>> {
    let mut ids = BTreeSet::new();
    let mut ops = Vec::new();
    for item in items {
        let item_id = id(item)?;
        if !ids.insert(item_id) {
            return Err(err(
                "duplicate_selector",
                "same source entity selected more than once",
            ));
        }
        let mut op = json!({"op":kind,"sourceDraftId":id(src)?,"sourceRevision":src["revision"]});
        match kind {
            "copyTheme" => {
                op["themeId"] = json!(item_id);
                op["targetRoundId"] = json!(destination.expect("theme destination"));
            }
            "copyQuestion" => {
                op["questionId"] = json!(item_id);
                op["targetThemeId"] = json!(destination.expect("question destination"));
            }
            _ => {
                op["roundId"] = json!(item_id);
            }
        }
        ops.push(op);
    }
    Ok(ops)
}
pub(super) fn copy_theme(
    origin: &str,
    args: CopyThemeArgs,
    profile: Option<&Profile>,
) -> Result<Value> {
    check_batch(&args.theme)?;
    if args.common.session.is_none() && args.to_round.is_none() && profile.is_none() {
        return Err(invalid_plan(
            "copy-theme requires --to-round with --to-pack, or explicit --session",
        ));
    }
    let pair = pair(origin, &args.common, profile)?;
    let source_rounds = rounds(&pair.source, args.from_round.as_deref())?;
    let list = all_themes(&source_rounds)?;
    let items = args
        .theme
        .iter()
        .map(|s| select(list.iter().copied(), s, "theme"))
        .collect::<Result<Vec<_>>>()?;
    let target_selector = if let Some(context) = &pair.context {
        context_id(context, "roundId")?
    } else {
        match args.to_round {
            Some(v) => v,
            None => profiles::require(profile)?.round_selector(id(&pair.target)?)?,
        }
    };
    let target_round = rounds(&pair.target, Some(&target_selector))?[0];
    let ops = make_ops(items, "copyTheme", &pair.source, Some(id(target_round)?))?;
    apply_copies(origin, &args.common, &pair, &ops)
}
pub(super) fn copy_question(
    origin: &str,
    args: CopyQuestionArgs,
    profile: Option<&Profile>,
) -> Result<Value> {
    check_batch(&args.question)?;
    if args.common.session.is_none() && args.to_theme.is_none() && profile.is_none() {
        return Err(invalid_plan(
            "copy-question requires --to-theme with --to-pack, or explicit --session",
        ));
    }
    let pair = pair(origin, &args.common, profile)?;
    let source_rounds = rounds(&pair.source, args.from_round.as_deref())?;
    let source_themes = themes(&source_rounds, args.from_theme.as_deref())?;
    let list = all_questions(&source_themes)?;
    let items = args
        .question
        .iter()
        .map(|s| select(list.iter().copied(), s, "question"))
        .collect::<Result<Vec<_>>>()?;
    let (to_round, to_theme) = if let Some(c) = &pair.context {
        (Some(context_id(c, "roundId")?), context_id(c, "themeId")?)
    } else {
        if let Some(theme) = args.to_theme {
            (args.to_round, theme)
        } else {
            let p = profiles::require(profile)?;
            let target_id = id(&pair.target)?;
            let round_selector = match args.to_round {
                Some(v) => v,
                None => p.round_selector(target_id)?,
            };
            let r = rounds(&pair.target, Some(&round_selector))?[0];
            (
                Some(format!("id:{}", id(r)?)),
                p.theme_selector(target_id, id(r)?)?,
            )
        }
    };
    let target_rounds = rounds(&pair.target, to_round.as_deref())?;
    let target_theme = themes(&target_rounds, Some(&to_theme))?[0];
    let ops = make_ops(items, "copyQuestion", &pair.source, Some(id(target_theme)?))?;
    apply_copies(origin, &args.common, &pair, &ops)
}
pub(super) fn copy_round(
    origin: &str,
    args: CopyRoundArgs,
    profile: Option<&Profile>,
) -> Result<Value> {
    check_batch(&args.round)?;
    let pair = pair(origin, &args.common, profile)?;
    let list = rounds(&pair.source, None)?;
    let items = args
        .round
        .iter()
        .map(|s| select(list.iter().copied(), s, "round"))
        .collect::<Result<Vec<_>>>()?;
    let ops = make_ops(items, "copyRound", &pair.source, None)?;
    apply_copies(origin, &args.common, &pair, &ops)
}
pub(super) fn scope(origin: &str, args: ScopeArgs, profile: Option<&Profile>) -> Result<Value> {
    let c = catalog(origin)?;
    let selector = match args.pack {
        Some(v) => v,
        None => profiles::require(profile)?.pack_selector()?,
    };
    let entry = selected_pack(&c, &selector)?;
    let snapshot = get_snapshot(origin, entry, None)?;
    let selected_rounds = rounds(&snapshot, args.round.as_deref())?;
    let selected_theme = if let Some(selector) = &args.theme {
        Some(id(select(
            all_themes(&selected_rounds)?,
            selector,
            "theme",
        )?)?)
    } else {
        None
    };
    let mut round_output = Vec::new();
    let mut entities = 0usize;
    for r in selected_rounds {
        let mut theme_output = Vec::new();
        for t in array(r, "themes")? {
            if selected_theme.is_some_and(|selected| id(t).ok() != Some(selected)) {
                continue;
            }
            let questions = array(t, "questions")?;
            let mut item = json!({"id":id(t)?,"name":t["name"],"questionCount":questions.len()});
            entities += 1;
            if args.questions {
                entities += questions.len();
                let mut out = Vec::new();
                for q in questions {
                    let preview = first_prompt(q).map(|p| p.chars().take(120).collect::<String>());
                    out.push(json!({"id":id(q)?,"price":q["price"],"type":q["type"],"promptPreview":preview}));
                }
                item["questions"] = json!(out);
            }
            if entities > 2000 {
                return Err(err(
                    "scope_too_large",
                    "narrow scope by round or theme before requesting more entries",
                ));
            }
            theme_output.push(item);
        }
        if selected_theme.is_none() || !theme_output.is_empty() {
            round_output
                .push(json!({"id":id(r)?,"name":r["name"],"type":r["type"],"themes":theme_output}));
        }
    }
    let output = json!({"draft":{"id":id(&snapshot)?,"name":snapshot["name"],"revision":snapshot["revision"]},"rounds":round_output});
    if output.to_string().len() > 1024 * 1024 {
        return Err(err(
            "scope_too_large",
            "narrow scope by round or theme to keep output bounded",
        ));
    }
    success(output)
}
