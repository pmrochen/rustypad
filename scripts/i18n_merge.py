#!/usr/bin/env python3
"""Turns a numbered translation file into a locale: `i18n_merge.py pl-PL.txt` with lines
`N|translation`, N being the key's index in locales/_source.json. Lines that are missing leave
the key untranslated (English is shown). Writes crates/rp-app/locales/<code>.json."""
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCALES = ROOT / "crates" / "rp-app" / "locales"


def main() -> None:
    keys = json.loads((LOCALES / "_source.json").read_text(encoding="utf-8"))
    for arg in sys.argv[1:]:
        path = pathlib.Path(arg)
        out = {}
        for line in path.read_text(encoding="utf-8").splitlines():
            if not line.strip() or "|" not in line:
                continue
            n, text = line.split("|", 1)
            out[keys[int(n)]] = text
        dest = LOCALES / f"{path.stem}.json"
        dest.write_text(json.dumps(dict(sorted(out.items(), key=lambda kv: kv[0].lower())), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        print(f"{path.stem}: {len(out)}/{len(keys)} -> {dest.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
