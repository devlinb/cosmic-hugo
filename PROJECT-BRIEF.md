# COSMIC Hugo editor: research and implementation brief

Date: 2026-11-07

## Objective

Build a native Linux editor for writing and managing an existing Hugo blog. The app should follow the COSMIC desktop theme, provide Markdown editing, integrate with Git, and present posts instead of exposing a raw directory tree.

The initial target is the user's existing blog at `/home/devlinb/code/Generative-Storytelling-Blog`. Its configuration is `hugo.toml`, its theme is Terminal, and an example post is `content/posts/mcgraw-day-program/mcgraw.md`. That post uses TOML front matter and multi-paragraph Markdown footnotes.

## User requirements and scope

- Native COSMIC interface that responds to desktop theme changes.
- Open an existing Hugo project by selecting its folder.
- Present posts by title, date, and draft status, with search and filters.
- Create posts through Hugo's own content creation commands and archetypes.
- Edit Markdown without damaging Hugo-specific content or metadata.
- Provide routine Git status, diff, staging, commit, and push operations.
- Make Hugo build and publishing workflows accessible from the app.
- No integrated preview is required. Hugo's development server and a browser suffice.

Do not assume that removing preview also removes the desire for formatted editing. The user currently writes in MarkText. Establish whether Markdown source with highlighting and formatting commands is sufficient, or whether formatted editing inside the document is required. This choice materially changes the effort.

A plugin system, embedded browser, theme designer, full Git conflict editor, and support for every possible Hugo project layout are outside the initial scope unless requested.

## Research findings

### Recommended base: Cedilla

Repository: https://github.com/mariinkys/cedilla

Cedilla is an existing Rust Markdown editor built for COSMIC using libcosmic. It is the strongest starting point for native desktop integration.

Source inspection found existing implementations of:

- Markdown source editing and syntax highlighting.
- Markdown formatting actions and list continuation.
- Undo and redo history.
- Folder-based project/vault navigation.
- System theme change subscriptions.
- File opening, saving, and external-change handling.
- Image paste and Markdown image insertion.
- A separate preview implementation, which this project does not need to extend.

Relevant source locations:

- `src/app.rs`: application integration, theme subscriptions, editor construction.
- `src/app/core/editor.rs`: editing behavior.
- `src/app/core/history.rs`: undo history.
- `src/app/core/project.rs`: existing folder navigation.
- `src/app/core/utils/markdown.rs`: Markdown formatting actions.
- `src/app/core/utils/files.rs`: loading and saving.
- `src/app/update/file.rs`: file lifecycle and external-change handling.
- `widgets/src/text_editor.rs`: adapted text editor widget.

Cedilla's current save helper uses a direct file write. Before trusting a derivative with writing, implement or confirm atomic saving and recovery. Existing features are reusable code, not proof of production reliability.

License: GPL-3.0. Preserve attribution and comply with the applicable license when distributing a derivative. Check individual copied files as well as the repository license.

### Scribe: formatted editing reference

Repository: https://github.com/gnacho/scribe

Scribe uses Rust, GTK4, libadwaita, and GtkSourceView. It renders formatting over an underlying Markdown buffer, including headings, emphasis, tables, footnotes, and other elements. The source remains Markdown rather than being regenerated from HTML.

Useful architectural references:

- `src/markdown_render.rs`: Markdown analysis and formatting spans, including footnote handling.
- `src/markdown_view.rs`: GTK-specific visual decorations and text presentation.

Its approach is useful for preserving source while displaying formatting, but its UI code cannot simply be dropped into libcosmic. Porting text layout, decoration, and cursor behavior would be substantial work.

License: AGPL-3.0-or-later. Review obligations before incorporating source; do not assume all researched projects share a compatible licensing arrangement for the intended distribution.

### Tachyon: inline formatted editing reference

Repository: https://github.com/DailenG/tachyon

Tachyon is a Rust Markdown editor built with GPUI. Its documented editing approach displays raw Markdown in the active block and formatted content elsewhere. It includes everyday editing facilities such as find/replace, navigation, and external-file handling.

It is a useful design and implementation reference for a MarkText-like experience, but GPUI is a different toolkit from libcosmic. Using it as the main base would not automatically deliver COSMIC theme integration.

The repository reports MIT and Apache-2.0 licenses. Check the specific files and dependencies before reuse.

### Other useful references

- COSMIC Text Editor: https://github.com/pop-os/cosmic-edit
- COSMIC application toolkit: https://github.com/pop-os/libcosmic
- Hugo CLI: https://gohugo.io/commands/
- Hugo content listing: https://gohugo.io/commands/hugo_list_all/
- Iced Markdown editor widget: https://docs.rs/iced-markdown-editor/latest/iced_markdown_editor/

The Iced widget documents WYSIWYG CommonMark editing with selected GFM extensions. It was found during research but was not cloned or assessed for libcosmic compatibility, source preservation, or Hugo footnotes and shortcodes. Treat it as an investigation candidate, not an established drop-in solution.

## Research limitations

Cedilla, Scribe, and Tachyon were downloaded and selected source files were inspected. None was compiled or exercised during this research. No compatibility or reliability claim should be interpreted as a completed runtime evaluation.

Temporary research checkouts, if still available:

- `/tmp/hugo-editor-research-cedilla`
- `/tmp/hugo-editor-research-scribe`
- `/tmp/hugo-editor-research-tachyon`

