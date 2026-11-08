# Upstream provenance and checkout

- Source: https://github.com/mariinkys/cedilla
- Baseline commit: `04568309cb96e4266ada224f5d7c32a326d572ac` (Cedilla 0.1.14).
- License: GPL-3.0; retain `LICENSE`, SPDX notices, and README attribution, including Frostmark credits.
- Imported on 2026-11-07 from `/tmp/hugo-editor-research-cedilla`, the brief's existing research checkout. Its origin matches the URL above. The initial GitHub fetch failed with DNS resolution failure. After sandbox permissions changed, `git ls-remote upstream HEAD` confirmed the same pinned commit and a normal GitHub fetch succeeded. History is shallow.
- The upstream files were checked out at the workspace root. `PROJECT-BRIEF.md` was preserved; `AGENTS.md` was corrected for the editor application.

## Git in this workspace

The earlier sandbox mounted `.git` read-only. Permissions are now unrestricted and normal Git is available. The user initialized `.git`; Cedilla history was fetched from the local research checkout and attached to branch `cosmic-hugo`. `upstream` points to GitHub. Use ordinary `git status`, `git diff`, and `git fetch upstream`.

The earlier `.git-local/` workaround remains ignored as a backup; do not use it for new work or commit its internals. No derivative remote was created and nothing was pushed.

## Inspection limits

The initial research did not compile Cedilla. Implementation now uses pinned Rust 1.95.0 (`rust-toolchain.toml`), because Rust 1.89 could not build upstream's pinned dependencies. The current derivative builds and starts; see `PROGRESS.md` for final checks and remaining manual evaluation.

Installed Snap Hugo 0.169.0 works under the new permissions. Its observed list schema is `path,slug,title,date,expiryDate,publishDate,draft,permalink,kind,section`. Snap cannot access disposable sites under `/tmp`; `scripts/smoke-hugo.sh` creates and removes its synthetic site inside this repository instead. Upstream dependency versions remain pinned; `Cargo.lock` changes identify the derivative and expose existing CSV/TOML dependencies directly.
