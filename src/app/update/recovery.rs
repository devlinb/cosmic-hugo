// SPDX-License-Identifier: GPL-3.0

use crate::app::core::{
    recovery::{self, RecoveryRecord},
    utils::CedillaToast,
};
use crate::app::{AppModel, Message, State, dialogs::DialogPage};
use cosmic::prelude::*;
use std::sync::Arc;

impl AppModel {
    fn stop_preview_and_exit(&mut self) -> Task<cosmic::Action<Message>> {
        if self.preview_stopping {
            return Task::none();
        }
        self.preview_stopping = true;
        let manager = self.preview_server.clone();
        Task::perform(
            async move {
                manager.stop().await;
            },
            |()| cosmic::action::app(Message::PreviewStoppedForExit),
        )
    }

    pub fn recovery_loaded(
        &mut self,
        result: Result<Option<RecoveryRecord>, String>,
    ) -> Task<cosmic::Action<Message>> {
        match result {
            Ok(record) => {
                self.recovery_ready = true;
                self.recovery_last = record.clone();
                self.recovery_pending = record;
                if self.recovery_pending.is_some() {
                    self.dialog_pages.push_back(DialogPage::RecoverUnsaved);
                }
                Task::none()
            }
            Err(error) => {
                // Preserve unreadable recovery rather than overwriting it on the next tick.
                self.handle_add_toast(CedillaToast::new(error))
            }
        }
    }

    pub fn sync_recovery(&mut self) -> Task<cosmic::Action<Message>> {
        if !self.recovery_ready {
            if self.exit_requested {
                return self.stop_preview_and_exit();
            }
            return Task::none();
        }
        if self.recovery_busy {
            return Task::none();
        }
        if self.recovery_pending.is_some() {
            if self.exit_requested {
                return self.stop_preview_and_exit();
            }
            return Task::none();
        }
        let record = match &self.state {
            State::Ready { editor, .. } if editor.needs_confirmation() && !self.exit_requested => {
                Some(RecoveryRecord {
                    path: editor.path.clone(),
                    original: editor.saved_content.clone(),
                    edited: editor.content.text(),
                })
            }
            _ => None,
        };
        if record == self.recovery_last {
            if self.exit_requested {
                return self.stop_preview_and_exit();
            }
            return Task::none();
        }
        if record
            .as_ref()
            .is_some_and(|r| r.original.len() + r.edited.len() > 32 * 1024 * 1024)
        {
            return self.handle_add_toast(CedillaToast::new(
                "Recovery snapshot exceeds 32 MiB. Save this document explicitly.",
            ));
        }
        self.recovery_busy = true;
        let snapshot = record.clone();
        Task::perform(
            async move {
                let directory = recovery::recovery_directory();
                match record {
                    Some(record) => recovery::store(directory, record).await,
                    None => recovery::clear(directory).await,
                }
            },
            move |result| cosmic::action::app(Message::RecoveryWritten(snapshot.clone(), result)),
        )
    }

    pub fn recovery_written(
        &mut self,
        record: Option<RecoveryRecord>,
        result: Result<(), String>,
    ) -> Task<cosmic::Action<Message>> {
        self.recovery_busy = false;
        match result {
            Ok(()) => {
                self.recovery_last = record;
                self.sync_recovery()
            }
            Err(error) => {
                self.exit_requested = false;
                self.handle_add_toast(CedillaToast::new(error))
            }
        }
    }

    pub fn restore_recovery(&mut self) -> Task<cosmic::Action<Message>> {
        if let State::Ready { editor, .. } = &self.state {
            if editor.needs_confirmation() {
                return self.handle_add_toast(CedillaToast::new(
                    "Save the current document before restoring recovery.",
                ));
            }
        }
        let Some(record) = self.recovery_pending.take() else {
            return Task::none();
        };
        self.dialog_pages
            .retain(|page| !matches!(page, DialogPage::RecoverUnsaved));
        let task = if let Some(path) = record.path {
            self.handle_open_file(Ok((path, Arc::new(record.original.clone()))))
        } else {
            self.handle_new_file()
        };
        if let State::Ready { editor, .. } = &mut self.state {
            editor.saved_content = record.original;
            let position = editor.content.cursor().position;
            editor.content.replace_text(&record.edited);
            editor.push_history_text((position.line, position.column), record.edited);
            editor.is_dirty = editor.needs_confirmation();
        }
        task
    }
}
