// SPDX-License-Identifier: GPL-3.0

use crate::app::core::editor::{EditorScrollState, EditorSearchState, EditorState};
use crate::app::core::history::HistoryState;
use crate::app::core::utils::files::canonical;
use crate::app::core::utils::{self, CedillaToast};
use crate::app::{AppModel, DiscardChangesAction, Message, State, editor_scrollable_id};
use crate::config::BoolState;
use cosmic::iced::widget::scrollable::scroll_to;
use cosmic::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use widgets::text_editor;

impl AppModel {
    pub fn open_file_task(&mut self, path: PathBuf) -> Task<cosmic::Action<Message>> {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        Task::perform(utils::files::load_file(path), move |result| {
            cosmic::action::app(Message::OpenFile(generation, result))
        })
    }

    pub fn handle_startup(
        &mut self,
        open_with_file: Option<PathBuf>,
    ) -> Task<cosmic::Action<Message>> {
        // Older versions remembered the article but accidentally skipped writing its project.
        let remembered_project = self.config.hugo_project.clone().or_else(|| {
            if open_with_file.is_none() && self.config.open_last_file == BoolState::Yes {
                let file = self.config.last_open_file.as_ref()?;
                file.parent()?
                    .ancestors()
                    .find(|root| {
                        root.join("hugo.toml").is_file() && root.join("content/posts").is_dir()
                    })
                    .map(PathBuf::from)
            } else {
                None
            }
        });
        // Restore the project before loading a file, so its editor starts without preview.
        if let Some(root) = remembered_project {
            let explicit_outside = open_with_file
                .as_ref()
                .is_some_and(|path| !canonical(path).starts_with(canonical(&root)));
            if !explicit_outside
                && root.join("hugo.toml").is_file()
                && root.join("content/posts").is_dir()
            {
                let selected_file = open_with_file.clone().or_else(|| {
                    if self.config.open_last_file == BoolState::Yes {
                        self.config.last_open_file.clone()
                    } else {
                        None
                    }
                });
                let activate = self.activate_hugo_project(root.clone());
                if self.hugo_root.is_some() {
                    if let Some(path) = selected_file.filter(|path| {
                        path.is_file() && canonical(path).starts_with(canonical(&root))
                    }) {
                        return Task::batch([activate, self.open_file_task(path)]);
                    }
                    return activate;
                }
            }
        }
        let path = open_with_file.or_else(|| match self.config.open_last_file {
            BoolState::Yes => self.config.last_open_file.clone(),
            BoolState::No => None,
        });

        if let Some(p) = path
            && p.exists()
        {
            return self.open_file_task(p);
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        self.document_generation = self.document_generation.wrapping_add(1);
        self.state = State::Ready {
            editor: EditorState {
                path: None,
                content: text_editor::Content::new(),
                is_dirty: false,
                saved_content: String::new(),
                history: HistoryState::default(),
                scroll: EditorScrollState::default(),
                search: EditorSearchState::default(),
            },
        };
        Task::none()
    }

    pub fn handle_new_file(&mut self) -> Task<cosmic::Action<Message>> {
        if let State::Ready { editor, .. } = &self.state {
            if editor.needs_confirmation() {
                return self.handle_dialog_action(
                    crate::app::dialogs::DialogAction::OpenConfirmCloseFileDialog(
                        DiscardChangesAction::NewFile,
                    ),
                );
            }
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        self.document_generation = self.document_generation.wrapping_add(1);
        self.state = State::Ready {
            editor: EditorState {
                path: None,
                content: text_editor::Content::new(),
                is_dirty: false,
                saved_content: String::new(),
                history: HistoryState::default(),
                scroll: EditorScrollState {
                    expected_editor_y: Some(0.0),
                    ..EditorScrollState::default()
                },
                search: EditorSearchState::default(),
            },
        };

        scroll_to(editor_scrollable_id(), crate::app::utils::scroll::abs(0.0))
            .map(cosmic::action::app)
    }

    pub fn handle_save_file(&mut self) -> Task<cosmic::Action<Message>> {
        if self.save_in_flight {
            return Task::none();
        }
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };
        if !editor.needs_confirmation() && !self.force_save {
            if let Some(action) = self.pending_after_save.take() {
                return self.handle_discard_changes(action);
            }
            return Task::none();
        }
        let content = editor.content.text();
        let expected = editor.saved_content.clone();
        let force = self.force_save;
        self.force_save = false;
        let snapshot = content.clone();
        let generation = self.document_generation;
        let path = editor.path.clone();
        let start_dir = self
            .hugo_root
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.save_in_flight = true;
        self.saving_content = Some(snapshot.clone());
        Task::perform(
            async move {
                match path {
                    Some(path) => {
                        if !force {
                            match tokio::fs::read_to_string(&path).await {
                                Ok(disk) if disk == expected => {}
                                _ => {
                                    return Some(Err(anywho::anywho!(
                                        "File changed externally; reload it or explicitly keep your version."
                                    )));
                                }
                            }
                        }
                        Some(utils::files::save_file(path, content).await)
                    }
                    None => match utils::files::open_markdown_file_saver(start_dir).await {
                        Some(path) => Some(utils::files::save_file(path.into(), content).await),
                        None => None,
                    },
                }
            },
            move |res| cosmic::action::app(Message::FileSaved(generation, snapshot.clone(), res)),
        )
    }

    pub fn handle_open_file(
        &mut self,
        result: Result<(PathBuf, Arc<String>), anywho::Error>,
    ) -> Task<cosmic::Action<Message>> {
        match result {
            Ok((path, content)) => {
                let path = canonical(&path);
                let pending = self.pending_open.take();
                if let State::Ready { editor, .. } = &self.state {
                    let discard_approved =
                        pending
                            .as_ref()
                            .is_some_and(|(generation, snapshot, approved_path)| {
                                *generation == self.document_generation
                                    && *snapshot == editor.content.text()
                                    && *approved_path == path
                            });
                    if editor.needs_confirmation() && !discard_approved {
                        return self.handle_dialog_action(
                            crate::app::dialogs::DialogAction::OpenConfirmCloseFileDialog(
                                DiscardChangesAction::OpenFile(path),
                            ),
                        );
                    }
                }

                self.document_generation = self.document_generation.wrapping_add(1);
                self.state = State::Ready {
                    editor: EditorState {
                        path: Some(path),
                        content: text_editor::Content::with_text(content.as_ref()),
                        is_dirty: false,
                        saved_content: content.to_string(),
                        history: HistoryState::new_with_content(content.to_string()),
                        scroll: EditorScrollState {
                            expected_editor_y: Some(0.0),
                            ..EditorScrollState::default()
                        },
                        search: EditorSearchState::default(),
                    },
                };

                scroll_to(editor_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                    .map(cosmic::action::app)
            }
            Err(e) => {
                self.pending_open = None;
                self.handle_add_toast(CedillaToast::new(e))
            }
        }
    }

    pub fn handle_file_saved(
        &mut self,
        generation: u64,
        saved_content: String,
        result: Option<Result<PathBuf, anywho::Error>>,
    ) -> Task<cosmic::Action<Message>> {
        self.save_in_flight = false;
        self.saving_content = None;
        if generation != self.document_generation {
            self.pending_after_save = None;
            return Task::none();
        }
        match result {
            Some(Ok(path)) => {
                if let State::Ready { editor, .. } = &mut self.state {
                    editor.path = Some(path);
                    editor.saved_content = saved_content;
                    editor.is_dirty = editor.needs_confirmation();
                    if editor.is_dirty {
                        self.pending_after_save = None;
                        return self.handle_add_toast(CedillaToast::new(
                            "Saved snapshot; newer edits are still unsaved.",
                        ));
                    }
                }
                if let Some(action) = self.pending_after_save.take() {
                    return self.handle_discard_changes(action);
                }
                let toast = self.handle_add_toast(CedillaToast::new("File saved"));
                if self.hugo_root.is_some() && !self.hugo_busy {
                    Task::batch([toast, self.refresh_hugo_posts()])
                } else if self.hugo_root.is_some() {
                    Task::batch([toast, self.refresh_unpublished_status()])
                } else {
                    toast
                }
            }
            Some(Err(error)) => {
                self.pending_after_save = None;
                if error.to_string().contains("changed externally") {
                    if let State::Ready { editor, .. } = &self.state {
                        if let Some(path) = editor.path.clone() {
                            self.dialog_pages.push_back(
                                crate::app::dialogs::DialogPage::ExternalFileModified(path),
                            );
                        }
                    }
                }
                self.handle_add_toast(CedillaToast::new(error))
            }
            None => {
                self.pending_after_save = None;
                Task::none()
            }
        }
    }

    fn revert_discarded_edits(&mut self) {
        if let State::Ready { editor, .. } = &mut self.state {
            editor.content = text_editor::Content::with_text(&editor.saved_content);
            editor.history = HistoryState::new_with_content(editor.saved_content.clone());
            editor.is_dirty = false;
        }
    }

    pub fn handle_discard_changes(
        &mut self,
        action: DiscardChangesAction,
    ) -> Task<cosmic::Action<Message>> {
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }
        match action {
            DiscardChangesAction::OpenProject(path) => self.activate_hugo_project(path),
            DiscardChangesAction::BuildSite => {
                self.revert_discarded_edits();
                self.start_hugo_build()
            }
            DiscardChangesAction::PublishSite => {
                self.revert_discarded_edits();
                self.start_publish_flow()
            }
            DiscardChangesAction::CreatePost(slug) => {
                self.revert_discarded_edits();
                self.create_hugo_post(slug)
            }
            DiscardChangesAction::NewFile => {
                if let State::Ready { editor, .. } = &mut self.state {
                    editor.saved_content = editor.content.text();
                }
                self.handle_new_file()
            }
            DiscardChangesAction::CloseApp => {
                self.exit_requested = true;
                self.sync_recovery()
            }
            DiscardChangesAction::OpenFile(path) => {
                if let State::Ready { editor, .. } = &self.state {
                    self.pending_open = Some((
                        self.document_generation,
                        editor.content.text(),
                        canonical(&path),
                    ));
                }
                self.open_file_task(path)
            }
        }
    }

    pub fn handle_external_file_changed(&mut self, path: PathBuf) -> Task<cosmic::Action<Message>> {
        let generation = self.document_generation;
        Task::perform(
            async move {
                let result = tokio::fs::read_to_string(&path)
                    .await
                    .map_err(|error| error.to_string());
                (path, result)
            },
            move |(path, result)| {
                cosmic::action::app(Message::ExternalFileRead(generation, path, result))
            },
        )
    }

    pub fn external_file_read(
        &mut self,
        generation: u64,
        path: PathBuf,
        result: Result<String, String>,
    ) -> Task<cosmic::Action<Message>> {
        if generation != self.document_generation {
            return Task::none();
        }
        let State::Ready { editor, .. } = &self.state else {
            return Task::none();
        };
        if editor.path.as_ref() != Some(&path) {
            return Task::none();
        }
        if let Ok(disk) = &result {
            if disk == &editor.saved_content || self.saving_content.as_ref() == Some(disk) {
                return Task::none();
            }
        }
        if !self.dialog_pages.iter().any(|page| {
            matches!(
                page,
                crate::app::dialogs::DialogPage::ExternalFileModified(_)
            )
        }) {
            self.dialog_pages
                .push_back(crate::app::dialogs::DialogPage::ExternalFileModified(path));
        }
        Task::none()
    }
}
