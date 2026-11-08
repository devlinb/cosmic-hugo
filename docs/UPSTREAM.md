# Upstream provenance and checkout

- Source: https://github.com/mariinkys/cedilla
- Baseline commit: `04568309cb96e4266ada224f5d7c32a326d572ac` (Cedilla 0.1.14).
- License: GPL-3.0; retain `LICENSE`, SPDX notices, and README attribution, including Frostmark credits.
- Imported on 2026-11-07 from `/tmp/hugo-editor-research-cedilla`, the brief's existing research checkout. Its origin matches the URL above. GitHub fetch failed with DNS resolution failure, so freshness against GitHub is **not verified**. History is shallow.
- The upstream files were checked out at the workspace root. `PROJECT-BRIEF.md` was preserved; `AGENTS.md` was corrected for the editor application.

## Git in this workspace

The earlier sandbox mounted `.git` read-only. Permissions are now unrestricted and normal Git is available. The user initialized `.git`; Cedilla history was fetched from the local research checkout and attached to branch `cosmic-hugo`. `upstream` points to GitHub. Use ordinary `git status`, `git diff`, and `git fetch upstream`.

The earlier `.git-local/` workaround remains ignored as a backup; do not use it for new work or commit its internals. No derivative remote was created and nothing was pushed.

## Inspection limits

No application build or desktop evaluation has been performed during planning. The installed Hugo resolves to `/snap/bin/hugo`; both version and content-list commands fail under this session's Snap restrictions. Confirm Hugo's CSV columns and command support on the host before implementing its adapter. Dependency versions remain those of upstream `Cargo.lock`.
