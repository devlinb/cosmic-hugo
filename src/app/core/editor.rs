use std::path::PathBuf;

use cosmic::widget::text_editor::{Cursor, Position};
use widgets::text_editor;

use crate::app::core::{
    history::HistoryState, preview::MarkdownPreview, utils::search::SearchMatch,
};

pub struct EditorState {
    /// Current if/any file path
    pub path: Option<PathBuf>,
    /// Text Editor Content
    pub content: text_editor::Content,
    /// Track if any changes have been made to the current file
    pub is_dirty: bool,
    /// Exact source at the last successful load or save.
    pub saved_content: String,
    /// Allows us to undo and redo
    pub history: HistoryState,
    /// Holds state about the scrollbars/scrolling of the editor
    pub scroll: EditorScrollState,
    /// Holds the state of the search faetures of the editor
    pub search: EditorSearchState,
    /// Helper field to not open the external changes dialog when we save a file, move, delete...
    pub ignore_next_external_change: bool,
}

/// Allows us to correctly follow the cursor with the scrollbar
#[derive(Default)]
pub struct EditorScrollState {
    /// Last viewport reported by the editor scrollable
    pub last_editor_viewport: Option<cosmic::iced::widget::scrollable::Viewport>,
    /// Last viewport reported by the preview scrollable
    pub last_preview_viewport: Option<cosmic::iced::widget::scrollable::Viewport>,
    /// Offset we asked the editor to scroll to, so its notification isn't mistaken for the user
    pub expected_editor_y: Option<f32>,
    /// Offset we asked the preview to scroll to, so its notification isn't mistaken for the user
    pub expected_preview_y: Option<f32>,
}

#[derive(Default)]
pub struct EditorSearchState {
    /// Controls wether the search box is shown or hidden
    pub show_search_box: bool,
    /// State of the search field
    pub search_value: String,
    /// Wether to use regex or not for searching
    pub use_regex: bool,
    /// Matches found (if any)
    pub matches: Vec<SearchMatch>,
    /// Contains the current match index
    pub current_match_index: Option<usize>,
    /// Errors parsing regex
    pub regex_error: Option<String>,
}

impl EditorState {
    pub fn push_history(&mut self, cursor_before: (usize, usize)) {
        let current_text = self.content.text();
        self.push_history_text(cursor_before, current_text);
    }

    /// Same as [`Self::push_history`] when the caller already has the current text.
    pub fn push_history_text(&mut self, cursor_before: (usize, usize), current_text: String) {
        let history = &mut self.history;

        // nothing actually changed (e.g. backspace at the start of the file)
        if history.snapshot(history.history_index) == current_text {
            return;
        }

        let cursor_after = self.content.cursor().position;

        // discard any redo steps above the current index
        history.history_snapshots.truncate(history.history_index);
        history.cursor_before.truncate(history.history_index);
        history.cursor_after.truncate(history.history_index);

        history.history_snapshots.push(current_text);
        history.cursor_before.push(cursor_before);
        history
            .cursor_after
            .push((cursor_after.line, cursor_after.column));

        // keep only the last MAX_HISTORY steps: the oldest snapshot becomes the new base
        if history.history_snapshots.len() > super::history::MAX_HISTORY {
            history.history_base = history.history_snapshots.remove(0);
            history.cursor_before.remove(0);
            history.cursor_after.remove(0);
        }

        history.history_index = history.history_snapshots.len();
    }

    pub fn undo(&mut self, preview: &mut MarkdownPreview) {
        if self.history.history_index > 0 {
            let (line, col) = self
                .history
                .cursor_before
                .get(self.history.history_index - 1)
                .copied()
                .unwrap_or((0, 0));

            self.history.history_index -= 1;
            let snapshot = self
                .history
                .snapshot(self.history.history_index)
                .to_string();

            self.content.replace_text(&snapshot);
            preview.update_content(&snapshot);

            self.is_dirty =
                self.history.history_index != 0 || !self.history.history_base.trim().is_empty();

            self.restore_cursor(line, col);
        }
    }

    pub fn redo(&mut self, preview: &mut MarkdownPreview) {
        if self.history.history_index < self.history.history_snapshots.len() {
            let (line, col) = self
                .history
                .cursor_after
                .get(self.history.history_index)
                .copied()
                .unwrap_or((0, 0));

            self.history.history_index += 1;
            let snapshot = self
                .history
                .snapshot(self.history.history_index)
                .to_string();

            self.content.replace_text(&snapshot);
            preview.update_content(&snapshot);

            self.restore_cursor(line, col);
        }
    }

    /// Moves the cursor to a [`SearchMatch`] and selects the matched text.
    pub fn navigate_to_match(&mut self, m: &SearchMatch) {
        self.content.move_to(m.into());
    }

    /// Returns true if it's a vault path with any modification or if it's a new file with any content
    pub fn needs_confirmation(&self) -> bool {
        self.content.text() != self.saved_content
    }

