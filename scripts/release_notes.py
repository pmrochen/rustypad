#!/usr/bin/env python3
"""Puts tags' release notes (.github/release-notes/<tag>.md) on their GitHub releases.

The release workflow does this by itself when it makes a release (vpk takes the file with
--releaseNotes). This script is for afterwards: corrected notes, or notes written for a release
made before they existed. The VirusTotal part at the end of a release's text (from
`<!-- virustotal -->` on, written by virustotal.py) is kept as it is.

    python3 scripts/release_notes.py [--dry-run] [--skip-unreleased] v0.8.0 [v0.8.1 …]
    python3 scripts/release_notes.py [--dry-run] --all

It needs the GitHub CLI (`gh`) signed in with write access to the repository; it uses only
`gh api`. --dry-run prints the new text instead of saving it. --skip-unreleased passes over a tag
that has no release yet (notes committed before the tag is pushed) instead of failing. --all
does every file in .github/release-notes, passing over those without a release.
"""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPO = "pmrochen/rustypad"
MARK = "<!-- virustotal -->"


class NotFound(Exception):
    pass


def gh(*args: str, data: dict | None = None) -> dict:
    cmd = ["gh", "api", *args]
    if data is not None:
        cmd += ["--input", "-"]
    out = subprocess.run(cmd, input=json.dumps(data) if data is not None else None, capture_output=True, text=True)
    if out.returncode != 0:
        if "HTTP 404" in out.stderr:
            raise NotFound()
        raise SystemExit(f"gh api {' '.join(args)} failed: {out.stderr.strip()}")
    return json.loads(out.stdout)


def virustotal_part(body: str) -> str:
    """The mark, the heading and the list of links; text after the list (notes added by hand
    after the scan) is not part of it."""
    if MARK not in body:
        return ""
    links = []
    for line in body[body.index(MARK) + len(MARK) :].split("\n"):
        if line.startswith("- ["):
            links.append(line)
        elif line.strip() and line.strip() != "**VirusTotal scans**":
            break
    return scans(links)


def scans(links: list[str]) -> str:
    """The VirusTotal part of a release's text (virustotal.py writes it too)."""
    return f"{MARK}\n\n**VirusTotal scans**\n\n" + "\n".join(links)


def apply(tag: str, dry_run: bool, skip_unreleased: bool) -> bool:
    notes = ROOT / ".github" / "release-notes" / f"{tag}.md"
    if not notes.is_file():
        print(f"{notes.relative_to(ROOT)} does not exist", file=sys.stderr)
        return False
    text = notes.read_text(encoding="utf-8").strip()
    try:
        release = gh(f"repos/{REPO}/releases/tags/{tag}")
    except NotFound:
        print(f"{tag}: no release yet", file=sys.stderr)
        return skip_unreleased
    body = (release.get("body") or "").replace("\r\n", "\n")
    links = virustotal_part(body)
    new = text + "\n\n" + links + "\n" if links else text + "\n"
    if dry_run:
        print(new, end="")
    elif new == body:
        print(f"{tag}: already up to date")
    else:
        gh("-X", "PATCH", f"repos/{REPO}/releases/{release['id']}", data={"body": new})
        print(f"{tag}: release notes updated{', VirusTotal links kept' if links else ''}")
    return True


def main() -> int:
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    tags = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--all" in flags:
        tags = sorted(p.stem for p in (ROOT / ".github" / "release-notes").glob("v*.md"))
        flags.add("--skip-unreleased")
    if not tags or flags - {"--dry-run", "--skip-unreleased", "--all"}:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    ok = [apply(t, "--dry-run" in flags, "--skip-unreleased" in flags) for t in tags]
    return 0 if all(ok) else 1


if __name__ == "__main__":
    sys.exit(main())
