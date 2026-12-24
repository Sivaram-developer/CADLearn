//! CADL Layer 5: AI-assisted explanation.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Provide a provider-agnostic abstraction over **OpenAI-compatible HTTP endpoints**
//!   supporting:
//!   - local inference servers (e.g. Ollama, LM Studio, llama.cpp),
//!   - privately hosted model deployments (e.g. vLLM serving open-weight models),
//!   - commercial OpenAI-compatible APIs.
//! - Never hardcode a specific provider URL or model identifier; read configuration at runtime.
//! - Keep all API credentials strictly outside source control (environment variables or
//!   external secret storage) and never log or embed secrets in generated documents.
//! - Explain reconstructed operations clearly while preserving uncertainty and verifying
//!   every cited coordinate, dimension, and command against the deterministic input from Layer 4.
//!
//! # Boundaries
//! - Upstream: Layer 4 (`cadl-reconstruct`).
//! - Downstream: Layer 6 (`cadl-docgen`).
//! - No HTTP client dependency is added until the Phase 4 dependency/license review approves one.
//!
//! # Status
//! Boundary scaffold established in Phase 0b. Implementation begins in Phase 4.
