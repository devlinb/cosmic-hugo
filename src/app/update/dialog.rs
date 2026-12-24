// SPDX-License-Identifier: GPL-3.0

use crate::app::dialogs;
use crate::app::{AppModel, Message, State};
use cosmic::prelude::*;

impl AppModel {
    pub fn handle_dialog_action(
        &mut self,
        action: dialogs::DialogAction,
    ) -> Task<cosmic::Action<Message>> {
        let State::Ready { .. } = &mut self.state else {
            return Task::none();
        };

        action.execute(&mut self.dialog_pages, &self.dialog_state)
    }
}
