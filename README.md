# COSMIC Hugo

COSMIC Hugo is an early-stage native Hugo blog editor built by extending
[Cedilla](https://github.com/mariinkys/cedilla), a Rust and libcosmic Markdown
editor. It is intended to open an existing Hugo project in place and edit its
Markdown source files without importing the project into an application vault.

Browse and edit posts in COSMIC Hugo, create posts and build with the installed
Hugo CLI through app buttons, and use an external terminal for Git.
Browser reuses a preview responding on port 1313, or starts `hugo server --buildDrafts`
and waits for readiness before opening the page. App-owned servers stop on project
switch or app exit; externally started servers are left running. Preview shows saved
files in your regular browser. Markdown remains the editable source.

This checkout is under active development. The native binary has passed a short launch smoke check, but full editing and
theme behavior still need manual evaluation on COSMIC. See [progress](docs/PROGRESS.md)
for completed checks and remaining work.

## Build and run

The repository targets Rust 1.95.0. From the repository root:

```sh
cargo +1.95.0 build --locked
cargo +1.95.0 run --locked --bin cosmic-hugo
```

Use `cargo +1.95.0 test --workspace --locked` to run the workspace tests.
`just build-release` builds a release binary. Packaging and installation have
not yet been validated on a COSMIC desktop. Use the native Cargo build for now;
the Flatpak scaffold does not yet bridge host Hugo or terminal executables.

## Hugo project safety

Open a Hugo project by selecting its existing directory. The project stays at
its current location; do not use Cedilla vault migration actions on it. Use a
disposable copy for write experiments until editing, save recovery, and project
switching have been checked on the target system. Recovery snapshots are stored
privately under the application state directory. Edits are sampled every two
seconds and writes are serialized; a crash may lose edits since the last snapshot. Restoring recovery
loads the editor and never silently overwrites a newer disk file.

## Attribution

COSMIC Hugo retains Cedilla's source editor and builds on the Cedilla project.
The upstream repository is <https://github.com/mariinkys/cedilla>.

> "[Pop Icons](http://github.com/pop-os/icon-theme)" by [System76](http://system76.com/)
> is licensed under [CC-SA-4.0](http://creativecommons.org/licenses/by-sa/4.0/).

> Markdown and HTML rendering uses work from [Mrmayman](https://github.com/Mrmayman)
> with [Frostmark](https://github.com/Mrmayman/frostmark), adapted for libcosmic.

## Copyright and licensing

Copyright 2026 © Alex Marín. Cedilla-derived code is released under the terms
of the [GPL-3.0](./LICENSE). Preserve upstream license notices and attribution
when modifying or distributing this derivative.
