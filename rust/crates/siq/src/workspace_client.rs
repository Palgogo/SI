//! Opt-in client of the trusted local Quiz Workspace API. Offline pack
//! commands never use this module or require curl.
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::Ipv6Addr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[path = "workspace_client/convenience.rs"]
mod convenience;

#[path = "workspace_client/media.rs"]
mod media;

#[path = "workspace_client/rounds.rs"]
mod rounds;

#[path = "workspace_client/profiles.rs"]
mod profiles;

#[path = "workspace_client/question_edit.rs"]
mod question_edit;

#[path = "workspace_client/creation.rs"]
mod creation;

const DEFAULT_URL: &str = "http://127.0.0.1:4173";
const SCHEMA_VERSION: u64 = 1;
const MAX_PLAN: u64 = 1024 * 1024;
const MAX_RESPONSE: u64 = 64 * 1024 * 1024;
const MAX_EXPORT: u64 = 250 * 1024 * 1024;
const MAX_DIFF_CHANGES: usize = 1000;
const MAX_REVISION: u64 = (1 << 53) - 1;
const PLAN_SCHEMA: &str = include_str!("../../../docs/siq-pack-workspace.schema.json");
const AGENT_HELP: &str = include_str!("../../../docs/siq-pack-workspace.md");

#[derive(Args)]
pub struct WorkspaceArgs {
    /// Trusted workspace origin (no path, credentials, query or fragment; loopback default without a profile).
    #[arg(long, global = true)]
    url: Option<String>,
    /// Explicit named local workspace profile (or SIQ_WORKSPACE_PROFILE); no implicit global context.
    #[arg(long, global = true)]
    profile: Option<String>,
    /// Explicitly trust a non-loopback HTTPS origin (TLS verification remains on).
    #[arg(long, global = true)]
    allow_remote: bool,
    #[command(subcommand)]
    command: WorkspaceCommand,
}

