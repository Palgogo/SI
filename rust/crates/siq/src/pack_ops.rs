//! Agent-facing SIQ discovery and bounded, source-preserving composition.
//! This operates on XML fragments, not the lossy legacy gameplay projection.
use crate::{Info, NS, Package, Parameter, load, parse_xml, read_bounded_xml, siq_archive};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use roxmltree::Node;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

mod editor_metadata;

pub const SCHEMA_VERSION: u32 = 1;
const MAX_INPUT: u64 = 512 * 1024 * 1024;
const MAX_MEDIA: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_MEDIA: u64 = 512 * 1024 * 1024;
const MAX_PLAN: u64 = 1024 * 1024;
const MAX_SOURCES: usize = 32;
const MAX_ROUNDS: usize = 100;
const MAX_THEMES: usize = 512;
const MAX_ENTRIES: usize = 4096;
const MAX_OUTPUT_XML: usize = 2 * 1024 * 1024;
// Editor-only archive-root files encode positional metadata that must not be copied
// after selecting or reordering rounds, themes, or questions.
const EDITOR_SIDECARS: [(&str, &str); 2] = [
    ("SIGameMaker.json", "pricing_and_interludes"),
    ("SIStudio-captions.json", "caption_layout"),
];

#[derive(Debug, Serialize)]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
}
type Result<T> = std::result::Result<T, CliError>;
fn err(code: &'static str, message: impl Into<String>) -> CliError {
    CliError {
        code,
        message: message.into(),
    }
}
fn io_error(error: impl std::fmt::Display) -> CliError {
    err("io", error.to_string())
}
fn invalid(message: impl std::fmt::Display) -> CliError {
    let message = message.to_string();
    let code = if message == crate::v4::NO_QUESTION_SECRET {
        "unsupported_legacy_secret_no_question"
    } else {
        "invalid_pack"
    };
    err(code, message)
}
fn plan_error(message: impl Into<String>) -> CliError {
    err("invalid_plan", message)
}

