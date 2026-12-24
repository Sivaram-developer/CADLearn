//! CADL Layer 3: Deterministic DXF geometric analysis.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Parse ASCII `.DXF` drawings produced by AutoCAD into an independent, versioned
//!   geometric representation.
//! - Preserve exact coordinates, entity types, layers, blocks, transforms, dimensions,
//!   and explicit gaps/unsupported entities without guessing units or intent.
//!
//! # Boundaries
//! - Upstream: Layer 1 (`cadl-ingest`).
//! - Downstream: Layer 4 (`cadl-reconstruct`) and Layer 6 (`cadl-docgen`).
//! - Purely deterministic; makes no AI or network calls.
//!
//! # Status
//! Clean scaffold awaiting Phase 1 (Engine) DXF reader design and implementation.