#[derive(Subcommand)]
enum WorkspaceCommand {
    /// Manage explicitly named local workspace context (no server writes).
    #[command(visible_alias = "p")]
    Profile(profiles::ProfileArgs),
    /// Revision-pinned question edits with optional explicit local profile defaults.
    #[command(visible_alias = "q")]
    Question(question_edit::QuestionArgs),
    /// Create an empty theme in a selected round, preview by default.
    #[command(visible_alias = "t")]
    Theme(creation::ThemeArgs),
    /// List draft stable IDs, names, revisions and active editor context.
    List,
    /// Inspect one draft by its stable ID; output may contain private quiz data.
    Inspect {
        id: String,
        /// Inspect an immutable retained revision instead of the current draft.
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Read the editor's last active draft/round/theme/question context.
    Context {
        /// Read this explicit editor session; unavailable sessions return null.
        #[arg(long)]
        session: Option<String>,
    },
    /// Request editor focus in an explicit active session; does not edit draft content.
    Focus {
        id: String,
        #[arg(long)]
        session: String,
        #[arg(long)]
        round_id: Option<String>,
        #[arg(long, requires = "round_id")]
        theme_id: Option<String>,
        #[arg(long, requires = "theme_id")]
        question_id: Option<String>,
    },
    /// Validate or apply a revision-pinned operation plan. Defaults to dry-run.
    Apply {
        /// Local plan path, or "-" for bounded JSON on stdin.
        #[arg(long)]
        plan: PathBuf,
        /// Explicitly preview without saving (the default).
        #[arg(long, conflicts_with = "execute")]
        dry_run: bool,
        /// Commit the complete plan once, using its pinned target revision.
        #[arg(long)]
        execute: bool,
    },
    /// Copy one or more exact themes from another open pack in one atomic plan.
    CopyTheme(convenience::CopyThemeArgs),
    /// Copy one or more exact questions from another open pack in one atomic plan.
    CopyQuestion(convenience::CopyQuestionArgs),
    /// Copy one or more exact rounds from another open pack in one atomic plan.
    CopyRound(convenience::CopyRoundArgs),
    /// Compact read-only discovery of one pack/round/theme without private answers.
    Scope(convenience::ScopeArgs),

    /// Insert or replace local image/audio/video files in the live workspace.
    #[command(visible_alias = "m")]
    Media(media::MediaArgs),
    /// List, create, select, rename or delete rounds in an existing draft.
    #[command(visible_alias = "r")]
    Round(rounds::RoundArgs),
    /// List retained prior committed revisions of a draft.
    History { id: String },
    /// Compare a pinned current revision with an older retained revision, read-only.
    Diff {
        id: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        from_revision: u64,
    },
    /// Download a revision-pinned SIQ export to a NEW local file (no server mutation).
    Export {
        id: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        output: PathBuf,
    },
    /// Preview or restore a retained revision as a new revision. Defaults to dry-run.
    #[command(visible_alias = "undo")]
    Restore {
        id: String,
        /// Current target revision from inspect/history.
        #[arg(long)]
        revision: u64,
        /// Retained historical revision to restore.
        #[arg(long)]
        restore_revision: u64,
        #[arg(long, conflicts_with = "execute")]
        dry_run: bool,
        /// Commit the restoration once, creating a new monotonic revision.
        #[arg(long)]
        execute: bool,
    },
    /// Print JSON Schema for an editable workspace plan (no connection).
    Schema,
    /// Print machine-readable agent instructions (no connection).
    AgentHelp,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceError {
    code: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation_index: Option<u64>,
}
type Result<T> = std::result::Result<T, WorkspaceError>;
fn err(code: &'static str, message: impl Into<String>) -> WorkspaceError {
    WorkspaceError {
        code,
        message: message.into(),
        http_status: None,
        revision: None,
        server_code: None,
        operation_index: None,
    }
}
fn invalid_plan(message: impl Into<String>) -> WorkspaceError {
    err("invalid_workspace_plan", message)
}
fn invalid_url(message: impl Into<String>) -> WorkspaceError {
    err("invalid_workspace_url", message)
}
fn invalid_response(message: impl Into<String>) -> WorkspaceError {
    err("workspace_response", message)
}

// Restrict input to an HTTP origin; never let curl interpret credentials,
// globbing, paths, alternate protocols, queries, or option-like input.
fn trusted_origin(input: &str, allow_remote: bool) -> Result<String> {
    let (scheme, authority) = input
        .split_once("://")
        .ok_or_else(|| invalid_url("expected http:// or https:// workspace origin"))?;
    if !matches!(scheme, "http" | "https") {
        return Err(invalid_url("only HTTP(S) workspace origins are accepted"));
    }
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.is_empty()
        || authority.bytes().any(|b| {
            b.is_ascii_control()
                || b.is_ascii_whitespace()
                || matches!(b, b'/' | b'\\' | b'?' | b'#' | b'@' | b'%')
        })
    {
        return Err(invalid_url(
            "workspace origin cannot contain credentials, paths, queries or fragments",
        ));
    }
    let (host, port, ipv6) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or_else(|| invalid_url("invalid bracketed IPv6 host"))?;
        host.parse::<Ipv6Addr>()
            .map_err(|_| invalid_url("invalid IPv6 host"))?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(
                tail.strip_prefix(':')
                    .ok_or_else(|| invalid_url("invalid port"))?,
            )
        };
        (host, port, true)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if host.is_empty()
            || host.len() > 253
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(invalid_url("invalid host"));
        }
        (host, port, false)
    };
    let port = match port {
        None => String::new(),
        Some(p) => {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid_url("invalid port"));
            }
            let p = p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| invalid_url("invalid port"))?;
            format!(":{p}")
        }
    };
    let local = if ipv6 {
        host.parse::<Ipv6Addr>()
            .is_ok_and(|addr| addr.is_loopback())
    } else {
        host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")
    };
    if !local && (scheme != "https" || !allow_remote) {
        return Err(invalid_url(
            "remote workspace origins require explicit --allow-remote and HTTPS; use a loopback SSH tunnel for HTTP",
        ));
    }
    let host = if ipv6 {
        format!("[{host}]")
    } else if scheme == "http" && host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1".to_owned()
    } else {
        host.to_ascii_lowercase()
    };
    Ok(format!("{scheme}://{host}{port}"))
}
fn draft_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn stable_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= 256 && !id.chars().any(char::is_control)
}
fn revision(value: &Value) -> Option<u64> {
    value.as_u64().filter(|n| (1..=MAX_REVISION).contains(n))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    schema_version: u64,
    draft_id: String,
    revision: u64,
    // Optional human provenance/rationale. Not sent to the server.
    #[serde(rename = "description")]
    _description: Option<String>,
    operations: Vec<Value>,
}
fn read_plan(path: &Path) -> Result<Plan> {
    let mut bytes = Vec::new();
    if path == Path::new("-") {
        std::io::stdin()
            .lock()
            .take(MAX_PLAN + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid_plan(format!("read stdin plan: {e}")))?;
    } else {
        let meta = fs::metadata(path).map_err(|e| invalid_plan(format!("open plan: {e}")))?;
        if !meta.is_file() || meta.len() > MAX_PLAN {
            return Err(invalid_plan("plan must be a regular file <= 1 MiB"));
        }
        let file = File::open(path).map_err(|e| invalid_plan(format!("open plan: {e}")))?;
        if !file
            .metadata()
            .map_err(|e| invalid_plan(format!("inspect plan: {e}")))?
            .is_file()
        {
            return Err(invalid_plan("plan must be a regular file"));
        }
        file.take(MAX_PLAN + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid_plan(format!("read plan: {e}")))?;
    }
    if bytes.len() as u64 > MAX_PLAN {
        return Err(invalid_plan("plan exceeds 1 MiB"));
    }
    let plan: Plan =
        serde_json::from_slice(&bytes).map_err(|e| invalid_plan(format!("parse plan: {e}")))?;
    if plan.schema_version != SCHEMA_VERSION {
        return Err(invalid_plan("unsupported workspace plan schema_version"));
    }
    if !draft_id(&plan.draft_id) || !(1..=MAX_REVISION).contains(&plan.revision) {
        return Err(invalid_plan(
            "valid draft_id and positive safe revision required",
        ));
    }
    if plan.operations.is_empty() || plan.operations.len() > 128 {
        return Err(invalid_plan("plan requires 1–128 operations"));
    }
    for (i, operation) in plan.operations.iter().enumerate() {
        validate_operation(operation)
            .map_err(|e| invalid_plan(format!("operation {}: {e}", i + 1)))?;
    }
    Ok(plan)
}
fn validate_operation(operation: &Value) -> std::result::Result<(), &'static str> {
    let obj = operation.as_object().ok_or("must be an object")?;
    let op = obj.get("op").and_then(Value::as_str).ok_or("missing op")?;
    if matches!(op, "createRound" | "deleteRound") {
        return rounds::validate_operation(operation);
    }
    if matches!(op, "createTheme" | "createQuestion") {
        return creation::validate_operation(operation);
    }
    if op == "insertRevealText" {
        return question_edit::validate_reveal_operation(operation);
    }
    if matches!(op, "insertMedia" | "replaceMedia" | "reuseMedia") {
        return media::validate_operation(operation);
    }
    let keys: &[&str] = match op {
        "setPack" => &["op", "packId", "fields"],
        "setRound" => &["op", "roundId", "fields"],
        "setTheme" => &["op", "themeId", "fields"],
        "setQuestion" => &["op", "questionId", "fields"],
        "setStep" => &["op", "questionId", "stepId", "fields"],
        "setAnswerDuration" => &["op", "questionId", "duration"],
        "copyQuestion" => &[
            "op",
            "sourceDraftId",
            "sourceRevision",
            "questionId",
            "targetThemeId",
        ],
        "copyTheme" => &[
            "op",
            "sourceDraftId",
            "sourceRevision",
            "themeId",
            "targetRoundId",
        ],
        "copyRound" => &["op", "sourceDraftId", "sourceRevision", "roundId"],
        _ => return Err("unsupported operation"),
    };
    if obj.len() != keys.len() || !keys.iter().all(|key| obj.contains_key(*key)) {
        return Err("missing or unknown operation fields");
    }
    for key in keys.iter().filter(|k| k.ends_with("Id")) {
        let validator = if *key == "sourceDraftId" {
            draft_id
        } else {
            stable_id
        };
        if !obj[*key].as_str().is_some_and(validator) {
            return Err("invalid stable ID");
        }
    }
    if op.starts_with("copy") && revision(&obj["sourceRevision"]).is_none() {
        return Err("copy requires a positive sourceRevision");
    }
    let allowed: &[&str] = match op {
        "setPack" => &["name", "author", "description", "difficulty", "language"],
        "setRound" | "setTheme" => &["name"],
        "setQuestion" => &[
            "type",
            "price",
            "answer",
            "alternatives",
            "wrong",
            "comment",
            "source",
            "cat",
            "correctOption",
            "options",
            "answerDeviation",
            "pointDeviation",
            "completionMode",
        ],
        "setStep" => &["value", "duration", "wait", "placement", "caption", "point"],
        "setAnswerDuration" if !obj["duration"].as_u64().is_some_and(|n| n <= 35_999) => {
            return Err("duration must be integer seconds 0–35999");
        }
        _ => return Ok(()),
    };
    let fields = obj["fields"]
        .as_object()
        .ok_or("fields must be an object")?;
    if fields.is_empty() || fields.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err("empty or unsupported edit fields");
    }
    if op == "setQuestion" && fields.contains_key("options") {
        creation::validate_choice_fields(fields)?;
    }
    for (field, value) in fields {
        let valid = match field.as_str() {
            "difficulty" => value.as_u64().is_some_and(|n| n <= 10),
            "price" => value.as_u64().is_some_and(|n| n <= 2_147_483_647),
            "type" => value.as_str().is_some_and(|s| {
                matches!(
                    s,
                    "simple"
                        | "forAll"
                        | "stake"
                        | "stakeAll"
                        | "bagcat"
                        | "noRisk"
                        | "secretNoQuestion"
                )
            }),
            "duration" => value.as_u64().is_some_and(|n| n <= 35_999),
            "wait" => value.is_boolean(),
            "placement" => value
                .as_str()
                .is_some_and(|s| matches!(s, "screen" | "replic" | "background")),
            "completionMode" => value
                .as_str()
                .is_some_and(|s| matches!(s, "all" | "firstCorrect")),
            "alternatives" | "wrong" => {
                value.is_string()
                    || value
                        .as_array()
                        .is_some_and(|a| a.iter().all(Value::is_string))
            }
            "correctOption" => value.as_str().is_some_and(|s| !s.is_empty()),
            "options" => value.is_array(),
            "answerDeviation" => value.as_str().is_some_and(|s| s.parse::<i64>().is_ok()),
            "pointDeviation" => value.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0),
            "point" => value.as_object().is_some_and(|p| {
                p.len() == 3
                    && ["x", "y"].iter().all(|k| {
                        p.get(*k)
                            .and_then(Value::as_f64)
                            .is_some_and(|n| (0.0..=1.0).contains(&n))
                    })
                    && p.get("ratio")
                        .and_then(Value::as_f64)
                        .is_some_and(|n| n.is_finite() && n > 0.0)
            }),
            "cat" => value.as_object().is_some_and(|cat| {
                !cat.is_empty()
                    && cat.iter().all(|(k, v)| match k.as_str() {
                        "theme" => v.is_string(),
                        "selectionMode" => v
                            .as_str()
                            .is_some_and(|s| matches!(s, "any" | "exceptCurrent")),
                        "showBeforeTransfer" => v.is_boolean(),
                        "price" => v.as_object().is_some_and(|p| {
                            !p.is_empty()
                                && !(p.contains_key("min") && p.contains_key("minimum"))
                                && !(p.contains_key("max") && p.contains_key("maximum"))
                                && p.iter().all(|(k, v)| {
                                    matches!(
                                        k.as_str(),
                                        "min" | "max" | "minimum" | "maximum" | "step"
                                    ) && v.as_i64().is_some()
                                })
                        }),
                        _ => false,
                    })
            }),
            _ => value.is_string(),
        };
        if !valid {
            return Err("invalid edit field value");
        }
    }
    Ok(())
}

