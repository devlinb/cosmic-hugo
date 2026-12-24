# Repository Guidelines

## Scope

Native COSMIC desktop Markdown editor for Hugo blogs, derived from Cedilla (Rust / libcosmic, GPL-3.0). Keep upstream GPL-3.0 notices and attribution intact.

## Structure

- `src/app.rs`: application state, messages, subscriptions, and views.
- `src/app/core/`: editor/history, Hugo discovery, command runner, publish config, preview server, recovery, and file utilities.
- `src/app/update/`: message handlers; `src/config.rs`: persisted COSMIC settings.
- `widgets/`: adapted text editor widget.
- `resources/`, `i18n/`, `scripts/`: desktop metadata, icon, translations, `.deb` packaging (`scripts/build-deb.sh`).

## Validation & Safety

- Build and test with `cargo +1.95.0 build --locked`, `cargo +1.95.0 test --workspace --locked`, and `cargo +1.95.0 fmt --all -- --check`.
- Build `.deb` packages with `just deb` (or `./scripts/build-deb.sh`).
- Keep subprocess work off the UI thread and pass command arguments separately (no interpolated shell strings).
- Preserve Markdown, TOML comments, unknown fields, shortcodes, and multi-paragraph footnotes byte-for-byte; use disposable directories for write tests.
