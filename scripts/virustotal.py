#!/usr/bin/env python3
"""Links a published release's downloads to their VirusTotal reports, at the end of its notes.

    python3 scripts/virustotal.py [--dry-run] v0.9.0

virustotal.yml runs it once a release has all its files. What people download is looked at (the
installers, portable zips, AppImages, archives, .deb and .rpm), not the update packages and feeds.
GitHub's list of the release's files has each one's SHA-256, by which VirusTotal is asked first: only
a file it has never seen is downloaded and sent there. The links go under the mark that
release_notes.py knows; a second run writes them anew.

It needs `gh` with write access to the repository, curl, and VirusTotal's API key in VT_API_KEY
(without one it does nothing). A free key may ask four times a minute: a new release's twelve files
take about eight minutes. --dry-run sends no file and only prints the links it found.
"""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

import release_notes

VIRUSTOTAL = os.environ.get("VT_URL", "https://www.virustotal.com")
DOWNLOADS = ("-Setup.exe", "-Portable.zip", ".AppImage", ".tar.gz", ".deb", ".rpm")
# the report that the repository's front page links to, under Deployments
FRONT = "win-x64-Setup.exe"
# seconds from one question to the next, and before one that failed is asked again
PACE = float(os.environ.get("VT_PACE", "15.5"))
# above this size a file goes to an address that is asked for first
LARGE = 32 * 1024 * 1024


class VirusTotal:
    def __init__(self, key: str):
        self.key = key
        self.next = 0.0

    def ask(self, url: str, send: pathlib.Path | None = None) -> tuple[int, dict]:
        """The HTTP status (0: no answer) and what came with it; `send` is a file to upload."""
        for last in (False, True):
            time.sleep(max(0.0, self.next - time.monotonic()))
            self.next = time.monotonic() + PACE
            status, answer = self.curl(url, send)
            if last or not (status in (0, 429) or status >= 500):
                return status, answer
            self.next += 3 * PACE

    def curl(self, url: str, send: pathlib.Path | None) -> tuple[int, dict]:
        command = ["curl", "--silent", "--show-error", "--max-time", "600", "--write-out", "\n%{http_code}", "--config", "-"]
        if send:
            command += ["--form", f"file=@{send}"]
        # (the key through standard input: a command line can be read by other programs)
        done = subprocess.run([*command, url], input=f'header = "x-apikey: {self.key}"', capture_output=True, text=True)
        if done.returncode:
            print(done.stderr.strip(), file=sys.stderr)
            return 0, {}
        answer, _, status = done.stdout.rpartition("\n")
        try:
            return int(status), json.loads(answer)
        except ValueError:
            return int(status), {}

    def knows(self, sha256: str) -> bool:
        return self.ask(f"{VIRUSTOTAL}/api/v3/files/{sha256}")[0] == 200

    def upload(self, file: pathlib.Path) -> tuple[int, str]:
        """The status, and the id of the analysis that has begun."""
        to = f"{VIRUSTOTAL}/api/v3/files"
        if file.stat().st_size > LARGE:
            status, answer = self.ask(f"{to}/upload_url")
            if status != 200:
                return status, ""
            to = answer["data"]
        status, answer = self.ask(to, send=file)
        return status, answer["data"]["id"] if status == 200 else ""


def report(vt: VirusTotal, tag: str, asset: dict, dry_run: bool) -> str | None:
    """The address of a file's report. None: there is none, and why is printed."""
    name = asset["name"]
    sha256 = (asset.get("digest") or "").removeprefix("sha256:")
    if not sha256:
        print(f"::warning::{name}: GitHub has no SHA-256 of it")
        return None
    known = f"{VIRUSTOTAL}/gui/file/{sha256}/detection"
    if vt.knows(sha256):
        return known
    if dry_run:
        print(f"{name}: not on VirusTotal yet")
        return None
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(["gh", "release", "download", tag, "--repo", release_notes.REPO, "--pattern", name, "--dir", folder], check=True)
        status, analysis = vt.upload(pathlib.Path(folder, name))
    if analysis:
        return f"{VIRUSTOTAL}/gui/file-analysis/{analysis}/detection"
    # (409: it is being looked at since a moment ago, and will have its report)
    if status == 409:
        return known
    print(f"::warning::{name}: VirusTotal answered {status}")
    return None


def main() -> int:
    tags = [a for a in sys.argv[1:] if a != "--dry-run"]
    dry_run = len(tags) < len(sys.argv) - 1
    if len(tags) != 1 or tags[0].startswith("-"):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    key = os.environ.get("VT_API_KEY")
    if not key:
        print("No VT_API_KEY: nothing is scanned")
        return 0
    release_of_tag = f"repos/{release_notes.REPO}/releases/tags/{tags[0]}"
    vt = VirusTotal(key)
    reports = {}
    for asset in sorted(release_notes.gh(release_of_tag)["assets"], key=lambda a: a["name"]):
        if asset["name"].endswith(DOWNLOADS):
            url = report(vt, tags[0], asset, dry_run)
            if url:
                reports[asset["name"]] = url
                print(f"{asset['name']}: {url}", flush=True)
    if dry_run or not reports:
        return 0
    front = next((url for name, url in reports.items() if name.endswith(FRONT)), None) or min(reports.values())
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            print(f"url={front}", file=out)
    # (the notes are read again: minutes have gone by, and someone may have edited them)
    release = release_notes.gh(release_of_tag)
    notes = (release.get("body") or "").replace("\r\n", "\n").partition(release_notes.MARK)[0].rstrip()
    links = release_notes.scans([f"- [`{name}`]({url})" for name, url in reports.items()])
    body = "\n\n".join(filter(None, [notes, links])) + "\n"
    release_notes.gh("-X", "PATCH", f"repos/{release_notes.REPO}/releases/{release['id']}", data={"body": body})
    return 0


if __name__ == "__main__":
    sys.exit(main())
