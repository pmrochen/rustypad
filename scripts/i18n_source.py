#!/usr/bin/env python3
"""Rebuilds crates/rp-app/locales/_source.json: every English UI string (the translation keys).

Keys are the literals of t!("...") and i18n::tf("...") in rp-app, plus the labels rp-core hands
to the UI: command labels and groups (keymap.rs) and language names (language.rs).
Run after adding or changing UI text, then fill the locales (scripts/i18n_check.py lists gaps).
"""
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
APP = ROOT / "crates" / "rp-app" / "src"
CORE = ROOT / "crates" / "rp-core" / "src"
OUT = ROOT / "crates" / "rp-app" / "locales" / "_source.json"

STR = r'"((?:[^"\\]|\\.)*)"'


# the language names of rp-core/src/language.rs that are ordinary words
TRANSLATED_LANGUAGE_NAMES = {"Plain text", "Assembly", "Batch", "Shell", "Git ignore", "Protocol Buffers"}


def unescape(s: str) -> str:
    return json.loads(f'"{s}"')


def collect() -> list[str]:
    keys: set[str] = set()
    for f in APP.rglob("*.rs"):
        text = f.read_text(encoding="utf-8")
        for m in re.finditer(r"\bt!\(\s*" + STR, text):
            keys.add(unescape(m.group(1)))
        for m in re.finditer(r"i18n::tf\(\s*" + STR, text):
            keys.add(unescape(m.group(1)))
        # settings pages and menus name things through i18n::t("...") too
        for m in re.finditer(r"i18n::t\(\s*" + STR, text):
            keys.add(unescape(m.group(1)))
        # the page list of the settings view
        for m in re.finditer(r"\(Page::\w+, L::\w+, " + STR, text):
            keys.add(unescape(m.group(1)))
    keymap = (CORE / "keymap.rs").read_text(encoding="utf-8")
    for m in re.finditer(r'\bc\(\s*"\w+",\s*' + STR, keymap):
        keys.add(unescape(m.group(1)))
    for m in re.finditer(r"Group::\w+ => " + STR, keymap):
        keys.add(unescape(m.group(1)))
    # language names are proper names ("Rust", "C#") and stay as they are, except these words
    keys.update(TRANSLATED_LANGUAGE_NAMES)
    keys.discard("")
    return sorted(keys, key=str.lower)


def main() -> None:
    keys = collect()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(keys, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"{len(keys)} keys -> {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
