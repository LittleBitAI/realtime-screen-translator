//! Fail-open multimodal Decisions API client used as a selective referee on
//! flagged manga balloons (`gemini-decision-2` for Gemini, `/v1/decisions`
//! with `gpt-6-luna` for OpenAI). Normal, unflagged balloons never call this
//! module.

use crate::export;
use crate::gemini::{self, Provider};
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

pub const GEMINI_DECISION_MODEL: &str = "gemini-decision-2";
pub const OPENAI_DECISION_MODEL: &str = "gpt-6-luna";
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(10);

const IS_DIALOGUE_INSTRUCTIONS: &str =
    "Does this cropped manga region contain actual spoken dialogue, thoughts, or narration that should be translated (NOT a sound effect, background sign, screen text, or empty artwork)?";

const TINY_CAUSE_INSTRUCTIONS: &str =
    "Diagnose why the Korean translation might look tiny, cramped, or misplaced in this cropped manga region.";

const TINY_CAUSE_OPTIONS: [(&str, &str); 5] = [
    ("bad_tight_box", "The text box or mask is much tighter than the actual white speech balloon around it, leaving unused space."),
    ("merged_balloons", "Two distinct speech balloons or dialogue blocks are merged together inside one box or crop."),
    ("translation_too_verbose", "The Korean translation is noticeably longer/more verbose than the original balloon can comfortably hold at normal lettering size."),
    ("intentional_small_text", "The original lettering inside the bubble is intentionally tiny (whisper, aside, or footnote) compared to normal dialogue."),
    ("fit_ok", "The lettering and bubble geometry are normal and fit cleanly without any of the problems above."),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinyCause {
    BadTightBox,
    MergedBalloons,
    TranslationTooVerbose,
    IntentionalSmallText,
    FitOk,
}

impl TinyCause {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bad_tight_box" => Some(Self::BadTightBox),
            "merged_balloons" => Some(Self::MergedBalloons),
            "translation_too_verbose" => Some(Self::TranslationTooVerbose),
            "intentional_small_text" => Some(Self::IntentionalSmallText),
            "fit_ok" => Some(Self::FitOk),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BadTightBox => "bad_tight_box",
            Self::MergedBalloons => "merged_balloons",
            Self::TranslationTooVerbose => "translation_too_verbose",
            Self::IntentionalSmallText => "intentional_small_text",
            Self::FitOk => "fit_ok",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BalloonDecision {
    pub is_dialogue_prob: f64,
    pub tiny_cause: TinyCause,
    pub tiny_cause_confidence: f64,
}

impl BalloonDecision {
    pub fn is_dialogue(&self) -> bool {
        self.is_dialogue_prob >= 0.5
    }
}

pub struct RefereeQuery<'a> {
    pub crop_png: &'a [u8],
    pub src: &'a str,
    pub ko: &'a str,
    pub lang: &'a str,
    pub font_px: u16,
    pub usual_ko_px: Option<f64>,
}

/// Per-request HTTP agent matching `gemini::agent()` with a shorter timeout
/// so a slow Decisions endpoint fails open promptly.
pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(DECISION_TIMEOUT))
        .proxy(ureq::Proxy::try_from_env())
        .build()
        .into()
}

/// Crop `rect` (`[x0, y0, x1, y1]` in page pixels) with padding fraction
/// `pad_frac` around it and encode as PNG bytes for the Decisions endpoint.
pub fn crop_png(page: &export::Rgb, rect: [f64; 4], pad_frac: f64) -> Option<Vec<u8>> {
    let rw = (rect[2] - rect[0]).max(1.0);
    let rh = (rect[3] - rect[1]).max(1.0);
    let px = (rw * pad_frac).max(12.0);
    let py = (rh * pad_frac).max(12.0);
    let x0 = (rect[0] - px).floor().clamp(0.0, page.w.saturating_sub(1) as f64) as u32;
    let y0 = (rect[1] - py).floor().clamp(0.0, page.h.saturating_sub(1) as f64) as u32;
    let x1 = (rect[2] + px).ceil().clamp((x0 + 1) as f64, page.w as f64) as u32;
    let y1 = (rect[3] + py).ceil().clamp((y0 + 1) as f64, page.h as f64) as u32;
    let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if cw == 0 || ch == 0 {
        return None;
    }
    let mut out = Vec::with_capacity((cw * ch * 3) as usize);
    for y in y0..y1 {
        let start = (y as usize * page.w as usize + x0 as usize) * 3;
        let end = start + cw as usize * 3;
        out.extend_from_slice(&page.px[start..end]);
    }
    export::encode_png(&export::Rgb { w: cw, h: ch, px: out }).ok()
}

