# Security Policy

## Supported Versions

CADLearn is currently in pre-1.0 development. Security fixes are applied to the latest `main` branch (`0.1.x`).

| Version | Supported |
| ------- | --------- |
| `main` (`0.1.x`) | Yes |
| Older commits | No |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities in public GitHub issues or pull requests.

Use GitHub's Private Vulnerability Reporting for this repository:

- https://github.com/Sivaram-developer/CADLearn/security/advisories/new

Include as much of the following as you can:
- A clear description of the issue and potential impact.
- Minimal reproduction steps (and, if applicable, a sanitized `.LOG` or `.DXF` test input).
- The affected crate(s), commit SHA, and OS/Rust version.

### Response Targets

- **Acknowledgement:** within 7 days.
- **Triage & fix plan:** once reproduced, we will coordinate a fix and disclosure timeline with you through the private advisory.

## Scope & Threat Model

CADLearn parses untrusted AutoCAD `.LOG` and ASCII `.DXF` files and produces structured JSON and Markdown teaching outputs. All Rust workspace crates forbid `unsafe` code (`unsafe_code = "forbid"`).

**In scope:**
- Parser/analyzer panics, unbounded memory growth, or algorithmic denial-of-service on crafted `.LOG` or `.DXF` inputs.
- File-system path traversal, symlink abuse, or unintended writes outside declared output paths.
- Markdown/HTML/SVG injection or script execution in generated teaching outputs.
- Dependency vulnerabilities in tracked `Cargo.lock` crates.

**Out of scope:**
- Vulnerabilities in AutoCAD itself or third-party CAD software.
- Local-only files intentionally excluded from the repository (such as gitignored scratch/internal notes).
