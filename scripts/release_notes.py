#!/usr/bin/env python3
"""Puts a tag's release notes (.github/release-notes/<tag>.md) on its GitHub release.

The release workflow does this by itself when it makes a release (vpk takes the file with
--releaseNotes). This script is for afterwards: corrected notes, or notes written for a release
made before they existed. The VirusTotal part at the end of the release's text (from
`<!-- virustotal -->` on, written by virustotal.yml) is kept as it is.

    python3 scripts/release_notes.py v0.8.0 [--dry-run]

It needs the GitHub CLI (`gh`) signed in with write access to the repository; it uses only
`gh api`. --dry-run prints the new text instead of saving it.
"""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPO = "pmrochen/rustypad"
MARK = "<!-- virustotal -->"


def gh(*args: str, data: dict | None = None) -> dict:
    cmd = ["gh", "api", *args]
    if data is not None:
        cmd += ["--input", "-"]
    out = subprocess.run(cmd, input=json.dumps(data) if data is not None else None, capture_output=True, text=True, check=True)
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
    # the same layout as virustotal.yml writes
    return f"{MARK}\n\n**VirusTotal scans**\n\n" + "\n".join(links)


def main() -> int:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    tag = args[0]
    notes = ROOT / ".github" / "release-notes" / f"{tag}.md"
    if not notes.is_file():
        print(f"{notes.relative_to(ROOT)} does not exist", file=sys.stderr)
        return 1
    text = notes.read_text(encoding="utf-8").strip()
    release = gh(f"repos/{REPO}/releases/tags/{tag}")
    body = (release.get("body") or "").replace("\r\n", "\n")
    scans = virustotal_part(body)
    new = text + "\n\n" + scans + "\n" if scans else text + "\n"
    if "--dry-run" in sys.argv:
        print(new, end="")
        return 0
    gh("-X", "PATCH", f"repos/{REPO}/releases/{release['id']}", data={"body": new})
    print(f"{tag}: release notes updated ({len(new)} characters{', VirusTotal links kept' if scans else ''})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
