// SPDX-License-Identifier: GPL-3.0

use std::{collections::VecDeque, path::PathBuf};

use cosmic::{Element, Task, theme, widget};

use crate::{
    app::{
        ContextPage, DiscardChangesAction, Message,
        core::publish::{PUBLISH_CONFIG_FILE, PublishMode},
        update::publish::{PublishConfirmState, PublishSetupState},
    },
    fl,
};

/// Represents a [`DialogPage`] of the application
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DialogPage {
    RecoverUnsaved,
    /// Dialog for when closing a file with pending changes
    ConfirmCloseFile(DiscardChangesAction),
    /// Open file was modified externally
    ExternalFileModified(PathBuf),
    /// Modal dialog for creating a new Hugo post
    NewHugoPost {
        slug: String,
        error: Option<String>,
    },
    /// Guided first-time publish setup when a Git repo / deploy config / script is detected
    SetupPublish(PublishSetupState),
    /// Preflight confirmation dialog before running Publish
    ConfirmPublish(PublishConfirmState),
}

impl DialogPage {
    /// View of the [`DialogPage`]
    pub fn display(&self, dialog_state: &DialogState) -> Option<Element<'_, Message>> {
        let spacing = theme::active().cosmic().spacing;

        let dialog = match &self {
            DialogPage::RecoverUnsaved => widget::dialog()
                .title("Recover unsaved writing?")
                .primary_action(widget::button::suggested("Restore to editor").on_press(Message::RestoreRecovery))
                .secondary_action(widget::button::destructive("Discard recovery").on_press(Message::DiscardRecovery))
                .control(widget::text("An unsaved document was found. Restoring opens it in the editor; it does not overwrite the file on disk.")),
            DialogPage::ConfirmCloseFile(action) => widget::dialog()
                .title(fl!("save-changes-closing"))
                .primary_action(
                    widget::button::suggested(fl!("save-file"))
                        .on_press(Message::DialogAction(DialogAction::DialogComplete)),
                )
                .secondary_action(
                    widget::button::destructive(fl!("discard-changes")).on_press(
                        Message::DialogAction(DialogAction::DiscardChanges(action.clone())),
                    ),
                )
                .tertiary_action(
                    widget::button::text(fl!("cancel"))
                        .on_press(Message::DialogAction(DialogAction::DialogCancel)),
                )
                .control(
                    widget::column::with_children(vec![
                        widget::text::body(fl!("save-warning")).into(),
                    ])
                    .spacing(spacing.space_xxs),
                ),
            DialogPage::ExternalFileModified(path) => {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("this file");

                widget::dialog()
                    .title(fl!("file-changed-externally"))
                    .primary_action(
                        widget::button::suggested(fl!("reload"))
                            .on_press(Message::DialogAction(DialogAction::DialogComplete)),
                    )
                    .secondary_action(
                        widget::button::standard(fl!("keep-my-version"))
                            .on_press(Message::DialogAction(DialogAction::KeepMyFile)),
                    )
                    .control(
                        widget::column::with_children(vec![
                            widget::text::body(format!("\"{file_name}\" {}", fl!("modified-text")))
                                .into(),
                        ])
                        .spacing(spacing.space_xxs),
                    )
            }
            DialogPage::NewHugoPost { slug, error } => {
                let mut controls: Vec<Element<Message>> = vec![
                    widget::text::caption("Creates content/posts/<slug>/index.md via Hugo.")
                        .into(),
                    widget::text_input("my-new-post", slug.as_str())
                        .id(dialog_state.dialog_text_input.clone())
                        .on_input(|next_slug| {
                            Message::DialogAction(DialogAction::DialogUpdate(
                                DialogPage::NewHugoPost {
                                    slug: next_slug,
                                    error: None,
                                },
                            ))
                        })
                        .on_submit(|_| Message::DialogAction(DialogAction::DialogComplete))
                        .into(),
                ];
                if let Some(err) = error {
                    controls.push(widget::text::caption(err.as_str()).into());
                }
                widget::dialog()
                    .title("New Post")
                    .primary_action(
                        widget::button::suggested("Create")
                            .on_press(Message::DialogAction(DialogAction::DialogComplete)),
                    )
                    .secondary_action(
                        widget::button::standard(fl!("cancel"))
                            .on_press(Message::DialogAction(DialogAction::DialogCancel)),
                    )
                    .control(widget::column::with_children(controls).spacing(spacing.space_xxs))
            }
            DialogPage::SetupPublish(setup) => {
                let mut controls: Vec<Element<Message>> = Vec::new();
                let intro = match setup.config.mode {
                    PublishMode::Git => {
                        if setup.detection.has_ci_build {
                            "This Hugo project is a Git repository with CI build files detected. Configure Publish to commit and push source changes?"
                        } else {
                            "This Hugo project is a Git repository. Configure Publish to commit and push your changes?"
                        }
                    }
                    PublishMode::HugoDeploy => {
                        "A [deployment] section was found in hugo.toml. Configure Publish to build and run `hugo deploy`?"
                    }
                    PublishMode::CustomCommand => {
                        "A publish script was detected in this project. Configure Publish to run it?"
                    }
                    PublishMode::None => "Configure how Publish should deploy this Hugo site.",
                };
                controls.push(widget::text::body(intro).into());
                controls.push(
                    widget::text::caption(format!(
                        "Settings are saved to {PUBLISH_CONFIG_FILE} in the project root (commit it to share, or add it to .gitignore)."
                    ))
                    .into(),
                );

                if setup.config.mode == PublishMode::Git {
                    let setup_clone = setup.clone();
                    controls.push(
                        widget::checkbox(setup.config.git_push_built_files)
                            .label("Build site and push generated files (public/)")
                            .on_toggle(move |checked| {
                            let mut next = setup_clone.clone();
                            next.config.git_push_built_files = checked;
                            next.config.run_hugo_build = checked;
                            Message::DialogAction(DialogAction::DialogUpdate(
                                DialogPage::SetupPublish(next),
                            ))
                        })
                        .into(),
                    );
                } else if setup.config.mode == PublishMode::CustomCommand {
                    controls.push(
                        widget::text::caption(format!("Command: {}", setup.config.command)).into(),
                    );
                }

                widget::dialog()
                    .title("Set up Publish workflow")
                    .primary_action(
                        widget::button::suggested("Configure & Publish")
                            .on_press(Message::DialogAction(DialogAction::DialogComplete)),
                    )
                    .secondary_action(
                        widget::button::standard("Open Settings")
                            .on_press(Message::DialogAction(DialogAction::OpenPublishSettings)),
                    )
                    .tertiary_action(
                        widget::button::text(fl!("cancel"))
                            .on_press(Message::DialogAction(DialogAction::DialogCancel)),
                    )
                    .control(
                        widget::column::with_children(controls).spacing(spacing.space_xs),
                    )
            }
            DialogPage::ConfirmPublish(confirm) => {
                let mut controls: Vec<Element<Message>> = Vec::new();

                if confirm.current_post_is_draft {
                    controls.push(
                        widget::text::body(
                            "Heads up: the currently open post is still marked draft = true and will not appear in production builds.",
                        )
                        .into(),
                    );
                }

                if confirm.config.mode == PublishMode::Git {
                    let confirm_for_msg = confirm.clone();
                    controls.push(widget::text::body("Commit message").into());
                    controls.push(
                        widget::text_input("Publish site updates", confirm.commit_message.as_str())
                            .id(dialog_state.dialog_text_input.clone())
                            .on_input(move |msg| {
                                let mut next = confirm_for_msg.clone();
                                next.commit_message = msg;
                                Message::DialogAction(DialogAction::DialogUpdate(
                                    DialogPage::ConfirmPublish(next),
                                ))
                            })
                            .on_submit(|_| Message::DialogAction(DialogAction::DialogComplete))
                            .into(),
                    );

                    if confirm.config.git_push_built_files {
                        controls.push(
                            widget::text::caption(
                                "Hugo will run before staging, and generated files in public/ will be included.",
                            )
                            .into(),
                        );
                    }

                    if confirm.git_files.is_empty() {
                        controls.push(
                            widget::text::caption(
                                "Working tree has no uncommitted changes; Publish will push existing commits.",
                            )
                            .into(),
                        );
                    } else {
                        controls.push(
                            widget::text::caption(
                                "Files to include in this commit (uncheck any extra files to skip):",
                            )
                            .into(),
                        );
                        let file_rows: Vec<Element<Message>> = confirm
                            .git_files
                            .iter()
                            .enumerate()
                            .map(|(idx, entry)| {
                                let confirm_for_toggle = confirm.clone();
                                let label = format!("[{}] {}", entry.status.trim(), entry.path);
                                widget::checkbox(entry.selected)
                                    .label(label)
                                    .on_toggle(move |checked| {
                                        let mut next = confirm_for_toggle.clone();
                                        if let Some(item) = next.git_files.get_mut(idx) {
                                            item.selected = checked;
                                        }
                                        Message::DialogAction(DialogAction::DialogUpdate(
                                            DialogPage::ConfirmPublish(next),
                                        ))
                                    })
                                    .into()
                            })
                            .collect();
                        controls.push(
                            widget::scrollable(
                                widget::column::with_children(file_rows)
                                    .spacing(spacing.space_xxxs),
                            )
                            .height(cosmic::iced::Length::Fixed(160.0))
                            .into(),
                        );
                    }
                } else {
                    controls.push(
                        widget::text::caption(format!(
                            "Working directory: {}",
                            confirm.project_root.display()
                        ))
                        .into(),
                    );
                    controls.push(widget::text::body("Steps to run:").into());
                    for (idx, step) in confirm.config.summary_steps().into_iter().enumerate() {
                        controls.push(widget::text::caption(format!("{}. {step}", idx + 1)).into());
                    }
                }

                widget::dialog()
                    .title("Publish Hugo Site")
                    .primary_action(
                        widget::button::suggested("Publish")
                            .on_press(Message::DialogAction(DialogAction::DialogComplete)),
                    )
                    .secondary_action(
                        widget::button::standard(fl!("cancel"))
                            .on_press(Message::DialogAction(DialogAction::DialogCancel)),
                    )
                    .control(
                        widget::column::with_children(controls).spacing(spacing.space_xs),
                    )
            }
        };

