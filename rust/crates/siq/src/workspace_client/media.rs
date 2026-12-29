//! Revision-pinned local media edits. Dry-run never uploads; no URL fetching.
use super::profiles::{self, Profile};
use super::{
    MAX_REVISION, Result, check_draft, draft_id, err, invalid_response, request, request_raw,
    stable_id, success,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
const MAX_MEDIA: u64 = 100 * 1024 * 1024;
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Kind {
    Image,
    Audio,
    Video,
}
impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }
}
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Role {
    Question,
    Answer,
}
impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Answer => "answer",
        }
    }
}
#[derive(Args)]
pub(super) struct MediaArgs {
    #[command(subcommand)]
    command: MediaCommand,
}
#[derive(Args)]
struct Common {
    /// Stable workspace draft ID (not the model pack ID).
    id: Option<String>,
    /// Exact current draft revision (profile may supply a fresh pinned revision).
    #[arg(long)]
    revision: Option<u64>,
    /// Stable selected question ID (profile may supply it).
    #[arg(long)]
    question_id: Option<String>,
    /// Local regular file, never a URL.
    #[arg(long)]
    file: PathBuf,
    /// Override extension default for ambiguous MP4/WebM/Ogg containers.
    #[arg(long, value_enum)]
    kind: Option<Kind>,
    /// Preview only (default).
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    /// Upload and commit once after read-only preflight.
    #[arg(long)]
    execute: bool,
}
struct ResolvedCommon {
    id: String,
    revision: u64,
    question_id: String,
    file: PathBuf,
    kind: Option<Kind>,
    execute: bool,
    shorthand: bool,
}
fn resolve_target(
    origin: &str,
    id: Option<String>,
    revision: Option<u64>,
    question_id: Option<String>,
    profile: Option<&Profile>,
) -> Result<(String, u64, String, bool)> {
    let shorthand = id.is_none() || revision.is_none() || question_id.is_none();
    let (id, revision, question_id) = match (id, revision, question_id) {
        (Some(id), Some(revision), Some(question_id)) => (id, revision, question_id),
        (id, revision, question_id) => {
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
            profiles::question_snapshot(origin, p, id.as_deref(), revision, question_id.as_deref())?
        }
    };
    Ok((id, revision, question_id, shorthand))
}
fn resolve_common(
    origin: &str,
    common: Common,
    profile: Option<&Profile>,
) -> Result<ResolvedCommon> {
    let (id, revision, question_id, shorthand) = resolve_target(
        origin,
        common.id,
        common.revision,
        common.question_id,
        profile,
    )?;
    Ok(ResolvedCommon {
        id,
        revision,
        question_id,
        file: common.file,
        kind: common.kind,
        execute: common.execute,
        shorthand,
    })
}
fn output(common: &ResolvedCommon, body: Value) -> Result<Value> {
    if common.shorthand {
        success(
            json!({"id":common.id,"previousRevision":common.revision,"revision":body["revision"],"dryRun":body["dryRun"],"changes":body["changes"],"mediaUploads":body["mediaUploads"],"uploadedBlob":body["uploadedBlob"]}),
        )
    } else {
        success(body)
    }
}
#[derive(Args)]
struct ReuseArgs {
    /// Stable draft ID (or use selected profile).
    id: Option<String>,
    #[arg(long)]
    revision: Option<u64>,
    #[arg(long)]
    question_id: Option<String>,
    /// Stable active source media step ID in the same question.
    #[arg(long, visible_alias = "from-step-id")]
    from_step: String,
    #[arg(long, value_enum)]
    role: Role,
    #[arg(long)]
    after_step_id: Option<String>,
    #[arg(long)]
    restore_dormant: bool,
    #[arg(long)]
    duration: Option<u32>,
    #[arg(long)]
    wait: Option<bool>,
    #[arg(long)]
    caption: Option<String>,
    #[arg(long, conflicts_with = "execute")]
    dry_run: bool,
    #[arg(long)]
    execute: bool,
}
#[derive(Subcommand)]
enum MediaCommand {
    /// Reuse an existing media reference in the same question; no file, upload or download.
    Reuse(ReuseArgs),
    /// Insert a new media step before/after the answer marker.
    Insert {
        #[command(flatten)]
        common: Common,
        #[arg(long, value_enum)]
        role: Role,
        /// Insert directly after this active step in the role.
        #[arg(long)]
        after_step_id: Option<String>,
        /// Explicitly restore dormant custom answer reveal before insertion.
        #[arg(long)]
        restore_dormant: bool,
        /// Display duration seconds; 0 uses game default.
        #[arg(long)]
        duration: Option<u32>,
        #[arg(long)]
        wait: Option<bool>,
        /// Optional image caption.
        #[arg(long)]
        caption: Option<String>,
    },
    /// Replace same-kind media file, preserving active step ID and settings.
    Replace {
        #[command(flatten)]
        common: Common,
        #[arg(long)]
        step_id: String,
        /// Optional verification of selected step's question/answer role.
        #[arg(long, value_enum)]
        role: Option<Role>,
    },
}
fn allowed(kind: &str, ext: &str) -> bool {
    match kind {
        "image" => matches!(
            ext,
            "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "avif"
                | "bmp"
                | "ico"
                | "tif"
                | "tiff"
                | "heic"
                | "heif"
        ),
        "audio" => matches!(
            ext,
            "mp3"
                | "wav"
                | "wave"
                | "ogg"
                | "oga"
                | "opus"
                | "flac"
                | "aac"
                | "m4a"
                | "mp4"
                | "weba"
                | "webm"
                | "aif"
                | "aiff"
                | "wma"
        ),
        "video" => matches!(
            ext,
            "mp4"
                | "m4v"
                | "mov"
                | "webm"
                | "mkv"
                | "avi"
                | "ogv"
                | "ogg"
                | "mpg"
                | "mpeg"
                | "ts"
                | "mts"
                | "m2ts"
                | "wmv"
        ),
        _ => false,
    }
}
fn infer(ext: &str) -> Option<&'static str> {
    if matches!(ext, "mp4" | "webm") {
        return Some("video");
    }
    ["image", "audio", "video"]
        .into_iter()
        .find(|k| allowed(k, ext))
}
fn at(data: &[u8], offset: usize, needle: &[u8]) -> bool {
    data.get(offset..offset + needle.len()) == Some(needle)
}
fn riff(data: &[u8], tag: &[u8]) -> bool {
    at(data, 0, b"RIFF") && at(data, 8, tag)
}
fn brands(data: &[u8]) -> Vec<&[u8]> {
    if data.len() < 16 || !at(data, 4, b"ftyp") {
        return vec![];
    }
    let size = u32::from_be_bytes(data[..4].try_into().expect("checked")) as usize;
    if size < 16 || size > data.len() || size % 4 != 0 {
        return vec![];
    }
    let mut out = vec![&data[8..12]];
    out.extend(
        data[16..size]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| b.as_slice()),
    );
    out
}
fn image_brand(br: &[u8]) -> bool {
    [
        b"avif", b"avis", b"heic", b"heix", b"hevc", b"hevx", b"mif1", b"msf1", b"heim", b"heis",
    ]
    .iter()
    .any(|b| br == *b)
}
fn media_bmff(data: &[u8]) -> bool {
    let br = brands(data);
    !br.is_empty() && !br.iter().any(|b| image_brand(b))
}
fn signature(ext: &str, data: &[u8]) -> bool {
    match ext {
        "png" => at(data, 0, &[137, 80, 78, 71, 13, 10, 26, 10]),
        "jpg" | "jpeg" => at(data, 0, &[255, 216, 255]),
        "webp" => riff(data, b"WEBP"),
        "gif" => at(data, 0, b"GIF87a") || at(data, 0, b"GIF89a"),
        "avif" => brands(data).iter().any(|b| *b == b"avif" || *b == b"avis"),
        "heic" | "heif" => brands(data)
            .iter()
            .any(|b| image_brand(b) && *b != b"avif" && *b != b"avis"),
        "bmp" => at(data, 0, b"BM"),
        "ico" => at(data, 0, &[0, 0, 1, 0]),
        "tif" | "tiff" => [b"II*\0", b"MM\0*", b"II+\0", b"MM\0+"]
            .iter()
            .any(|b| at(data, 0, *b)),
        "mp3" => {
            at(data, 0, b"ID3")
                || data.len() >= 2 && data[0] == 255 && (data[1] & 224) == 224 && (data[1] & 6) != 0
        }
        "wav" | "wave" => riff(data, b"WAVE") || (at(data, 0, b"RF64") && at(data, 8, b"WAVE")),
        "ogg" | "oga" | "opus" | "ogv" => at(data, 0, b"OggS"),
        "flac" => at(data, 0, b"fLaC"),
        "aac" => data.len() >= 2 && data[0] == 255 && (data[1] & 246) == 240,
        "m4a" | "mp4" | "m4v" => media_bmff(data),
        "mov" => {
            media_bmff(data)
                || [b"moov", b"mdat", b"wide", b"free"]
                    .iter()
                    .any(|b| at(data, 4, *b))
        }
        "weba" | "webm" | "mkv" => at(data, 0, &[0x1a, 0x45, 0xdf, 0xa3]),
        "aif" | "aiff" => at(data, 0, b"FORM") && (at(data, 8, b"AIFF") || at(data, 8, b"AIFC")),
        "avi" => riff(data, b"AVI "),
        "mpg" | "mpeg" => at(data, 0, &[0, 0, 1, 0xba]) || at(data, 0, &[0, 0, 1, 0xb3]),
        "ts" | "mts" | "m2ts" => [0, 4].into_iter().any(|start| {
            [188, 192]
                .into_iter()
                .any(|stride| (0..3).all(|i| data.get(start + i * stride) == Some(&0x47)))
        }),
        "wma" | "wmv" => at(
            data,
            0,
            &[
                0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00, 0x62,
                0xce, 0x6c,
            ],
        ),
        _ => false,
    }
}
fn safe_filename(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 255
        && !matches!(name, "." | "..")
        && !name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
}
fn extension(name: &str) -> Option<String> {
    name.rsplit_once('.')
        .map(|(_, x)| x.to_ascii_lowercase())
        .filter(|x| !x.is_empty())
}
fn inspect_local(path: &Path, kind: Option<Kind>) -> Result<(Value, Vec<u8>)> {
    let filename = path
        .file_name()
        .and_then(|x| x.to_str())
        .filter(|x| safe_filename(x))
        .ok_or_else(|| {
            err(
                "invalid_local_media",
                "local media must have a safe UTF-8 filename",
            )
        })?;
    let ext = extension(filename)
        .ok_or_else(|| err("unsupported_media_format", "local media extension required"))?;
    let kind = kind
        .map(Kind::as_str)
        .or_else(|| infer(&ext))
        .filter(|k| allowed(k, &ext))
        .ok_or_else(|| {
            err(
                "unsupported_media_format",
                "extension is not supported for requested media kind",
            )
        })?;
    let path_meta = std::fs::metadata(path)
        .map_err(|e| err("invalid_local_media", format!("inspect local media: {e}")))?;
    if !path_meta.is_file() || path_meta.len() == 0 || path_meta.len() > MAX_MEDIA {
        return Err(err(
            "invalid_local_media",
            "media must be a nonempty regular file no larger than 100 MiB",
        ));
    }
    let file = File::open(path)
        .map_err(|e| err("invalid_local_media", format!("open local media: {e}")))?;
    let metadata = file
        .metadata()
        .map_err(|e| err("invalid_local_media", format!("inspect local media: {e}")))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_MEDIA {
        return Err(err(
            "invalid_local_media",
            "media must be a nonempty regular file no larger than 100 MiB",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_MEDIA + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| err("invalid_local_media", format!("read local media: {e}")))?;
    if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > MAX_MEDIA {
        return Err(err(
            "invalid_local_media",
            "local file length changed while reading",
        ));
    }
    if !signature(&ext, &bytes[..bytes.len().min(65536)]) {
        return Err(err(
            "media_format_mismatch",
            "file header does not match the declared media container",
        ));
    }
    Ok((
        json!({"sha256":format!("{:x}",Sha256::digest(&bytes)),"bytes":bytes.len(),"filename":filename,"kind":kind}),
        bytes,
    ))
}
pub(super) fn validate_operation(operation: &Value) -> std::result::Result<(), &'static str> {
    let o = operation
        .as_object()
        .ok_or("media operation must be an object")?;
    let op = o
        .get("op")
        .and_then(Value::as_str)
        .ok_or("missing media op")?;
    let (required, optional): (&[&str], &[&str]) = match op {
        "insertMedia" => (
            &["op", "questionId", "role", "media"],
            &[
                "afterStepId",
                "restoreDormant",
                "duration",
                "wait",
                "caption",
            ],
        ),
        "replaceMedia" => (&["op", "questionId", "stepId", "media"], &["role"]),
        "reuseMedia" => (
            &["op", "questionId", "fromStepId", "role"],
            &[
                "afterStepId",
                "restoreDormant",
                "duration",
                "wait",
                "caption",
            ],
        ),
        _ => return Err("unsupported media operation"),
    };
    if required.iter().any(|k| !o.contains_key(*k))
        || o.keys()
            .any(|k| !required.contains(&k.as_str()) && !optional.contains(&k.as_str()))
    {
        return Err("missing or unsupported media operation fields");
    }
    for key in ["questionId", "stepId", "fromStepId", "afterStepId"] {
        if o.contains_key(key) && !o[key].as_str().is_some_and(stable_id) {
            return Err("invalid media stable ID");
        }
    }
    if o.contains_key("role")
        && !o["role"]
            .as_str()
            .is_some_and(|s| matches!(s, "question" | "answer"))
    {
        return Err("invalid media role");
    }
    if o.contains_key("duration") && !o["duration"].as_u64().is_some_and(|n| n <= 35999) {
        return Err("invalid media duration");
    }
    if ["wait", "restoreDormant"]
        .iter()
        .any(|k| o.contains_key(*k) && !o[*k].is_boolean())
    {
        return Err("invalid media flag");
    }
    if o.contains_key("caption")
        && !o["caption"]
            .as_str()
            .is_some_and(|s| s.chars().count() <= 1024 * 1024)
    {
        return Err("invalid media caption");
    }
    if op == "reuseMedia" {
        return Ok(());
    }
    let m = o["media"].as_object().ok_or("invalid media descriptor")?;
    if m.len() != 4
        || !["sha256", "bytes", "filename", "kind"]
            .iter()
            .all(|k| m.contains_key(*k))
    {
        return Err("invalid media descriptor fields");
    }
    if !m["sha256"].as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    }) {
        return Err("invalid media SHA");
    }
    if !m["bytes"].as_u64().is_some_and(|n| n > 0 && n <= MAX_MEDIA) {
        return Err("invalid media size");
    }
    let filename = m["filename"]
        .as_str()
        .filter(|s| safe_filename(s))
        .ok_or("invalid media filename")?;
    let ext = extension(filename).ok_or("missing media extension")?;
    if !m["kind"].as_str().is_some_and(|k| allowed(k, &ext)) {
        return Err("unsupported media kind/extension");
    }
    Ok(())
}
fn apply(origin: &str, common: &ResolvedCommon, operation: &Value, dry_run: bool) -> Result<Value> {
    let result = request(
        origin,
        &format!("/api/workspace/drafts/{}/apply", common.id),
        "POST",
        Some(&json!({"revision":common.revision,"operations":[operation],"dryRun":dry_run})),
    )?;
    let expected = if dry_run {
        common.revision
    } else {
        common.revision + 1
    };
    if check_draft(&result, Some(&common.id), true)? != expected
        || result["dryRun"].as_bool() != Some(dry_run)
        || !result["changes"].as_array().is_some_and(|a| {
            a.len() == 1 && a[0]["op"] == operation["op"] && a[0]["operationIndex"] == 0
        })
    {
        return Err(invalid_response(
            "media apply response must match pinned revision and operation; inspect before retrying",
        ));
    }
    let uploads = result["mediaUploads"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or_else(|| invalid_response("missing media upload preflight"))?;
    let u = &uploads[0];
    if ["sha256", "bytes", "filename", "kind"]
        .iter()
        .any(|k| u[*k] != operation["media"][*k])
        || u["operationIndex"] != 0
        || u["present"].as_bool().is_none()
        || (!dry_run && u["present"] != true)
    {
        return Err(invalid_response(
            "media upload descriptor differs from the requested file",
        ));
    }
    Ok(result)
}
fn reuse(origin: &str, args: ReuseArgs, profile: Option<&Profile>) -> Result<Value> {
    let (id, revision, question_id, shorthand) =
        resolve_target(origin, args.id, args.revision, args.question_id, profile)?;
    let mut op = json!({"op":"reuseMedia","questionId":question_id,"fromStepId":args.from_step,"role":args.role.as_str()});
    if let Some(x) = args.after_step_id {
        op["afterStepId"] = json!(x);
    }
    if args.restore_dormant {
        op["restoreDormant"] = json!(true);
    }
    if let Some(x) = args.duration {
        op["duration"] = json!(x);
    }
    if let Some(x) = args.wait {
        op["wait"] = json!(x);
    }
    if let Some(x) = args.caption {
        op["caption"] = json!(x);
    }
    validate_operation(&op).map_err(|e| err("invalid_workspace_plan", e))?;
    let check = |body: &Value| -> Result<()> {
        let change = &body["changes"][0];
        let reused = body["mediaReuses"]
            .as_array()
            .filter(|v| v.len() == 1)
            .ok_or_else(|| invalid_response("missing verified media reuse descriptor"))?;
        let r = &reused[0];
        if r["reuse"] != true
            || r["present"] != true
            || r["operationIndex"] != 0
            || r["sourceStepId"] != op["fromStepId"]
            || change["sourceStepId"] != op["fromStepId"]
            || change["questionId"] != op["questionId"]
            || change["role"] != op["role"]
            || change["stepId"] == op["fromStepId"]
            || !change["stepId"].as_str().is_some_and(stable_id)
            || change["reused"] != true
            || r["mediaId"] != change["media"]["id"]
            || r["sha256"] != change["media"]["sha256"]
            || r["filename"] != change["media"]["filename"]
            || change["after"]["mediaId"] != r["mediaId"]
            || change["after"]["id"] != change["stepId"]
            || !body["mediaUploads"].is_null()
        {
            return Err(invalid_response(
                "media reuse response does not match the requested source and target; inspect before retrying",
            ));
        }
        Ok(())
    };
    let mut body = super::apply_operations(origin, &id, revision, std::slice::from_ref(&op), true)?;
    check(&body)?;
    if args.execute {
        let committed =
            super::apply_operations(origin, &id, revision, std::slice::from_ref(&op), false)?;
        check(&committed)?;
        if committed["changes"] != body["changes"]
            || committed["mediaReuses"] != body["mediaReuses"]
        {
            return Err(invalid_response(
                "committed reuse differs from preview; inspect before retrying",
            ));
        }
        body = committed;
    }
    body["uploadedBlob"] = json!(false);
    if shorthand {
        success(
            json!({"id":id,"previousRevision":revision,"revision":body["revision"],"dryRun":body["dryRun"],"changes":body["changes"],"mediaReuses":body["mediaReuses"],"uploadedBlob":false}),
        )
    } else {
        success(body)
    }
}
pub(super) fn run(origin: &str, args: MediaArgs, profile: Option<&Profile>) -> Result<Value> {
    let (common, mut operation) = match args.command {
        MediaCommand::Reuse(args) => return reuse(origin, args, profile),
        MediaCommand::Insert {
            common,
            role,
            after_step_id,
            restore_dormant,
            duration,
            wait,
            caption,
        } => {
            let common = resolve_common(origin, common, profile)?;
            let mut o =
                json!({"op":"insertMedia","questionId":common.question_id,"role":role.as_str()});
            if let Some(x) = after_step_id {
                o["afterStepId"] = json!(x);
            }
            if restore_dormant {
                o["restoreDormant"] = json!(true);
            }
            if let Some(x) = duration {
                o["duration"] = json!(x);
            }
            if let Some(x) = wait {
                o["wait"] = json!(x);
            }
            if let Some(x) = caption {
                o["caption"] = json!(x);
            }
            (common, o)
        }
        MediaCommand::Replace {
            common,
            step_id,
            role,
        } => {
            let common = resolve_common(origin, common, profile)?;
            let mut o =
                json!({"op":"replaceMedia","questionId":common.question_id,"stepId":step_id});
            if let Some(x) = role {
                o["role"] = json!(x.as_str());
            }
            (common, o)
        }
    };
    if !draft_id(&common.id) || !(1..MAX_REVISION).contains(&common.revision) {
        return Err(err(
            "invalid_workspace_plan",
            "valid draft ID and positive safe revision with room for a new revision required",
        ));
    }
    let (descriptor, bytes) = inspect_local(&common.file, common.kind)?;
    operation["media"] = descriptor.clone();
    validate_operation(&operation).map_err(|e| err("invalid_workspace_plan", e))?;
    let mut preview = apply(origin, &common, &operation, true)?;
    if !common.execute {
        preview["uploadedBlob"] = json!(false);
        return output(&common, preview);
    }
    let present = preview["mediaUploads"][0]["present"] == true;
    let sha = descriptor["sha256"].as_str().expect("local hash");
    if !present {
        let b = request_raw(
            origin,
            &format!("/api/blob/{sha}"),
            "PUT",
            Some(&bytes),
            1024 * 1024,
            "Accept: application/json",
            ("application/octet-stream", "180"),
        )?;
        let v: Value = serde_json::from_slice(&b).map_err(|_| {
            invalid_response("invalid media upload response; no draft operation sent")
        })?;
        if v["ok"] != true {
            return Err(invalid_response(
                "media upload not confirmed; no draft operation sent",
            ));
        }
    }
    let mut final_result=apply(origin,&common,&operation,false).map_err(|mut e|{
  if !present{e.message.push_str(&format!(" Verified blob {sha} may be retained unreferenced; draft apply was not retried. Inspect current revision before retrying."));}
  e
 })?;
    if final_result["changes"][0]["stepId"] != preview["changes"][0]["stepId"]
        || final_result["changes"][0]["media"]["id"] != preview["changes"][0]["media"]["id"]
    {
        return Err(invalid_response(
            "media commit identifiers differ from preflight; inspect before retrying",
        ));
    }
    final_result["uploadedBlob"] = json!(!present);
    output(&common, final_result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kind_mapping_and_signatures() {
        assert_eq!(infer("avif"), Some("image"));
        assert_eq!(infer("opus"), Some("audio"));
        assert_eq!(infer("mp4"), Some("video"));
        assert!(allowed("audio", "mp4"));
        assert!(!allowed("image", "svg"));
        assert!(!allowed("audio", "png"));
        assert!(!signature("png", b"not png"));
        let avif = [
            0, 0, 0, 16, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', 0, 0, 0, 0,
        ];
        assert!(signature("avif", &avif));
        assert!(!signature("mp4", &avif));
        assert!(signature("opus", b"OggSfixture"));
    }
}
