# Repository Guidelines

## Purpose & Scope

Build a native COSMIC Hugo editor by extending Cedilla, a Rust/libcosmic application. Read `PROJECT-BRIEF.md`, `docs/IMPLEMENTATION-PLAN.md`, and `docs/UPSTREAM.md` before changing code. The latest user direction takes precedence: use installed Git through external commands or a terminal, and Hugo/browser preview. Keep the existing Markdown source editor; formatted editing is a separate optional project.

## Project Structure

- `src/app.rs`: application state, messages, subscriptions, and views.
- `src/app/core/`: editor/history, Hugo discovery, command runner, recovery, and file utilities.
- `src/app/update/`: message handlers; `src/config.rs`: persisted COSMIC settings.
- `widgets/`: adapted text editor; `frostmark/`: existing rendering implementation.
- `i18n/`, `resources/`: translations, desktop metadata, and icons.
- `docs/`: implementation tasks, upstream provenance, and execution progress.

The target blog is `/home/devlinb/code/Generative-Storytelling-Blog`. Use disposable copies for write experiments. Opening a Hugo project must never move or import it into Cedilla's vault.

## Development & Validation

Use `cargo build --locked`, `cargo run --locked`, `cargo fmt --all -- --check`, and `cargo test --workspace --locked`. `just check` runs upstream's pedantic Clippy checks. Consult `README.md` and `justfile` for packaging. Dependency downloads require network access; record blockers rather than claiming successful builds.

Add focused Rust tests for post discovery, source preservation, command errors, and save/recovery behavior. Test on disposable files, and manually check editing and theme changes on COSMIC. No coverage threshold is established.

## Style & Safety

Use rustfmt, four-space Rust indentation, `snake_case` functions/modules, and `PascalCase` types. Keep handlers small and subprocess work off the UI thread. Pass command arguments separately with a working directory; avoid interpolated shell strings. Preserve Markdown, TOML comments, unknown fields, shortcodes, and multi-paragraph footnotes. Do not rewrite whole documents from parsed trees. Preserve GPL notices and upstream attribution.

## Commits & Handoffs

The shallow upstream history shows `chore: up version`; use short imperative subjects with optional conventional prefixes. Keep each task focused. PRs/handoffs must name the task, changed behavior, checks and blockers, and screenshots for UI changes. Use ordinary Git commands on branch `cosmic-hugo`; the former read-only sandbox restriction is resolved. See `docs/UPSTREAM.md`.
