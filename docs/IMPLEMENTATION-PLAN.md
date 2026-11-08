# COSMIC Hugo editor implementation plan

Execution results and remaining manual checks are recorded in [PROGRESS.md](PROGRESS.md). The later user request for a smart Browser button supersedes the original unmanaged-server choice below: Browser now starts or reuses Hugo and waits for readiness.

## Decisions and baseline

Extend Cedilla's existing source editor and native theme integration. First release: open a Hugo folder, browse/search posts, edit/save safely, create via archetypes, build with visible errors, and open a terminal for Git and Hugo server. No Git library, staging UI, embedded browser, or managed preview server is needed. This narrows the earlier brief's Git-client scope according to the latest user direction. Formatted editing remains optional; source editing is the planning assumption, not a claim that MarkText parity exists.

All line citations below refer to Cedilla commit `04568309cb96e4266ada224f5d7c32a326d572ac`. New modules are proposed paths, not existing code. Re-find the named symbol after earlier tasks change line numbers. See [checkout provenance](UPSTREAM.md) for Git commands and environment blockers.

The actual blog uses `hugo.toml`, Terminal, TOML front matter, `content/posts/*.md`, `index.md` leaf bundles, and a named `mcgraw.md` file inside a directory. Do not assume every directory is a Hugo leaf bundle: let Hugo identify entries. Its `archetypes/default.md` supplies date, draft, and title. Do not duplicate the author's personal post text into fixtures; use synthetic examples with the same syntax.

## Complete solution alternatives

| Solution | End-to-end workflow | Tradeoff |
| --- | --- | --- |
| **A: recommended lean native app** | Cedilla editor + Hugo-backed post list/new/build + terminal buttons for Git and `hugo server` | Native daily writing workflow; small command adapter, no process supervisor or Git UI. |
| **B: smallest complete personal workflow** | Cedilla opens the blog folder; a shell helper lists posts and opens the chosen file; terminal runs new/build/server/Git | Very little Rust work; folder tree remains in Cedilla and post selection occurs outside it. Does not satisfy the brief's native post-list requirement. Use only if that compromise is accepted. |
| **C: richer native controls** | A plus asynchronous Git status/diff/selected staging/commit/push and supervised Hugo server | Meets more of the original brief, but adds authentication, process lifecycle, and conflict handling. Defer unless explicitly requested. |
| **D: formatted native editor** | A plus source-backed inline formatting in Cedilla's widget | Retains COSMIC but entails text layout/cursor work. A Scribe or Tachyon base is another complete editor route, with toolkit/theme integration costs; neither is a drop-in widget. Requires a separate prototype and decision. |

Choose A. Do not remove all upstream preview/rendering code in the first pass: it is coupled to editing/history. Hide and bypass it first. Do not add a general plugin/task framework. For metadata, edit the existing source initially; a title/date/draft form is optional.

## Execution and model assignment

Luna assignments below are judgments about bounded tasks, not measured model guarantees. Give each agent only its task, dependency contracts, cited files, and acceptance checks. Use Sol medium for libcosmic integration and error/state work; use Sol high or a stronger reviewer for file integrity and source preservation. Architectural changes to the editor widget warrant a stronger model. No agent has been launched during planning.

Sequence: T0 → T1 → T2 → T3 → T4 → T5 → T6 → T7. After T2 contracts stabilize, discovery parsing and command-result view work can be implemented independently. One integrator owns `app.rs`, `config.rs`, and message wiring to avoid overlapping edits. Each task is a separate reviewable commit; report exact checks and remaining limitations.

### T0 — Establish a runnable baseline (Sol medium; Luna for documentation)

