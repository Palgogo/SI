//! Limited SIQ v5 reader for the first Rust walking-skeleton slice.
#[path = "../../../shared/siq_archive.rs"]
mod siq_archive;
mod v4;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;
use serde_json::{Value, json};
use siq_archive::safe_file_path;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::{Read, Seek, SeekFrom},
};

const MAX_XML_BYTES: u64 = 2 * 1024 * 1024;
const MAX_XML_NODES: u32 = 200_000;
const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_IMAGE_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const NS: &str = "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd";

#[derive(Debug, Serialize, Default)]
pub struct Info {
    pub authors: Vec<String>,
    pub sources: Vec<String>,
    pub comments: String,
}

#[derive(Debug, Serialize, Default)]
pub struct MediaFiles {
    pub images: Vec<String>,
    pub audio: Vec<String>,
    pub video: Vec<String>,
    pub html: Vec<String>,
}

#[derive(Debug)]
pub struct Package {
    pub name: String,
    pub version: u32,
    pub restriction: String,
    pub publisher: String,
    pub difficulty: i32,
    pub date: String,
    pub language: String,
    pub logo: String,
    pub tags: Vec<String>,
    pub info: Info,
    pub rounds: Vec<Round>,
    pub media: MediaFiles,
}

#[derive(Debug)]
pub struct Round {
    pub name: String,
    pub kind: String,
    pub info: Info,
    pub themes: Vec<Theme>,
}

#[derive(Debug)]
pub struct Theme {
    pub name: String,
    pub info: Info,
    pub questions: Vec<Question>,
}

#[derive(Debug)]
pub struct Question {
    pub price: i32,
    pub type_name: String,
    pub parameters: Vec<Parameter>,
    pub right: Vec<String>,
    pub wrong: Vec<String>,
    pub info: Info,
}

