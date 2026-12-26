#!/usr/bin/env python3
"""CI privacy and manifest-integrity gate for committed CADLearn session fixtures.

Checks tests/fixtures/sessions/ (and tests/fixtures/exercises/ when present) for:
- Non-neutral user profile paths (Windows C:\\Users\\..., macOS /Users/..., Linux /home/...)
- Non-neutral DXF $LASTSAVEDBY header values
- Email addresses
- Mismatched SHA-256 hashes relative to manifest.json
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SESSIONS_DIR = ROOT / "tests" / "fixtures" / "sessions"
EXERCISES_DIR = ROOT / "tests" / "fixtures" / "exercises"
MANIFEST_PATH = SESSIONS_DIR / "manifest.json"
TEXT_SUFFIXES = {".log", ".dxf", ".json", ".jsonl", ".md", ".txt"}

ALLOWED_USERS = {"cadlearnfixture", "example", "placeholder", "user", "redacted", "unknown"}
WIN_PATH_RE = re.compile(r"(?i)[A-Za-z]:\\Users\\([^\\\/\"'\r\n]+)")
POSIX_HOME_RE = re.compile(r"(?:/Users|/home)/([^/\"'\r\n]+)")
EMAIL_RE = re.compile(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b")


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def scan_text_file(path: Path, is_dxf: bool) -> list[str]:
    errors: list[str] = []
    rel = path.relative_to(ROOT).as_posix()
    text = path.read_bytes().decode("latin-1")
    lines = text.splitlines()

    for idx, line in enumerate(lines, start=1):
        for match in WIN_PATH_RE.finditer(line):
            user = match.group(1).strip().lower()
            if user not in ALLOWED_USERS:
                errors.append(f"{rel}:{idx}: non-neutral Windows user path detected")
        for match in POSIX_HOME_RE.finditer(line):
            user = match.group(1).strip().lower()
            if user not in ALLOWED_USERS:
                errors.append(f"{rel}:{idx}: non-neutral POSIX home path detected")
        if EMAIL_RE.search(line):
            errors.append(f"{rel}:{idx}: email address pattern detected")

    if is_dxf:
        for i in range(len(lines) - 2):
            if lines[i].strip() == "$LASTSAVEDBY" and lines[i + 1].strip() == "1":
                val = lines[i + 2].strip().lower()
                if val and val not in ALLOWED_USERS:
                    errors.append(f"{rel}:{i + 3}: non-neutral DXF $LASTSAVEDBY detected")
    return errors


def check_manifest() -> list[str]:
    errors: list[str] = []
    data = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    for entry in data.get("sessions", []):
        sid = entry.get("id", "<unknown>")
        if entry.get("status") == "pending_capture":
            continue
        for path_key, hash_key in (("log_path", "log_sha256"), ("dxf_path", "dxf_sha256")):
            rel_path = entry.get(path_key)
            expected = entry.get(hash_key)
            if not rel_path or not expected:
                errors.append(f"manifest:{sid}: missing {path_key} or {hash_key}")
                continue
            target = SESSIONS_DIR / rel_path
            if not target.is_file():
                errors.append(f"manifest:{sid}: missing fixture file {rel_path}")
                continue
            actual = sha256_file(target)
            if actual != expected:
                errors.append(f"manifest:{sid}: SHA-256 mismatch for {rel_path} (expected {expected}, got {actual})")
    return errors


def main() -> int:
    errors: list[str] = []
    if not SESSIONS_DIR.is_dir():
        print(f"error: missing {SESSIONS_DIR}", file=sys.stderr)
        return 1

    if not SESSIONS_DIR.is_dir():
        print(f"error: missing {SESSIONS_DIR}", file=sys.stderr)
        return 1

    for scan_dir in (SESSIONS_DIR, EXERCISES_DIR):
        if not scan_dir.is_dir():
            continue
        for path in sorted(scan_dir.rglob("*")):
            if not path.is_file():
                continue
            suffix = path.suffix.lower()
            if suffix in TEXT_SUFFIXES:
                errors.extend(scan_text_file(path, is_dxf=(suffix == ".dxf")))

    errors.extend(check_manifest())

    if errors:
        print("Fixture privacy/integrity check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print("Fixture privacy/integrity check PASSED.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