fn evidence_text(q: &RefereeQuery<'_>) -> String {
    let usual = q.usual_ko_px.map(|u| format!("{u:.1}px")).unwrap_or_else(|| "unknown".into());
    let src_lang = if q.lang == "en" { "English" } else { "Japanese" };
    format!(
        "Manga balloon crop (source language: {src_lang}). Source text: {:?}. \
         Korean translation: {:?} ({} chars). Computed font_px: {}px vs page usual_ko_px: {usual}.",
        q.src,
        q.ko,
        q.ko.chars().filter(|c| !c.is_whitespace()).count(),
        q.font_px
    )
}

/// Evaluate a flagged balloon crop against the active provider's Decisions
/// endpoint. Returns `None` on any error, timeout, or unusable response so
/// callers fail open to deterministic layout.
pub fn evaluate(
    agent: &ureq::Agent,
    provider: Provider,
    base: &str,
    key: &str,
    query: &RefereeQuery<'_>,
) -> Option<BalloonDecision> {
    match provider {
        Provider::Gemini => evaluate_gemini(agent, base, key, query),
        Provider::OpenAi => evaluate_openai(agent, base, key, query),
    }
}

pub fn gemini_decision_url(base: &str) -> String {
    format!("{}/v1beta/decisions", base.trim_end_matches('/'))
}

pub fn openai_decision_url(base: &str) -> String {
    format!("{}/v1/decisions", base.trim_end_matches('/'))
}

fn evaluate_gemini(agent: &ureq::Agent, base: &str, key: &str, query: &RefereeQuery<'_>) -> Option<BalloonDecision> {
    let trimmed = base.trim_end_matches('/');
    // Vertex Express (`AQ.`) requires a project/location URL for Decisions,
    // which is not configured here; fail open when targeting the default host.
    if key.starts_with("AQ.") && trimmed == gemini::DEFAULT_BASE {
        return None;
    }
    let url = gemini_decision_url(trimmed);
    let data = base64::engine::general_purpose::STANDARD.encode(query.crop_png);
    let mut criteria = serde_json::Map::new();
    for (k, desc) in TINY_CAUSE_OPTIONS {
        criteria.insert(k.to_string(), Value::String(desc.to_string()));
    }
    let body = json!({
        "model": GEMINI_DECISION_MODEL,
        "input": [
            {"type": "text", "text": evidence_text(query)},
            {"type": "image", "mime_type": "image/png", "data": data}
        ],
        "questions": {
            "is_dialogue": {
                "type": "noul",
                "instructions": IS_DIALOGUE_INSTRUCTIONS
            },
            "tiny_cause": {
                "type": "choice",
                "instructions": TINY_CAUSE_INSTRUCTIONS,
                "criteria": Value::Object(criteria)
            }
        }
    });
    let resp = match agent
        .post(&url)
        .header("x-goog-api-key", key)
        .header("content-type", "application/json")
        .send(body.to_string())
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("gemini decision request failed: {e}");
            return None;
        }
    };
    let mut resp = resp;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        eprintln!("gemini decision answered {status}: {}", text.chars().take(200).collect::<String>());
        return None;
    }
    parse_gemini_response(&text)
}

pub fn parse_gemini_response(body: &str) -> Option<BalloonDecision> {
    let v: Value = serde_json::from_str(body).ok()?;
    let answers = v.get("answers")?.as_object()?;
    let dlg = answers.get("is_dialogue")?;
    let is_dialogue_prob = dlg
        .get("noul")
        .or_else(|| dlg.get("probability"))
        .and_then(Value::as_f64)?;
    if !(0.0..=1.0).contains(&is_dialogue_prob) {
        return None;
    }
    let cause_obj = answers.get("tiny_cause")?;
    let cause = TinyCause::parse(cause_obj.get("choice")?.as_str()?)?;
    let tiny_cause_confidence = cause_obj.get("confidence").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0);
    Some(BalloonDecision { is_dialogue_prob, tiny_cause: cause, tiny_cause_confidence })
}