fn request_bytes(
    origin: &str,
    path: &str,
    method: &str,
    body: Option<&Value>,
    max_response: u64,
    accept: &str,
) -> Result<Vec<u8>> {
    let payload = body.map(Value::to_string);
    request_raw(
        origin,
        path,
        method,
        payload.as_deref().map(str::as_bytes),
        max_response,
        accept,
        ("application/json", "45"),
    )
}

fn request_raw(
    origin: &str,
    path: &str,
    method: &str,
    payload: Option<&[u8]>,
    max_response: u64,
    accept: &str,
    transport: (&str, &str),
) -> Result<Vec<u8>> {
    let (content_type, max_time) = transport;
    let url = format!("{origin}{path}");
    let mut cmd = Command::new("curl");
    // --disable MUST be first: never inherit .curlrc flags, credentials,
    // proxies, redirects, header additions, or TLS bypass options.
    cmd.args([
        "--disable",
        "--silent",
        "--globoff",
        "--path-as-is",
        "--noproxy",
        "*",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "0",
        "--connect-timeout",
        "5",
        "--max-time",
        max_time,
        "--http1.1",
        "--max-filesize",
        &max_response.to_string(),
        "--header",
        "X-Quiz-Workspace: 1",
        "--header",
        accept,
        "--output",
        "-",
        "--write-out",
        "\n%{http_code}",
        "--request",
        method,
    ]);
    if let Some(authority) = origin
        .strip_prefix("https://localhost")
        .filter(|s| s.is_empty() || s.starts_with(':'))
    {
        let port = if authority.is_empty() {
            "443"
        } else {
            authority.trim_start_matches(':')
        };
        cmd.args(["--resolve", &format!("localhost:{port}:127.0.0.1")]);
    }
    if payload.is_some() {
        cmd.args([
            "--header",
            &format!("Content-Type: {content_type}"),
            "--data-binary",
            "@-",
        ]);
    }
    let mut child = cmd
        .arg("--url")
        .arg(url)
        .stdin(if payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                err(
                    "workspace_transport",
                    "curl is required for the opt-in workspace client; install curl",
                )
            } else {
                err("workspace_transport", format!("could not start curl: {e}"))
            }
        })?;
    if let Some(payload) = payload {
        let result = child
            .stdin
            .take()
            .expect("piped curl stdin")
            .write_all(payload);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err(
                "workspace_transport",
                "request upload failed; inspect revision/context before retrying a write",
            ));
        }
    }
    let mut out = Vec::new();
    let result = child
        .stdout
        .take()
        .expect("piped curl stdout")
        .take(max_response + 5)
        .read_to_end(&mut out);
    if result.is_err() || out.len() as u64 > max_response + 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err(
            "workspace_transport",
            "response exceeded permitted size or could not be read; inspect revision/context before retrying a write",
        ));
    }
    let status = child
        .wait()
        .map_err(|_| err("workspace_transport", "could not wait for curl"))?;
    if !status.success() {
        return Err(err(
            "workspace_transport",
            format!(
                "curl failed (exit {:?}); verify trusted origin, TLS and server. Inspect revision/context before retrying a write.",
                status.code()
            ),
        ));
    }
    let split = out
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or_else(|| invalid_response("missing HTTP status; inspect before retrying a write"))?;
    let code = std::str::from_utf8(&out[split + 1..])
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| (100..=599).contains(n))
        .ok_or_else(|| invalid_response("invalid HTTP status; inspect before retrying a write"))?;
    if !(200..300).contains(&code) {
        let body: Value = serde_json::from_slice(&out[..split]).unwrap_or(Value::Null);
        let server_code = body
            .get("code")
            .and_then(Value::as_str)
            .map(|s| s.chars().take(128).collect::<String>());
        let mut error = err(
            match server_code.as_deref() {
                Some("revision_conflict") => "revision_conflict",
                Some("stale_source" | "source_revision_conflict") => "stale_source",
                Some("revision_not_found") => "revision_not_found",
                Some("invalid_operation") => "invalid_operation",
                Some("invalid_field") => "invalid_field",
                Some("not_found") => "not_found",
                Some("incompatible_round") => "incompatible_round",
                Some("missing_media") => "missing_media",
                Some("media_corrupt") => "media_corrupt",
                Some("invalid_model") => "invalid_model",
                Some("migration_required") => "migration_required",
                Some("workspace_not_migrated") => "workspace_not_migrated",
                _ => "workspace_http",
            },
            body.get("error")
                .and_then(Value::as_str)
                .map(|s| s.chars().take(4000).collect())
                .unwrap_or_else(|| format!("workspace returned HTTP {code}")),
        );
        error.http_status = Some(code);
        error.revision = body.get("revision").and_then(revision);
        error.server_code = server_code;
        error.operation_index = body.get("operationIndex").and_then(Value::as_u64);
        return Err(error);
    }
    out.truncate(split);
    Ok(out)
}
fn request(origin: &str, path: &str, method: &str, body: Option<&Value>) -> Result<Value> {
    let bytes = request_bytes(
        origin,
        path,
        method,
        body,
        MAX_RESPONSE,
        "Accept: application/json",
    )?;
    serde_json::from_slice(&bytes).map_err(|_| {
        invalid_response("workspace returned invalid JSON; inspect before retrying a write")
    })
}

