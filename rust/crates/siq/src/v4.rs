//! Upgrade of SIQ v4 (`ygpackage3.0.xsd`) packages to v5 XML, following
//! SIPackages `Question.Upgrade`. The v5 reader then applies its usual checks.
use roxmltree::{Document, Node};

pub(crate) const V4_NS: &str = "http://vladimirkhil.com/ygpackage3.0.xsd";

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

pub(crate) fn upgrade(xml: &str) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| format!("invalid SIQ v4 XML: {e}"))?;
    let root = doc.root_element();
    let mut out = String::new();
    out.push_str(&format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package name="{}" version="5" difficulty="{}" date="{}" publisher="{}" restriction="{}" language="{}" xmlns="{}">"#,
        esc(root.attribute("name").unwrap_or("")),
        esc(root.attribute("difficulty").unwrap_or("5")),
        esc(root.attribute("date").unwrap_or("")),
        esc(root.attribute("publisher").unwrap_or("")),
        esc(root.attribute("restriction").unwrap_or("")),
        esc(root.attribute("language").unwrap_or("")),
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
            r#"<round name="{}"{kind}><themes>"#,
            esc(round.attribute("name").unwrap_or(""))
        ));
        for theme in first(round, "themes")
            .into_iter()
            .flat_map(|t| elements(t, "theme"))
        {
            out.push_str(&format!(
                r#"<theme name="{}"><questions>"#,
                esc(theme.attribute("name").unwrap_or(""))
            ));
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
            v5_type = if knows == "before" {
                "secretPublicPrice"
            } else {
                // "never" (secretNoQuestion) is played as a plain secret.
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
        _ => {}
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
        let item = format!(
            r#"<item type="{}" isRef="{is_ref}" placement="{placement}">{}</item>"#,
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
    out.push_str(&format!(
        r#"><params><param name="question" type="content">{question_items}</param>"#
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