fn hash_reader(mut reader: impl Read) -> Result<(String, u64)> {
    let mut sha = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        sha.update(&buf[..n]);
    }
    Ok((format!("{:x}", sha.finalize()), total))
}
fn hash_file(file: &mut File) -> Result<String> {
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let size = file.metadata().map_err(io_error)?.len();
    if size > MAX_INPUT {
        return Err(invalid("input archive exceeds 512 MiB"));
    }
    let (sum, total) = hash_reader((&mut *file).take(MAX_INPUT + 1))?;
    if total > MAX_INPUT {
        return Err(invalid("input archive exceeds 512 MiB"));
    }
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    Ok(sum)
}
struct Source {
    file: File,
    package: Package,
    xml: String,
    hash: String,
    version: u32,
    editor_sidecars: Vec<(&'static str, &'static str)>,
}
impl Source {
    fn open(path: &Path) -> Result<Self> {
        if path.to_str().is_none() {
            return Err(invalid(
                "non-UTF-8 file paths are not supported by the JSON CLI",
            ));
        }
        if !fs::metadata(path).map_err(io_error)?.is_file() {
            return Err(invalid("input is not a regular file"));
        }
        let mut file =
            File::open(path).map_err(|e| err("io", format!("open {}: {e}", path.display())))?;
        if !file.metadata().map_err(io_error)?.is_file() {
            return Err(invalid("input is not a regular file"));
        }
        let hash = hash_file(&mut file)?;
        let package = load(&mut file).map_err(invalid)?;
        file.seek(SeekFrom::Start(0)).map_err(io_error)?;
        let (xml, editor_sidecars) = {
            let (mut archive, entries) = siq_archive::open(&mut file).map_err(invalid)?;
            let index = entries
                .iter()
                .position(|e| e.name == "content.xml" && !e.is_dir)
                .ok_or_else(|| invalid("missing content.xml"))?;
            let sidecars = EDITOR_SIDECARS
                .into_iter()
                .filter(|(name, _)| entries.iter().any(|e| !e.is_dir && e.name == *name))
                .collect();
            let xml =
                read_bounded_xml(archive.by_index(index).map_err(invalid)?).map_err(invalid)?;
            (xml, sidecars)
        };
        // roxmltree positions refer to the parsed text (the reader strips UTF-8 BOM).
        let xml = xml.trim_start_matches('\u{feff}').to_owned();
        let version = if parse_xml(&xml)
            .map_err(invalid)?
            .root_element()
            .tag_name()
            .namespace()
            == Some(NS)
        {
            5
        } else {
            4
        };
        if hash_file(&mut file)? != hash {
            return Err(err("source_changed", "source changed during inspection"));
        }
        Ok(Self {
            file,
            package,
            xml,
            hash,
            version,
            editor_sidecars,
        })
    }
}
fn question_json(q: &crate::Question, index: usize, include_answers: bool) -> Value {
    let text: Vec<&str> = q
        .content("question")
        .unwrap_or_default()
        .iter()
        .filter(|item| item.kind == "text" && !item.is_ref)
        .map(|item| item.value.as_str())
        .collect();
    let mut v = json!({"index":index,"price":q.price,"type":q.type_name,"text":text});
    if include_answers {
        v["right"] = json!(q.right);
        v["wrong"] = json!(q.wrong);
        v["info"] = json!(q.info);
    }
    v
}
fn inspect_info(info: &Info, answers: bool) -> Value {
    if answers {
        json!(info)
    } else {
        json!({"authors":info.authors,"sources":info.sources,"comments":info.comments})
    }
}
pub fn inspect(path: &Path, questions: bool, answers: bool) -> Result<Value> {
    let s = Source::open(path)?;
    let p = &s.package;
    let mut round_count = 0;
    let mut question_count = 0;
    let rounds:Vec<_>=p.rounds.iter().enumerate().map(|(ri,r)|{
        round_count+=1;
        let themes:Vec<_>=r.themes.iter().enumerate().map(|(ti,t)|{
            question_count+=t.questions.len();
            let mut item=json!({"index":ti+1,"name":t.name,"question_count":t.questions.len(),"info":inspect_info(&t.info, answers)});
            if questions||answers {item["questions"]=json!(t.questions.iter().enumerate().map(|(i,q)|question_json(q,i+1,answers)).collect::<Vec<_>>());}
            item
        }).collect();
        json!({"index":ri+1,"name":r.name,"kind":r.kind,"info":inspect_info(&r.info, answers),"themes":themes})
    }).collect();
    let mut result = json!({"schema_version":SCHEMA_VERSION,"ok":true,"path":path,"sha256":s.hash,"source_version":s.version,
        "package":{"name":p.name,"description":p.info.comments,"authors":p.info.authors,"sources":p.info.sources,"tags":p.tags,"language":p.language,"difficulty":p.difficulty,"restriction":p.restriction},
        "round_count":round_count,"question_count":question_count,"rounds":rounds,
        "media":{"images":p.media.images.len(),"audio":p.media.audio.len(),"video":p.media.video.len(),"html":p.media.html.len()},
        "missing_media":p.missing_media()});
    if answers {
        if let Some(value) = &p.info.showman_comments {
            result["package"]["showmanComments"] = json!(value);
        }
        if let Some(value) = &p.info.extension {
            result["package"]["extension"] = json!(value);
        }
    }
    Ok(result)
}
fn contains_text(value: &Value, query: &str) -> bool {
    match value {
        Value::String(text) => text.to_lowercase().contains(query),
        Value::Array(values) => values.iter().any(|v| contains_text(v, query)),
        Value::Object(fields) => fields.values().any(|v| contains_text(v, query)),
        _ => false,
    }
}
pub fn catalog(directory: &Path, query: Option<&str>, limit: usize) -> Result<Value> {
    if limit == 0 || limit > 500 {
        return Err(plan_error("catalog limit must be between 1 and 500"));
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        if entry.file_type().map_err(io_error)?.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("siq"))
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    let available = paths.len();
    let mut packs = Vec::new();
    let mut errors = Vec::new();
    let query = query.map(str::to_lowercase);
    for path in paths.into_iter().take(limit) {
        match inspect(&path, false, false) {
            Ok(v) => {
                if query.as_ref().is_none_or(|q| {
                    let fields = json!({"package":v["package"],"rounds":v["rounds"]});
                    contains_text(&fields, q)
                }) {
                    packs.push(v);
                }
            }
            Err(error) => errors.push(json!({"path":path.display().to_string(),"error":error})),
        }
    }
    Ok(
        json!({"schema_version":SCHEMA_VERSION,"ok":true,"available":available,"scanned":available.min(limit),"truncated":available>limit,"packs":packs,"errors":errors}),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub language: Option<String>,
    pub difficulty: Option<u32>,
    #[serde(deserialize_with = "unique_sources")]
    pub sources: BTreeMap<String, SourceSpec>,
    pub editor_metadata: Option<editor_metadata::MetadataPlan>,
    pub rounds: Vec<RoundSpec>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    pub path: PathBuf,
    pub sha256: String,
}
fn unique_sources<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, SourceSpec>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = BTreeMap<String, SourceSpec>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a map of unique source aliases")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, SourceSpec>()? {
                if result.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate source alias"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Visitor)
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundSpec {
    pub name: Option<String>,
    pub take: Vec<Selection>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub source: String,
    pub round: usize,
    pub themes: Option<Vec<usize>>,
}
#[derive(Debug, Clone)]
struct Asset {
    source: String,
    name: String,
    size: u64,
    sha256: String,
}
struct RoundTemplate {
    name: String,
    kind: String,
    info: Value,
    attributes: BTreeMap<String, String>,
    info_xml: String,
}
pub struct Prepared {
    sources: BTreeMap<String, Source>,
    xml: String,
    assets: BTreeMap<String, Asset>,
    editor_files: BTreeMap<&'static str, Vec<u8>>,
    summary: Value,
}
impl Prepared {
    pub fn summary(&self) -> &Value {
        &self.summary
    }
}
fn read_plan(path: &Path) -> Result<Plan> {
    let file = File::open(path).map_err(io_error)?;
    let mut bytes = Vec::new();
    file.take(MAX_PLAN + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_PLAN {
        return Err(plan_error("plan exceeds 1 MiB"));
    }
    let plan: Plan = serde_json::from_slice(&bytes).map_err(|e| plan_error(e.to_string()))?;
    if plan.schema_version != SCHEMA_VERSION
        || plan.name.trim().is_empty()
        || plan.sources.is_empty()
        || plan.sources.len() > MAX_SOURCES
        || plan.rounds.is_empty()
        || plan.rounds.len() > MAX_ROUNDS
    {
        return Err(plan_error(
            "expected schema_version 1, a name, 1..32 sources and 1..100 rounds",
        ));
    }
    if plan.difficulty.is_some_and(|d| !(1..=10).contains(&d)) {
        return Err(plan_error("difficulty must be 1..10"));
    }
    Ok(plan)
}
fn local_child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|n| {
        n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(NS)
    })
}
fn raw<'a>(xml: &'a str, node: Node<'_, '_>) -> &'a str {
    &xml[node.range()]
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn add_tag(out: &mut String, name: &str, value: &str) {
    out.push_str(&format!("<{name}>{}</{name}>", escape(value)));
}
fn add_list(out: &mut String, outer: &str, inner: &str, values: &BTreeSet<String>) {
    if values.is_empty() {
        return;
    }
    out.push_str(&format!("<{outer}>"));
    for v in values {
        add_tag(out, inner, v);
    }
    out.push_str(&format!("</{outer}>"));
}
fn clean_info(info: &Info) -> Value {
    json!(info)
}
fn add_namespaces(node: Node<'_, '_>, ns: &mut BTreeMap<String, String>) -> Result<()> {
    for item in node.namespaces() {
        let prefix = item.name().unwrap_or("");
        if prefix == "xml" {
            continue;
        }
        if prefix.is_empty() && item.uri() != NS {
            return Err(plan_error(
                "selected fragment uses an incompatible default namespace",
            ));
        }
        if let Some(old) = ns.get(prefix)
            && old != item.uri()
        {
            return Err(plan_error(format!(
                "conflicting namespace prefix {prefix}; split the composition"
            )));
        }
        ns.insert(prefix.to_owned(), item.uri().to_owned());
    }
    Ok(())
}
fn attrs(round: Node<'_, '_>) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for a in round.attributes() {
        if a.namespace().is_some() {
            return Err(plan_error(
                "namespaced round attributes are not supported by composition",
            ));
        }
        if !["name", "type"].contains(&a.name()) {
            out.insert(a.name().to_owned(), a.value().to_owned());
        }
    }
    Ok(out)
}
fn ref_parameter(p: &Parameter, needed: &mut BTreeSet<String>) -> Result<()> {
    if p.is_ref {
        return Err(plan_error(format!(
            "parameter-level reference {} requires a dedicated importer",
            p.name
        )));
    }
    if let Some(group) = &p.group {
        for param in group {
            ref_parameter(param, needed)?;
        }
    }
    if let Some(items) = &p.content {
        for item in items {
            let folder = match item.kind.as_str() {
                "image" => Some("Images"),
                "audio" => Some("Audio"),
                "video" => Some("Video"),
                "html" => Some("Html"),
                _ => None,
            };
            if item.is_ref {
                let folder = folder.ok_or_else(|| {
                    plan_error(format!("unsupported reference kind {}", item.kind))
                })?;
                if !siq_archive::safe_file_path(&item.value) {
                    return Err(invalid("unsafe referenced media name"));
                }
                needed.insert(format!("{folder}/{}", item.value));
            } else if matches!(item.kind.as_str(), "image" | "audio" | "video")
                && !item.value.is_empty()
            {
                return Err(plan_error(
                    "external media is not fetched; embed it in the source package",
                ));
            }
        }
    }
    Ok(())
}
fn read_assets(source_id: &str, s: &mut Source, needed: &BTreeSet<String>) -> Result<Vec<Asset>> {
    s.file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let (mut arch, entries) = siq_archive::open(&mut s.file).map_err(invalid)?;
    let mut out = Vec::new();
    let mut total = 0u64;
    for (i, e) in entries
        .iter()
        .enumerate()
        .filter(|(_, e)| needed.contains(&e.name))
    {
        if e.is_dir {
            return Err(invalid("media reference resolves to a directory"));
        }
        let mut f = arch.by_index(i).map_err(invalid)?;
        if f.size() > MAX_MEDIA {
            return Err(invalid(format!("media exceeds 128 MiB: {}", e.name)));
        }
        let expected = f.size();
        let (sha256, size) = hash_reader((&mut f).take(MAX_MEDIA + 1))?;
        if size != expected || size > MAX_MEDIA {
            return Err(invalid("media size mismatch"));
        }
        total = total
            .checked_add(size)
            .ok_or_else(|| invalid("media size overflow"))?;
        if total > MAX_TOTAL_MEDIA {
            return Err(invalid("selected media exceeds 512 MiB"));
        }
        out.push(Asset {
            source: source_id.to_owned(),
            name: e.name.clone(),
            size,
            sha256,
        });
    }
    if out.len() != needed.len() {
        return Err(invalid(
            "one or more selected internal media references are missing",
        ));
    }
    Ok(out)
}
pub fn prepare(path: &Path) -> Result<Prepared> {
    let plan = read_plan(path)?;
    let base = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let used: BTreeSet<_> = plan
        .rounds
        .iter()
        .flat_map(|r| &r.take)
        .map(|s| s.source.as_str())
        .collect();
    if used.len() != plan.sources.len() || used.iter().any(|id| !plan.sources.contains_key(*id)) {
        return Err(plan_error("source aliases must exactly match selections"));
    }
    let mut sources = BTreeMap::new();
    for (id, spec) in &plan.sources {
        if id.trim().is_empty()
            || spec.sha256.len() != 64
            || !spec
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(plan_error("source alias and lowercase SHA-256 required"));
        }
        let s = Source::open(&base.join(&spec.path))?;
        if s.hash != spec.sha256 {
            return Err(err(
                "source_changed",
                format!("SHA-256 mismatch for source {id}"),
            ));
        }
        if s.version != 5 {
            return Err(plan_error(
                "compose accepts SIQ v5 sources only; inspect can read v4",
            ));
        }
        sources.insert(id.clone(), s);
    }
    let mut namespaces = BTreeMap::from([(String::new(), NS.to_owned())]);
    let mut need: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut selected = HashSet::new();
    let mut xml_rounds = String::new();
    let mut summary_rounds = Vec::new();
    let mut theme_count = 0usize;
    let mut question_count = 0usize;
    let mut warnings = BTreeSet::new();
    for (idx, round_plan) in plan.rounds.iter().enumerate() {
        if round_plan.take.is_empty() {
            return Err(plan_error("round take must not be empty"));
        }
        let mut template: Option<RoundTemplate> = None;
        let mut theme_fragments = String::new();
        let mut theme_summary = Vec::new();
        for take in &round_plan.take {
            let s = sources
                .get(&take.source)
                .ok_or_else(|| plan_error("unknown source alias"))?;
            let ri = take
                .round
                .checked_sub(1)
                .ok_or_else(|| plan_error("round indices are 1-based"))?;
            let round = s
                .package
                .rounds
                .get(ri)
                .ok_or_else(|| plan_error("round index out of bounds"))?;
            if !["standart", "table", "final"].contains(&round.kind.as_str()) {
                return Err(plan_error(format!(
                    "unsupported output round kind {}",
                    round.kind
                )));
            }
            if round.kind == "final" && (idx + 1 != plan.rounds.len() || round_plan.take.len() != 1)
            {
                return Err(plan_error(
                    "a final round must be last and selected from a single source round",
                ));
            }
            let doc = parse_xml(&s.xml).map_err(invalid)?;
            let round_node = local_child(doc.root_element(), "rounds")
                .and_then(|n| {
                    n.children()
                        .filter(|n| n.is_element() && n.tag_name().name() == "round")
                        .nth(ri)
                })
                .ok_or_else(|| invalid("round XML/model mismatch"))?;
            add_namespaces(round_node, &mut namespaces)?;
            let attributes = attrs(round_node)?;
            let info = clean_info(&round.info);
            let info_xml = local_child(round_node, "info")
                .map(|n| raw(&s.xml, n).to_owned())
                .unwrap_or_default();
            if let Some(first) = &template {
                if first.kind != round.kind
                    || first.info != info
                    || first.attributes != attributes
                    || first.info_xml != info_xml
                {
                    return Err(plan_error(
                        "combined themes have incompatible round kind, metadata or attributes; use separate output rounds",
                    ));
                }
            } else {
                template = Some(RoundTemplate {
                    name: round.name.clone(),
                    kind: round.kind.clone(),
                    info,
                    attributes,
                    info_xml,
                });
            }
            let themes_node =
                local_child(round_node, "themes").ok_or_else(|| invalid("round has no themes"))?;
            if themes_node.attributes().len() != 0 {
                return Err(plan_error("themes container has unsupported attributes"));
            }
            let raw_themes: Vec<_> = themes_node
                .children()
                .filter(|n| n.is_element() && n.tag_name().name() == "theme")
                .collect();
            if raw_themes.len() != round.themes.len() {
                return Err(invalid("theme XML/model mismatch"));
            }
            let indices = take
                .themes
                .clone()
                .unwrap_or_else(|| (1..=round.themes.len()).collect());
            if indices.is_empty() {
                return Err(plan_error("theme selection must not be empty"));
            }
            for ti in indices {
                let tix = ti
                    .checked_sub(1)
                    .ok_or_else(|| plan_error("theme indices are 1-based"))?;
                let theme = round
                    .themes
                    .get(tix)
                    .ok_or_else(|| plan_error("theme index out of bounds"))?;
                if !selected.insert((s.hash.clone(), ri, tix)) {
                    return Err(plan_error(
                        "duplicate theme selection; remove the duplicate",
                    ));
                }
                theme_count += 1;
                question_count += theme.questions.len();
                if theme_count > MAX_THEMES {
                    return Err(plan_error("composition exceeds 512 themes"));
                }
                if theme.questions.is_empty() {
                    return Err(plan_error("empty theme selected"));
                }
                if round.kind == "final" && theme.questions.len() != 1 {
                    return Err(plan_error(
                        "a final theme must have exactly one authored question",
                    ));
                }
                let raw_theme = raw_themes[tix];
                add_namespaces(raw_theme, &mut namespaces)?;
                theme_fragments.push_str(raw(&s.xml, raw_theme));
                if xml_rounds.len().saturating_add(theme_fragments.len()) > MAX_OUTPUT_XML {
                    return Err(plan_error("composed content.xml exceeds 2 MiB"));
                }
                let needed = need.entry(take.source.clone()).or_default();
                for q in &theme.questions {
                    for param in &q.parameters {
                        ref_parameter(param, needed)?;
                    }
                }
                theme_summary.push(json!({"source":take.source,"round":take.round,"theme":ti,"name":theme.name,"question_count":theme.questions.len()}));
            }
        }
        let RoundTemplate {
            name: original,
            kind,
            attributes,
            info_xml: info,
            ..
        } = template.ok_or_else(|| plan_error("empty round"))?;
        let name = round_plan.name.as_deref().unwrap_or(&original);
        if name.trim().is_empty() {
            return Err(plan_error("round name must not be empty"));
        }
        xml_rounds.push_str(&format!(
            "<round name=\"{}\" type=\"{}\"",
            escape(name),
            escape(&kind)
        ));
        for (k, v) in attributes {
            xml_rounds.push_str(&format!(" {k}=\"{}\"", escape(&v)));
        }
        xml_rounds.push('>');
        xml_rounds.push_str(&info);
        xml_rounds.push_str("<themes>");
        xml_rounds.push_str(&theme_fragments);
        xml_rounds.push_str("</themes></round>");
        summary_rounds.push(json!({"index":idx+1,"name":name,"kind":kind,"themes":theme_summary}));
    }
    let mut authors: BTreeSet<_> = plan.authors.iter().cloned().collect();
    let mut tags: BTreeSet<_> = plan.tags.iter().cloned().collect();
    let mut credits = BTreeSet::new();
    let mut restrictions = BTreeSet::new();
    let mut languages = BTreeSet::new();
    let mut showman_comments = BTreeSet::new();
    let mut extensions = BTreeSet::new();
    for s in sources.values() {
        showman_comments.insert(s.package.info.showman_comments.as_deref());
        extensions.insert(s.package.info.extension.as_deref());
        authors.extend(s.package.info.authors.iter().cloned());
        tags.extend(s.package.tags.iter().cloned());
        credits.extend(s.package.info.sources.iter().cloned());
        credits.insert(format!("Source package: {}", s.package.name));
        if !s.package.publisher.is_empty() {
            credits.insert(format!("Publisher: {}", s.package.publisher));
        }
        if !s.package.restriction.is_empty() {
            restrictions.insert(s.package.restriction.clone());
        }
        if !s.package.language.is_empty() {
            languages.insert(s.package.language.clone());
        }
        if !s.package.file_hashes.is_empty() {
            warnings.insert("The new package omits source integrity registries; output media SHA-256 is verified separately.".to_owned());
        }
        if !s.package.logo.is_empty() {
            warnings.insert(
                "Source package logos are not included in the newly composed package.".to_owned(),
            );
        }
        if !s.package.info.comments.is_empty() {
            warnings.insert("Package-level descriptions are replaced by the planned description; round/theme/question info is preserved.".to_owned());
        }
    }
    if showman_comments.len() > 1 || extensions.len() > 1 {
        return Err(plan_error(
            "source package showmanComments or extension conflicts; separate those packs",
        ));
    }
    if restrictions.len() > 1 {
        return Err(plan_error(
            "source restrictions conflict; separate those packs",
        ));
    }
    let language = plan
        .language
        .clone()
        .or_else(|| {
            if languages.len() == 1 {
                languages.first().cloned()
            } else {
                None
            }
        })
        .unwrap_or_default();
    if languages.len() > 1 && plan.language.is_none() {
        warnings
            .insert("Sources have different languages; output language is unspecified.".to_owned());
    }
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><package name=\"{}\" version=\"5\" difficulty=\"{}\"",
        escape(&plan.name),
        plan.difficulty.unwrap_or(5)
    );
    if !language.is_empty() {
        xml.push_str(&format!(" language=\"{}\"", escape(&language)));
    }
    if let Some(restriction) = restrictions.first() {
        xml.push_str(&format!(" restriction=\"{}\"", escape(restriction)));
    }
    for (prefix, uri) in namespaces {
        if prefix.is_empty() {
            xml.push_str(&format!(" xmlns=\"{}\"", escape(&uri)));
        } else {
            xml.push_str(&format!(" xmlns:{prefix}=\"{}\"", escape(&uri)));
        }
    }
    xml.push('>');
    add_list(&mut xml, "tags", "tag", &tags);
    xml.push_str("<info>");
    add_list(&mut xml, "authors", "author", &authors);
    add_list(&mut xml, "sources", "source", &credits);
    if !plan.description.is_empty() {
        add_tag(&mut xml, "comments", &plan.description);
    }
    if let Some(Some(value)) = showman_comments.first() {
        add_tag(&mut xml, "showmanComments", value);
    }
    if let Some(Some(value)) = extensions.first() {
        add_tag(&mut xml, "extension", value);
    }
    xml.push_str("</info><rounds>");
    xml.push_str(&xml_rounds);
    xml.push_str("</rounds></package>");
    if xml.len() > MAX_OUTPUT_XML {
        return Err(plan_error("composed content.xml exceeds 2 MiB"));
    }
    parse_xml(&xml).map_err(invalid)?;
    let mut assets: BTreeMap<String, Asset> = BTreeMap::new();
    let mut folded = BTreeMap::new();
    let mut media_total = 0u64;
    for (id, s) in &mut sources {
        let needed = need.remove(id).unwrap_or_default();
        for asset in read_assets(id, s, &needed)? {
            let case = asset.name.to_lowercase();
            if let Some(previous) = folded.insert(case, asset.name.clone())
                && previous != asset.name
            {
                return Err(err(
                    "media_collision",
                    "case-insensitive media path collision",
                ));
            }
            if let Some(old) = assets.get(&asset.name) {
                if old.sha256 != asset.sha256 {
                    return Err(err(
                        "media_collision",
                        format!(
                            "different bytes for {} in sources {} and {}; resolve explicitly",
                            asset.name, old.source, asset.source
                        ),
                    ));
                }
                continue;
            }
            media_total = media_total
                .checked_add(asset.size)
                .ok_or_else(|| invalid("media size overflow"))?;
            if media_total > MAX_TOTAL_MEDIA {
                return Err(plan_error("output media exceeds 512 MiB"));
            }
            if asset.name.starts_with("Html/") {
                warnings.insert("HTML media is copied as opaque bytes; this does not enable HTML execution or guarantee host playback.".to_owned());
            }
            assets.insert(asset.name.clone(), asset);
        }
        if hash_file(&mut s.file)? != s.hash {
            return Err(err(
                "source_changed",
                format!("source {id} changed during planning"),
            ));
        }
    }
    let (editor_files, editor_summary) = if let Some(config) = &plan.editor_metadata {
        editor_metadata::remap(config, &mut sources, &summary_rounds)?
    } else {
        (BTreeMap::new(), Value::Null)
    };
    for (id, source) in &mut sources {
        if hash_file(&mut source.file)? != source.hash {
            return Err(err(
                "source_changed",
                format!("source {id} changed during metadata remapping"),
            ));
        }
    }
    if assets.len() + editor_files.len() + 2 > MAX_ENTRIES {
        return Err(plan_error("output exceeds 4096 archive entries"));
    }
    let omitted_editor_sidecars: Vec<_> = sources
        .iter()
        .filter(|_| editor_files.is_empty())
        .flat_map(|(id, source)| {
            source.editor_sidecars.iter().map(move |(name, purpose)| {
                json!({"source":id,"member":name,"purpose":purpose,"reason":"positional_editor_metadata_not_remapped"})
            })
        })
        .collect();
    if !omitted_editor_sidecars.is_empty() {
        warnings.insert("Editor-only positional sidecars are omitted; pricing/interlude behavior or caption layout may change when reopened in the editor. Review omitted_editor_sidecars.".to_owned());
    }
    let mut summary = json!({"schema_version":SCHEMA_VERSION,"ok":true,"dry_run":true,"name":plan.name,"round_count":plan.rounds.len(),"theme_count":theme_count,"question_count":question_count,
        "media_count":assets.len(),"media_bytes":media_total,"rounds":summary_rounds,"warnings":warnings,"omitted_editor_sidecars":omitted_editor_sidecars,
        "sources":sources.iter().map(|(id,s)|json!({"id":id,"sha256":s.hash})).collect::<Vec<_>>()});
    if !editor_summary.is_null() {
        summary["editor_metadata"] = editor_summary;
    }
    Ok(Prepared {
        sources,
        xml,
        assets,
        editor_files,
        summary,
    })
}