    pub fn handle_list_continuation(&mut self) {
        match crate::app::utils::markdown::get_list_continuation(&self.content) {
            Some(continuation) if continuation.is_empty() => {
                // empty list item, clear the prefix and break out
                self.content
                    .perform(text_editor::Action::Move(text_editor::Motion::Home));
                self.content
                    .perform(text_editor::Action::Select(text_editor::Motion::End));
                self.content
                    .perform(text_editor::Action::Edit(text_editor::Edit::Delete));
            }
            Some(continuation) => {
                self.content
                    .perform(text_editor::Action::Edit(text_editor::Edit::Enter));
                self.content
                    .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                        std::sync::Arc::new(continuation),
                    )));
            }
            None => {
                self.content
                    .perform(text_editor::Action::Edit(text_editor::Edit::Enter));
            }
        }
    }

    pub fn handle_list_indent(&mut self) {
        let cursor_line = self.content.cursor().position.line;
        let line = self
            .content
            .line(cursor_line)
            .map(|l| l.text)
            .unwrap_or_default();

        if crate::app::utils::markdown::is_list_line(&line) {
            self.content
                .perform(text_editor::Action::Move(text_editor::Motion::Home));
            self.content
                .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                    std::sync::Arc::new("  ".to_string()),
                )));
            self.content
                .perform(text_editor::Action::Move(text_editor::Motion::End));
        } else {
            self.content
                .perform(text_editor::Action::Edit(text_editor::Edit::Insert('\t')));
        }
    }

    fn restore_cursor(&mut self, line: usize, column: usize) {
        let line_count = self.content.line_count();
        let safe_line = line.min(line_count.saturating_sub(1));

        // clamp column to actual char count of that line
        let safe_col = self
            .content
            .line(safe_line)
            .map(|l| column.min(l.text.chars().count()))
            .unwrap_or(0);

        self.content.move_to(Cursor {
            position: Position {
                line: safe_line,
                column: safe_col,
            },
            selection: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{EditorScrollState, EditorSearchState, EditorState};
    use crate::app::core::{history::HistoryState, preview::MarkdownPreview};
    use std::collections::{HashMap, HashSet};
    use widgets::text_editor;

    const SOURCE_LF: &str = "+++\ntitle = \"A story about café ☕\" # keep this comment\ndate = 2026-11-07T09:30:00-08:00\ndraft = true\nunknown_field = { keep = [\"one\", \"two\"] }\n+++\n\nUnicode stays: naïve 東京 🪐.\n\n{{< note arg=\"a b\" >}}\n\n<div data-custom=\"yes\">raw HTML</div>\n\nA reference[^parents].\n\n[^parents]: First paragraph.\n\n    Second paragraph remains part of the footnote.";

    fn editor_with_saved_source(source: &str) -> EditorState {
        EditorState {
            path: Some("synthetic-post.md".into()),
            content: text_editor::Content::with_text(source),
            is_dirty: false,
            saved_content: source.to_owned(),
            history: HistoryState::new_with_content(source.to_owned()),
            scroll: EditorScrollState::default(),
            search: EditorSearchState::default(),
            ignore_next_external_change: false,
        }
    }

    fn preview() -> MarkdownPreview {
        MarkdownPreview {
            enabled: false,
            markstate: frostmark::MarkState::with_html_and_markdown(""),
            images: HashMap::new(),
            svgs: HashMap::new(),
            images_in_progress: HashSet::new(),
        }
    }

    #[test]
    fn widget_round_trips_source_and_line_endings_exactly() {
        let crlf = SOURCE_LF.replace('\n', "\r\n");
        let lf_with_final_newline = format!("{SOURCE_LF}\n");
        let crlf_with_final_newline = format!("{crlf}\r\n");
        let fixtures = [
            SOURCE_LF,
            lf_with_final_newline.as_str(),
            crlf.as_str(),
            crlf_with_final_newline.as_str(),
            "",
            "\n",
        ];

        for source in fixtures {
            let content: text_editor::Content = text_editor::Content::with_text(source);
            assert_eq!(
                content.text().as_bytes(),
                source.as_bytes(),
                "source: {source:?}"
            );
        }
    }

    #[test]
    fn needs_confirmation_tracks_exact_saved_source() {
        let mut editor = editor_with_saved_source(SOURCE_LF);
        assert!(!editor.needs_confirmation());

        editor.content.replace_text("edited source");
        assert!(editor.needs_confirmation());

        editor.content.replace_text(SOURCE_LF);
        assert!(!editor.needs_confirmation());
    }

    #[test]
    fn undo_returns_to_saved_source_baseline() {
        let mut editor = editor_with_saved_source(SOURCE_LF);
        editor.content.replace_text("edited source");
        let changed = editor.content.text();
        editor.push_history_text((0, 0), changed);
        assert!(editor.needs_confirmation());

        editor.undo(&mut preview());

        assert_eq!(editor.content.text().as_bytes(), SOURCE_LF.as_bytes());
        assert!(!editor.needs_confirmation());
    }
}