Record exact upstream commits when starting implementation; temporary directories and upstream branch contents may change.

## Recommended implementation approach

Start by evaluating Cedilla as a fork or source base. Retain its existing editor while adding Hugo project management and Git. Avoid rewriting the editor engine in the first milestone.

### Hugo integration

- Select a project root, validate it, and remember recent projects.
- Use Hugo's own commands where practical instead of duplicating its behavior.
- Investigate `hugo list all` for discovering content, including drafts and future posts. Inspect the installed version's actual output rather than assuming a JSON format.
- Account for ordinary Markdown files and leaf page bundles. Display one post per content entry rather than treating bundle assets as posts.
- Initially support the user's current configuration and layout; expand support deliberately.
- Create posts with `hugo new content` and the site's archetypes.
- Keep front matter and body separate in the UI if useful, while preserving their original source representation.
- Preserve comments, unknown metadata, shortcode syntax, embedded HTML, footnotes, and whitespace outside the user's edits.
- Keep Hugo's development server external or offer a simple start/stop command and browser link. Do not build an embedded preview.
- Show build output and actionable errors. Determine the existing deployment mechanism before implementing a Publish button; Git push and deployment are not universally equivalent.

### Git integration

Use the installed Git executable and existing authentication for the first release.

- Read repository status and display diffs.
- Allow explicit staging of selected files.
- Commit with a user-provided message and push to the configured remote.
- Show authentication errors, rejected pushes, and conflicts clearly.
- Do not silently stage unrelated files or automatically discard, reset, or force-push changes.
- A full merge conflict editor is not required initially; detect conflicts and explain how to resolve them externally.
- Execute commands with structured arguments and a project working directory rather than interpolating paths or messages into shell strings.
- Keep long-running Git and Hugo commands off the UI thread.

### Editing and file integrity

- Reuse the existing source buffer and editor behavior where possible.
- Add or verify atomic saves, unsaved-change prompts, crash recovery, and external-change handling.
- Ensure post switching does not lose edits or mix undo histories.
- Keep Hugo extensions readable and editable even when the editor cannot visually interpret them.
- Verify multi-paragraph footnotes, including references such as `[^parents]` and definitions such as `[^parents]:`.
- Avoid automatically reformatting entire posts or regenerating Markdown from a parsed representation.
- Check keyboard navigation, selection, paste, Unicode, scrolling, and theme switching on the actual COSMIC desktop.

## Suggested milestones

1. Establish the base: inspect licensing, pin dependencies, compile Cedilla, and evaluate basic editing on the user's machine. Confirm the desired source-versus-formatted editing experience before major changes.
2. Add Hugo project opening and a searchable post list with titles, dates, and draft status.
3. Add new-post creation, archetype selection where needed, and conservative metadata editing.
4. Add routine Git operations and Hugo build commands with visible output.
5. Strengthen saving, recovery, external edits, command failures, and packaging.
6. Consider inline formatted editing only after the source-editing workflow is usable and that requirement is confirmed.

Verification should focus on document preservation, successful Hugo builds, Git behavior in disposable repositories, and actual desktop editing behavior. A screenshot of a working window is insufficient evidence of editor reliability.

## Revised effort estimates

Assumptions: reuse Cedilla's existing source editor, target one Linux/COSMIC environment and the user's current blog first, use installed Hugo/Git, and leave preview to Hugo's dev server. Estimates are engineering judgments, not benchmarks or guarantees.

| Milestone | Cumulative development and debugging effort | Cumulative model tokens |
| --- | --- | --- |
| Prototype: open blog, list posts, edit/save, create posts | 8–18 hours | 150k–450k |
| Useful personal editor: metadata, search/filtering, Git workflow, Hugo commands and errors | 20–50 hours | 400k–1.2M |
| Dependable daily editor: recovery, external edits, Git failures, packaging, use-driven fixes | 45–100 hours | 1–3M |

Working budget for a useful personal release: approximately **30–50 hours and 600k–1.2M total model tokens**.

If MarkText-style formatted editing inside a native COSMIC interface is required, allow approximately **80–200 hours and 2–6M total tokens**, including Hugo/Git features. Scribe and Tachyon offer approaches to study, but their toolkit-specific implementations still require adaptation.

All figures are cumulative rather than additive. Hours represent combined implementation, debugging, and review effort, not guaranteed elapsed time or solely the user's hands-on time. Tokens include repeated input, output, reasoning, documentation, and debugging across calls; they are not generated source size. Caching and billing differences mean total tokens do not translate directly into a fixed monetary cost.

## GPT-6.1 Sol at medium: practical expectations

Extending an existing COSMIC application is more predictable than generating a new editor. Sol medium is a reasonable implementation model for incremental project browsing, Hugo command integration, metadata handling, and routine Git workflows.

Expect repeated correction around libcosmic APIs, keyboard/focus behavior, process lifecycle, editor state, and dependency compatibility. Reserve closer architectural review or stronger reasoning for undo/recovery, source preservation, and formatted editing.

No measured completion probability was established for this specific project. Reliable progress requires runnable increments, focused verification, and user evaluation on COSMIC. Do not equate a compiling prototype with a dependable writing tool.

## Initial recommendation

Evaluate Cedilla first, then build the Hugo post browser and command integrations around its existing editor. This makes the first version an extension of a functioning native Markdown app and keeps the largest uncertainty—formatted editing—out of the critical path until its necessity is confirmed.