fn archive_name(name: &str) -> String {
    // Match the source reader's one percent-decode, retaining directory separators.
    name.split('/')
        .map(|s| {
            utf8_percent_encode(s, NON_ALPHANUMERIC)
                .to_string()
                .replace("%2D", "-")
                .replace("%2E", ".")
                .replace("%5F", "_")
                .replace("%7E", "~")
        })
        .collect::<Vec<_>>()
        .join("/")
}
fn content_types(
    assets: &BTreeMap<String, Asset>,
    editor_files: &BTreeMap<&str, Vec<u8>>,
) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"si/xml\" />",
    );
    for name in editor_files.keys() {
        out.push_str(&format!(
            "<Override PartName=\"/{}\" ContentType=\"application/json\" />",
            escape(name)
        ));
    }
    for name in assets.keys() {
        let ext = Path::new(name)
            .extension()
            .and_then(|p| p.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            "avif" => "image/avif",
            "bmp" => "image/bmp",
            "svg" => "image/svg+xml",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "opus" | "ogg" => "audio/ogg",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "html" | "htm" => "text/html",
            _ => "application/octet-stream",
        };
        out.push_str(&format!(
            "<Override PartName=\"/{}\" ContentType=\"{mime}\" />",
            escape(&archive_name(name))
        ));
    }
    out.push_str("</Types>");
    out
}
// Validate the same bounded archive and selected-media digests before publishing.
// Never overwrite an existing pack or modify source files.
pub fn apply(mut prepared: Prepared, output: &Path) -> Result<Value> {
    if output.to_str().is_none() {
        return Err(plan_error("output path must be UTF-8"));
    }
    if output
        .extension()
        .is_none_or(|e| !e.eq_ignore_ascii_case("siq"))
    {
        return Err(plan_error("output must end in .siq"));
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
    let mut temp = NamedTempFile::new_in(dir).map_err(io_error)?;
    {
        let mut writer = ZipWriter::new(temp.as_file_mut());
        let xml_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let media_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer
            .start_file("content.xml", xml_opts)
            .map_err(io_error)?;
        writer
            .write_all(prepared.xml.as_bytes())
            .map_err(io_error)?;
        writer
            .start_file("[Content_Types].xml", xml_opts)
            .map_err(io_error)?;
        writer
            .write_all(content_types(&prepared.assets, &prepared.editor_files).as_bytes())
            .map_err(io_error)?;
        for (&name, bytes) in &prepared.editor_files {
            writer.start_file(name, xml_opts).map_err(io_error)?;
            writer.write_all(bytes).map_err(io_error)?;
        }
        for (id, s) in &mut prepared.sources {
            if hash_file(&mut s.file)? != s.hash {
                return Err(err(
                    "source_changed",
                    format!("source {id} changed before writing"),
                ));
            }
            s.file.seek(SeekFrom::Start(0)).map_err(io_error)?;
            {
                let (mut arch, entries) = siq_archive::open(&mut s.file).map_err(invalid)?;
                for (i, e) in entries.iter().enumerate() {
                    let Some(asset) = prepared.assets.get(&e.name).filter(|a| &a.source == id)
                    else {
                        continue;
                    };
                    let mut f = arch.by_index(i).map_err(invalid)?;
                    if f.size() != asset.size {
                        return Err(err("source_changed", "selected media size changed"));
                    }
                    writer
                        .start_file(archive_name(&asset.name), media_opts)
                        .map_err(io_error)?;
                    let mut sha = Sha256::new();
                    let mut total = 0;
                    let mut buf = [0; 64 * 1024];
                    loop {
                        let n = f.read(&mut buf).map_err(io_error)?;
                        if n == 0 {
                            break;
                        }
                        total += n as u64;
                        if total > asset.size {
                            return Err(err("source_changed", "selected media grew"));
                        }
                        sha.update(&buf[..n]);
                        writer.write_all(&buf[..n]).map_err(io_error)?;
                    }
                    if total != asset.size || format!("{:x}", sha.finalize()) != asset.sha256 {
                        return Err(err("source_changed", "selected media bytes changed"));
                    }
                }
            }
            if hash_file(&mut s.file)? != s.hash {
                return Err(err(
                    "source_changed",
                    format!("source {id} changed while writing"),
                ));
            }
        }
        writer.finish().map_err(io_error)?;
    }
    temp.as_file_mut().sync_all().map_err(io_error)?;
    let mut reopened = Source::open(temp.path())?;
    editor_metadata::verify(&mut reopened, &prepared.editor_files)?;
    if !reopened.package.missing_media().is_empty() {
        return Err(invalid("output has missing referenced media"));
    }
    let expected: BTreeSet<_> = prepared.assets.keys().cloned().collect();
    let actual = read_assets("output", &mut reopened, &expected)?;
    if actual.len() != prepared.assets.len()
        || actual.iter().any(|a| {
            prepared
                .assets
                .get(&a.name)
                .is_none_or(|expected| a.sha256 != expected.sha256 || a.size != expected.size)
        })
    {
        return Err(invalid("output media verification failed"));
    }
    let actual_themes: usize = reopened.package.rounds.iter().map(|r| r.themes.len()).sum();
    let actual_questions: usize = reopened
        .package
        .rounds
        .iter()
        .flat_map(|r| &r.themes)
        .map(|t| t.questions.len())
        .sum();
    if prepared.summary["round_count"] != json!(reopened.package.rounds.len())
        || prepared.summary["theme_count"] != json!(actual_themes)
        || prepared.summary["question_count"] != json!(actual_questions)
    {
        return Err(invalid(
            "output model counts disagree with the composition plan",
        ));
    }
    let hash = reopened.hash.clone();
    drop(reopened);
    temp.persist_noclobber(output).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            err("output_exists", "output already exists")
        } else {
            io_error(e.error)
        }
    })?;
    let mut summary = prepared.summary;
    summary["dry_run"] = json!(false);
    summary["output"] = json!(output);
    summary["sha256"] = json!(hash);
    summary["validated"] = json!(true);
    Ok(summary)
}
pub fn validate(path: &Path) -> Result<Value> {
    let mut source = Source::open(path)?;
    let missing = source.package.missing_media();
    if !missing.is_empty() {
        return Err(invalid(format!(
            "{} missing internal media references",
            missing.len()
        )));
    }
    let mut names = BTreeSet::new();
    for (folder, files) in [
        ("Images", &source.package.media.images),
        ("Audio", &source.package.media.audio),
        ("Video", &source.package.media.video),
        ("Html", &source.package.media.html),
    ] {
        for file in files {
            names.insert(format!("{folder}/{file}"));
        }
    }
    let assets = read_assets("input", &mut source, &names)?;
    if hash_file(&mut source.file)? != source.hash {
        return Err(err("source_changed", "pack changed during validation"));
    }
    Ok(
        json!({"schema_version":SCHEMA_VERSION,"ok":true,"sha256":source.hash,"source_version":source.version,"media_crc_and_sha256_verified":assets.len(),"missing_media":0,"host_playback_verified":false}),
    )
}
