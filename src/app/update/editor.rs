// SPDX-License-Identifier: GPL-3.0

use crate::app::core::editor::{EditorSearchState, EditorState};
use crate::app::core::utils::clipboard::{ClipboardContent, PasteMode};
use crate::app::core::utils::search::SearchAction;
use crate::app::core::utils::{self};
use crate::app::{AppModel, Message, State, editor_scrollable_id, search_input_id, text_editor_id};
use cosmic::iced::widget::scrollable::scroll_to;
use cosmic::prelude::*;
use widgets::text_editor;

impl AppModel {
    pub fn handle_edit(&mut self, action: text_editor::Action) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        let was_edit = action.is_edit();
        let moves_cursor = matches!(
            action,
            text_editor::Action::Move(_) | text_editor::Action::Select(_)
        );
        let cursor_before = editor.content.cursor().position;

        if let text_editor::Action::Edit(text_editor::Edit::Enter) = &action {
            editor.handle_list_continuation();
        } else if let text_editor::Action::Edit(text_editor::Edit::Insert('\t')) = &action {
            editor.handle_list_indent();
        } else {
            editor.content.perform(action);
        }

        if !was_edit {
            return if moves_cursor {
                ensure_cursor_visible()
            } else {
                Task::none()
            };
        }

        let text = editor.content.text();
        editor.is_dirty = true;
        editor.push_history_text((cursor_before.line, cursor_before.column), text);

        ensure_cursor_visible()
    }

    pub fn handle_apply_formatting(
        &mut self,
        action: utils::SelectionAction,
    ) -> Task<cosmic::Action<Message>> {
        self.apply_formatting_to_selection(action)
    }

    /// Ctrl+P / menu action: paste an image from the clipboard.
    pub fn handle_paste_image(&mut self) -> Task<cosmic::Action<Message>> {
        read_clipboard(PasteMode::ImageOnly)
    }

    /// Ctrl+V: pastes images as Markdown, falling back to plain text.
    pub fn handle_smart_paste(&mut self) -> Task<cosmic::Action<Message>> {
        read_clipboard(PasteMode::Smart)
    }

    pub fn handle_clipboard_data(
        &mut self,
        mode: PasteMode,
        content: Option<ClipboardContent>,
    ) -> Task<cosmic::Action<Message>> {
        match content {
            Some(content) => self.paste_clipboard_content(mode, content),
            // Nothing recognised was offered, or the backend can't read typed data (X11)
            None => cosmic::iced::clipboard::read()
                .map(move |text| cosmic::action::app(Message::ClipboardText(mode, text))),
        }
    }

    pub fn handle_clipboard_text(
        &mut self,
        mode: PasteMode,
        text: Option<String>,
    ) -> Task<cosmic::Action<Message>> {
        match text {
            Some(text) => self.paste_clipboard_content(mode, ClipboardContent::Text(text)),
            None => match mode {
                PasteMode::Smart => Task::none(),
                PasteMode::ImageOnly => self.no_image_in_clipboard_toast(),
            },
        }
    }

    fn paste_clipboard_content(
        &mut self,
        mode: PasteMode,
        content: ClipboardContent,
    ) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };

        let target_dir = match &editor.path {
            Some(path) => path
                .parent()
                .map(std::path::PathBuf::from)
                .or_else(|| self.hugo_root.clone())
                .unwrap_or_else(std::env::temp_dir),
            None => self.hugo_root.clone().unwrap_or_else(std::env::temp_dir),
        };

        let image_ref = match &content {
            ClipboardContent::Image { bytes, extension } => {
                utils::images::save_image_bytes(&target_dir, bytes, extension).map(Some)
            }
            ClipboardContent::Text(text) => {
                utils::images::copy_image_from_text_path(&target_dir, text)
            }
        };

        match (image_ref, content, mode) {
            (Ok(Some(file_name)), _, _) => self.insert_image_tag(&file_name),
            (Ok(None), ClipboardContent::Text(text), PasteMode::Smart) => {
                self.insert_pasted_text(text)
            }
            (Err(err), ClipboardContent::Text(text), PasteMode::Smart) => {
                eprintln!("Failed to paste image: {err}");
                self.insert_pasted_text(text)
            }
            (Err(err), _, PasteMode::Smart) => {
                eprintln!("Failed to paste image: {err}");
                Task::none()
            }
            (Err(err), _, PasteMode::ImageOnly) => {
                eprintln!("Failed to paste image: {err}");
                self.no_image_in_clipboard_toast()
            }
            (Ok(None), _, _) => self.no_image_in_clipboard_toast(),
        }
    }

    fn insert_image_tag(&mut self, file_name: &str) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        let cursor_before = editor.content.cursor().position;
        let selection = editor.content.selection().unwrap_or_default();
        let alt = if selection.is_empty() { "" } else { &selection };
        let image_tag = format!("![{alt}]({file_name})");

        editor
            .content
            .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                std::sync::Arc::new(image_tag),
            )));

        editor.is_dirty = true;
        editor.push_history((cursor_before.line, cursor_before.column));

        ensure_cursor_visible()
    }

    fn insert_pasted_text(&mut self, text: String) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        let cursor_before = editor.content.cursor().position;
        editor
            .content
            .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                std::sync::Arc::new(text),
            )));

        editor.is_dirty = true;
        editor.push_history((cursor_before.line, cursor_before.column));

        ensure_cursor_visible()
    }

    fn no_image_in_clipboard_toast(&mut self) -> Task<cosmic::Action<Message>> {
        self.handle_add_toast(utils::CedillaToast::new(crate::fl!("no-image-clipboard")))
    }

    pub fn handle_ensure_cursor_visible(&mut self) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        scroll_to_cursor(editor)
    }

    pub fn handle_scroll_changed(
        &mut self,
        id: cosmic::widget::Id,
        viewport: cosmic::iced::widget::scrollable::Viewport,
    ) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };
        if id == editor_scrollable_id() {
            editor.scroll.last_editor_viewport = Some(viewport);
            editor.scroll.expected_editor_y = None;
        }
        Task::none()
    }

    pub fn handle_undo(&mut self) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        editor.undo();
        ensure_cursor_visible()
    }

    pub fn handle_redo(&mut self) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        editor.redo();
        ensure_cursor_visible()
    }

    pub fn handle_copy(&mut self) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };

        let Some(selection) = editor.content.selection() else {
            return Task::none();
        };
        if selection.is_empty() {
            return Task::none();
        }

        cosmic::iced::clipboard::write(selection)
    }

    pub fn handle_cut(&mut self) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };

        let Some(selection) = editor.content.selection() else {
            return Task::none();
        };
        if selection.is_empty() {
            return Task::none();
        }

        let write_task = cosmic::iced::clipboard::write(selection);
        let edit_task = self.handle_edit(text_editor::Action::Edit(text_editor::Edit::Delete));
        Task::batch([write_task, edit_task])
    }

    pub fn handle_select_all(&mut self) -> Task<cosmic::Action<Message>> {
        self.handle_edit(text_editor::Action::SelectAll)
    }

    pub fn handle_search(&mut self, action: SearchAction) -> Task<cosmic::Action<Message>> {
        let State::Ready { editor, .. } = &mut self.state else {
            return Task::none();
        };

        match action {
            SearchAction::ToggleSearch => {
                editor.search.show_search_box = !editor.search.show_search_box;
                // clear state when closing
                if !editor.search.show_search_box {
                    editor.search = EditorSearchState::default();
                    widgets::text_editor::focus(text_editor_id()).chain(ensure_cursor_visible())
                } else {
                    cosmic::widget::text_input::focus(search_input_id())
                }
            }

            SearchAction::UpdateSearchValue(new_value) => {
                editor.search.search_value = new_value;
                editor.search.compute_matches(&editor.content.text());

                if let Some(idx) = editor.search.current_match_index {
                    editor.navigate_to_match(&editor.search.matches[idx].clone());
                    ensure_cursor_visible()
                } else {
                    Task::none()
                }
            }

            SearchAction::ToggleRegex => {
                editor.search.use_regex = !editor.search.use_regex;
                editor.search.compute_matches(&editor.content.text());

                if let Some(idx) = editor.search.current_match_index {
                    editor.navigate_to_match(&editor.search.matches[idx].clone());
                    ensure_cursor_visible()
                } else {
                    Task::none()
                }
            }

            SearchAction::NextResult => {
                if let Some(m) = editor.search.next_match().cloned() {
                    editor.navigate_to_match(&m);
                    ensure_cursor_visible()
                } else {
                    Task::none()
                }
            }

            SearchAction::PrevResult => {
                if let Some(m) = editor.search.prev_match().cloned() {
                    editor.navigate_to_match(&m);
                    ensure_cursor_visible()
                } else {
                    Task::none()
                }
            }

            SearchAction::FocusSearchField => cosmic::widget::text_input::focus(search_input_id()),
        }
    }
}