impl Question {
    /// Resolve by SIQ parameter name, not element order. The metadata reader
    /// preserves ordered parameters for the C# model contract; the engine
    /// separately validates the playable subset.
    pub fn content(&self, name: &str) -> Option<&[ContentItem]> {
        self.parameters
            .iter()
            .find(|p| p.name == name)?
            .content
            .as_deref()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub is_ref: bool,
    pub simple: String,
    pub content: Option<Vec<ContentItem>>,
    pub group: Option<()>,
    pub numbers: Option<NumberSet>,
}

#[derive(Debug, Clone, Copy, Serialize, Eq, PartialEq)]
pub struct NumberSet {
    pub min: i32,
    pub max: i32,
    pub step: i32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
    pub is_ref: bool,
    pub placement: String,
    pub duration: u64,
    pub wait_for_finish: bool,
}

/// Read metadata from a real SIQ ZIP without extracting or decoding media.
/// Only modern v5 simple questions are accepted in this first slice.
pub fn load(reader: impl Read + Seek) -> Result<Package, String> {
    let (mut archive, entries) = siq_archive::open(reader)?;
    let mut media = MediaFiles::default();
    let mut content = None;
    for (index, entry) in entries.into_iter().enumerate() {
        if entry.is_dir {
            continue;
        }
        let name = entry.name;
        match name.as_str() {
            "content.xml" => {
                let file = archive
                    .by_index(index)
                    .map_err(|e| format!("ZIP entry {name}: {e}"))?;
                content = Some(read_bounded_xml(file)?);
            }
            "Texts/authors.xml" | "Texts/sources.xml" => {
                let file = archive
                    .by_index(index)
                    .map_err(|e| format!("ZIP entry {name}: {e}"))?;
                let xml = read_bounded_xml(file)?;
                let doc = parse_xml(&xml)?;
                if doc.root_element().children().any(|n| n.is_element()) {
                    return Err("non-empty author/source registries are not supported yet".into());
                }
            }
            _ => {
                if let Some((collection, filename)) = name.split_once('/') {
                    let files = match collection {
                        "Images" => Some(&mut media.images),
                        "Audio" => Some(&mut media.audio),
                        "Video" => Some(&mut media.video),
                        "Html" => Some(&mut media.html),
                        _ => None,
                    };
                    if let Some(files) = files {
                        files.push(filename.to_owned());
                    }
                }
            }
        }
    }
    for files in [
        &mut media.images,
        &mut media.audio,
        &mut media.video,
        &mut media.html,
    ] {
        // C# StringComparer.Ordinal orders UTF-16 code units.
        files.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    }
    let mut xml = content.ok_or("SIQ archive is missing content.xml")?;
    let is_v4 = parse_xml(&xml)?.root_element().tag_name().namespace() == Some(v4::V4_NS);
    if is_v4 {
        xml = v4::upgrade(&xml)?;
    }
    let doc = parse_xml(&xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "package" || root.tag_name().namespace() != Some(NS) {
        return Err("expected a v5 SIQ package root and namespace".into());
    }
    let version = root.attribute("version").unwrap_or("5");
    if version != "5" && version != "5.0" {
        return Err(format!("unsupported package version {version}"));
    }
    // `files` is a hash registry for integrity tools; the package logo is
    // shown by SIGame only in its lobby. Neither changes the game.
    only_children(root, &["tags", "info", "files", "rounds"])?;
    let rounds = children(root, "rounds", "round")?
        .into_iter()
        .map(parse_round)
        .collect::<Result<_, _>>()?;
    Ok(Package {
        name: required_attr(root, "name")?,
        version: 5,
        restriction: attr(root, "restriction", ""),
        publisher: attr(root, "publisher", ""),
        difficulty: attr(root, "difficulty", "5")
            .parse()
            .map_err(|_| "invalid difficulty")?,
        date: attr(root, "date", ""),
        language: attr(root, "language", ""),
        logo: String::new(),
        tags: text_list(root, "tags", "tag")?,
        info: parse_info(root)?,
        rounds,
        media,
    })
}

/// Read only referenced image entries from the already parsed package's ZIP.
/// A caller may use the metadata-only reader independently; this operation
/// refuses missing images rather than filling gaps or touching the filesystem.
/// Both entry count and actual decompressed bytes are bounded.
pub fn read_image_assets(
    mut reader: impl Read + Seek,
    package: &Package,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let wanted = package.image_refs();
    if wanted.iter().any(|name| !safe_file_path(name)) {
        return Err("unsafe image reference".into());
    }
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("seek SIQ: {e}"))?;
    let (mut archive, entries) = siq_archive::open(reader)?;
    let mut images = HashMap::new();
    let mut remaining = MAX_IMAGE_TOTAL_BYTES;
    for (index, entry) in entries.into_iter().enumerate() {
        let Some(reference) = entry.name.strip_prefix("Images/") else {
            continue;
        };
        if entry.is_dir || !wanted.contains(reference) {
            continue;
        }
        let file = archive
            .by_index(index)
            .map_err(|e| format!("ZIP image {reference}: {e}"))?;
        let limit = MAX_IMAGE_BYTES.min(remaining);
        let declared = file.size();
        if declared == 0 {
            return Err(format!("empty internal image Images/{reference}"));
        }
        if declared > limit {
            return Err(format!("image {reference} exceeds SIQ image byte budget"));
        }
        let mut bytes = Vec::new();
        file.take(declared + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("read image {reference}: {e}"))?;
        if bytes.len() as u64 > limit {
            return Err(format!("image {reference} exceeds SIQ image byte budget"));
        }
        if bytes.len() as u64 != declared {
            return Err(format!("ZIP image {reference} size mismatch"));
        }
        remaining -= bytes.len() as u64;
        images.insert(reference.to_owned(), bytes);
    }
    for reference in wanted {
        if !images.contains_key(reference) {
            return Err(format!("missing internal image Images/{reference}"));
        }
    }
    Ok(images)
}

fn read_bounded_xml(file: zip::read::ZipFile<'_, impl Read>) -> Result<String, String> {
    let declared = file.size();
    if declared > MAX_XML_BYTES {
        return Err("SIQ XML exceeds 2 MiB limit".into());
    }
    let mut data = String::new();
    file.take(declared + 1)
        .read_to_string(&mut data)
        .map_err(|e| format!("read SIQ XML: {e}"))?;
    if data.len() as u64 > MAX_XML_BYTES {
        return Err("SIQ XML exceeds 2 MiB limit".into());
    }
    if data.len() as u64 != declared {
        return Err("SIQ XML ZIP size mismatch".into());
    }
    Ok(data)
}

fn parse_xml(xml: &str) -> Result<Document<'_>, String> {
    Document::parse_with_options(
        xml.trim_start_matches('\u{feff}'),
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_XML_NODES,
        },
    )
    .map_err(|e| format!("invalid SIQ XML: {e}"))
}

fn attr(node: Node<'_, '_>, name: &str, default: &str) -> String {
    node.attribute(name).unwrap_or(default).to_owned()
}

fn required_attr(node: Node<'_, '_>, name: &str) -> Result<String, String> {
    node.attribute(name)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} missing attribute {name}", node.tag_name().name()))
}

