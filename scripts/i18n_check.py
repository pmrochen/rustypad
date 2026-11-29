#!/usr/bin/env python3
"""Checks the translations against locales/_source.json.

Fails (exit 1) on what would show wrong text: a locale that is not valid JSON, or a translation
whose {placeholders} differ from its key's. Missing and stale keys are listed as warnings (a
missing text falls back to English). `--strict` fails on missing keys too.
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCALES = ROOT / "crates" / "rp-app" / "locales"


def holes(s: str) -> list[str]:
    return sorted(re.findall(r"\{[a-z_]+\}", s))


def main() -> int:
    strict = "--strict" in sys.argv
    source = json.loads((LOCALES / "_source.json").read_text(encoding="utf-8"))
    keys = set(source)
    failed = False
    for f in sorted(LOCALES.glob("*.json")):
        if f.name.startswith("_"):
            continue
        try:
            table = json.loads(f.read_text(encoding="utf-8"))
        except json.JSONDecodeError as e:
            print(f"ERROR {f.name}: {e}")
            failed = True
            continue
        missing = [k for k in source if not table.get(k)]
        stale = [k for k in table if k not in keys]
        for k, v in table.items():
            if v and holes(k) != holes(v):
                print(f"ERROR {f.name}: placeholders of {k!r}: {holes(k)} vs {holes(v)}")
                failed = True
        status = "ok" if not missing else f"{len(missing)} missing"
        print(f"{f.stem:8} {len(keys) - len(missing):4}/{len(keys)}  {status}{f', {len(stale)} stale' if stale else ''}")
        if strict and missing:
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
