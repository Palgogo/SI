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

const DEFAULT_URL: &str = "http://127.0.0.1:4173";
const SCHEMA_VERSION: u64 = 1;
const MAX_PLAN: u64 = 1024 * 1024;
const MAX_RESPONSE: u64 = 64 * 1024 * 1024;
const MAX_REVISION: u64 = (1 << 53) - 1;
const PLAN_SCHEMA: &str = include_str!("../../../docs/siq-pack-workspace.schema.json");
const AGENT_HELP: &str = include_str!("../../../docs/siq-pack-workspace.md");

#[derive(Args)]
pub struct WorkspaceArgs {
    /// Trusted workspace origin (no path, credentials, query or fragment).
    #[arg(long, global = true, default_value = DEFAULT_URL)]
    url: String,
    /// Explicitly trust a non-loopback HTTPS origin (TLS verification remains on).
    #[arg(long, global = true)]
    allow_remote: bool,
    #[command(subcommand)]
    command: WorkspaceCommand,
}

#[derive(Subcommand)]
enum WorkspaceCommand {
    /// List draft stable IDs, names, revisions and active editor context.
    List,
    /// Inspect one draft by its stable ID; output may contain private quiz data.
    Inspect { id: String },
    /// Read the editor's last active draft/round/theme/question context.
    Context,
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
        #[arg(long)]
        plan: PathBuf,
        /// Explicitly preview without saving (the default).
        #[arg(long, conflicts_with = "execute")]
        dry_run: bool,
        /// Commit the complete plan once, using its pinned target revision.
        #[arg(long)]
        execute: bool,
    },
    /// List retained prior committed revisions of a draft.
    History { id: String },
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
    let mut bytes = Vec::new();
    file.take(MAX_PLAN + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid_plan(format!("read plan: {e}")))?;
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
    for (field, value) in fields {
        let valid = match field.as_str() {
            "difficulty" => value.as_u64().is_some_and(|n| (1..=10).contains(&n)),
            "price" => value.as_u64().is_some_and(|n| n <= 2_147_483_647),
            "type" => value.as_str().is_some_and(|s| {
                matches!(
                    s,
                    "simple" | "forAll" | "stake" | "stakeAll" | "bagcat" | "noRisk"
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
            "correctOption" => value.as_str().is_some_and(|s| !s.is_empty()),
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
                                && p.iter().all(|(k, v)| {
                                    matches!(k.as_str(), "min" | "max" | "step")
                                        && v.as_i64().is_some()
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

fn request(origin: &str, path: &str, method: &str, body: Option<&Value>) -> Result<Value> {
    let url = format!("{origin}{path}");
    let payload = body.map(Value::to_string);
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
        "45",
        "--http1.1",
        "--max-filesize",
        &MAX_RESPONSE.to_string(),
        "--header",
        "X-Quiz-Workspace: 1",
        "--header",
        "Accept: application/json",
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
            "Content-Type: application/json",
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
            .write_all(payload.as_bytes());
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
        .take(MAX_RESPONSE + 5)
        .read_to_end(&mut out);
    if result.is_err() || out.len() as u64 > MAX_RESPONSE + 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err(
            "workspace_transport",
            "response exceeded 64 MiB or could not be read; inspect revision/context before retrying a write",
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
                Some("stale_source") => "stale_source",
                Some("revision_not_found") => "revision_not_found",
                Some("invalid_operation") => "invalid_operation",
                Some("invalid_field") => "invalid_field",
                Some("not_found") => "not_found",
                Some("incompatible_round") => "incompatible_round",
                Some("missing_media") => "missing_media",
                Some("invalid_model") => "invalid_model",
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
    serde_json::from_slice(&out[..split]).map_err(|_| {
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
pub fn run(args: WorkspaceArgs) -> Result<Value> {
    if matches!(args.command, WorkspaceCommand::Schema) {
        return serde_json::from_str(PLAN_SCHEMA)
            .map_err(|_| err("schema", "invalid embedded workspace plan schema"));
    }
    if matches!(args.command, WorkspaceCommand::AgentHelp) {
        return Ok(
            json!({"schema_version":SCHEMA_VERSION,"ok":true,"guide":AGENT_HELP,"commands":["list","inspect","context","focus","apply","history","restore","schema","agent-help"],"default_url":DEFAULT_URL,"default_dry_run":true,"requires":["curl"]}),
        );
    }
    let origin = trusted_origin(&args.url, args.allow_remote)?;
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
            check_context(
                body.get("context")
                    .ok_or_else(|| invalid_response("missing editor context"))?,
            )?;
            success(body)
        }
        WorkspaceCommand::Inspect { id } => {
            if !draft_id(&id) {
                return Err(err(
                    "invalid_workspace_id",
                    "draft ID must be a stable ID from workspace list",
                ));
            }
            let body = request(&origin, &format!("/api/workspace/drafts/{id}"), "GET", None)?;
            check_draft(&body, Some(&id), true)?;
            success(body)
        }
        WorkspaceCommand::Context => {
            let body = request(&origin, "/api/workspace/context", "GET", None)?;
            check_context(&body)?;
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
            let dry_run = !execute;
            let expected_ops: Vec<_> = plan
                .operations
                .iter()
                .map(|op| op["op"].as_str().expect("checked op").to_owned())
                .collect();
            let body = request(
                &origin,
                &format!("/api/workspace/drafts/{}/apply", plan.draft_id),
                "POST",
                Some(
                    &json!({"revision":plan.revision,"operations":plan.operations,"dryRun":dry_run}),
                ),
            )?;
            let rev = check_draft(&body, Some(&plan.draft_id), true)?;
            let expected = if dry_run {
                plan.revision
            } else {
                plan.revision + 1
            };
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
        WorkspaceCommand::Schema | WorkspaceCommand::AgentHelp => {
            unreachable!("offline handled above")
        }
    }
}
