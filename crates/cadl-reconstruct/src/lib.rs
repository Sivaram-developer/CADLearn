//! CADL Layer 4: Drawing-process reconstruction.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Combine normalised command history (Layer 2) with analysed DXF geometry (Layer 3)
//!   into a logical, staged sequence of drawing operations.
//! - Preserve exact numeric values, coordinates, distances, and parameters (e.g. `OFFSET 10`).
//! - Tag every step and claim with explicit epistemic status distinguishing:
//!   - observed / proven by command log,
//!   - established by final DXF geometry,
//!   - inferred heuristically,
//!   - unknown / missing evidence.
//! - Never assume command history alone establishes exact drawing intent; report gaps,
//!   unaligned entities, cancelled edits, and ambiguities explicitly.
//!
//! # Boundaries
//! - Upstream: Layer 2 (`cadl-log-parser`) and Layer 3 (`cadl-analysis`).
//! - Downstream: Layer 5 (`cadl-explainer`) and Layer 6 (`cadl-docgen`).
//! - Purely deterministic; makes no AI or network calls.
//!
//! # Status
//! Boundary scaffold established in Phase 0b. Implementation begins in Phase 3.
