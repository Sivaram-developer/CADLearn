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
        if cite.line_start > cite.line_end {
            findings.push(VerifierFinding {
                code: "CITATION_LINE_INVERTED".to_owned(),
                message: format!(
                    "Cited line range {}..={} is inverted (line_start > line_end).",
                    cite.line_start, cite.line_end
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
            if contains_whole_phrase(&lower, phrase) {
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

fn contains_whole_phrase(haystack_lower: &str, phrase: &str) -> bool {
    let mut search_from = 0usize;
    while let Some(rel) = haystack_lower[search_from..].find(phrase) {
        let start = search_from + rel;
        let end = start + phrase.len();
        let before_ok = haystack_lower[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
        let after_ok = haystack_lower[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
        if before_ok && after_ok {
            return true;
        }
        search_from = start + 1;
    }
    false
}

fn extract_numeric_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let starts_signed = ch == '-' && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if !ch.is_ascii_digit() && !starts_signed {
            i += 1;
            continue;
        }
        let mut buf = String::new();
        buf.push(ch);
        i += 1;
        let mut seen_dot = false;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_digit() {
                buf.push(c);
                i += 1;
            } else if c == '.' && !seen_dot && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
                seen_dot = true;
                buf.push(c);
                i += 1;
            } else {
                break;
            }
        }
        if let Some(&exp) = chars.get(i)
            && (exp == 'e' || exp == 'E')
        {
            let mut j = i + 1;
            if let Some(&sign) = chars.get(j)
                && (sign == '+' || sign == '-')
            {
                j += 1;
            }
            if chars.get(j).is_some_and(char::is_ascii_digit) {
                buf.push(exp);
                i += 1;
                if i < j {
                    buf.push(chars[i]);
                    i += 1;
                }
                while i < chars.len() && chars[i].is_ascii_digit() {
                    buf.push(chars[i]);
                    i += 1;
                }
            }
        }
        if buf.chars().any(|c| c.is_ascii_digit()) {
            out.push(buf);
        }
    }
    out
}

fn number_supported(candidate: f64, allowed: &[f64]) -> bool {
    allowed.iter().any(|&a| (a - candidate).abs() <= 1e-4)
}

#[cfg(test)]
mod tests {
    use cadl_reconstruct::EpistemicTag;

    use super::*;
    use crate::dto::CitedEvidenceRef;

    fn sample_request(status: StepMatchStatus, summary: &str) -> StepExplanationRequest {
        StepExplanationRequest {
            step_id: "step-001".to_owned(),
            command: "CIRCLE".to_owned(),
            line_start: 10,
            line_end: 13,
            epistemic: EpistemicTag::ObservedLog,
            match_status: status,
            deterministic_summary: summary.to_owned(),
            operation_json: serde_json::Value::Null,
            geometry_matches: Vec::new(),
            candidate_matches: Vec::new(),
            caveats: Vec::new(),
        }
    }

    #[test]
    fn rejects_inverted_citation_range() {
        let req = sample_request(StepMatchStatus::Confirmed, "Draw CIRCLE radius 8");
        let draft = RawExplanationDraft {
            prose: "Creates a circle of radius 8.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 13,
                line_end: 10,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let verified = verify_explanation(&req, draft);
        assert_eq!(verified.status, ExplanationStatus::BlockedByVerifier);
        assert!(
            verified
                .verifier_findings
                .iter()
                .any(|f| f.code == "CITATION_LINE_INVERTED")
        );
    }

    #[test]
    fn matches_status_keywords_on_whole_word_boundaries() {
        let req = sample_request(StepMatchStatus::Ambiguous, "Draw CIRCLE radius 8");
        let safe_draft = RawExplanationDraft {
            prose: "This match is unconfirmed and remains non-confirmed for radius 8.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let safe_verified = verify_explanation(&req, safe_draft);
        assert_eq!(safe_verified.status, ExplanationStatus::PendingReview);
        assert!(safe_verified.verifier_findings.is_empty());

        let overstated_draft = RawExplanationDraft {
            prose: "This circle is confirmed.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let overstated = verify_explanation(&req, overstated_draft);
        assert_eq!(overstated.status, ExplanationStatus::BlockedByVerifier);
        assert!(
            overstated
                .verifier_findings
                .iter()
                .any(|f| f.code == "OVERSTATED_CERTAINTY")
        );
    }

    #[test]
    fn parses_scientific_exponents_in_numeric_tokens() {
        assert_eq!(
            extract_numeric_tokens("tol=1e-3 max=2.5E+4 count=1e2 neg=-1.5e-2 raw=10e bad=1e-x"),
            vec!["1e-3", "2.5E+4", "1e2", "-1.5e-2", "10", "1"]
        );

        let req = sample_request(StepMatchStatus::Confirmed, "Scale 100 with ref 1 and 5");
        let unsupported = RawExplanationDraft {
            prose: "Uses distance 1e5.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let res = verify_explanation(&req, unsupported);
        assert_eq!(res.status, ExplanationStatus::BlockedByVerifier);
        assert!(
            res.verifier_findings
                .iter()
                .any(|f| f.code == "UNSUPPORTED_NUMBER" && f.message.contains("1e5"))
        );

        let supported = RawExplanationDraft {
            prose: "Uses scale 1e2.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let res_ok = verify_explanation(&req, supported);
        assert_eq!(res_ok.status, ExplanationStatus::PendingReview);
        assert!(res_ok.verifier_findings.is_empty());
    }
}
