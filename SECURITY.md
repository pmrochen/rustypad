# Reporting Security Issues

If you find a security issue (vulnerability) in rustypad, **do not post it in a public issue or pull request**.
Please report it privately through **GitHub private vulnerability reporting**: use "Report a vulnerability" on this
repository's [Security](https://github.com/pmrochen/rustypad/security) tab.

## What to include

- What the issue is, and its possible impact
- Steps to reproduce (and the file that triggers it, if any)
- The rustypad version, and your OS and its version

Please make sure the file that triggers the issue contains no personal or confidential information.

## Scope

- The latest release, and the latest code on `main`
- Issues triggered by opening files (text and code files, and Markdown, CSV and JSON files shown in the preview):
  arbitrary code execution, memory corruption, reading or writing files outside the app, files that crash the app,
  and the like
- The updater: how rustypad checks for, downloads and applies updates from this repository's GitHub releases (for
  example, a way to make it install something other than a rustypad release, or to tamper with an update on the way
  or on disk)
- Replace Notepad: the `notepad.exe` redirect (Image File Execution Options), which rustypad writes through a copy of
  itself started with administrator rights (`--set-notepad-redirect`), and the redirected launches that follow (for
  example, a way to gain administrator rights through the helper, or to make the redirect start another program)

For issues in components we depend on (such as GPUI), please also notify their authors.

## How we respond

- We will acknowledge your report and look into it.
- Please do not disclose the issue until a release with the fix is out.
- When we publish the fix, we will credit you by name (unless you prefer not to be named).
