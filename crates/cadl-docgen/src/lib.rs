//! CADL Layer 6: Teaching-document generation.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Define a versioned, human-editable teaching-document intermediate representation
//!   supporting review, reordering, deletion, and supplementation of steps before export.
//! - Generate deterministic vector illustrations from analysed geometry (Layer 3), clearly
//!   labeling any intermediate view that cannot be proven from the log or final DXF.
//! - Expose a format-independent exporter interface so PDF is produced first without coupling
//!   document structure to a single renderer (HTML/DOCX may follow later).
//!
//! # Deferred Decisions
//! - **PDF engine:** Deferred until the core command-analysis and drawing-reconstruction
//!   pipeline is validated (per Phase 0b decision `DEC-004`).
//! - **UI framework:** Deferred until the core pipeline is validated (`DEC-004`).
//!
//! # Status
//! Boundary scaffold established in Phase 0b. Implementation begins in Phase 5.
