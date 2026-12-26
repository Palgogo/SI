//! Built-in Classic rule metadata and reference callback prelude.
//!
//! The C# TraceDriver uses a headless/pass policy (callbacks return false).
//! The native moderator separately resolves the human-facing decisions;
//! callbacks themselves do not invent players, scores or wager choices.
use serde_json::{Value, json};
use siq::Question;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    Simple,
    NoRisk,
    ForAll { first_correct: bool },
    Stake,
    StakeAll,
}

impl Rule {
    pub fn from_question(q: &Question) -> Result<Self, String> {
        let rule = match q.type_name.as_str() {
            "" | "simple" => Self::Simple,
            "noRisk" => Self::NoRisk,
            "forAll" => Self::ForAll {
                first_correct: match simple_parameter(q, "completionMode")? {
                    None => false,
                    Some("firstCorrect") => true,
                    Some(_) => return Err("unsupported forAll completionMode".into()),
                },
            },
            "stake" => Self::Stake,
            "stakeAll" => Self::StakeAll,
            other => return Err(format!("unsupported Classic question type {other}")),
        };
        if rule == Self::NoRisk && q.price.checked_mul(2).is_none() {
            return Err("noRisk doubled price exceeds i32 range".into());
        }
        Ok(rule)
    }

    pub fn type_name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::NoRisk => "noRisk",
            Self::ForAll { .. } => "forAll",
            Self::Stake => "stake",
            Self::StakeAll => "stakeAll",
        }
    }

    pub fn buttons_required(self) -> bool {
        self == Self::Simple
    }

    pub fn accepts_parameter(self, name: &str) -> bool {
        matches!((self, name), (Self::ForAll { .. }, "completionMode"))
    }

    pub fn prelude(self) -> Vec<Value> {
        match self {
            Self::Simple => vec![],
            Self::NoRisk => vec![
                json!({"e":"OnSetAnswerer","mode":"current","select":null,"stakeVisibility":null,"ret":false}),
                json!({"e":"OnSetPrice","mode":"multiply","range":null,"ret":false}),
            ],
            Self::ForAll { .. } => vec![
                json!({"e":"OnSetAnswerer","mode":"all","select":null,"stakeVisibility":null,"ret":false}),
            ],
            Self::Stake => vec![
                json!({"e":"OnSetAnswerer","mode":"stake","select":"highest","stakeVisibility":"visible","ret":false}),
            ],
            Self::StakeAll => vec![
                json!({"e":"OnSetAnswerer","mode":"stake","select":"allPossible","stakeVisibility":"hidden","ret":false}),
            ],
        }
    }

    pub fn ask_answer(self) -> Value {
        json!({
            "e": "OnAskAnswer",
            "mode": if self.buttons_required() { "button" } else { "direct" },
            "duration": 0,
            "completionMode": matches!(self, Self::ForAll { first_correct: true }).then_some("firstCorrect"),
        })
    }
}

fn simple_parameter<'a>(q: &'a Question, name: &str) -> Result<Option<&'a str>, String> {
    let mut params = q.parameters.iter().filter(|p| p.name == name);
    let Some(param) = params.next() else {
        return Ok(None);
    };
    if params.next().is_some() || param.kind != "simple" || param.is_ref {
        return Err(format!("invalid or duplicate {name} parameter"));
    }
    Ok(Some(param.simple.as_str()))
}
