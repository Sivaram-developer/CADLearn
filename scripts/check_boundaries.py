#!/usr/bin/env python3
"""CI crate dependency-boundary gate for CADLearn.

Enforces:
1. Only cadl-analysis (and civkit-drawing -> civkit-geometry) may depend on civkit-* crates.
2. Nothing inside crates/ may depend on apps/ or integrations/.
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CIVKIT_ALLOWED = {
    "cadl-analysis": {"civkit-drawing", "civkit-geometry"},
    "civkit-drawing": {"civkit-geometry"},
}


def dep_names(doc: dict) -> set[str]:
    names: set[str] = set()
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        table = doc.get(section, {})
        if isinstance(table, dict):
            names.update(table.keys())
    targets = doc.get("target", {})
    if isinstance(targets, dict):
        for target_cfg in targets.values():
            if isinstance(target_cfg, dict):
                for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                    table = target_cfg.get(section, {})
                    if isinstance(table, dict):
                        names.update(table.keys())
    return names


def dep_paths(doc: dict) -> list[str]:
    paths: list[str] = []
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        table = doc.get(section, {})
        if isinstance(table, dict):
            for spec in table.values():
                if isinstance(spec, dict) and "path" in spec:
                    paths.append(str(spec["path"]))
    return paths


def main() -> int:
    errors: list[str] = []
    manifests = sorted(
        list((ROOT / "crates").glob("*/Cargo.toml"))
        + list((ROOT / "apps").glob("*/src-tauri/Cargo.toml"))
    )

    for manifest in manifests:
        doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
        pkg_name = doc.get("package", {}).get("name", manifest.parent.name)
        rel = manifest.relative_to(ROOT).as_posix()
        deps = dep_names(doc)

        allowed_ck = CIVKIT_ALLOWED.get(pkg_name, set())
        for ck in ("civkit-drawing", "civkit-geometry"):
            if ck in deps and ck not in allowed_ck:
                errors.append(f"{rel}: crate '{pkg_name}' must not depend on '{ck}' (only cadl-analysis may import CivKit)")

        if manifest.is_relative_to(ROOT / "crates"):
            for p in dep_paths(doc):
                norm = p.replace("\\", "/")
                if "apps/" in norm or "integrations/" in norm:
                    errors.append(f"{rel}: engine crate '{pkg_name}' must not depend on path '{p}'")

    if errors:
        print("Dependency boundary check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"Dependency boundary check PASSED ({len(manifests)} manifests checked).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
