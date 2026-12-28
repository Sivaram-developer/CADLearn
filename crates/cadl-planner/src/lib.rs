//! CADL Deterministic Reverse-Construction Planner (`cadl-planner`).
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Architecture & Invariants
//! - Built directly on `cadl-knowledge` (`cadl.knowledge.kb` `1.0.0`) rather than introducing a
//!   separate competing pattern registry.
//! - Pure Rust (`#![forbid(unsafe_code)]`), **zero AI/LLM/neural weights**, zero random seeds,
//!   zero AutoCAD SDK, zero `cadl-bridge`, and zero MCP dependencies.
//! - Generates **multiple plausible construction plans** whenever valid alternatives exist
//!   (both structural inverse-modifier peels and KB-backed workflow variants).
//! - Validates every candidate plan against target geometry using a pure-Rust 2D replay kernel
//!   ([`sim2d`]) and bijective locus verifier ([`diff`]).
//! - Strictly separates `VerifiedSyntheticPlan`, `Inferred`, and `UnverifiedSyntheticFallback`
//!   operations and **never** claims any synthesized plan is the historical sequence.

pub mod diff;
pub mod dto;
pub mod planner;
pub mod sim2d;
pub mod student_eval;

pub use diff::{scene_to_sim_entities, validate_plan_against_scene};
pub use dto::{
    CandidatePlanDto, ConstructionPlanSetDto, PLANNER_RESULT_SCHEMA_ID,
    PLANNER_RESULT_SCHEMA_VERSION, PlanScoreDto, PlanStrategySource, PlanValidationReportDto,
    PlannedOpDto, PlannedOpParams, default_guide_title_and_subtitle,
};
pub use planner::{PlanOptions, plan_construction};
pub use sim2d::{SimEntity, simulate_plan};
pub use student_eval::{
    ObservedWorkflowSummaryDto, STUDENT_EVAL_SCHEMA_ID, STUDENT_EVAL_SCHEMA_VERSION,
    StudentEvaluationDto, StudentFindingDto, evaluate_student_workflow, summarize_process_commands,
};
