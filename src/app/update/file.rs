// SPDX-License-Identifier: GPL-3.0

use crate::app::core::editor::{EditorScrollState, EditorSearchState, EditorState};
use crate::app::core::history::HistoryState;
use crate::app::core::preview::MarkdownPreview;
use crate::app::core::project::canonical;
use crate::app::core::utils::{self, CedillaToast};
use crate::app::{
    AppModel, Message, PreviewState, State, editor_scrollable_id, preview_scrollable_id,
};
use crate::app::{DiscardChangesAction, create_default_panes};
use crate::config::{BoolState, ShowState};
use cosmic::iced::widget::scrollable::scroll_to;
use cosmic::prelude::*;
use frostmark::MarkState;
use std::collections::{HashMap, HashSet};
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
        let panes = create_default_panes();

        let preview_state = match self.config.last_preview_showstate {
            ShowState::Show => PreviewState::Shown,
            ShowState::Hide => PreviewState::Hidden,
        };

        let path = open_with_file.or_else(|| match self.config.open_last_file {
            BoolState::Yes => self.config.last_open_file.clone(),
            BoolState::No => None,
        });

        if let Some(p) = path
            && p.exists()
        {
            // store parent directory of selected file
            self.selected_nav_path = p.parent().map(|p| p.to_path_buf());

            return self.open_file_task(p).chain(Task::done(cosmic::action::app(
                Message::SetPreviewState(preview_state),
            )));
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
                ignore_next_external_change: false,
            },
            preview: MarkdownPreview {
                enabled: self.hugo_root.is_none(),
                markstate: MarkState::with_html_and_markdown(""),
                images: HashMap::new(),
                svgs: HashMap::new(),
                images_in_progress: HashSet::new(),
            },
            panes,
            preview_state,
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
        let panes = get_previous_pane_state(self);
        let preview_state = get_previous_preview_state(self);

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
                    // the scroll-to-top resets we're about to fire
                    expected_editor_y: Some(0.0),
                    expected_preview_y: Some(0.0),
                    ..EditorScrollState::default()
                },
                search: EditorSearchState::default(),
                ignore_next_external_change: false,
            },
            preview: MarkdownPreview {
                enabled: self.hugo_root.is_none(),
                markstate: MarkState::with_html_and_markdown(""),
                images: HashMap::new(),
                svgs: HashMap::new(),
                images_in_progress: HashSet::new(),
            },
            panes,
            preview_state,
        };

        // nothing is open anymore, clear the navbar highlight
        self.sync_nav_selection();

        Task::batch([
            scroll_to(editor_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                .map(cosmic::action::app),
            scroll_to(preview_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                .map(cosmic::action::app),
        ])
    }

    pub fn handle_new_vault_file(&mut self, file_name: String) -> Task<cosmic::Action<Message>> {
        let dir = self.selected_directory();

        // find a name that doesn't already exist
        let file_path = {
            let base = dir.join(format!("{}.md", file_name));
            if !base.exists() {
                base
            } else {
                let mut i = 1;
                loop {
                    let candidate = dir.join(format!("{}-{}.md", file_name, i));
                    if !candidate.exists() {
                        break candidate;
                    }
                    i += 1;
                }
            }
        };

        // create the file on disk
        if let Err(e) = std::fs::write(&file_path, "") {
            return self.handle_add_toast(CedillaToast::new(e));
        }

        let panes = get_previous_pane_state(self);
        let preview_state = get_previous_preview_state(self);

        self.document_generation = self.document_generation.wrapping_add(1);
        self.state = State::Ready {
            editor: EditorState {
                path: Some(file_path.clone()),
                content: text_editor::Content::new(),
                is_dirty: false,
                saved_content: String::new(),
                history: HistoryState::default(),
                scroll: EditorScrollState {
                    // the scroll-to-top resets we're about to fire
                    expected_editor_y: Some(0.0),
                    expected_preview_y: Some(0.0),
                    ..EditorScrollState::default()
                },
                search: EditorSearchState::default(),
                ignore_next_external_change: false,
            },
            preview: MarkdownPreview {
                enabled: self.hugo_root.is_none(),
                markstate: MarkState::with_html_and_markdown(""),
                images: HashMap::new(),
                svgs: HashMap::new(),
                images_in_progress: HashSet::new(),
            },
            panes,
            preview_state,
        };

        // show the new file in the navbar and highlight it
        self.reveal_in_nav(&file_path);
        self.rebuild_nav();

        Task::batch([
            scroll_to(editor_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                .map(cosmic::action::app),
            scroll_to(preview_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                .map(cosmic::action::app),
        ])
    }

    pub fn handle_new_vault_folder(
        &mut self,
        folder_name: String,
    ) -> Task<cosmic::Action<Message>> {
        let dir = self.selected_directory();

        let folder_path = {
            let base = dir.join(&folder_name);
            if !base.exists() {
                base
            } else {
                let mut i = 1;
                loop {
                    let candidate = dir.join(format!("{}-{}", folder_name, i));
                    if !candidate.exists() {
                        break candidate;
                    }
                    i += 1;
                }
            }
        };

        // create the folder on disk
        if let Err(e) = std::fs::create_dir(&folder_path) {
            return self.handle_add_toast(CedillaToast::new(e));
        }

        // show the new folder in the navbar
        self.reveal_in_nav(&folder_path);
        self.rebuild_nav();

        Task::none()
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
        let vault_path = self.config.vault_path.clone();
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
                    None => match utils::files::open_markdown_file_saver(vault_path).await {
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

                // store parent directory of selected file in nav_path only if path is inside vault
                let vault_path = canonical(&self.config.vault_path());
                if path.starts_with(&vault_path) {
                    self.selected_nav_path = path.parent().map(|p| p.to_path_buf());
                }

                // expand the folders down to the file (no-op outside the vault)
                self.reveal_in_nav(&path);

                let panes = get_previous_pane_state(self);
                let preview_state = get_previous_preview_state(self);

                let markstate = MarkState::with_html_and_markdown(if self.hugo_root.is_some() {
                    ""
                } else {
                    content.as_ref()
                });
                let images_in_progress = HashSet::new();

                self.document_generation = self.document_generation.wrapping_add(1);
                self.state = State::Ready {
                    editor: EditorState {
                        path: Some(path),
                        content: text_editor::Content::with_text(content.as_ref()),
                        is_dirty: false,
                        saved_content: content.to_string(),
                        history: HistoryState::new_with_content(content.to_string()),
                        scroll: EditorScrollState {
                            // the scroll-to-top resets we're about to fire
                            expected_editor_y: Some(0.0),
                            expected_preview_y: Some(0.0),
                            ..EditorScrollState::default()
                        },
                        search: EditorSearchState::default(),
                        ignore_next_external_change: false,
                    },
                    preview: MarkdownPreview {
                        enabled: self.hugo_root.is_none(),
                        markstate,
                        images: HashMap::new(),
                        svgs: HashMap::new(),
                        images_in_progress,
                    },
                    panes,
                    preview_state,
                };

                let reset_editor =
                    scroll_to(editor_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                        .map(cosmic::action::app);

                let reset_preview =
                    scroll_to(preview_scrollable_id(), crate::app::utils::scroll::abs(0.0))
                        .map(cosmic::action::app);

                // highlight the opened file
                self.rebuild_nav();

                if let State::Ready {
                    editor, preview, ..
                } = &mut self.state
                {
                    return utils::images::download_images(
                        &mut preview.markstate,
                        &mut preview.images_in_progress,
                        &editor.path,
                    )
                    .chain(reset_editor)
                    .chain(reset_preview);
                }

                Task::none()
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
                self.rebuild_nav();
                if let Some(action) = self.pending_after_save.take() {
                    return self.handle_discard_changes(action);
                }
                let toast = self.handle_add_toast(CedillaToast::new("File saved"));
                if self.hugo_root.is_some() && !self.hugo_busy {
                    Task::batch([toast, self.refresh_hugo_posts()])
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

/// Returns the previous state of the panes if available, default if not
fn get_previous_pane_state(
    app_model: &AppModel,
) -> cosmic::widget::pane_grid::State<crate::app::PaneContent> {
    let State::Ready { panes, .. } = &app_model.state else {
        return create_default_panes();
    };

    panes.clone()
}

/// Returns the previous state of the preview if available, default if not
fn get_previous_preview_state(app_model: &AppModel) -> PreviewState {
    let State::Ready { preview_state, .. } = &app_model.state else {
        return PreviewState::Shown;
    };

    preview_state.clone()
}