        Some(dialog.into())
    }
}

/// Represents an Action related to a Dialog
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DialogAction {
    /// File has been modified externally and user want's to keep it's version of the file
    KeepMyFile,
    /// Asks to open the [`DialogPage`] for asking confirmation before closing a file
    OpenConfirmCloseFileDialog(DiscardChangesAction),
    /// Action after user confirms wants to discard changes on Save dialog
    DiscardChanges(DiscardChangesAction),
    /// Action after user confirms/ok's/accepts the action of a Dialog
    DialogComplete,
    /// Action after user cancels the action of a Dialog
    DialogCancel,
    /// Updates the value of the given [`DialogPage`]
    DialogUpdate(DialogPage),
    /// Dismiss setup dialog and jump directly to Settings
    OpenPublishSettings,
    /// Open the modal dialog for creating a new Hugo post
    OpenNewHugoPostDialog,
}

impl DialogAction {
    /// Executes the [`DialogAction`]
    pub fn execute(
        self,
        dialog_pages: &mut VecDeque<DialogPage>,
        dialog_state: &DialogState,
    ) -> Task<cosmic::Action<Message>> {
        match self {
            DialogAction::KeepMyFile => {
                dialog_pages.pop_front();
                Task::done(cosmic::action::app(Message::ForceSaveFile))
            }
            DialogAction::DialogComplete => {
                if let Some(dialog_page) = dialog_pages.pop_front() {
                    match dialog_page {
                        DialogPage::RecoverUnsaved => {
                            return Task::done(cosmic::action::app(Message::RestoreRecovery));
                        }
                        DialogPage::ConfirmCloseFile(action) => {
                            return Task::done(cosmic::action::app(Message::SaveThen(action)));
                        }
                        DialogPage::ExternalFileModified(path) => {
                            return Task::done(cosmic::action::app(Message::DiscardChanges(
                                DiscardChangesAction::OpenFile(path.clone()),
                            )));
                        }
                        DialogPage::NewHugoPost { slug, .. } => {
                            if let Err(err) = crate::app::core::hugo::validate_slug(&slug) {
                                dialog_pages.push_front(DialogPage::NewHugoPost {
                                    slug,
                                    error: Some(err),
                                });
                                return widget::text_input::focus(
                                    dialog_state.dialog_text_input.clone(),
                                );
                            }
                            return Task::done(cosmic::action::app(Message::CreatePost(slug)));
                        }
                        DialogPage::SetupPublish(setup) => {
                            return Task::done(cosmic::action::app(Message::PublishSetupConfirm(
                                setup.config,
                            )));
                        }
                        DialogPage::ConfirmPublish(confirm) => {
                            return Task::done(cosmic::action::app(Message::PublishExecute(
                                confirm,
                            )));
                        }
                    }
                }
                Task::none()
            }
            DialogAction::DiscardChanges(action) => {
                dialog_pages.pop_front();
                Task::done(cosmic::action::app(Message::DiscardChanges(action)))
            }
            DialogAction::DialogCancel => {
                dialog_pages.pop_front();
                Task::none()
            }
            DialogAction::DialogUpdate(dialog_page) => {
                if !dialog_pages.is_empty() {
                    dialog_pages[0] = dialog_page;
                }
                Task::none()
            }
            DialogAction::OpenPublishSettings => {
                dialog_pages.pop_front();
                Task::done(cosmic::action::app(Message::ToggleContextPage(
                    ContextPage::Settings,
                )))
            }
            DialogAction::OpenConfirmCloseFileDialog(action) => {
                dialog_pages.push_back(DialogPage::ConfirmCloseFile(action));
                Task::none()
            }
            DialogAction::OpenNewHugoPostDialog => {
                dialog_pages.push_back(DialogPage::NewHugoPost {
                    slug: String::new(),
                    error: None,
                });
                widget::text_input::focus(dialog_state.dialog_text_input.clone())
            }
        }
    }
}

/// State of all the dialog widgets of the app
pub struct DialogState {
    /// Input inside of the Dialog Pages of the Application
    pub dialog_text_input: widget::Id,
}

impl Default for DialogState {
    fn default() -> Self {
        Self {
            dialog_text_input: widget::Id::unique(),
        }
    }
}
