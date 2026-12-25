#!/usr/bin/env python3
"""Deterministic privacy sanitizer for paired AutoCAD .LOG and ASCII .DXF fixtures.

Replaces user-specific home paths and DXF $LASTSAVEDBY values with neutral placeholders
while preserving line endings, line counts, and DXF group-code structure.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

WIN_USER_PATH_RE = re.compile(
    r"(?i)([A-Za-z]:\\Users\\)(?!CADLearnFixture\\|example\\|placeholder\\|user\\)([^\\\/\"'\r\n]+)"
)
POSIX_HOME_RE = re.compile(
    r"((?:/Users|/home)/)(?!cadlearn_fixture/|example/|placeholder/|user/)([^/\"'\r\n]+)"
)
NEUTRAL_WIN_USER = r"C:\CADLearnFixtures\neutral"
NEUTRAL_LAST_SAVED_BY = "CADLearnFixture"


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def scrub_text_paths(text: str, extra_tokens: list[str]) -> tuple[str, int]:
    count = 0

    def repl_win(match: re.Match[str]) -> str:
        nonlocal count
        count += 1
        return f"{match.group(1)}CADLearnFixture"

    def repl_posix(match: re.Match[str]) -> str:
        nonlocal count
        count += 1
        return f"{match.group(1)}cadlearn_fixture"

    out = WIN_USER_PATH_RE.sub(repl_win, text)
    out = POSIX_HOME_RE.sub(repl_posix, out)
    # Also replace LOGFILENAME AutoCAD AppData path tails cleanly when present.
    out, n_appdata = re.subn(
        r"(?i)C:\\Users\\CADLearnFixture\\AppData\\Local\\Autodesk\\AutoCAD\s+\d+\\R[\d.]+\\[a-z]+\\",
        r"C:\\CADLearnFixtures\\logs\\",
        out,
    )
    count += n_appdata
    for token in extra_tokens:
        if token and token in out:
            n = out.count(token)
            out = out.replace(token, NEUTRAL_LAST_SAVED_BY)
            count += n
    return out, count


def scrub_dxf_bytes(raw: bytes, extra_tokens: list[str]) -> tuple[bytes, int]:
    # Decode with latin-1 so every raw byte round-trips losslessly outside scrubbed tokens.
    text = raw.decode("latin-1")
    lines = text.splitlines(keepends=True)
    count = 0
    for i in range(len(lines) - 2):
        stripped = lines[i].strip()
        if stripped == "$LASTSAVEDBY" and lines[i + 1].strip() == "1":
            val_line = lines[i + 2]
            eol = "\r\n" if val_line.endswith("\r\n") else ("\n" if val_line.endswith("\n") else ("\r" if val_line.endswith("\r") else ""))
            old_val = val_line[: len(val_line) - len(eol)]
            if old_val.strip() and old_val.strip() != NEUTRAL_LAST_SAVED_BY:
                lines[i + 2] = f"{NEUTRAL_LAST_SAVED_BY}{eol}"
                count += 1
    rebuilt = "".join(lines)
    rebuilt, path_hits = scrub_text_paths(rebuilt, extra_tokens)
    return rebuilt.encode("latin-1"), count + path_hits


def scrub_log_bytes(raw: bytes, extra_tokens: list[str]) -> tuple[bytes, int]:
    # Preserve CRLF/LF/CR terminators and trailing bytes outside matched path spans.
    if raw.startswith(b"\xff\xfe") or raw.startswith(b"\xfe\xff"):
        enc = "utf-16"
        text = raw.decode(enc)
        scrubbed, count = scrub_text_paths(text, extra_tokens)
        return scrubbed.encode(enc), count
    text = raw.decode("latin-1")
    scrubbed, count = scrub_text_paths(text, extra_tokens)
    return scrubbed.encode("latin-1"), count


def main() -> int:
    parser = argparse.ArgumentParser(description="Sanitize AutoCAD .LOG / .DXF fixtures.")
    parser.add_argument("--log", type=Path, help="Path to .LOG file")
    parser.add_argument("--dxf", type=Path, help="Path to ASCII .DXF file")
    parser.add_argument("--in-place", action="store_true", help="Overwrite input files in place")
    parser.add_argument("--redact-token", action="append", default=[], help="Extra literal token to redact")
    args = parser.parse_args()

    if not args.log and not args.dxf:
        parser.error("Provide at least --log or --dxf")
    if not args.in_place:
        parser.error("Pass --in-place to apply deterministic sanitization")

    summary: dict[str, object] = {}
    if args.log:
        raw = args.log.read_bytes()
        scrubbed, count = scrub_log_bytes(raw, args.redact_token)
        if count:
            args.log.write_bytes(scrubbed)
        summary["log"] = {
            "path": str(args.log),
            "redactions": count,
            "byte_len": len(scrubbed),
            "sha256": sha256_hex(scrubbed),
        }

    if args.dxf:
        raw = args.dxf.read_bytes()
        scrubbed, count = scrub_dxf_bytes(raw, args.redact_token)
        if count:
            args.dxf.write_bytes(scrubbed)
        summary["dxf"] = {
            "path": str(args.dxf),
            "redactions": count,
            "byte_len": len(scrubbed),
            "sha256": sha256_hex(scrubbed),
        }

    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
