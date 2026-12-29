//! Upgrade of SIQ v4 (`ygpackage3.0.xsd`) packages to v5 XML, following
//! SIPackages `Question.Upgrade`. The v5 reader then applies its usual checks.
use roxmltree::{Document, Node};

pub(crate) const V4_NS: &str = "http://vladimirkhil.com/ygpackage3.0.xsd";
pub(crate) const NO_QUESTION_SECRET: &str =
    "legacy bagcat knows=never (secretNoQuestion) is not supported yet";

fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn elements<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    node.children()
        .filter(move |n| n.is_element() && n.tag_name().name() == name)
}

fn first<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> Option<Node<'a, 'i>> {
    elements(node, name).next()
}

fn text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect()
}

fn list(node: Node<'_, '_>, container: &str, item: &str) -> Vec<String> {
    first(node, container)
        .map(|c| elements(c, item).map(text).collect())
        .unwrap_or_default()
}

// Preserve the supported legacy info model at every scope. The v5
// parser supplies the same validation for authored metadata after upgrade.
fn upgrade_info(owner: Node<'_, '_>, out: &mut String) -> Result<(), String> {
    let Some(info) = first(owner, "info") else {
        return Ok(());
    };
    out.push_str("<info>");
    for node in info.children().filter(Node::is_element) {
        let name = node.tag_name().name();
        match name {
            "authors" | "sources" => {
                let item = if name == "authors" {
                    "author"
                } else {
                    "source"
                };
                out.push_str(&format!("<{name}>"));
                for child in node.children().filter(Node::is_element) {
                    if child.tag_name().name() != item || child.children().any(|n| n.is_element()) {
                        return Err("unsupported legacy info list item".into());
                    }
                    out.push_str(&format!("<{item}>{}</{item}>", esc(&text(child))));
                }
                out.push_str(&format!("</{name}>"));
            }
            "comments" | "showmanComments" | "extension" => {
                if node.children().any(|n| n.is_element()) {
                    return Err("unsupported structured legacy info".into());
                }
                out.push_str(&format!("<{name}>{}</{name}>", esc(&text(node))));
            }
            _ => return Err(format!("unsupported legacy info field {name}")),
        }
    }
    out.push_str("</info>");
    Ok(())
}

pub(crate) fn upgrade(xml: &str) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| format!("invalid SIQ v4 XML: {e}"))?;
    let root = doc.root_element();
    let mut out = String::new();
    out.push_str(&format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package name="{}" version="5" difficulty="{}" date="{}" publisher="{}" restriction="{}" language="{}" logo="{}" xmlns="{}">"#,
        esc(root.attribute("name").unwrap_or("")),
        esc(root.attribute("difficulty").unwrap_or("5")),
        esc(root.attribute("date").unwrap_or("")),
        esc(root.attribute("publisher").unwrap_or("")),
        esc(root.attribute("restriction").unwrap_or("")),
        esc(root.attribute("language").unwrap_or("")),
        esc(root.attribute("logo").unwrap_or("")),
        super::NS
    ));
    let tags = list(root, "tags", "tag");
    if !tags.is_empty() {
        out.push_str("<tags>");
        for tag in tags {
            out.push_str(&format!("<tag>{}</tag>", esc(&tag)));
        }
        out.push_str("</tags>");
    }
    upgrade_info(root, &mut out)?;
    out.push_str("<rounds>");
    for round in first(root, "rounds")
        .into_iter()
        .flat_map(|r| elements(r, "round"))
    {
        let kind = if round.attribute("type") == Some("final") {
            r#" type="final""#
        } else {
            ""
        };
        out.push_str(&format!(
            r#"<round name="{}"{kind}>"#,
            esc(round.attribute("name").unwrap_or(""))
        ));
        upgrade_info(round, &mut out)?;
        out.push_str("<themes>");
        for theme in first(round, "themes")
            .into_iter()
            .flat_map(|t| elements(t, "theme"))
        {
            out.push_str(&format!(
                r#"<theme name="{}">"#,
                esc(theme.attribute("name").unwrap_or(""))
            ));
            upgrade_info(theme, &mut out)?;
            out.push_str("<questions>");
            for question in first(theme, "questions")
                .into_iter()
                .flat_map(|q| elements(q, "question"))
            {
                out.push_str(&upgrade_question(question)?);
            }
            out.push_str("</questions></theme>");
        }
        out.push_str("</themes></round>");
    }
    out.push_str("</rounds></package>");
    Ok(out)
}