Read [Cargo.toml lines 1–49](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/Cargo.toml#L1-L49), [justfile lines 1–66](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/justfile#L1-L66), and [README](../README.md). Run `cargo build --locked` and launch upstream on COSMIC before feature changes. Document missing system dependencies and baseline warnings. Retain lockfile and licenses. Do not upgrade dependencies opportunistically. Acceptance: a runnable baseline or a precise reproducible blocker; never label an unbuilt checkout working.

### T1 — Make saving and switching safe (Sol high; stronger review)

Change [files.rs lines 7–31](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/core/utils/files.rs#L7-L31): keep filesystem paths distinct from picker URIs; avoid percent-decoding arbitrary real filenames. Replace direct write with a same-directory temporary file, preserved permissions, file sync, atomic rename, and parent-directory sync on Linux. Define symlink behavior explicitly; simplest safe policy is refuse saving symlinks with a clear error. Preserve original file on failure.

Update [file.rs lines 213–398](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/file.rs#L213-L398), [editor.rs lines 10–24 and 94–149](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/core/editor.rs#L94-L149), and [navigation lines 563–583](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L563-L583). Introduce document identity, edit revision, and last-saved text: a late save completion must not clear newer edits or another document's dirty flag. Base confirmation/undo dirty status on saved content, not history index. Replace the single ignored-watcher-event assumption with content/version checks; handle external changes without silent overwrite.

Acceptance: fixtures cover Unicode, literal `%20` paths, footnotes, shortcodes, final-newline preservation, failed writes, editing during save, switching during save, undo to saved state, and external modification. If the editor normalizes source, resolve it before claiming lossless editing. No broad editor rewrite.

### T2 — Small command adapter (Sol medium; Luna can implement isolated result formatting)

Add `src/app/core/commands.rs`; register it in [core.rs](../src/app/core.rs). Use a single typed request/result: project root, operation ID, executable, separate argument vector; result carries exit status, stdout, stderr, and request/project identity. Use `Task::perform` like [file.rs lines 226–241](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/file.rs#L226-L241). Enable Tokio process support in [Cargo.toml line 64](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/Cargo.toml#L64) if using `tokio::process`; alternatively use a blocking worker. Do not execute blocking subprocess calls on the UI thread. Limit retained output and report missing executable, nonzero exit, timeout, and stale results. Only one mutating Hugo action at a time. No arbitrary command-string interpreter.

Acceptance: disposable helper processes demonstrate spaces in paths, stderr, nonzero status, bounded output, and late completion after project switch. This adapter owns short-lived commands only; terminal owns long-running Hugo server and interactive Git.

### T3 — Open Hugo projects without moving files (Sol medium)

Add `HugoProject` state with root and request generation. Reuse [folder picker at files.rs line 222](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/core/utils/files.rs#L222), but **do not call** [handle_move_vault, vault.rs lines 144–160](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/vault.rs#L144-L160), which migrates existing content. Validate this initial site's `hugo.toml`, remember recent folders, and leave everything in place. Clearly report unsupported configurations rather than pretending universal Hugo discovery.

Extend [config.rs lines 14–64](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/config.rs#L14-L64), [AppModel/messages at app.rs lines 46–236](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L46-L236), and update dispatch at lines 706–773. Apply T1's unsaved-change handling to project changes. Disable vault move/delete/rename actions in Hugo mode until they have post-aware semantics.

Acceptance: cancel/invalid folder changes nothing; opening a disposable blog does not move, delete, or create content; stale discovery results cannot replace the current project.

### T4a — Discover posts (Luna with a fixed parser contract; Sol reviews integration)

Add `src/app/core/hugo.rs` with `Post { path, title, date, draft }` and a pure CSV-to-posts parser. On a working host first capture `hugo list all` header/output, including drafts and future entries. Use a CSV crate rather than splitting on commas. Resolve returned paths against project root, require content files inside it, filter this site's posts section, and exclude assets. If draft status is absent from the installed CLI's output, read only the front matter for that field using a TOML parser; do not serialize it back. Surface malformed metadata with a filename instead of silently hiding it.

Replace folder scanning in [project.rs lines 26–78 and 237–297](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/core/project.rs#L237-L297) for Hugo mode, retaining the existing file-opening path. Keep CLI output/schema details behind the adapter. Alternative: recursively read Markdown metadata directly, but this duplicates Hugo inclusion rules; choose it only as an explicitly limited site-specific fallback, never silently after Hugo errors.

Acceptance: synthetic CSV/metadata fixtures cover quoted commas, drafts, future dates, standalone posts, `index.md`, named Markdown in directories, malformed rows, and asset exclusion. Do not assume the current Snap command has been evaluated successfully.

### T4b — Native post list and filters (Sol medium; Luna for pure filtering)

Change [nav_bar at app.rs lines 412–456](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L412-L456), nav selection at lines 545–585, and Hugo-mode `rebuild_nav`. Show title, date, draft marker, title search, and All/Draft/Published filter; use stable paths as identity. Sorting should be deterministic, with missing dates last. Search typing must not run Hugo repeatedly. Refresh explicitly and after successful creation/save; keep the current editor open when filtered out. Hide raw vault context actions in Hugo mode.

Acceptance: selection still goes through unsaved-change protection; duplicate titles remain distinct; loading/error/empty states are visible; no post click moves files. Unit-test pure filtering with small in-memory records.

### T5 — Create posts through Hugo (Sol medium; Luna for dialog strings)

Replace the Hugo-mode route to [handle_new_vault_file, file.rs lines 114–177](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/file.rs#L114-L177) and [dialogs.rs lines 37–60 and 268–288](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/dialogs.rs#L37-L60). Prompt for a slug and invoke `hugo new content posts/<slug>/index.md` at project root, using the site's default archetype. Validate slug, reject absolute paths/parent traversal and existing destinations, and never use force overwrite. If this Hugo version uses a different command form, report a version prerequisite rather than guessing. Keep the first release to the default archetype; optional kind selection can follow.

On success refresh discovery, then open the created file through the T1 lifecycle; on failure leave the current buffer intact and show command output. Read title/date/draft in source; no metadata form is needed initially. A later form must patch specific source spans without rewriting comments or unknown fields.

Acceptance: a disposable site receives exactly one new draft with archetype defaults; duplicate/invalid slug cannot overwrite a file; cancellation preserves edits. New-post operation remains disabled until unsaved edits are resolved.

### T6 — Build, browser preview, and external Git (Sol medium; Luna for help text)

Add simple actions to [header_start at app.rs lines 378–381](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L378-L381) and message/update routing at lines 130–236 and 706–773. Build runs `hugo` through T2 and shows exit status and bounded output in a plain text panel. Warn about unsaved edits and offer save before build; never imply Hugo sees unsaved buffers.

Open a terminal at the project root for user-controlled `git status`, `git diff`, `git add -- <path>`, `git commit`, `git push`, and `hugo server --buildDrafts`. Prefer one configured terminal executable with structured arguments and an explicit working-directory option verified on COSMIC; fallback to displaying/copying commands and root path. Do not invent a universal terminal invocation or interpolate user paths into `sh -c`. The terminal owns authentication and the server lifetime. Provide an Open browser action for `http://localhost:1313`, with the server URL/port editable in settings if necessary. No background server manager, port probing, or embedded preview.

Hide the upstream preview toggle at [app.rs lines 383–409](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L383-L409), default Hugo mode to the existing hidden-editor layout at lines 1077 onward, and bypass automatic parsing/image downloads in [file.rs lines 264–313](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/file.rs#L264-L313) and [update/editor.rs lines 24–109](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/editor.rs#L24-L109). History methods currently update preview too; guard those calls before declaring preview work disabled. Keep widget formatting actions and source highlighting. Deleting `frostmark/` or PDF dependencies is optional later cleanup, not a prerequisite.

Acceptance: failed Hugo build produces useful errors, missing terminal has a useful fallback, Git is entirely explicit in the terminal, and no preview parsing/download tasks run during Hugo-mode typing/open/undo. Test browser/terminal launching on COSMIC. No Publish button until the site's deployment workflow is known.

### T7 — Recovery and release readiness (Sol high for recovery; Luna for assets/docs)

Add a debounced per-document recovery record outside the blog with original path, original content fingerprint, and edited source. Wire editing at [update/editor.rs line 24](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/editor.rs#L24), startup at [file.rs line 22](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/file.rs#L22), and shutdown at [update/others.rs line 62](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app/update/others.rs#L62). Offer recovery into the editor; never silently overwrite newer disk data. Delete recovery only for a matching successful save/discard. Bound storage, use restrictive permissions, and document debounce's possible loss window.

Give the derivative a distinct app identity: [app.rs line 266](https://github.com/mariinkys/cedilla/blob/04568309cb96e4266ada224f5d7c32a326d572ac/src/app.rs#L266), Cargo package/bin names, `justfile` identifiers, desktop/metainfo/Flatpak files and icons under `resources/`. Keep Cedilla attribution and licensing. A packaging agent must use the app ID chosen by the integrator consistently, rather than independently choosing another one.

Acceptance: kill/restart recovers a synthetic unsaved post, unrelated edits cannot reuse its recovery, original Cedilla settings remain untouched, installed launcher starts the derivative, and system theme switching works. Run `cargo fmt --all -- --check`, focused Rust tests, `cargo test --workspace --locked`, `cargo build --locked`, and `just check`; distinguish inherited warnings from regressions. Smoke-test on a disposable copy of the actual blog before daily use. Document manual keyboard, Unicode, paste/image paths, footnotes, external edits, and unsaved-switch checks. Never test writes against the only copy of the author's blog.

## Optional projects after the lean release

- **Metadata form (Sol medium with strong source-preservation review):** patch title/date/draft spans only; preserve TOML comments and unsupported values; test exact unchanged body bytes.
- **Full Git controls (Sol medium/high):** use the installed CLI, NUL-delimited status parsing, explicit selected staging, user commit messages, and configured push; conflicts/authentication remain external. This is optional solution C, not part of A.
- **Formatted editing (strong model, separate prototype):** investigate `widgets/src/text_editor.rs` against Hugo fixtures before promising MarkText behavior. Validate selection/cursor/undo and exact source preservation; no Markdown-to-HTML-to-Markdown round trip. Review licenses before borrowing Scribe/Tachyon code.

Each handoff should return: task ID, baseline/current commit, changed files, commands/check outcomes, manual evaluation still needed, and the next task's usable contract. Avoid token/hour guarantees; increase model strength when failures involve data integrity or toolkit architecture rather than repeatedly expanding a Luna task.