fn bool_attr(node: Node<'_, '_>, name: &str, default: bool) -> Result<bool, String> {
    match node.attribute(name) {
        None => Ok(default),
        Some(value) if value.eq_ignore_ascii_case("true") => Ok(true),
        Some(value) if value.eq_ignore_ascii_case("false") => Ok(false),
        Some(_) => Err(format!("invalid boolean attribute {name}")),
    }
}

fn only_children(node: Node<'_, '_>, allowed: &[&str]) -> Result<(), String> {
    for child in node.children().filter(Node::is_element) {
        if child.tag_name().namespace() != Some(NS) || !allowed.contains(&child.tag_name().name()) {
            return Err(format!(
                "unsupported XML element {} in {}",
                child.tag_name().name(),
                node.tag_name().name()
            ));
        }
    }
    Ok(())
}

fn child<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> Result<Option<Node<'a, 'input>>, String> {
    let mut found = node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == name);
    let first = found.next();
    if found.next().is_some() {
        return Err(format!("duplicate {name} element"));
    }
    Ok(first)
}

fn children<'a, 'input>(
    node: Node<'a, 'input>,
    container: &str,
    item: &str,
) -> Result<Vec<Node<'a, 'input>>, String> {
    let Some(list) = child(node, container)? else {
        return Ok(Vec::new());
    };
    only_children(list, &[item])?;
    Ok(list.children().filter(Node::is_element).collect())
}

fn text(node: Node<'_, '_>) -> Result<String, String> {
    only_children(node, &[])?;
    Ok(node
        .children()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect())
}

fn text_list(node: Node<'_, '_>, container: &str, item: &str) -> Result<Vec<String>, String> {
    children(node, container, item)?
        .into_iter()
        .map(text)
        .collect()
}

fn parse_info(node: Node<'_, '_>) -> Result<Info, String> {
    let Some(info) = child(node, "info")? else {
        return Ok(Info::default());
    };
    only_children(info, &["authors", "sources", "comments"])?;
    Ok(Info {
        authors: text_list(info, "authors", "author")?,
        sources: text_list(info, "sources", "source")?,
        comments: child(info, "comments")?
            .map(text)
            .transpose()?
            .unwrap_or_default(),
    })
}

fn parse_round(node: Node<'_, '_>) -> Result<Round, String> {
    only_children(node, &["info", "themes"])?;
    let kind = attr(node, "type", "standart");
    if !matches!(kind.as_str(), "standart" | "table" | "final") {
        return Err(format!("round type {kind} is not supported yet"));
    }
    let mut themes: Vec<Theme> = children(node, "themes", "theme")?
        .into_iter()
        .map(parse_theme)
        .collect::<Result<_, _>>()?;
    if kind == "final" {
        // Every final question is played as the classic final: each player
        // wagers privately, so the authored type and price do not apply.
        for question in themes.iter_mut().flat_map(|theme| &mut theme.questions) {
            question.type_name.clear();
            question.price = question.price.max(0);
            question
                .parameters
                .retain(|p| !matches!(p.name.as_str(), "price" | "selectionMode" | "theme"));
        }
    }
    Ok(Round {
        name: required_attr(node, "name")?,
        kind,
        info: parse_info(node)?,
        themes,
    })
}

fn parse_theme(node: Node<'_, '_>) -> Result<Theme, String> {
    only_children(node, &["info", "questions"])?;
    Ok(Theme {
        name: required_attr(node, "name")?,
        info: parse_info(node)?,
        questions: children(node, "questions", "question")?
            .into_iter()
            .map(parse_question)
            .collect::<Result<_, _>>()?,
    })
}

