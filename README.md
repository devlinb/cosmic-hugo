# COSMIC Hugo

A native COSMIC desktop Markdown editor for Hugo blogs.

![COSMIC Hugo screenshot](resources/screenshots/cosmic-hugo.png)

Opens an existing Hugo site folder in place without moving or importing your files. Browse, search, and filter posts, create posts through `hugo new content`, preview saved changes in your browser via `hugo server`, and publish via Git, `hugo deploy`, or a custom script.

## Features

- Opens existing Hugo projects in place (`hugo.toml` + `content/posts`)
- Searchable post list with All / Draft / Published filters
- New post creation via `hugo new content`
- Markdown source editing with syntax highlighting, formatting toolbar, atomic saves, and crash recovery
- One-click browser preview (starts or reuses `hugo server --buildDrafts` on port 1313)
- Configurable Publish workflow stored per-repo in `.cosmic-hugo.toml` (Git commit & push, `hugo deploy`, or custom script/command)
- Follows COSMIC system Light/Dark themes plus a built-in low-contrast Linen theme

## Install (.deb)

Build a `.deb` package on Pop!_OS / Ubuntu / Debian:

```sh
cargo +1.95.0 build --locked --release
./scripts/build-deb.sh
sudo apt install ./dist/cosmic-hugo_*.deb
```

Or install locally for your user:

```sh
cargo +1.95.0 build --locked --release
just prefix=~/.local install
```

Requires `hugo` (and `git` if using Git publish) installed on your `PATH`.

## Publish configuration

Publish settings live in `.cosmic-hugo.toml` at your blog's root. Commit it to share settings across contributors, or add it to `.gitignore` to keep it local. Clicking **Publish** on an unconfigured repo offers auto-detection for Git repos, `[deployment]` in `hugo.toml`, and root deploy scripts.

## License & Attribution

COSMIC Hugo is a modified derivative of [Cedilla](https://github.com/mariinkys/cedilla)
(based on commit `04568309`, modifications started 2026-11-07).

- Original Cedilla code: Copyright 2026 © Alex Marín
- COSMIC Hugo modifications: Copyright 2026 © Devlin & contributors
- [Pop Icons](https://github.com/pop-os/icon-theme) by System76: [CC-SA-4.0](https://creativecommons.org/licenses/by-sa/4.0/)

Released under the [GPL-3.0](./LICENSE).
