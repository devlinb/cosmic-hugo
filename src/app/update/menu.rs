// SPDX-License-Identifier: GPL-3.0

use crate::app::app_menu::MenuAction;
use crate::app::context_page::ContextPage;
use crate::app::core::utils;
use crate::app::{AppModel, Message, State, dialogs};
use cosmic::prelude::*;

impl AppModel {
    pub fn handle_menu_action(&mut self, action: MenuAction) -> Task<cosmic::Action<Message>> {
        if self.hugo_root.is_some() && matches!(action, MenuAction::NewFile) {
            return self.handle_dialog_action(dialogs::DialogAction::OpenNewHugoPostDialog);
        }
        let State::Ready { .. } = &mut self.state else {
            return Task::none();
        };

        match action {
            MenuAction::OpenProject => self.select_hugo_project(),
            MenuAction::About => self.handle_toggle_context_page(ContextPage::About),
            MenuAction::Settings => self.handle_toggle_context_page(ContextPage::Settings),
            MenuAction::OpenFile => {
                self.load_generation = self.load_generation.wrapping_add(1);
                let generation = self.load_generation;
                Task::perform(
                    async move {
                        match utils::files::open_markdown_file_picker().await {
                            Some(path) => Some(utils::files::load_file(path.into()).await),
                            None => None,
                        }
                    },
                    move |res| match res {
                        Some(result) => cosmic::action::app(Message::OpenFile(generation, result)),
                        None => cosmic::action::none(),
                    },
                )
            }
            MenuAction::NewFile => self.handle_new_file(),
            MenuAction::SaveFile => self.handle_save_file(),
            MenuAction::Undo => self.handle_undo(),
            MenuAction::Redo => self.handle_redo(),
            MenuAction::Cut => self
                .handle_cut()
                .chain(widgets::text_editor::focus(crate::app::text_editor_id())),
            MenuAction::Copy => self
                .handle_copy()
                .chain(widgets::text_editor::focus(crate::app::text_editor_id())),
            MenuAction::Paste => self
                .handle_smart_paste()
                .chain(widgets::text_editor::focus(crate::app::text_editor_id())),
            MenuAction::SelectAll => self
                .handle_select_all()
                .chain(widgets::text_editor::focus(crate::app::text_editor_id())),
            MenuAction::PasteImage => self.handle_paste_image(),
            MenuAction::Search => self.handle_search(utils::search::SearchAction::ToggleSearch),
            MenuAction::CloseCurrentDialog => {
                if !self.dialog_pages.is_empty() {
                    self.handle_dialog_action(dialogs::DialogAction::DialogCancel)
                } else if matches!(
                    &self.state,
                    State::Ready { editor } if editor.search.show_search_box
                ) {
                    self.handle_search(utils::search::SearchAction::ToggleSearch)
                } else {
                    Task::none()
                }
            }
        }
    }
}