fn parse_question(node: Node<'_, '_>) -> Result<Question, String> {
    only_children(node, &["info", "params", "right", "wrong"])?;
    let type_name = attr(node, "type", "");
    if !matches!(
        type_name.as_str(),
        "" | "simple" | "noRisk" | "forAll" | "stake" | "stakeAll" | "secret" | "secretPublicPrice"
    ) {
        return Err(format!("question type {type_name} is not supported yet"));
    }
    let (groups, plain): (Vec<_>, Vec<_>) = children(node, "params", "param")?
        .into_iter()
        .partition(|param| param.attribute("type") == Some("group"));
    let mut parameters = plain
        .into_iter()
        .map(parse_parameter)
        .collect::<Result<Vec<_>, _>>()?;
    let mut options = Vec::new();
    for group in groups {
        if group.attribute("name") != Some("answerOptions") {
            return Err("only the answerOptions parameter group is supported".into());
        }
        for option in group.children().filter(Node::is_element) {
            let option = parse_parameter(option)?;
            let items = option.content.ok_or("answer option must be content")?;
            options.push((option.name, items));
        }
    }
    if parameters
        .iter()
        .filter(|p| p.name == "question" && p.content.is_some())
        .count()
        != 1
    {
        return Err("question requires exactly one content parameter named question".into());
    }
    let price: i32 = required_attr(node, "price")?
        .parse()
        .map_err(|_| "invalid question price")?;
    if matches!(type_name.as_str(), "secret" | "secretPublicPrice") {
        let prices = parameters
            .iter()
            .filter(|p| p.name == "price" && p.numbers.is_some())
            .count();
        if prices > 1 {
            return Err("secret has more than one numberSet price".into());
        }
        if prices == 0 {
            // Like SIEngine: without a price range the secret question keeps
            // its own price.
            parameters.retain(|p| p.name != "price");
            parameters.push(Parameter {
                name: "price".into(),
                kind: "numberSet".into(),
                is_ref: false,
                simple: String::new(),
                content: None,
                group: None,
                numbers: Some(NumberSet {
                    min: price,
                    max: price,
                    step: 0,
                }),
            });
        }
    }
    let mut right = text_list(node, "right", "answer")?;
    if !options.is_empty() {
        show_answer_options(&mut parameters, &mut right, options);
    }
    Ok(Question {
        price,
        type_name,
        parameters,
        right,
        wrong: text_list(node, "wrong", "answer")?,
        info: parse_info(node)?,
    })
}

/// The native host has no option picker yet. Like a printed quiz, the options
/// follow the question content as one more slide ("A) ..."), and the right
/// answer letter is expanded to the option text for the host and the reveal.
fn show_answer_options(
    parameters: &mut [Parameter],
    right: &mut [String],
    options: Vec<(String, Vec<ContentItem>)>,
) {
    let text_of = |items: &[ContentItem]| {
        items
            .iter()
            .filter(|item| item.kind == "text")
            .map(|item| item.value.trim())
            .collect::<Vec<_>>()
            .join(" ")
    };
    for answer in right.iter_mut() {
        if let Some((name, items)) = options.iter().find(|(name, _)| name == answer.trim()) {
            let label = text_of(items);
            if !label.is_empty() {
                *answer = format!("{name}) {label}");
            }
        }
    }
    let Some(question) = parameters
        .iter_mut()
        .find(|p| p.name == "question")
        .and_then(|p| p.content.as_mut())
    else {
        return;
    };
    let text_item = |value: String, wait_for_finish: bool| ContentItem {
        kind: "text".into(),
        value,
        is_ref: false,
        placement: "screen".into(),
        duration: 0,
        wait_for_finish,
    };
    if options
        .iter()
        .all(|(_, items)| items.iter().all(|item| item.kind == "text"))
    {
        let lines: Vec<String> = options
            .iter()
            .map(|(name, items)| format!("{name}) {}", text_of(items)))
            .collect();
        question.push(text_item(lines.join("\n"), true));
        return;
    }
    // Picture options: one slide per option, the letter as its caption.
    for (name, items) in options {
        let label = text_of(&items);
        let caption = if label.is_empty() {
            format!("{name})")
        } else {
            format!("{name}) {label}")
        };
        question.push(text_item(caption, false));
        if let Some(mut picture) = items.into_iter().find(|item| item.kind != "text") {
            picture.wait_for_finish = true;
            question.push(picture);
        } else if let Some(last) = question.last_mut() {
            last.wait_for_finish = true;
        }
    }
}

fn parse_parameter(node: Node<'_, '_>) -> Result<Parameter, String> {
    let name = required_attr(node, "name")?;
    let kind = attr(node, "type", "simple");
    let is_ref = bool_attr(node, "isRef", false)?;
    let (simple, content, numbers) = match kind.as_str() {
        "content" if !is_ref => {
            only_children(node, &["item"])?;
            let items = node
                .children()
                .filter(Node::is_element)
                .map(parse_item)
                .collect::<Result<_, _>>()?;
            (String::new(), Some(items), None)
        }
        "simple" => (text(node)?, None, None),
        "numberSet" if !is_ref => {
            only_children(node, &["numberSet"])?;
            let mut children = node.children().filter(Node::is_element);
            let ns = children.next().ok_or("missing numberSet")?;
            if children.next().is_some() {
                return Err("duplicate numberSet".into());
            }
            only_children(ns, &[])?;
            let number = |name| -> Result<i32, String> {
                attr(ns, name, "0")
                    .parse()
                    .map_err(|_| format!("invalid numberSet {name}"))
            };
            (
                String::new(),
                None,
                Some(NumberSet {
                    min: number("minimum")?,
                    max: number("maximum")?,
                    step: number("step")?,
                }),
            )
        }
        _ => return Err(format!("parameter type {kind} is not supported yet")),
    };
    Ok(Parameter {
        name,
        kind,
        is_ref,
        simple,
        content,
        group: None,
        numbers,
    })
}

