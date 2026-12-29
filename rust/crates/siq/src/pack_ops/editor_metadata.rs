//! Strict opt-in remapping of the two known SIGameMaker v1 sidecars.
use super::{BTreeMap, Result, Source, err, invalid, io_error, plan_error, siq_archive};
use crate::{Package, Question};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};

const PRICING: &str = "SIGameMaker.json";
const CAPTIONS: &str = "SIStudio-captions.json";
const MAX_PRICING: u64 = 128 * 1024;
const MAX_CAPTIONS: u64 = 16 * 1024 * 1024;
const SAFE_INTEGER: u64 = 9_007_199_254_740_991;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataPlan {
    pub mode: MetadataMode,
    pub pricing_source: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetadataMode {
    Preserve,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    base_price: u64,
    price_step: u64,
    questions: u64,
    multiply_prices: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            base_price: 100,
            price_step: 100,
            questions: 5,
            multiply_prices: true,
        }
    }
}
impl Settings {
    fn valid(&self) -> bool {
        self.base_price <= SAFE_INTEGER && self.price_step <= SAFE_INTEGER && self.questions <= 100
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoundSetting {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(
        default,
        deserialize_with = "present_nonnull",
        skip_serializing_if = "Option::is_none"
    )]
    question_price: Option<i32>,
    // Required key, but null is valid.
    #[serde(deserialize_with = "required_nullable")]
    price_multiplier: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present_nonnull",
        skip_serializing_if = "Option::is_none"
    )]
    pricing: Option<Settings>,
}
fn present_nonnull<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
fn required_nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(d)
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pricing {
    version: u8,
    pricing: Settings,
    rounds: Vec<RoundSetting>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Caption {
    index: usize,
    text: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Captions {
    version: u8,
    captions: Vec<Vec<Caption>>,
}
struct SourceMetadata {
    pricing: Pricing,
    captions: Vec<Vec<Caption>>,
}

fn fail(msg: impl Into<String>) -> super::CliError {
    err("editor_metadata_conflict", msg)
}
fn maker_kind(kind: &str) -> &str {
    match kind {
        "standart" | "standard" | "table" => "standard",
        "final" => "final",
        other => other,
    }
}
fn read_member(s: &mut Source, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    s.file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let (mut arch, entries) = siq_archive::open(&mut s.file).map_err(invalid)?;
    let Some(index) = entries.iter().position(|e| !e.is_dir && e.name == name) else {
        return Ok(None);
    };
    let mut f = arch.by_index(index).map_err(invalid)?;
    if f.name() != name || f.size() >= limit {
        return Err(fail(format!("unsupported path or size for {name}")));
    }
    let size = f.size();
    let mut out = Vec::new();
    (&mut f)
        .take(limit)
        .read_to_end(&mut out)
        .map_err(io_error)?;
    if out.len() as u64 != size {
        return Err(fail(format!("size mismatch for {name}")));
    }
    Ok(Some(out))
}
fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8], name: &str) -> Result<T> {
    serde_json::from_slice(bytes)
        .map_err(|_| fail(format!("malformed or unsupported {name} version-1 fields")))
}
fn valid_pricing(p: &Package, data: &Pricing) -> bool {
    data.version == 1
        && data.pricing.valid()
        && p.rounds.len() == data.rounds.len()
        && p.rounds.iter().zip(&data.rounds).all(|(r, s)| {
            let kind = maker_kind(&r.kind);
            s.name == r.name
                && (s.kind == kind || (s.kind == "interlude" && kind == "standard"))
                && matches!(s.kind.as_str(), "standard" | "final" | "interlude")
                && s.price_multiplier
                    .is_none_or(|v| (1..=SAFE_INTEGER).contains(&v))
                && s.pricing.as_ref().is_none_or(Settings::valid)
                && if s.kind == "interlude" {
                    s.question_price.is_some_and(|price| {
                        price >= 0
                            && r.themes
                                .iter()
                                .flat_map(|t| &t.questions)
                                .all(|q| q.price == price)
                    })
                } else {
                    s.question_price.is_none()
                }
        })
}
fn valid_captions(q: &Question, records: &[Caption]) -> bool {
    if records.is_empty() {
        return true;
    }
    let Some(before) = q.content("question") else {
        return false;
    };
    let after = q.content("answer").unwrap_or_default();
    let steps: Vec<_> = before
        .iter()
        .map(Some)
        .chain(std::iter::once(None))
        .chain(after.iter().map(Some))
        .collect();
    let point = q
        .parameters
        .iter()
        .any(|p| p.name == "answerType" && p.simple == "point");
    let mut end = 0;
    for r in records {
        let Some(next) = r.index.checked_add(1) else {
            return false;
        };
        if r.index < end || next >= steps.len() {
            return false;
        }
        let (Some(first), Some(last)) = (steps[r.index], steps[next]) else {
            return false;
        };
        let reversed = point && next + 1 == before.len();
        let (image, text) = if reversed {
            (last, first)
        } else {
            (first, last)
        };
        let Some(sum) = first.duration.checked_add(last.duration) else {
            return false;
        };
        if image.kind != "image"
            || !image.is_ref
            || text.kind != "text"
            || text.is_ref
            || first.wait_for_finish
            || text.value != r.text
            || r.text.trim().is_empty()
            || first.duration % 1000 != 0
            || last.duration % 1000 != 0
            || first.duration != (sum / 2000) * 1000
            || image.placement != text.placement
        {
            return false;
        }
        end = next + 1;
    }
    true
}
fn load(s: &mut Source) -> Result<SourceMetadata> {
    let source_pricing = read_member(s, PRICING, MAX_PRICING)?;
    let source_captions = read_member(s, CAPTIONS, MAX_CAPTIONS)?;
    let p = &s.package;
    let pricing = match source_pricing {
        Some(bytes) => parse(&bytes, PRICING)?,
        None => Pricing {
            version: 1,
            pricing: Settings::default(),
            rounds: p
                .rounds
                .iter()
                .map(|r| RoundSetting {
                    name: r.name.clone(),
                    kind: maker_kind(&r.kind).into(),
                    question_price: None,
                    price_multiplier: None,
                    pricing: None,
                })
                .collect(),
        },
    };
    if !valid_pricing(p, &pricing) {
        return Err(fail(
            "pricing sidecar does not match source round names, types or prices",
        ));
    }
    let questions: Vec<_> = p
        .rounds
        .iter()
        .flat_map(|r| &r.themes)
        .flat_map(|t| &t.questions)
        .collect();
    let captions = match source_captions {
        Some(bytes) => {
            let value: Captions = parse(&bytes, CAPTIONS)?;
            if value.version != 1
                || value.captions.len() != questions.len()
                || !questions
                    .iter()
                    .zip(&value.captions)
                    .all(|(q, c)| valid_captions(q, c))
            {
                return Err(fail(
                    "caption sidecar does not match source question scenario",
                ));
            }
            value.captions
        }
        None => vec![vec![]; questions.len()],
    };
    Ok(SourceMetadata { pricing, captions })
}

