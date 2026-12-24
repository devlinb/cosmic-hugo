// SPDX-License-Identifier: GPL-3.0

use crate::app::core::utils::CedillaToast;
use crate::app::{AppModel, DiscardChangesAction, Message, State, dialogs};
use crate::config::ShowState;
use cosmic::prelude::*;
use std::path::Path;

impl AppModel {
    /// Opens the given path in the default file explorer (or default app if target is not a directory)
    pub fn handle_open_in_file_explorer(&self, path: &Path) -> Task<cosmic::Action<Message>> {
        match open::that(path) {
            Ok(()) => Task::none(),
            Err(err) => {
                eprintln!("failed to open {path:?}: {err}");
                Task::none()
            }
        }
    }

    pub fn handle_app_close_requested(&mut self) -> Task<cosmic::Action<Message>> {
        if self.save_in_flight || self.hugo_busy {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish before closing.",
            ));
        }
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };

        if let Some(handler) = &self.config_handler {
            let current_nav_state = match self.core.nav_bar_active() {
                true => ShowState::Show,
                false => ShowState::Hide,
            };

            if let Err(err) = self
                .config
                .set_last_navbar_showstate(handler, current_nav_state)
            {
                eprintln!("{err}");
            }

            if let Err(err) = self.config.set_last_open_file(handler, editor.path.clone()) {
                eprintln!("{err}");
            }
        }

        if editor.is_dirty && editor.needs_confirmation() {
            self.handle_dialog_action(dialogs::DialogAction::OpenConfirmCloseFileDialog(
                DiscardChangesAction::CloseApp,
            ))
        } else {
            self.exit_requested = true;
            self.sync_recovery()
        }
    }
}
