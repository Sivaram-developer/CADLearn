//! Deterministic anti-fabrication verifier for Layer 5 explanation drafts.
//!
//! Ensures AI-generated prose cites valid evidence pointers, never invents numeric parameters or
//! DXF handles absent from Layer 4, and never claims certainty on ambiguous/unverified steps.

use std::collections::BTreeSet;

use cadl_reconstruct::StepMatchStatus;

use crate::dto::{
    EXPLAINER_SCHEMA_ID, EXPLAINER_SCHEMA_VERSION, ExplanationStatus, RawExplanationDraft,
    StepExplanationDto, StepExplanationRequest, VerifierFinding,
};

const DEFINITIVE_PHRASES: &[&str] = &[
    "confirmed",
    "proven",
    "guaranteed",
    "definitely created",
    "definitely modified",
    "definitely deleted",
];

/// Verifies `draft` strictly against `request` and returns a reviewable [`StepExplanationDto`].
#[must_use]
pub fn verify_explanation(
    request: &StepExplanationRequest,
    draft: RawExplanationDraft,
) -> StepExplanationDto {
    let mut findings = Vec::new();

    if draft.citations.is_empty() {
        findings.push(VerifierFinding {
            code: "MISSING_CITATIONS".to_owned(),
            message: "Explanation must cite at least one command-log line range.".to_owned(),
            blocking: true,
        });
    }

    let allowed_handles = collect_allowed_handles(request);
    for cite in &draft.citations {
        if cite.step_id != request.step_id {
            findings.push(VerifierFinding {
                code: "CITATION_STEP_MISMATCH".to_owned(),
                message: format!(
                    "Citation referenced step '{}' instead of '{}'.",
                    cite.step_id, request.step_id
                ),
                blocking: true,
            });
        }
        if cite.line_start < request.line_start || cite.line_end > request.line_end {
            findings.push(VerifierFinding {
                code: "CITATION_LINE_OUT_OF_RANGE".to_owned(),
                message: format!(
                    "Cited lines {}..={} fall outside step bounds {}..={}.",
                    cite.line_start, cite.line_end, request.line_start, request.line_end
                ),
                blocking: true,
            });
        }
        if let Some(h) = &cite.entity_handle
            && !allowed_handles.contains(&h.to_ascii_uppercase())
        {
            findings.push(VerifierFinding {
                code: "UNKNOWN_ENTITY_HANDLE".to_owned(),
                message: format!(
                    "Cited DXF handle '{h}' is not present in step '{}' matches or candidates.",
                    request.step_id
                ),
                blocking: true,
            });
        }
    }

    let allowed_numbers = collect_allowed_numbers(request);
    for token in extract_numeric_tokens(&draft.prose) {
        if let Ok(val) = token.parse::<f64>()
            && val.is_finite()
            && !number_supported(val, &allowed_numbers)
        {
            findings.push(VerifierFinding {
                code: "UNSUPPORTED_NUMBER".to_owned(),
                message: format!(
                    "Numeric value '{token}' does not appear in deterministic evidence for step '{}'.",
                    request.step_id
                ),
                blocking: true,
            });
        }
    }

    if matches!(
        request.match_status,
        StepMatchStatus::Ambiguous | StepMatchStatus::Unverified | StepMatchStatus::Unmatched
    ) {
        let lower = draft.prose.to_ascii_lowercase();
        for phrase in DEFINITIVE_PHRASES {
            if lower.contains(phrase) {
                findings.push(VerifierFinding {
                    code: "OVERSTATED_CERTAINTY".to_owned(),
                    message: format!(
                        "Draft used definitive phrase '{phrase}' despite step match status {:?}.",
                        request.match_status
                    ),
                    blocking: true,
                });
            }
        }
    }

    let blocked = findings.iter().any(|f| f.blocking);
    StepExplanationDto {
        schema: EXPLAINER_SCHEMA_ID.to_owned(),
        schema_version: EXPLAINER_SCHEMA_VERSION.to_owned(),
        prose: draft.prose,
        citations: draft.citations,
        status: if blocked {
            ExplanationStatus::BlockedByVerifier
        } else {
            ExplanationStatus::PendingReview
        },
        verifier_findings: findings,
        provider_label: draft.provider_label,
    }
}

fn collect_allowed_handles(request: &StepExplanationRequest) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for m in &request.geometry_matches {
        if let Some(h) = &m.entity_handle {
            set.insert(h.to_ascii_uppercase());
        }
    }
    for c in &request.candidate_matches {
        if let Some(h) = &c.entity_handle {
            set.insert(h.to_ascii_uppercase());
        }
    }
    set
}

fn collect_allowed_numbers(request: &StepExplanationRequest) -> Vec<f64> {
    let mut nums = vec![request.line_start as f64, request.line_end as f64];
    collect_json_numbers(&request.operation_json, &mut nums);
    for text in std::iter::once(&request.deterministic_summary).chain(request.caveats.iter()) {
        for tok in extract_numeric_tokens(text) {
            if let Ok(v) = tok.parse::<f64>()
                && v.is_finite()
            {
                nums.push(v);
            }
        }
    }
    for m in &request.geometry_matches {
        for tok in extract_numeric_tokens(&m.match_reason) {
            if let Ok(v) = tok.parse::<f64>()
                && v.is_finite()
            {
                nums.push(v);
            }
        }
    }
    nums
}

fn collect_json_numbers(val: &serde_json::Value, out: &mut Vec<f64>) {
    match val {
        serde_json::Value::Number(n) => {
            if let Some(f) = n.as_f64()
                && f.is_finite()
            {
                out.push(f);
            }
        }
        serde_json::Value::String(s) => {
            for tok in extract_numeric_tokens(s) {
                if let Ok(v) = tok.parse::<f64>()
                    && v.is_finite()
                {
                    out.push(v);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_numbers(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_json_numbers(v, out);
            }
        }
        _ => {}
    }
}

fn extract_numeric_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        let is_sign =
            ch == '-' && buf.is_empty() && chars.get(idx + 1).is_some_and(char::is_ascii_digit);
        if ch.is_ascii_digit() || (ch == '.' && !buf.is_empty() && !buf.contains('.')) || is_sign {
            buf.push(ch);
        } else if !buf.is_empty() {
            let trimmed = buf.trim_end_matches('.');
            if trimmed.chars().any(|c| c.is_ascii_digit()) {
                out.push(trimmed.to_owned());
            }
            buf.clear();
        }
    }
    if !buf.is_empty() {
        let trimmed = buf.trim_end_matches('.');
        if trimmed.chars().any(|c| c.is_ascii_digit()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn number_supported(candidate: f64, allowed: &[f64]) -> bool {
    allowed.iter().any(|&a| (a - candidate).abs() <= 1e-4)
}