fn check_draft(body: &Value, id: Option<&str>, detail: bool) -> Result<u64> {
    let obj = body
        .as_object()
        .ok_or_else(|| invalid_response("draft is not an object"))?;
    let actual_id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| draft_id(id))
        .ok_or_else(|| invalid_response("missing or invalid draft id"))?;
    if id.is_some_and(|id| id != actual_id) {
        return Err(invalid_response(
            "response draft ID differs from requested ID",
        ));
    }
    if !obj.get("name").is_some_and(Value::is_string) {
        return Err(invalid_response("missing draft name"));
    }
    if detail
        && !["current", "media", "merge"]
            .iter()
            .all(|key| obj.contains_key(*key))
    {
        return Err(invalid_response("incomplete draft detail"));
    }
    obj.get("revision")
        .and_then(revision)
        .ok_or_else(|| invalid_response("missing or invalid draft revision"))
}
fn check_context(body: &Value) -> Result<()> {
    if body.is_null() {
        return Ok(());
    }
    let obj = body
        .as_object()
        .ok_or_else(|| invalid_response("context is not an object or null"))?;
    if !obj.get("session").is_some_and(Value::is_string)
        || !obj
            .get("draftId")
            .is_some_and(|v| v.is_null() || v.as_str().is_some_and(draft_id))
        || !["roundId", "themeId", "questionId"].iter().all(|key| {
            obj.get(*key)
                .is_some_and(|v| v.is_null() || v.as_str().is_some_and(stable_id))
        })
    {
        return Err(invalid_response("invalid editor context"));
    }
    Ok(())
}
fn success(mut body: Value) -> Result<Value> {
    let obj = body
        .as_object_mut()
        .ok_or_else(|| invalid_response("expected object response"))?;
    if obj
        .get("schema_version")
        .is_some_and(|v| v.as_u64() != Some(SCHEMA_VERSION))
    {
        return Err(invalid_response("unsupported workspace schema_version"));
    }
    if obj.get("ok").is_some_and(|v| v.as_bool() != Some(true)) {
        return Err(invalid_response("invalid workspace success response"));
    }
    obj.insert("schema_version".into(), json!(SCHEMA_VERSION));
    obj.insert("ok".into(), json!(true));
    Ok(body)
}
fn checked_revision_target(id: &str, revision: u64) -> Result<()> {
    if !draft_id(id) || !(1..=MAX_REVISION).contains(&revision) {
        return Err(invalid_plan(
            "explicit stable draft ID and positive safe revision required",
        ));
    }
    Ok(())
}
fn diff_values(
    before: Option<&Value>,
    after: Option<&Value>,
    path: &str,
    changes: &mut Vec<Value>,
    count: &mut usize,
    depth: usize,
) {
    if before == after {
        return;
    }
    match (before, after) {
        (Some(Value::Object(a)), Some(Value::Object(b))) if depth < 128 => {
            let keys: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let key_path = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                diff_values(a.get(key), b.get(key), &key_path, changes, count, depth + 1);
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) if depth < 128 => {
            for i in 0..a.len().max(b.len()) {
                diff_values(
                    a.get(i),
                    b.get(i),
                    &format!("{path}/{i}"),
                    changes,
                    count,
                    depth + 1,
                );
            }
        }
        _ => {
            *count += 1;
            if changes.len() < MAX_DIFF_CHANGES {
                // A privacy-conscious path-only diff; use inspect for values.
                changes.push(json!({"path":path,"kind":if before.is_none() {"added"} else if after.is_none() {"removed"} else {"changed"}}));
            }
        }
    }
}
fn export_draft(origin: &str, id: &str, current: u64, output: &Path) -> Result<Value> {
    if output.to_str().is_none()
        || output
            .extension()
            .is_none_or(|x| !x.eq_ignore_ascii_case("siq"))
    {
        return Err(invalid_plan("export output must be a UTF-8 .siq path"));
    }
    if output.exists() {
        return Err(err(
            "output_exists",
            "output already exists; choose a fresh filename",
        ));
    }
    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary =
        tempfile::NamedTempFile::new_in(dir).map_err(|e| err("io", e.to_string()))?;
    let bytes = request_bytes(
        origin,
        &format!("/api/workspace/drafts/{id}/export?revision={current}"),
        "GET",
        None,
        MAX_EXPORT,
        "Accept: application/zip",
    )?;
    temporary
        .write_all(&bytes)
        .map_err(|e| err("io", e.to_string()))?;
    drop(bytes);
    temporary
        .as_file_mut()
        .sync_all()
        .map_err(|e| err("io", e.to_string()))?;
    let validation = siq::pack_ops::validate(temporary.path()).map_err(|_| {
        err(
            "invalid_export",
            "downloaded archive did not pass SIQ/reference validation; output was not published",
        )
    })?;
    temporary.persist_noclobber(output).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            err(
                "output_exists",
                "output already exists; choose a fresh filename",
            )
        } else {
            err("io", e.error.to_string())
        }
    })?;
    success(
        json!({"id":id,"revision":current,"output":output,"sha256":validation["sha256"],"validated":true,"media_crc_and_sha256_verified":validation["media_crc_and_sha256_verified"],"host_playback_verified":false}),
    )
}
fn apply_operations(
    origin: &str,
    draft: &str,
    current: u64,
    operations: &[Value],
    dry_run: bool,
) -> Result<Value> {
    checked_revision_target(draft, current)?;
    if operations.is_empty() || operations.len() > 128 || (!dry_run && current == MAX_REVISION) {
        return Err(invalid_plan(
            "apply requires 1–128 operations and a committable revision",
        ));
    }
    for (i, operation) in operations.iter().enumerate() {
        validate_operation(operation)
            .map_err(|e| invalid_plan(format!("operation {}: {e}", i + 1)))?;
    }

    let expected_ops: Vec<_> = operations
        .iter()
        .map(|op| op["op"].as_str().expect("checked op").to_owned())
        .collect();
    let body = request(
        origin,
        &format!("/api/workspace/drafts/{}/apply", draft),
        "POST",
        Some(&json!({"revision":current,"operations":operations,"dryRun":dry_run})),
    )?;
    let rev = check_draft(&body, Some(draft), true)?;
    let expected = if dry_run { current } else { current + 1 };
    if rev != expected
        || body["dryRun"].as_bool() != Some(dry_run)
        || !body
            .get("changes")
            .and_then(Value::as_array)
            .is_some_and(|changes| {
                changes.len() == expected_ops.len()
                    && changes.iter().enumerate().all(|(i, change)| {
                        change["operationIndex"].as_u64() == Some(i as u64)
                            && change["op"].as_str() == Some(expected_ops[i].as_str())
                    })
            })
    {
        return Err(invalid_response(
            "apply response does not match expected revision/dryRun/changes; inspect before retrying an execute",
        ));
    }
    success(body)
}