/// Scrolls the editor so the cursor stays visible, once the current changes are laid out.
///
/// The editor only lays out (shapes) its text during the widget layout pass, so right after an
/// edit (and especially after undo/redo, which replace the whole text) the caret position isn't
/// known yet. Sending a message defers the work until after the next layout.
fn ensure_cursor_visible() -> Task<cosmic::Action<Message>> {
    Task::done(cosmic::action::app(Message::EnsureCursorVisible))
}

/// Scrolls the editor so the cursor stays visible.
fn scroll_to_cursor(editor: &mut EditorState) -> Task<cosmic::Action<Message>> {
    let Some(editor_vp) = editor.scroll.last_editor_viewport else {
        return Task::none();
    };

    let viewport_height = editor_vp.bounds().height;
    let scroll_y = editor_vp.absolute_offset().y;

    // real caret position, so wrapped lines are accounted for
    let cursor_top = editor.content.cursor_y();

    // approximate line height (only used for the cursor height and the margin around it)
    let total_lines = editor.content.line_count().max(1);
    let line_height = (editor_vp.content_bounds().height / total_lines as f32).max(1.0);
    let cursor_bottom = cursor_top + line_height;

    // keep a few lines of margin, but never so much that both conditions can be true at once
    let padding = (line_height * 3.0).min(((viewport_height - line_height) / 2.0).max(0.0));

    let new_editor_y = if cursor_top < scroll_y + padding {
        cursor_top - padding
    } else if cursor_bottom > scroll_y + viewport_height - padding {
        cursor_bottom + padding - viewport_height
    } else {
        return Task::none();
    }
    .max(0.0);

    if (new_editor_y - scroll_y).abs() < 0.5 {
        return Task::none();
    }

    editor.scroll.expected_editor_y = Some(new_editor_y);
    scroll_to(editor_scrollable_id(), utils::scroll::abs(new_editor_y)).map(cosmic::action::app)
}

/// Reads the clipboard through the window's own clipboard.
fn read_clipboard(mode: PasteMode) -> Task<cosmic::Action<Message>> {
    cosmic::iced::clipboard::read_data::<ClipboardContent>()
        .map(move |content| cosmic::action::app(Message::ClipboardData(mode, content)))
}