fn evaluate_openai(agent: &ureq::Agent, base: &str, key: &str, query: &RefereeQuery<'_>) -> Option<BalloonDecision> {
    let url = openai_decision_url(base);
    let data = base64::engine::general_purpose::STANDARD.encode(query.crop_png);
    let choices: Vec<Value> = TINY_CAUSE_OPTIONS
        .iter()
        .map(|(value, description)| json!({"value": value, "description": description}))
        .collect();
    let body = json!({
        "model": OPENAI_DECISION_MODEL,
        "input": [
            {
                "role": "user",
                "content": [
                    {"type": "input_text", "text": evidence_text(query)},
                    {"type": "input_image", "image_url": format!("data:image/png;base64,{data}")}
                ]
            }
        ],
        "questions": [
            {
                "type": "predicate",
                "name": "is_dialogue",
                "instructions": IS_DIALOGUE_INSTRUCTIONS
            },
            {
                "type": "choice",
                "name": "tiny_cause",
                "instructions": TINY_CAUSE_INSTRUCTIONS,
                "choices": choices
            }
        ]
    });
    let resp = match agent
        .post(&url)
        .header("Authorization", format!("Bearer {key}"))
        .header("content-type", "application/json")
        .send(body.to_string())
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("openai decision request failed: {e}");
            return None;
        }
    };
    let mut resp = resp;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        eprintln!("openai decision answered {status}: {}", text.chars().take(200).collect::<String>());
        return None;
    }
    parse_openai_response(&text)
}

pub fn parse_openai_response(body: &str) -> Option<BalloonDecision> {
    let v: Value = serde_json::from_str(body).ok()?;
    let answers = v.get("answers")?.as_array()?;
    let dlg = answers.iter().find(|a| a.get("name").and_then(Value::as_str) == Some("is_dialogue"))?;
    let is_dialogue_prob = dlg
        .get("probability")
        .or_else(|| dlg.get("noul"))
        .and_then(Value::as_f64)?;
    if !(0.0..=1.0).contains(&is_dialogue_prob) {
        return None;
    }
    let cause_obj = answers.iter().find(|a| a.get("name").and_then(Value::as_str) == Some("tiny_cause"))?;
    let cause = TinyCause::parse(cause_obj.get("choice")?.as_str()?)?;
    let tiny_cause_confidence = cause_obj.get("confidence").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0);
    Some(BalloonDecision { is_dialogue_prob, tiny_cause: cause, tiny_cause_confidence })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gemini_and_openai_decision_payloads_and_rejects_malformed() {
        let g_ok = r#"{"answers":{"is_dialogue":{"noul":0.92,"confidence":0.92},"tiny_cause":{"choice":"bad_tight_box","confidence":0.84,"probabilities":{"bad_tight_box":0.84}}}}"#;
        let g = parse_gemini_response(g_ok).unwrap();
        assert!(g.is_dialogue());
        assert_eq!(g.tiny_cause, TinyCause::BadTightBox);
        assert!((g.tiny_cause_confidence - 0.84).abs() < 1e-9);

        let o_ok = r#"{"answers":[{"type":"predicate","name":"is_dialogue","probability":0.12},{"type":"choice","name":"tiny_cause","choice":"merged_balloons","confidence":0.91,"probabilities":{"merged_balloons":0.91}}]}"#;
        let o = parse_openai_response(o_ok).unwrap();
        assert!(!o.is_dialogue());
        assert_eq!(o.tiny_cause, TinyCause::MergedBalloons);

        assert_eq!(parse_gemini_response("{}"), None);
        assert_eq!(parse_gemini_response(r#"{"answers":{"is_dialogue":{"noul":1.5},"tiny_cause":{"choice":"fit_ok"}}}"#), None);
        assert_eq!(parse_openai_response(r#"{"answers":[{"name":"is_dialogue","probability":0.9},{"name":"tiny_cause","choice":"unknown_reason"}]}"#), None);
    }

    #[test]
    fn fails_open_on_transport_error_and_non_200_and_skips_aq_on_default_base() {
        let ag = agent();
        let q = RefereeQuery { crop_png: b"\x89PNG\r\n\x1a\n", src: "HI", ko: "안녕", lang: "en", font_px: 8, usual_ko_px: Some(20.0) };
        assert_eq!(evaluate(&ag, Provider::Gemini, gemini::DEFAULT_BASE, "AQ.VertexKey.1234567890", &q), None);
        assert_eq!(evaluate(&ag, Provider::Gemini, "http://127.0.0.1:9", "AIzaTestKey1234567890", &q), None);
        assert_eq!(evaluate(&ag, Provider::OpenAi, "http://127.0.0.1:9", "sk-TestKey1234567890", &q), None);

        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let _ = req.respond(tiny_http::Response::from_string("err").with_status_code(503));
            }
        });
        assert_eq!(evaluate(&ag, Provider::Gemini, &url, "AIzaTestKey1234567890", &q), None);
        assert_eq!(evaluate(&ag, Provider::OpenAi, &url, "sk-TestKey1234567890", &q), None);
    }
}