pub fn run(args: WorkspaceArgs) -> Result<Value> {
    if matches!(args.command, WorkspaceCommand::Schema) {
        return serde_json::from_str(PLAN_SCHEMA)
            .map_err(|_| err("schema", "invalid embedded workspace plan schema"));
    }
    if matches!(args.command, WorkspaceCommand::AgentHelp) {
        return Ok(
            json!({"schema_version":SCHEMA_VERSION,"ok":true,"guide":AGENT_HELP,"commands":["list","inspect","context","focus","apply","copy-theme","copy-question","copy-round","scope","media","round","profile","theme","question","history","diff","restore","export","schema","agent-help"],"default_url":DEFAULT_URL,"default_dry_run":true,"requires":["curl"]}),
        );
    }
    let profile_name = profiles::chosen_name(args.profile.as_deref())?;
    if let WorkspaceCommand::Profile(command) = args.command {
        return profiles::run(
            command,
            profile_name,
            args.url.as_deref(),
            args.allow_remote,
        );
    }
    let stored = profile_name
        .as_deref()
        .map(|name| {
            profiles::load(name).and_then(|p| {
                p.ok_or_else(|| err("profile_not_found", "profile not found; run profile set"))
            })
        })
        .transpose()?;
    let origin = trusted_origin(
        args.url
            .as_deref()
            .or(stored.as_ref().map(|p| p.origin.as_str()))
            .unwrap_or(DEFAULT_URL),
        args.allow_remote,
    )?;
    // An explicit URL may override the saved URL but may never carry old
    // target IDs across origins. Explicit destination arguments still work.
    let profile = stored.as_ref().filter(|p| p.origin == origin);
    match args.command {
        WorkspaceCommand::List => {
            let body = request(&origin, "/api/workspace", "GET", None)?;
            if body["schema_version"] != SCHEMA_VERSION {
                return Err(invalid_response("unsupported workspace list response"));
            }
            let drafts = body["drafts"]
                .as_array()
                .ok_or_else(|| invalid_response("missing draft list"))?;
            let mut ids = std::collections::BTreeSet::new();
            for draft in drafts {
                check_draft(draft, None, false)?;
                if !ids.insert(draft["id"].as_str().expect("checked id")) {
                    return Err(invalid_response("duplicate draft IDs in list"));
                }
            }
            if body.get("migrated").and_then(Value::as_bool) == Some(false) {
                if !drafts.is_empty()
                    || !body["legacy_revision"]
                        .as_u64()
                        .is_some_and(|r| r <= MAX_REVISION)
                {
                    return Err(invalid_response("invalid unmigrated workspace response"));
                }
                // Do not implicitly migrate or fabricate context; the user must opt in via the editor.
                return success(body);
            }
            check_context(
                body.get("context")
                    .ok_or_else(|| invalid_response("missing editor context"))?,
            )?;
            success(body)
        }
        WorkspaceCommand::Inspect {
            id,
            revision: retained,
        } => {
            if !draft_id(&id) {
                return Err(err(
                    "invalid_workspace_id",
                    "draft ID must be a stable ID from workspace list",
                ));
            }
            let path = if let Some(rev) = retained {
                checked_revision_target(&id, rev)?;
                format!("/api/workspace/drafts/{id}/revisions/{rev}")
            } else {
                format!("/api/workspace/drafts/{id}")
            };
            let body = request(&origin, &path, "GET", None)?;
            let found = check_draft(&body, Some(&id), true)?;
            if retained.is_some_and(|rev| rev != found) {
                return Err(invalid_response(
                    "historical revision differs from requested revision",
                ));
            }
            success(body)
        }
        WorkspaceCommand::Context { session } => {
            if session.as_deref().is_some_and(|s| !stable_id(s)) {
                return Err(invalid_plan("invalid editor session ID"));
            }
            let path = if let Some(s) = &session {
                format!(
                    "/api/workspace/context?session={}",
                    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC)
                )
            } else {
                "/api/workspace/context".into()
            };
            let body = request(&origin, &path, "GET", None)?;
            check_context(&body)?;
            if let Some(s) = session
                && !body.is_null()
                && body["session"].as_str() != Some(s.as_str())
            {
                return Err(invalid_response(
                    "context response belongs to a different session",
                ));
            }
            success(json!({"context":body}))
        }
        WorkspaceCommand::Focus {
            id,
            session,
            round_id,
            theme_id,
            question_id,
        } => {
            if !draft_id(&id)
                || !stable_id(&session)
                || [&round_id, &theme_id, &question_id]
                    .iter()
                    .any(|v| v.as_deref().is_some_and(|id| !stable_id(id)))
            {
                return Err(err(
                    "invalid_workspace_id",
                    "focus requires explicit session and stable IDs from workspace context/inspect",
                ));
            }
            let requested = json!({"session":session,"draftId":id,"roundId":round_id,"themeId":theme_id,"questionId":question_id});
            let body = request(&origin, "/api/workspace/context", "PUT", Some(&requested))?;
            check_context(&body)?;
            if body != requested {
                return Err(invalid_response(
                    "focus response differs from requested editor context",
                ));
            }
            success(json!({"context":body}))
        }
        WorkspaceCommand::Apply {
            plan,
            dry_run: _,
            execute,
        } => {
            let plan = read_plan(&plan)?;
            apply_operations(
                &origin,
                &plan.draft_id,
                plan.revision,
                &plan.operations,
                !execute,
            )
        }
        WorkspaceCommand::CopyTheme(args) => convenience::copy_theme(&origin, args, profile),
        WorkspaceCommand::CopyQuestion(args) => convenience::copy_question(&origin, args, profile),
        WorkspaceCommand::CopyRound(args) => convenience::copy_round(&origin, args, profile),
        WorkspaceCommand::Scope(args) => convenience::scope(&origin, args, profile),

        WorkspaceCommand::Media(args) => media::run(&origin, args, profile),
        WorkspaceCommand::Round(args) => rounds::run(&origin, args, profile),
        WorkspaceCommand::Question(args) => question_edit::run(&origin, args, profile),
        WorkspaceCommand::Theme(args) => creation::run_theme(&origin, args, profile),
        WorkspaceCommand::History { id } => {
            if !draft_id(&id) {
                return Err(err(
                    "invalid_workspace_id",
                    "draft ID must be a stable ID from workspace list",
                ));
            }
            let body = request(
                &origin,
                &format!("/api/workspace/drafts/{id}/history"),
                "GET",
                None,
            )?;
            if body["id"].as_str() != Some(id.as_str()) {
                return Err(invalid_response(
                    "history response ID differs from requested draft",
                ));
            }
            let rev = body
                .get("revision")
                .and_then(revision)
                .ok_or_else(|| invalid_response("missing history revision"))?;
            let history = body["history"]
                .as_array()
                .ok_or_else(|| invalid_response("missing history list"))?;
            let mut last = rev;
            if history.len() > 50
                || !history.iter().all(|item| {
                    if let Some(old) = item
                        .get("revision")
                        .and_then(revision)
                        .filter(|old| *old < last)
                    {
                        last = old;
                        true
                    } else {
                        false
                    }
                })
            {
                return Err(invalid_response("invalid history revision ordering"));
            }
            success(body)
        }
        WorkspaceCommand::Diff {
            id,
            revision: current,
            from_revision,
        } => {
            checked_revision_target(&id, current)?;
            if !(1..current).contains(&from_revision) {
                return Err(invalid_plan(
                    "diff requires an older retained from-revision",
                ));
            }
            let current_body =
                request(&origin, &format!("/api/workspace/drafts/{id}"), "GET", None)?;
            let found = check_draft(&current_body, Some(&id), true)?;
            if found != current {
                let mut e = err(
                    "revision_conflict",
                    "current draft revision differs from pinned revision; inspect again",
                );
                e.revision = Some(found);
                return Err(e);
            }
            let old = request(
                &origin,
                &format!("/api/workspace/drafts/{id}/revisions/{from_revision}"),
                "GET",
                None,
            )?;
            if check_draft(&old, Some(&id), true)? != from_revision {
                return Err(invalid_response(
                    "historical revision differs from requested revision",
                ));
            }
            let mut changes = Vec::new();
            let mut count = 0;
            for k in ["name", "current", "media", "merge", "originalImportId"] {
                diff_values(
                    old.get(k),
                    current_body.get(k),
                    &format!("/{k}"),
                    &mut changes,
                    &mut count,
                    0,
                );
            }
            success(
                json!({"id":id,"revision":current,"fromRevision":from_revision,"changeCount":count,"truncated":count>changes.len(),"changes":changes}),
            )
        }
        WorkspaceCommand::Export {
            id,
            revision: current,
            output,
        } => {
            checked_revision_target(&id, current)?;
            export_draft(&origin, &id, current, &output)
        }
        WorkspaceCommand::Restore {
            id,
            revision: current,
            restore_revision,
            dry_run: _,
            execute,
        } => {
            if !draft_id(&id) {
                return Err(err(
                    "invalid_workspace_id",
                    "draft ID must be a stable ID from workspace list",
                ));
            }
            if !(1..MAX_REVISION).contains(&current) || !(1..current).contains(&restore_revision) {
                return Err(invalid_plan(
                    "restore requires a positive current revision and an older retained restore-revision",
                ));
            }
            let dry_run = !execute;
            let body = request(
                &origin,
                &format!("/api/workspace/drafts/{id}/restore"),
                "POST",
                Some(
                    &json!({"revision":current,"restoreRevision":restore_revision,"dryRun":dry_run}),
                ),
            )?;
            let rev = check_draft(&body, Some(&id), true)?;
            let expected = if dry_run { current } else { current + 1 };
            if rev != expected
                || body["restoreRevision"] != restore_revision
                || body["dryRun"].as_bool() != Some(dry_run)
            {
                return Err(invalid_response(
                    "restore response does not match expected revision and dryRun; inspect before retrying an execute",
                ));
            }
            success(body)
        }
        WorkspaceCommand::Schema | WorkspaceCommand::AgentHelp | WorkspaceCommand::Profile(_) => {
            unreachable!("offline handled above")
        }
    }
}