// Summaries are generated directly from validated selections. Only source indices, never names or text, identify selected elements.
pub(super) fn remap(
    config: &MetadataPlan,
    sources: &mut BTreeMap<String, Source>,
    rounds: &[Value],
) -> Result<(BTreeMap<&'static str, Vec<u8>>, Value)> {
    let MetadataMode::Preserve = config.mode;
    let mut metadata = BTreeMap::new();
    for (id, source) in sources.iter_mut() {
        metadata.insert(
            id.clone(),
            load(source).map_err(|e| fail(format!("source {id}: {}", e.message)))?,
        );
    }
    let (first_id, first) = metadata
        .first_key_value()
        .ok_or_else(|| plan_error("no metadata sources"))?;
    let package_settings = if let Some(id) = &config.pricing_source {
        metadata
            .get(id)
            .ok_or_else(|| {
                plan_error("editor_metadata.pricing_source must be a selected source alias")
            })?
            .pricing
            .pricing
            .clone()
    } else {
        if metadata
            .values()
            .any(|s| s.pricing.pricing != first.pricing.pricing)
        {
            return Err(fail(
                "source package pricing defaults conflict; set editor_metadata.pricing_source explicitly",
            ));
        }
        first.pricing.pricing.clone()
    };
    let mut output = Pricing {
        version: 1,
        pricing: package_settings.clone(),
        rounds: vec![],
    };
    let mut captions = Captions {
        version: 1,
        captions: vec![],
    };
    let mut materialized = 0;
    for round in rounds {
        let name = round["name"]
            .as_str()
            .ok_or_else(|| plan_error("missing output name"))?;
        let themes = round["themes"]
            .as_array()
            .ok_or_else(|| plan_error("missing output themes"))?;
        let mut target: Option<RoundSetting> = None;
        for theme in themes {
            let id = theme["source"]
                .as_str()
                .ok_or_else(|| plan_error("missing source alias"))?;
            let ri = theme["round"]
                .as_u64()
                .ok_or_else(|| plan_error("missing source round"))? as usize
                - 1;
            let ti = theme["theme"]
                .as_u64()
                .ok_or_else(|| plan_error("missing source theme"))? as usize
                - 1;
            let s = &sources[id];
            let m = &metadata[id];
            let saved = &m.pricing.rounds[ri];
            let mut effective = saved.clone();
            effective.name = name.to_owned();
            let local = saved.pricing.as_ref().unwrap_or(&m.pricing.pricing);
            // Preserve explicit overrides even if equal to package defaults.
            effective.pricing = if saved.pricing.is_some() || local != &package_settings {
                Some(local.clone())
            } else {
                None
            };
            if saved.price_multiplier.is_none() {
                effective.price_multiplier = Some((ri + 1) as u64);
            }
            if let Some(prior) = &target {
                let prior_settings = prior.pricing.as_ref().unwrap_or(&package_settings);
                if prior.kind != effective.kind
                    || prior.question_price != effective.question_price
                    || prior.price_multiplier != effective.price_multiplier
                    || prior_settings != local
                {
                    return Err(fail(
                        "combined source rounds have incompatible editor pricing/interlude behavior; split the destination rounds",
                    ));
                }
                if prior.pricing.is_some() {
                    effective.pricing = prior.pricing.clone();
                }
            }
            if target.is_none() && saved.price_multiplier.is_none() {
                materialized += 1;
            }
            target = Some(effective);
            let start: usize = s.package.rounds[..ri]
                .iter()
                .flat_map(|r| &r.themes)
                .map(|t| t.questions.len())
                .sum::<usize>()
                + s.package.rounds[ri].themes[..ti]
                    .iter()
                    .map(|t| t.questions.len())
                    .sum::<usize>();
            let count = s.package.rounds[ri].themes[ti].questions.len();
            captions
                .captions
                .extend_from_slice(&m.captions[start..start + count]);
        }
        output
            .rounds
            .push(target.ok_or_else(|| plan_error("empty output round"))?);
    }
    let mut files = BTreeMap::new();
    let bytes = serde_json::to_vec(&output).map_err(io_error)?;
    if bytes.len() as u64 >= MAX_PRICING {
        return Err(fail("remapped pricing metadata exceeds Maker limit"));
    }
    files.insert(PRICING, bytes);
    if captions.captions.iter().any(|v| !v.is_empty()) {
        let bytes = serde_json::to_vec(&captions).map_err(io_error)?;
        if bytes.len() as u64 >= MAX_CAPTIONS {
            return Err(fail("remapped caption metadata exceeds Maker limit"));
        }
        files.insert(CAPTIONS, bytes);
    }
    let count: usize = captions.captions.iter().map(Vec::len).sum();
    Ok((
        files,
        json!({"mode":"preserve","pricing_source":config.pricing_source.as_deref().unwrap_or(first_id),"round_count":output.rounds.len(),"caption_count":count,"materialized_round_multipliers":materialized}),
    ))
}
pub(super) fn verify(source: &mut Source, files: &BTreeMap<&'static str, Vec<u8>>) -> Result<()> {
    for (&name, expected) in files {
        let limit = if name == PRICING {
            MAX_PRICING
        } else {
            MAX_CAPTIONS
        };
        if read_member(source, name, limit)?.as_ref() != Some(expected) {
            return Err(invalid(
                "output editor metadata bytes disagree with the composition plan",
            ));
        }
    }
    if !files.is_empty() {
        load(source)?;
    }
    Ok(())
}