fn upgrade_question(question: Node<'_, '_>) -> Result<String, String> {
    let price_text = question.attribute("price").unwrap_or("0");
    let price: i32 = price_text
        .trim()
        .parse()
        .map_err(|_| "invalid question price")?;
    let kind = first(question, "type");
    let type_name = kind.and_then(|t| t.attribute("name")).unwrap_or("simple");
    let param = |name: &str| {
        kind.and_then(|t| elements(t, "param").find(|p| p.attribute("name") == Some(name)))
            .map(text)
    };
    let mut params = String::new();
    let mut v5_type = "";
    match type_name {
        "auction" => v5_type = "stake",
        "sponsored" => v5_type = "noRisk",
        "cat" | "bagcat" if price >= 0 => {
            let knows = if type_name == "bagcat" {
                param("knows").unwrap_or_else(|| "after".into())
            } else {
                "after".into()
            };
            if knows == "never" {
                // Official Question.Upgrade returns secretNoQuestion without
                // a scenario. Native host does not implement that scoring
                // rule yet, so never play this as an ordinary secret.
                return Err(NO_QUESTION_SECRET.into());
            }
            v5_type = if knows == "before" {
                "secretPublicPrice"
            } else {
                "secret"
            };
            let self_allowed = type_name == "bagcat" && param("self").as_deref() == Some("true");
            // A missing or zero cost keeps the nominal price.
            let cost = param("cost")
                .and_then(|c| c.trim().parse::<i32>().ok())
                .filter(|c| *c > 0)
                .unwrap_or(price);
            params.push_str(&format!(
                r#"<param name="theme">{}</param><param name="price" type="numberSet"><numberSet minimum="{cost}" maximum="{cost}" step="0" /></param><param name="selectionMode">{}</param>"#,
                esc(&param("theme").unwrap_or_default()),
                if self_allowed { "any" } else { "exceptCurrent" }
            ));
        }
        "simple" | "" => {}
        _ => {
            return Err(format!(
                "legacy question type {type_name} is not supported yet"
            ));
        }
    }
    let mut question_items = String::new();
    let mut answer_items = String::new();
    let mut in_answer = false;
    for atom in first(question, "scenario")
        .into_iter()
        .flat_map(|s| elements(s, "atom"))
    {
        let atom_type = atom.attribute("type").unwrap_or("text");
        if atom_type == "marker" {
            in_answer = true;
            continue;
        }
        let value = text(atom);
        let (kind, placement) = match atom_type {
            "say" => ("text", "replic"),
            "voice" => ("audio", "background"),
            other => (other, "screen"),
        };
        let (is_ref, value) = match value.strip_prefix('@') {
            Some(link) => (true, link.to_owned()),
            None => (false, value),
        };
        // SIPackages Atom.AtomTime is an integer; XML reader leaves
        // missing/non-integer/out-of-range time at zero. -1 alone is
        // the no-wait sentinel. Other negative values are not playable.
        let seconds = atom
            .attribute("time")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(0);
        if seconds < -1 {
            return Err("negative legacy atom time is not supported".into());
        }
        let wait = seconds != -1;
        let seconds = seconds.max(0);
        let days = seconds / 86_400;
        let hours = (seconds / 3_600) % 24;
        let minutes = (seconds / 60) % 60;
        let secs = seconds % 60;
        let duration = format!("{days}.{hours:02}:{minutes:02}:{secs:02}");
        let item = format!(
            r#"<item type="{}" isRef="{is_ref}" placement="{placement}" duration="{duration}" waitForFinish="{wait}">{}</item>"#,
            esc(kind),
            esc(&value)
        );
        if in_answer {
            answer_items.push_str(&item);
        } else {
            question_items.push_str(&item);
        }
    }
    let mut out = format!(r#"<question price="{price}""#);
    if !v5_type.is_empty() {
        out.push_str(&format!(r#" type="{v5_type}""#));
    }
    out.push('>');
    upgrade_info(question, &mut out)?;
    out.push_str(&format!(
        r#"<params><param name="question" type="content">{question_items}</param>"#
    ));
    if !answer_items.is_empty() {
        out.push_str(&format!(
            r#"<param name="answer" type="content">{answer_items}</param>"#
        ));
    }
    out.push_str(&params);
    out.push_str("</params><right>");
    for answer in list(question, "right", "answer") {
        out.push_str(&format!("<answer>{}</answer>", esc(&answer)));
    }
    out.push_str("</right>");
    let wrong = list(question, "wrong", "answer");
    if !wrong.is_empty() {
        out.push_str("<wrong>");
        for answer in wrong {
            out.push_str(&format!("<answer>{}</answer>", esc(&answer)));
        }
        out.push_str("</wrong>");
    }
    out.push_str("</question>");
    Ok(out)
}
