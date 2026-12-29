//! Explicit, local, private agent profiles. Stored IDs are selectors, never
//! authority to replay a write. Re-resolve the live revision before each edit.
use super::convenience::{array, catalog, first_prompt, get_snapshot, id, select, selected_pack};
use super::{
    DEFAULT_URL, Result, SCHEMA_VERSION, check_draft, draft_id, err, invalid_plan,
    invalid_response, stable_id, success, trusted_origin,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

const MAX_PROFILE: u64 = 64 * 1024;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    pub(super) id: String,
    name: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    schema_version: u64,
    pub(super) origin: String,
    pub(super) pack: Option<Selection>,
    pub(super) round: Option<Selection>,
    pub(super) theme: Option<Selection>,
    pub(super) question: Option<Selection>,
    // Feedback only; this is never used as an implicit write precondition.
    last_observed_revision: Option<u64>,
}
impl Profile {
    fn new(origin: String) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            origin,
            pack: None,
            round: None,
            theme: None,
            question: None,
            last_observed_revision: None,
        }
    }
    fn clear(&mut self, level: Level) {
        match level {
            Level::All | Level::Pack => {
                self.pack = None;
                self.round = None;
                self.theme = None;
                self.question = None;
                self.last_observed_revision = None;
            }
            Level::Round => {
                self.round = None;
                self.theme = None;
                self.question = None;
            }
            Level::Theme => {
                self.theme = None;
                self.question = None;
            }
            Level::Question => self.question = None,
        }
    }
    pub(super) fn pack_selector(&self) -> Result<String> {
        self.pack
            .as_ref()
            .map(|p| format!("id:{}", p.id))
            .ok_or_else(|| {
                err(
                    "profile_selection_missing",
                    "profile has no selected pack; run profile set --pack NAME",
                )
            })
    }
    pub(super) fn draft_id(&self) -> Result<String> {
        self.pack
            .as_ref()
            .map(|p| p.id.clone())
            .ok_or_else(|| err("profile_selection_missing", "profile has no selected pack"))
    }
    pub(super) fn round_selector(&self, draft: &str) -> Result<String> {
        self.same_pack(draft)?;
        self.round
            .as_ref()
            .map(|p| format!("id:{}", p.id))
            .ok_or_else(|| {
                err(
                    "profile_selection_missing",
                    "profile has no selected round; run profile set --round NAME",
                )
            })
    }
    pub(super) fn theme_selector(&self, draft: &str, round: &str) -> Result<String> {
        self.same_pack(draft)?;
        if self.round.as_ref().is_none_or(|r| r.id != round) {
            return Err(err(
                "profile_parent_mismatch",
                "explicit round is not the profile round; provide an explicit theme",
            ));
        }
        self.theme
            .as_ref()
            .map(|p| format!("id:{}", p.id))
            .ok_or_else(|| {
                err(
                    "profile_selection_missing",
                    "profile has no selected theme; run profile set --theme NAME",
                )
            })
    }
    pub(super) fn question_id(&self, draft: &str) -> Result<String> {
        self.same_pack(draft)?;
        self.question.as_ref().map(|p| p.id.clone()).ok_or_else(|| {
            err(
                "profile_selection_missing",
                "profile has no selected question; run profile set --question ID or price:NUMBER",
            )
        })
    }
    fn same_pack(&self, draft: &str) -> Result<()> {
        if self.pack.as_ref().is_none_or(|p| p.id != draft) {
            return Err(err(
                "profile_parent_mismatch",
                "explicit destination is not the profile pack; provide explicit descendants",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, ValueEnum)]
enum Level {
    All,
    Pack,
    Round,
    Theme,
    Question,
}
#[derive(Args)]
pub(super) struct ProfileArgs {
    #[command(subcommand)]
    command: ProfileCommand,
}
#[derive(Subcommand)]
enum ProfileCommand {
    /// Set/update this explicitly named profile (local only; reads live catalog).
    Set {
        #[arg(long)]
        pack: Option<String>,
        #[arg(long)]
        round: Option<String>,
        #[arg(long)]
        theme: Option<String>,
        /// Exact first clue text, price:<integer> or id:<stable question ID>.
        #[arg(long)]
        question: Option<String>,
    },
    /// Show saved context; by default re-resolve live names and revision, without writing.
    Show {
        /// Show stored IDs/labels only (offline).
        #[arg(long)]
        stored: bool,
    },
    /// Clear a selected level and all descendants locally; does not delete any workspace data.
    Clear {
        #[arg(long, value_enum, default_value = "all")]
        level: Level,
    },
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
pub(super) fn chosen_name(explicit: Option<&str>) -> Result<Option<String>> {
    let name = if let Some(value) = explicit {
        Some(value.to_owned())
    } else {
        match std::env::var("SIQ_WORKSPACE_PROFILE") {
            Ok(v) => Some(v),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => {
                return Err(invalid_plan(
                    "profile name environment variable is not UTF-8",
                ));
            }
        }
    };
    if name.as_deref().is_some_and(|s| !valid_name(s)) {
        return Err(invalid_plan(
            "profile name must be 1–64 ASCII letters, digits, dot, underscore or hyphen (not . or ..)",
        ));
    }
    Ok(name)
}
fn dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("SIQ_WORKSPACE_PROFILE_DIR") {
        return Ok(PathBuf::from(path));
    }
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| {
            err(
                "profile_io",
                "set XDG_CONFIG_HOME or HOME to use local profiles",
            )
        })?;
    Ok(root.join("siq-pack").join("profiles"))
}
fn path(name: &str) -> Result<PathBuf> {
    if !valid_name(name) {
        return Err(invalid_plan("invalid profile name"));
    }
    Ok(dir()?.join(format!("{name}.json")))
}
fn check(p: &Profile) -> Result<()> {
    if p.schema_version != SCHEMA_VERSION || trusted_origin(&p.origin, true)? != p.origin {
        return Err(err(
            "invalid_profile",
            "unsupported profile version or unsafe server origin",
        ));
    }
    if p.pack.as_ref().is_some_and(|s| !draft_id(&s.id))
        || [&p.round, &p.theme, &p.question]
            .iter()
            .any(|s| s.as_ref().is_some_and(|s| !stable_id(&s.id)))
        || p.pack.is_none()
            && (p.round.is_some()
                || p.theme.is_some()
                || p.question.is_some()
                || p.last_observed_revision.is_some())
        || p.round.is_none() && (p.theme.is_some() || p.question.is_some())
        || p.theme.is_none() && p.question.is_some()
        || p.last_observed_revision
            .is_some_and(|n| n == 0 || n > super::MAX_REVISION)
    {
        return Err(err("invalid_profile", "invalid saved context hierarchy"));
    }
    Ok(())
}
pub(super) fn load(name: &str) -> Result<Option<Profile>> {
    let p = path(name)?;
    let meta = match fs::symlink_metadata(&p) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err("profile_io", format!("inspect profile: {e}"))),
    };
    if !meta.is_file() || meta.len() > MAX_PROFILE {
        return Err(err(
            "invalid_profile",
            "profile must be a regular, non-symlink file <=64 KiB",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(&p)
        .map_err(|e| err("profile_io", format!("open profile: {e}")))?
        .take(MAX_PROFILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| err("profile_io", format!("read profile: {e}")))?;
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(err("invalid_profile", "profile exceeds size limit"));
    }
    let profile: Profile = serde_json::from_slice(&bytes)
        .map_err(|_| err("invalid_profile", "malformed profile JSON"))?;
    check(&profile)?;
    Ok(Some(profile))
}
fn save(name: &str, p: &Profile) -> Result<()> {
    check(p)?;
    let target = path(name)?;
    let parent = target.parent().expect("profile path parent");
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(parent)
        .map_err(|e| err("profile_io", format!("create profile directory: {e}")))?;
    if let Ok(meta) = fs::symlink_metadata(&target)
        && !meta.is_file()
    {
        return Err(err(
            "invalid_profile",
            "refuse replacing a non-regular profile file",
        ));
    }
    let bytes = serde_json::to_vec_pretty(p).map_err(|e| err("profile_io", e.to_string()))?;
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(err("invalid_profile", "profile exceeds size limit"));
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| err("profile_io", e.to_string()))?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file_mut().sync_all())
        .map_err(|e| err("profile_io", e.to_string()))?;
    temp.persist(&target)
        .map_err(|e| err("profile_io", e.error.to_string()))?;
    Ok(())
}
fn selection(value: &Value, question: bool) -> Result<Selection> {
    let label = if question {
        first_prompt(value)
            .map(|p| p.chars().take(120).collect())
            .unwrap_or_else(|| format!("Question {}", value["price"]))
    } else {
        value["name"]
            .as_str()
            .ok_or_else(|| invalid_response("selected entity lacks display name"))?
            .chars()
            .take(512)
            .collect()
    };
    Ok(Selection {
        id: id(value)?.to_owned(),
        name: label,
    })
}
fn live_profile(
    origin: &str,
    mut p: Profile,
    pack: Option<String>,
    round: Option<String>,
    theme: Option<String>,
    question: Option<String>,
) -> Result<Profile> {
    if pack.is_none() && p.pack.is_none() {
        if round.is_some() || theme.is_some() || question.is_some() {
            return Err(invalid_plan("select a pack before selecting a descendant"));
        }
        return Ok(p);
    }
    let selector = match pack {
        Some(v) => v,
        None => p.pack_selector()?,
    };
    let c = catalog(origin)?;
    let entry = selected_pack(&c, &selector)?;
    let doc = get_snapshot(origin, entry, None)?;
    let selected = selection(entry, false)?;
    if p.pack.as_ref().is_none_or(|prior| prior.id != selected.id) {
        p.clear(Level::Pack);
    }
    p.pack = Some(selected);
    p.last_observed_revision = Some(check_draft(&doc, None, true)?);
    let list = array(&doc["current"], "rounds")?;
    let selected_round = if let Some(selector) =
        round.or_else(|| p.round.as_ref().map(|s| format!("id:{}", s.id)))
    {
        let value = select(list, &selector, "round")?;
        let chosen = selection(value, false)?;
        if p.round.as_ref().is_none_or(|s| s.id != chosen.id) {
            p.clear(Level::Round);
        }
        p.round = Some(chosen);
        Some(value)
    } else {
        None
    };
    let selected_theme = if let Some(selector) =
        theme.or_else(|| p.theme.as_ref().map(|s| format!("id:{}", s.id)))
    {
        let r = selected_round
            .ok_or_else(|| invalid_plan("select a round before selecting a theme"))?;
        let value = select(array(r, "themes")?, &selector, "theme")?;
        let chosen = selection(value, false)?;
        if p.theme.as_ref().is_none_or(|s| s.id != chosen.id) {
            p.clear(Level::Theme);
        }
        p.theme = Some(chosen);
        Some(value)
    } else {
        None
    };
    if let Some(selector) = question.or_else(|| p.question.as_ref().map(|s| format!("id:{}", s.id)))
    {
        let t = selected_theme
            .ok_or_else(|| invalid_plan("select a theme before selecting a question"))?;
        let value = select(array(t, "questions")?, &selector, "question")?;
        p.question = Some(selection(value, true)?);
    }
    Ok(p)
}
fn result(name: &str, p: Profile, live: bool) -> Result<Value> {
    success(json!({"profile":name,"live":live,"context":p}))
}
pub(super) fn run(
    args: ProfileArgs,
    name: Option<String>,
    url: Option<&str>,
    allow_remote: bool,
) -> Result<Value> {
    let name = name.ok_or_else(|| {
        invalid_plan("profile commands require --profile NAME or SIQ_WORKSPACE_PROFILE")
    })?;
    let saved = load(&name)?;
    match args.command {
        ProfileCommand::Set {
            pack,
            round,
            theme,
            question,
        } => {
            let value = url
                .or(saved.as_ref().map(|p| p.origin.as_str()))
                .unwrap_or(DEFAULT_URL);
            let origin = trusted_origin(value, allow_remote)?;
            let p = saved
                .filter(|p| p.origin == origin)
                .unwrap_or_else(|| Profile::new(origin.clone()));
            let updated = live_profile(&origin, p, pack, round, theme, question)?;
            save(&name, &updated)?;
            result(&name, updated, true)
        }
        ProfileCommand::Show { stored } => {
            let p = saved
                .ok_or_else(|| err("profile_not_found", "profile not found; run profile set"))?;
            if stored {
                return result(&name, p, false);
            }
            let origin = trusted_origin(url.unwrap_or(&p.origin), allow_remote)?;
            if origin != p.origin {
                return Err(err(
                    "profile_origin_mismatch",
                    "profile selection belongs to another origin; use profile set with new URL",
                ));
            }
            let current = live_profile(&origin, p, None, None, None, None)?;
            result(&name, current, true)
        }
        ProfileCommand::Clear { level } => {
            let mut p = saved.ok_or_else(|| err("profile_not_found", "profile not found"))?;
            p.clear(level);
            save(&name, &p)?;
            result(&name, p, false)
        }
    }
}
// Resolve an explicitly selected or profile-derived question and a fresh
// revision. Validate the entire saved ancestry, not only the question ID.
pub(super) fn question_snapshot(
    origin: &str,
    p: &Profile,
    explicit_draft: Option<&str>,
    explicit_revision: Option<u64>,
    explicit_question: Option<&str>,
) -> Result<(String, u64, String)> {
    let draft = match explicit_draft {
        Some(d) => d.to_owned(),
        None => p.draft_id()?,
    };
    if !draft_id(&draft) {
        return Err(invalid_plan("invalid destination draft ID"));
    }
    let c = catalog(origin)?;
    let entry = selected_pack(&c, &format!("id:{draft}"))?;
    let doc = get_snapshot(origin, entry, explicit_revision)?;
    let revision = check_draft(&doc, Some(&draft), true)?;
    let question = if let Some(q) = explicit_question {
        q.to_owned()
    } else {
        let question = p.question_id(&draft)?;
        let round = p.round_selector(&draft)?;
        let r = select(array(&doc["current"], "rounds")?, &round, "round")?;
        let theme = p.theme_selector(&draft, id(r)?)?;
        let t = select(array(r, "themes")?, &theme, "theme")?;
        select(
            array(t, "questions")?,
            &format!("id:{question}"),
            "question",
        )?;
        question
    };
    if !stable_id(&question) {
        return Err(invalid_plan("invalid question ID"));
    }
    Ok((draft, revision, question))
}
pub(super) fn require(profile: Option<&Profile>) -> Result<&Profile> {
    profile.ok_or_else(|| {
        invalid_plan("provide explicit selectors or set an explicit workspace profile")
    })
}
