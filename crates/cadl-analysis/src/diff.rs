//! Deterministic checkpoint DXF diffing by entity handle for before-and-after inspection.
//!
//! Compares two [`GeometrySceneDto`] snapshots (e.g. user-supplied `before.dxf` and `after.dxf`)
//! without synthesizing intermediate geometry.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dto::{EntitySummaryDto, GeometrySceneDto};

/// Stable summary of a single entity change between two DXF checkpoint snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffEntityEntryDto {
    /// DXF entity handle (uppercase hex).
    pub handle: String,
    /// Canonical entity type (e.g. `"LINE"`, `"CIRCLE"`).
    pub entity_type: String,
    /// Layer name in the relevant snapshot.
    pub layer: String,
    /// Brief factual change summary when modified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_fields: Vec<String>,
}

/// Result of comparing two DXF checkpoints deterministically by entity handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneDiffDto {
    /// Entities present only in `after`.
    pub added: Vec<DiffEntityEntryDto>,
    /// Entities present only in `before`.
    pub removed: Vec<DiffEntityEntryDto>,
    /// Entities sharing a handle whose layer or geometric summary changed.
    pub modified: Vec<DiffEntityEntryDto>,
    /// Count of handle-matched entities whose summarized fields are unchanged.
    pub unchanged_count: usize,
    /// Entities in `before` lacking a handle (cannot be diffed reliably by handle).
    pub unkeyed_before_count: usize,
    /// Entities in `after` lacking a handle (cannot be diffed reliably by handle).
    pub unkeyed_after_count: usize,
}

/// Computes a deterministic handle-based diff between two [`GeometrySceneDto`] snapshots.
#[must_use]
pub fn diff_dxf_scenes(before: &GeometrySceneDto, after: &GeometrySceneDto) -> SceneDiffDto {
    let mut before_map: BTreeMap<String, &EntitySummaryDto> = BTreeMap::new();
    let mut after_map: BTreeMap<String, &EntitySummaryDto> = BTreeMap::new();
    let mut unkeyed_before_count = 0usize;
    let mut unkeyed_after_count = 0usize;

    for e in &before.entities {
        if let Some(h) = &e.handle {
            before_map.insert(h.clone(), e);
        } else {
            unkeyed_before_count += 1;
        }
    }
    for e in &after.entities {
        if let Some(h) = &e.handle {
            after_map.insert(h.clone(), e);
        } else {
            unkeyed_after_count += 1;
        }
    }

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();
    let mut unchanged_count = 0usize;

    for (h, b) in &before_map {
        match after_map.get(h) {
            None => removed.push(DiffEntityEntryDto {
                handle: h.clone(),
                entity_type: b.entity_type.clone(),
                layer: b.layer.clone(),
                changed_fields: Vec::new(),
            }),
            Some(a) => {
                let changed_fields = changed_summary_fields(b, a);
                if changed_fields.is_empty() {
                    unchanged_count += 1;
                } else {
                    modified.push(DiffEntityEntryDto {
                        handle: h.clone(),
                        entity_type: a.entity_type.clone(),
                        layer: a.layer.clone(),
                        changed_fields,
                    });
                }
            }
        }
    }

    for (h, a) in &after_map {
        if !before_map.contains_key(h) {
            added.push(DiffEntityEntryDto {
                handle: h.clone(),
                entity_type: a.entity_type.clone(),
                layer: a.layer.clone(),
                changed_fields: Vec::new(),
            });
        }
    }

    SceneDiffDto {
        added,
        removed,
        modified,
        unchanged_count,
        unkeyed_before_count,
        unkeyed_after_count,
    }
}

fn opt_f64_diff(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => (x - y).abs() > 1e-6,
        _ => true,
    }
}

fn opt_pt_diff(a: Option<crate::Point2Dto>, b: Option<crate::Point2Dto>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(p), Some(q)) => (p.x - q.x).abs() > 1e-6 || (p.y - q.y).abs() > 1e-6,
        _ => true,
    }
}

fn changed_summary_fields(before: &EntitySummaryDto, after: &EntitySummaryDto) -> Vec<String> {
    let mut fields = Vec::new();
    if before.entity_type != after.entity_type {
        fields.push("entity_type".to_owned());
    }
    if before.layer != after.layer {
        fields.push("layer".to_owned());
    }
    if opt_pt_diff(before.center, after.center) {
        fields.push("center".to_owned());
    }
    if opt_pt_diff(before.start, after.start) {
        fields.push("start".to_owned());
    }
    if opt_pt_diff(before.end, after.end) {
        fields.push("end".to_owned());
    }
    if opt_f64_diff(before.radius, after.radius) {
        fields.push("radius".to_owned());
    }
    if opt_f64_diff(before.length, after.length) {
        fields.push("length".to_owned());
    }
    if opt_f64_diff(before.area, after.area) {
        fields.push("area".to_owned());
    }
    if before.closed != after.closed {
        fields.push("closed".to_owned());
    }
    if before.text_value != after.text_value {
        fields.push("text_value".to_owned());
    }
    if before.block_name != after.block_name {
        fields.push("block_name".to_owned());
    }
    fields
}
