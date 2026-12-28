//! Authored answer types for the offline native moderator.
//! Player choices are still collected and judged by the moderator; this
//! metadata never awards points or leaks the correct answer to the audience.
use serde_json::{Value, json};
use siq::{ContentItem, MediaFiles, Parameter, Question};

#[derive(Debug, Clone, Copy)]
pub struct AnswerOption<'a> {
    pub label: &'a str,
    pub content: &'a ContentItem,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointTarget {
    pub x: f64,
    pub y: f64,
    pub aspect_ratio: f64,
    pub deviation: f64,
}

#[derive(Debug)]
pub enum AnswerKind<'a> {
    Text,
    Select(Vec<AnswerOption<'a>>),
    Point(PointTarget),
}

pub fn is_answer_parameter(name: &str) -> bool {
    matches!(
        name,
        "answerType" | "answerOptions" | "answerDuration" | "answerDeviation"
    )
}

fn parameter<'a>(q: &'a Question, name: &str) -> Option<&'a Parameter> {
    q.parameters.iter().find(|p| p.name == name)
}

fn simple<'a>(q: &'a Question, name: &str) -> Result<Option<&'a str>, String> {
    let Some(value) = parameter(q, name) else {
        return Ok(None);
    };
    if value.kind != "simple" || value.is_ref {
        return Err(format!("{name} must be a simple parameter"));
    }
    Ok(Some(value.simple.as_str()))
}

/// C# AskAnswer duration is in whole seconds; zero means use the normal
/// moderator setting. Bound authored durations to one day.
pub fn answer_duration(q: &Question) -> Result<u64, String> {
    let Some(raw) = simple(q, "answerDuration")? else {
        return Ok(0);
    };
    let seconds = raw.parse::<u64>().map_err(|_| "invalid answerDuration")?;
    if seconds > 24 * 60 * 60 {
        return Err("answerDuration exceeds one day".into());
    }
    Ok(seconds)
}

pub fn kind(q: &Question) -> Result<AnswerKind<'_>, String> {
    let answer_type = simple(q, "answerType")?.unwrap_or("text");
    match answer_type {
        "text" => {
            if parameter(q, "answerOptions").is_some() || parameter(q, "answerDeviation").is_some()
            {
                return Err("text answer has unexpected typed-answer parameters".into());
            }
            Ok(AnswerKind::Text)
        }
        "select" => {
            let group = parameter(q, "answerOptions").ok_or("select requires answerOptions")?;
            if group.kind != "group" || group.is_ref || parameter(q, "answerDeviation").is_some() {
                return Err("invalid answerOptions group".into());
            }
            let options = group
                .group
                .as_deref()
                .ok_or("missing answerOptions entries")?;
            if !(2..=8).contains(&options.len()) {
                return Err("select requires two to eight options".into());
            }
            let mut answer_options = Vec::new();
            for option in options {
                let items = option.content.as_deref().ok_or("option requires content")?;
                let [item] = items else {
                    return Err("each option must have one text or image item".into());
                };
                if option.name.is_empty()
                    || option.name.chars().count() > 12
                    || option.kind != "content"
                    || option.is_ref
                    || item.placement != "screen"
                    || !matches!(
                        (item.kind.as_str(), item.is_ref),
                        ("text", false) | ("image", true)
                    )
                    || (item.kind == "text" && item.value.trim().is_empty())
                {
                    return Err("invalid select option".into());
                }
                answer_options.push(AnswerOption {
                    label: &option.name,
                    content: item,
                });
            }
            if q.right.is_empty()
                || q.right
                    .iter()
                    .any(|right| !answer_options.iter().any(|option| option.label == right))
            {
                return Err("right select answer must name an authored option".into());
            }
            Ok(AnswerKind::Select(answer_options))
        }
        "point" => {
            if parameter(q, "answerOptions").is_some() {
                return Err("point answer cannot have select options".into());
            }
            let [right] = q.right.as_slice() else {
                return Err("point answer requires one target coordinate".into());
            };
            let parts: Vec<_> = right.split(',').map(str::trim).collect();
            let [x, y, ..] = parts.as_slice() else {
                return Err("point answer requires x,y[,aspectRatio]".into());
            };
            if parts.len() > 3 {
                return Err("point answer requires x,y[,aspectRatio]".into());
            }
            let parse = |value: &str| {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or("invalid point coordinate")
            };
            let x = parse(x)?;
            let y = parse(y)?;
            let aspect_ratio = parts
                .get(2)
                .map(|value| parse(value))
                .transpose()?
                .unwrap_or(1.0);
            let deviation = simple(q, "answerDeviation")?
                .map(parse)
                .transpose()?
                .unwrap_or(0.0);
            if !(0.0..=1.0).contains(&x)
                || !(0.0..=1.0).contains(&y)
                || !(0.01..=100.0).contains(&aspect_ratio)
                || !(0.0..=1.0).contains(&deviation)
            {
                return Err("point coordinates or tolerance are out of range".into());
            }
            Ok(AnswerKind::Point(PointTarget {
                x,
                y,
                aspect_ratio,
                deviation,
            }))
        }
        other => Err(format!("unsupported answer type {other}")),
    }
}

pub fn validate(q: &Question, media: &MediaFiles) -> Result<(), String> {
    answer_duration(q)?;
    match kind(q)? {
        AnswerKind::Text => Ok(()),
        AnswerKind::Select(options) => {
            if options.iter().any(|option| {
                option.content.kind == "image" && !media.images.contains(&option.content.value)
            }) {
                return Err("missing internal select-option image".into());
            }
            Ok(())
        }
        AnswerKind::Point(_) => {
            let content = q
                .content("question")
                .ok_or("missing point question content")?;
            let start = content[..content.len().saturating_sub(1)]
                .iter()
                .rposition(|item| item.wait_for_finish)
                .map_or(0, |index| index + 1);
            let last = &content[start..];
            // Only one image can be the coordinate space, and it must still
            // be visible when the moderator collects the answer.
            if last.iter().filter(|item| item.kind == "image").count() != 1
                || last
                    .iter()
                    .any(|item| !matches!(item.kind.as_str(), "text" | "image"))
            {
                return Err("point answers require one final-batch image".into());
            }
            Ok(())
        }
    }
}

/// Match the C# question callback data, while the native presenter manages its
/// own explicit reveal screen instead of silently consuming an answer.
pub fn prelude(q: &Question) -> Result<Vec<Value>, String> {
    match kind(q)? {
        AnswerKind::Text => Ok(Vec::new()),
        AnswerKind::Point(target) => Ok(vec![
            json!({"e":"OnPointAnswerType","deviation":target.deviation,"ret":false}),
        ]),
        AnswerKind::Select(options) => {
            let mut screens: Vec<Vec<&ContentItem>> = Vec::new();
            for parameter in &q.parameters {
                let Some(content) = &parameter.content else {
                    continue;
                };
                let mut batch = Vec::new();
                for item in content.iter().filter(|item| item.placement == "screen") {
                    batch.push(item);
                    if item.wait_for_finish {
                        screens.push(std::mem::take(&mut batch));
                    }
                }
                if !batch.is_empty() {
                    screens.push(batch);
                }
            }
            let options: Vec<_> = options
                .iter()
                .map(|option| json!({"label":option.label,"content":option.content}))
                .collect();
            Ok(vec![
                json!({"e":"OnAnswerOptions","options":options,"screens":screens,"ret":false}),
            ])
        }
    }
}
