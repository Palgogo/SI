//! Revision-pinned round management; browser focus never edits pack content.
use super::convenience::{array, catalog, get_snapshot, id, select, selected_pack};
use super::profiles::{self, Profile};
use super::{
    Result, apply_operations, check_context, err, invalid_plan, invalid_response, request,
    stable_id, success,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};

#[derive(Args)]
pub(super) struct RoundArgs {
    #[command(subcommand)]
    command: RoundCommand,
}
#[derive(Clone, ValueEnum)]
enum RoundType {
    Standard,
    Final,
    Interlude,
}
impl RoundType {
    fn wire(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Final => "final",
            Self::Interlude => "interlude",
        }
    }
}
#[derive(Args)]
pub(super) struct Mutation {
    /// Exact pack name, id:<draft ID>, or a raw stable draft ID.
    pack: Option<String>,
    #[arg(long)]
    revision: Option<u64>,
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    #[arg(long)]
    pub(super) execute: bool,
}
#[derive(Subcommand)]
enum RoundCommand {
    /// List round IDs, names, types and theme/question counts.
    List { pack: Option<String> },
    /// Add an empty round (before an existing final). Preview by default.
    Create {
        #[command(flatten)]
        common: Mutation,
        #[arg(long)]
        name: String,
        #[arg(long = "type", value_enum, default_value = "standard")]
        kind: RoundType,
        /// Shorthand for --type final.
        #[arg(long = "final", conflicts_with = "kind")]
        final_round: bool,
    },
    /// Select an existing round by exact name or id:<round ID> in an explicit active editor session.
    #[command(visible_alias = "focus")]
    Select {
        pack: Option<String>,
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        session: String,
    },
    /// Rename an existing round. Preview by default.
    Rename {
        #[command(flatten)]
        common: Mutation,
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        name: String,
    },
    /// Remove an entire round (with all themes and questions). Preview by default; undo via history.
    Delete {
        #[command(flatten)]
        common: Mutation,
        #[arg(long)]
        round: Option<String>,
    },
}
pub(super) fn valid_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.encode_utf16().count() <= 150
        && !s.chars().any(|c| c.is_ascii_control())
}
pub(super) fn validate_operation(op: &Value) -> std::result::Result<(), &'static str> {
    let obj = op.as_object().ok_or("must be an object")?;
    match op["op"].as_str() {
        Some("createRound")
            if obj.len() == 3
                && op["name"].as_str().is_some_and(valid_name)
                && matches!(
                    op["type"].as_str(),
                    Some("standard" | "final" | "interlude")
                ) =>
        {
            Ok(())
        }
        Some("deleteRound") if obj.len() == 2 && op["roundId"].as_str().is_some_and(stable_id) => {
            Ok(())
        }
        _ => Err("invalid round operation"),
    }
}
// Existing convention recognizes id: selectors, and raw stable IDs are
// accepted only on an exact unique match (never choose between ID and name).
pub(super) fn entity<'a>(items: &'a [Value], selector: &str, kind: &str) -> Result<&'a Value> {
    if selector.starts_with("id:") || selector.starts_with("name:") {
        return select(items, selector, kind);
    }
    let matching: Vec<_> = items
        .iter()
        .filter(|v| v["id"].as_str() == Some(selector) || v["name"].as_str() == Some(selector))
        .collect();
    if matching.len() > 1 {
        return Err(err(
            "ambiguous_selector",
            "multiple exact matches; use id:<stable ID>",
        ));
    }
    matching
        .first()
        .copied()
        .ok_or_else(|| err("selector_not_found", "no exact match; run round list"))
}
fn snapshot(origin: &str, pack: &str, revision: Option<u64>) -> Result<Value> {
    let cat = catalog(origin)?;
    let entry = if pack.starts_with("id:") || pack.starts_with("name:") {
        selected_pack(&cat, pack)?
    } else {
        entity(array(&cat, "drafts")?, pack, "pack")?
    };
    get_snapshot(origin, entry, revision)
}
pub(super) fn selected_round<'a>(snapshot: &'a Value, selector: &str) -> Result<&'a Value> {
    entity(array(&snapshot["current"], "rounds")?, selector, "round")
}
fn pack_selector(pack: Option<&str>, profile: Option<&Profile>) -> Result<String> {
    match pack {
        Some(v) => Ok(v.to_owned()),
        None => profiles::require(profile)?.pack_selector(),
    }
}
pub(super) fn round_selector(
    round: Option<&str>,
    profile: Option<&Profile>,
    snap: &Value,
) -> Result<String> {
    match round {
        Some(v) => Ok(v.to_owned()),
        None => profiles::require(profile)?.round_selector(id(snap)?),
    }
}
pub(super) fn mutation_snapshot(
    origin: &str,
    common: &Mutation,
    profile: Option<&Profile>,
) -> Result<Value> {
    if common.revision.is_none() && profile.is_none() {
        return Err(invalid_plan(
            "explicit --revision required without a configured profile",
        ));
    }
    let selector = pack_selector(common.pack.as_deref(), profile)?;
    // A profile may fill the revision only for that selected pack; a different
    // explicitly provided pack must retain the prior explicit revision guard.
    let snap = snapshot(origin, &selector, common.revision)?;
    if common.revision.is_none() && profiles::require(profile)?.draft_id()? != id(&snap)? {
        return Err(err(
            "profile_parent_mismatch",
            "explicit pack differs from profile; provide --revision",
        ));
    }
    Ok(snap)
}
fn mutate(origin: &str, common: &Mutation, snap: &Value, op: Value) -> Result<Value> {
    let revision = super::check_draft(snap, Some(id(snap)?), true)?;
    let result = apply_operations(origin, id(snap)?, revision, &[op], !common.execute)?;
    if common.pack.is_none() || common.revision.is_none() {
        success(
            json!({"id":id(snap)?,"previousRevision":revision,"revision":result["revision"],"dryRun":result["dryRun"],"changes":result["changes"]}),
        )
    } else {
        Ok(result)
    }
}
pub(super) fn run(origin: &str, args: RoundArgs, profile: Option<&Profile>) -> Result<Value> {
    match args.command {
        RoundCommand::List { pack } => {
            let snap = snapshot(origin, &pack_selector(pack.as_deref(), profile)?, None)?;
            let mut list = Vec::new();
            for r in array(&snap["current"], "rounds")? {
                let themes = array(r, "themes")?;
                let questions = themes
                    .iter()
                    .map(|t| array(t, "questions").map(|q| q.len()))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .sum::<usize>();
                list.push(json!({"id":id(r)?,"name":r["name"],"type":r["type"],"themeCount":themes.len(),"questionCount":questions}));
            }
            success(
                json!({"draft":{"id":id(&snap)?,"name":snap["name"],"revision":snap["revision"]},"rounds":list}),
            )
        }
        RoundCommand::Create {
            common,
            name,
            kind,
            final_round,
        } => {
            if !valid_name(&name) {
                return Err(invalid_plan(
                    "round name must contain 1–150 visible characters",
                ));
            }
            let snap = mutation_snapshot(origin, &common, profile)?;
            mutate(
                origin,
                &common,
                &snap,
                json!({"op":"createRound","name":name,"type":if final_round{"final"}else{kind.wire()}}),
            )
        }
        RoundCommand::Rename {
            common,
            round,
            name,
        } => {
            if !valid_name(&name) {
                return Err(invalid_plan(
                    "round name must contain 1–150 visible characters",
                ));
            }
            let snap = mutation_snapshot(origin, &common, profile)?;
            mutate(
                origin,
                &common,
                &snap,
                json!({"op":"setRound","roundId":id(selected_round(&snap,&round_selector(round.as_deref(),profile,&snap)?)?)?,"fields":{"name":name}}),
            )
        }
        RoundCommand::Delete { common, round } => {
            let snap = mutation_snapshot(origin, &common, profile)?;
            mutate(
                origin,
                &common,
                &snap,
                json!({"op":"deleteRound","roundId":id(selected_round(&snap,&round_selector(round.as_deref(),profile,&snap)?)?)?}),
            )
        }
        RoundCommand::Select {
            pack,
            round,
            session,
        } => {
            if !stable_id(&session) {
                return Err(invalid_plan("invalid editor session ID"));
            }
            let path = format!(
                "/api/workspace/context?session={}",
                percent_encoding::utf8_percent_encode(&session, percent_encoding::NON_ALPHANUMERIC)
            );
            let registered = request(origin, &path, "GET", None)?;
            check_context(&registered)?;
            if registered["session"].as_str() != Some(session.as_str()) {
                return Err(err(
                    "session_not_found",
                    "select requires a registered browser session; run context after opening a pack",
                ));
            }
            let snap = snapshot(origin, &pack_selector(pack.as_deref(), profile)?, None)?;
            let requested = json!({"session":session,"draftId":id(&snap)?,"roundId":id(selected_round(&snap,&round_selector(round.as_deref(),profile,&snap)?)?)?,"themeId":null,"questionId":null});
            let body = request(origin, "/api/workspace/context", "PUT", Some(&requested))?;
            check_context(&body)?;
            if body != requested {
                return Err(invalid_response(
                    "focus response differs from requested context",
                ));
            }
            success(json!({"context":body}))
        }
    }
}
