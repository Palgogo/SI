//! Built-in Classic rule metadata and reference callback prelude.
//!
//! The C# TraceDriver uses a headless/pass policy (callbacks return false).
//! The native moderator separately resolves the human-facing decisions;
//! callbacks themselves do not invent players, scores or wager choices.
use serde_json::{Value, json};
use siq::{NumberSet, Question};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    Simple,
    NoRisk,
    ForAll {
        first_correct: bool,
    },
    Stake,
    StakeAll,
    Secret {
        public_price: bool,
        selection: Option<SelectionMode>,
        price: NumberSet,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionMode {
    Any,
    ExceptCurrent,
}
impl SelectionMode {
    fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::ExceptCurrent => "exceptCurrent",
        }
    }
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
            "secret" | "secretPublicPrice" => {
                let selection = match simple_parameter(q, "selectionMode")? {
                    None => None,
                    Some("any") => Some(SelectionMode::Any),
                    Some("exceptCurrent") => Some(SelectionMode::ExceptCurrent),
                    _ => return Err("unsupported secret selectionMode".into()),
                };
                simple_parameter(q, "theme")?;
                let mut prices = q.parameters.iter().filter(|p| p.name == "price");
                let price_param = prices.next();
                let price = if let Some(p) = price_param {
                    p.numbers.ok_or("secret price must be a numberSet")?
                } else {
                    // C# leaves the nominal price unchanged if SetPrice has
                    // no range. Preserve absence in the source model.
                    NumberSet {
                        min: q.price,
                        max: q.price,
                        step: 0,
                    }
                };
                if prices.next().is_some()
                    || price_param.is_some_and(|p| p.is_ref || p.kind != "numberSet")
                    || !(price
                        == (NumberSet {
                            min: 0,
                            max: 0,
                            step: 0,
                        })
                        || (price.min > 0
                            && price.max >= price.min
                            && ((price.min == price.max && price.step == 0)
                                || (price.step > 0 && (price.max - price.min) % price.step == 0))))
                {
                    return Err("invalid or duplicate secret numberSet".into());
                }
                Self::Secret {
                    public_price: q.type_name == "secretPublicPrice",
                    selection,
                    price,
                }
            }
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
            Self::Secret { public_price, .. } => {
                if public_price {
                    "secretPublicPrice"
                } else {
                    "secret"
                }
            }
        }
    }

    pub fn buttons_required(self) -> bool {
        self == Self::Simple
    }

    pub fn accepts_parameter(self, name: &str) -> bool {
        matches!(
            (self, name),
            (Self::ForAll { .. }, "completionMode")
                | (Self::Secret { .. }, "selectionMode" | "price" | "theme")
        )
    }

    pub fn prelude(self, q: &Question) -> Vec<Value> {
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
            Self::Secret {
                public_price,
                selection,
                price,
            } => {
                let recipient = json!({"e":"OnSetAnswerer","mode":"byCurrent","select":selection.map(SelectionMode::name),"stakeVisibility":null,"ret":false});
                let mut events = Vec::new();
                if !public_price {
                    events.push(recipient.clone());
                }
                if let Some(theme) = q.parameters.iter().find(|p| p.name == "theme") {
                    events.push(json!({"e":"OnSetTheme","themeName": theme.simple,"ret":false}));
                }
                let range = q
                    .parameters
                    .iter()
                    .any(|p| p.name == "price")
                    .then_some(price);
                if let Some(range) = range {
                    events.push(json!({"e":"OnAnnouncePrice","range":range,"ret":false}));
                }
                if public_price {
                    events.push(recipient);
                }
                events.push(json!({"e":"OnSetPrice","mode":"select","range":range,"ret":false}));
                events
            }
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