fn parse_item(node: Node<'_, '_>) -> Result<ContentItem, String> {
    let kind = attr(node, "type", "text");
    if !matches!(kind.as_str(), "text" | "image" | "audio" | "video" | "html") {
        return Err(format!("content type {kind} is not supported yet"));
    }
    let is_ref = bool_attr(node, "isRef", false)?;
    let value = text(node)?;
    if is_ref && !safe_file_path(&value) {
        return Err("unsafe media reference".into());
    }
    Ok(ContentItem {
        placement: {
            let placement = attr(
                node,
                "placement",
                if kind == "audio" {
                    "background"
                } else {
                    "screen"
                },
            );
            // Only sound can play behind the screen; "replic" host lines and
            // background pictures or text are shown on screen.
            if kind == "audio" && placement == "background" {
                placement
            } else {
                "screen".into()
            }
        },
        kind,
        value,
        is_ref,
        duration: 0,
        wait_for_finish: bool_attr(node, "waitForFinish", true)?,
    })
}

impl Package {
    /// Unique internal image references, excluding unrelated archive entries.
    pub fn image_refs(&self) -> BTreeSet<&str> {
        self.rounds
            .iter()
            .flat_map(|round| &round.themes)
            .flat_map(|theme| &theme.questions)
            .flat_map(|question| &question.parameters)
            .filter_map(|parameter| parameter.content.as_ref())
            .flatten()
            .filter(|item| item.kind == "image" && item.is_ref)
            .map(|item| item.value.as_str())
            .collect()
    }

    /// Canonical C# PackageModelDump lines for the supported v5 subset.
    pub fn model_trace(&self) -> String {
        let mut lines = Vec::new();
        let mut write = |event: Value| lines.push(event.to_string());
        write(
            json!({"e":"package","name":self.name,"version":self.version,"restriction":self.restriction,
            "publisher":self.publisher,"difficulty":self.difficulty,"date":self.date,"language":self.language,
            "logo":self.logo,"authors":[],"tags":self.tags,"info":self.info,"rounds":self.rounds.len()}),
        );
        write(
            json!({"e":"files","images":self.media.images,"audio":self.media.audio,
            "video":self.media.video,"html":self.media.html}),
        );
        for (r, round) in self.rounds.iter().enumerate() {
            write(
                json!({"e":"round","r":r,"name":round.name,"type":round.kind,"info":round.info,"themes":round.themes.len()}),
            );
            for (t, theme) in round.themes.iter().enumerate() {
                write(
                    json!({"e":"theme","r":r,"t":t,"name":theme.name,"info":theme.info,"questions":theme.questions.len()}),
                );
                for (q, question) in theme.questions.iter().enumerate() {
                    write(
                        json!({"e":"question","r":r,"t":t,"q":q,"price":question.price,
                        "typeName":question.type_name,"parameters":question.parameters,"right":question.right,
                        "wrong":question.wrong,"script":null,"info":question.info}),
                    );
                }
            }
        }
        lines.join("\n") + "\n"
    }

    /// Missing internal references are reported separately; loading metadata is still useful.
    pub fn missing_media(&self) -> Vec<String> {
        let [images, audio, video, html] = [
            &self.media.images,
            &self.media.audio,
            &self.media.video,
            &self.media.html,
        ]
        .map(|files| files.iter().map(String::as_str).collect::<HashSet<_>>());
        let mut missing = BTreeSet::new();
        for item in self
            .rounds
            .iter()
            .flat_map(|r| &r.themes)
            .flat_map(|t| &t.questions)
            .flat_map(|q| &q.parameters)
            .filter_map(|p| p.content.as_ref())
            .flatten()
            .filter(|i| i.is_ref)
        {
            let (folder, files) = match item.kind.as_str() {
                "image" => ("Images", &images),
                "audio" => ("Audio", &audio),
                "video" => ("Video", &video),
                "html" => ("Html", &html),
                _ => continue,
            };
            if !files.contains(item.value.as_str()) {
                missing.insert(format!("{folder}/{}", item.value));
            }
        }
        missing.into_iter().collect()
    }
}
