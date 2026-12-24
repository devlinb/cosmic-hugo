// SPDX-License-Identifier: GPL-3.0

use std::{ffi::OsString, path::PathBuf};

use cosmic::prelude::*;

use crate::app::{
    AppModel, ContextPage, Message, State,
    core::{
        commands::{self, CommandRequest, CommandResult},
        publish::{
            self, GitStatusEntry, PUBLISH_CONFIG_FILE, PublishConfig, PublishDetection,
            PublishMode, UnpublishedState,
        },
        utils::{self, CedillaToast},
    },
    dialogs::DialogPage,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishSetupState {
    pub detection: PublishDetection,
    pub config: PublishConfig,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishConfirmState {
    pub config: PublishConfig,
    pub commit_message: String,
    pub git_files: Vec<GitStatusEntry>,
    pub current_post_is_draft: bool,
    pub project_root: PathBuf,
}

#[derive(Clone, Debug)]
pub enum PublishConfigInput {
    ModeChanged(usize),
    GitPushBuiltFiles(bool),
    RunHugoBuild(bool),
    HugoArgsChanged(String),
    GitRemoteChanged(String),
    GitBranchChanged(String),
    DeployTargetChanged(String),
    CommandChanged(String),
    CommandArgsChanged(String),
    BrowseCommand,
    AutoDetect,
    Save,
}

#[derive(Clone, Debug)]
pub struct PublishOutcome {
    pub project_root: PathBuf,
    pub generation: u64,
    pub operation_id: u64,
    pub success: bool,
    pub output: String,
    pub is_git_error: bool,
}

impl AppModel {
    pub fn load_project_publish_config(&mut self, root: &std::path::Path) {
        let detection = publish::detect_project(root);
        self.publish_base_url = detection.base_url;
        match publish::load(root) {
            Ok(Some(config)) => {
                self.set_publish_config_ui(config, false);
            }
            Ok(None) => {
                self.set_publish_config_ui(PublishConfig::default(), false);
            }
            Err(err) => {
                self.set_publish_config_ui(PublishConfig::default(), false);
                self.hugo_output = err;
            }
        }
    }

    fn set_publish_config_ui(&mut self, config: PublishConfig, dirty: bool) {
        self.publish_hugo_args_input = publish::format_args(&config.hugo_args);
        self.publish_command_args_input = publish::format_args(&config.command_args);
        self.publish_config = config;
        self.publish_dirty = dirty;
    }

    fn sync_publish_args_from_inputs(&mut self) -> Result<(), String> {
        self.publish_config.hugo_args = publish::parse_args(&self.publish_hugo_args_input)?;
        self.publish_config.command_args = publish::parse_args(&self.publish_command_args_input)?;
        Ok(())
    }

    pub fn handle_publish_config_input(
        &mut self,
        input: PublishConfigInput,
    ) -> Task<cosmic::Action<Message>> {
        match input {
            PublishConfigInput::ModeChanged(index) => {
                let mode = PublishMode::from_index(index);
                self.publish_config.mode = mode;
                if mode == PublishMode::HugoDeploy {
                    self.publish_config.run_hugo_build = true;
                }
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::GitPushBuiltFiles(push_built) => {
                self.publish_config.git_push_built_files = push_built;
                self.publish_config.run_hugo_build = push_built;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::RunHugoBuild(run_build) => {
                self.publish_config.run_hugo_build = run_build;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::HugoArgsChanged(value) => {
                self.publish_hugo_args_input = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::GitRemoteChanged(value) => {
                self.publish_config.git_remote = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::GitBranchChanged(value) => {
                self.publish_config.git_branch = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::DeployTargetChanged(value) => {
                self.publish_config.deploy_target = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::CommandChanged(value) => {
                self.publish_config.command = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::CommandArgsChanged(value) => {
                self.publish_command_args_input = value;
                self.publish_dirty = true;
                Task::none()
            }
            PublishConfigInput::BrowseCommand => {
                let start = self
                    .hugo_root
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Task::perform(utils::files::open_script_file_picker(start), |path| {
                    cosmic::action::app(Message::PublishScriptPicked(path))
                })
            }
            PublishConfigInput::AutoDetect => {
                let Some(root) = self.hugo_root.clone() else {
                    return Task::none();
                };
                let detection = publish::detect_project(&root);
                self.publish_base_url = detection.base_url.clone();
                if let Some(suggested) = detection.suggested_config() {
                    self.set_publish_config_ui(suggested, true);
                    self.handle_add_toast(CedillaToast::new(
                        "Detected project settings. Review and click Save.",
                    ))
                } else {
                    self.handle_add_toast(CedillaToast::new(
                        "No Git repo, deploy target, or script detected.",
                    ))
                }
            }
            PublishConfigInput::Save => {
                let Some(root) = self.hugo_root.clone() else {
                    return Task::none();
                };
                if let Err(err) = self.sync_publish_args_from_inputs() {
                    return self.handle_add_toast(CedillaToast::new(err));
                }
                match publish::save(&root, &self.publish_config) {
                    Ok(_) => {
                        self.publish_dirty = false;
                        self.hugo_output =
                            format!("Saved publish settings to {PUBLISH_CONFIG_FILE}");
                        self.handle_add_toast(CedillaToast::new(format!(
                            "Saved {PUBLISH_CONFIG_FILE}"
                        )))
                    }
                    Err(err) => {
                        self.hugo_output = err.clone();
                        self.handle_add_toast(CedillaToast::new(err))
                    }
                }
            }
        }
    }

    pub fn publish_script_picked(&mut self, path: Option<String>) -> Task<cosmic::Action<Message>> {
        let Some(picked) = path else {
            return Task::none();
        };
        let display = if let Some(root) = &self.hugo_root {
            let picked_path = PathBuf::from(&picked);
            if let Ok(rel) = picked_path.strip_prefix(root) {
                format!("./{}", rel.display())
            } else {
                picked
            }
        } else {
            picked
        };
        self.publish_config.command = display;
        self.publish_dirty = true;
        Task::none()
    }

    pub fn start_publish_flow(&mut self) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }

        // Apply any unsaved text-input edits in Settings before checking configuration.
        if self.publish_dirty {
            if let Err(err) = self.sync_publish_args_from_inputs() {
                return self.handle_add_toast(CedillaToast::new(err));
            }
        }

        if !self.publish_config.is_configured() {
            let detection = publish::detect_project(&root);
            self.publish_base_url = detection.base_url.clone();
            if let Some(suggested) = detection.suggested_config() {
                self.dialog_pages
                    .push_back(DialogPage::SetupPublish(PublishSetupState {
                        detection,
                        config: suggested,
                    }));
                return Task::none();
            }
            self.context_page = ContextPage::Settings;
            self.core.window.show_context = true;
            return self.handle_add_toast(CedillaToast::new(
                "Configure a publish workflow in Settings first.",
            ));
        }

        self.open_publish_preflight(root, self.publish_config.clone())
    }

    pub fn confirm_publish_setup(
        &mut self,
        config: PublishConfig,
    ) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        match publish::save(&root, &config) {
            Ok(_) => {
                self.set_publish_config_ui(config.clone(), false);
                self.hugo_output = format!("Saved publish settings to {PUBLISH_CONFIG_FILE}");
                self.open_publish_preflight(root, config)
            }
            Err(err) => {
                self.hugo_output = err.clone();
                self.handle_add_toast(CedillaToast::new(err))
            }
        }
    }

    fn current_post_info(&self) -> (Option<String>, bool) {
        let current_path = match &self.state {
            State::Ready { editor, .. } => editor.path.as_deref(),
            _ => None,
        };
        let Some(path) = current_path else {
            return (None, false);
        };
        self.hugo_posts
            .iter()
            .find(|post| post.path == path)
            .map(|post| (Some(post.title.clone()), post.draft))
            .unwrap_or((None, false))
    }

    fn open_publish_preflight(
        &mut self,
        root: PathBuf,
        config: PublishConfig,
    ) -> Task<cosmic::Action<Message>> {
        let (title, is_draft) = self.current_post_info();
        let commit_message = publish::default_commit_message(title.as_deref());

        if config.mode == PublishMode::Git {
            self.hugo_busy = true;
            self.hugo_operation = self.hugo_operation.wrapping_add(1);
            self.hugo_output = "Checking Git status…".into();
            let request = CommandRequest {
                project_root: root,
                generation: self.hugo_generation,
                operation_id: self.hugo_operation,
                program: "git".into(),
                args: vec![
                    "status".into(),
                    "--porcelain=v1".into(),
                    "-z".into(),
                    "--untracked-files=all".into(),
                ],
            };
            return Task::perform(commands::run(request), move |result| {
                cosmic::action::app(Message::PublishGitStatusLoaded(
                    result,
                    config,
                    commit_message,
                    is_draft,
                ))
            });
        }

        self.dialog_pages
            .push_back(DialogPage::ConfirmPublish(PublishConfirmState {
                config,
                commit_message,
                git_files: Vec::new(),
                current_post_is_draft: is_draft,
                project_root: root,
            }));
        Task::none()
    }

    pub fn publish_git_status_loaded(
        &mut self,
        result: CommandResult,
        config: PublishConfig,
        commit_message: String,
        current_post_is_draft: bool,
    ) -> Task<cosmic::Action<Message>> {
        if self.hugo_root.as_ref() != Some(&result.project_root)
            || self.hugo_generation != result.generation
            || self.hugo_operation != result.operation_id
        {
            return Task::none();
        }
        self.hugo_busy = false;
        if !result.success {
            self.hugo_output = format!(
                "Could not read Git status.\n{}\n{}",
                result.stderr,
                result.error.as_deref().unwrap_or("")
            );
            return self.handle_add_toast(CedillaToast::new(
                "Git status failed. See the output panel for details.",
            ));
        }

        let git_files =
            publish::parse_git_status_porcelain_z(&result.stdout, config.git_push_built_files);
        self.dialog_pages
            .push_back(DialogPage::ConfirmPublish(PublishConfirmState {
                config,
                commit_message,
                git_files,
                current_post_is_draft,
                project_root: result.project_root,
            }));
        cosmic::widget::text_input::focus(self.dialog_state.dialog_text_input.clone())
    }

    pub fn execute_publish(&mut self, state: PublishConfirmState) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }

        self.hugo_busy = true;
        self.hugo_operation = self.hugo_operation.wrapping_add(1);
        let generation = self.hugo_generation;
        let operation_id = self.hugo_operation;
        self.hugo_output = "Publishing…".into();

        Task::perform(
            run_publish_pipeline(root, generation, operation_id, state),
            |outcome| cosmic::action::app(Message::PublishFinished(outcome)),
        )
    }

    pub fn refresh_unpublished_status(&self) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        let generation = self.hugo_generation;
        let include_public = self.publish_config.git_push_built_files;
        Task::perform(
            publish::detect_unpublished(root, generation, include_public),
            |(root, generation, state)| {
                cosmic::action::app(Message::UnpublishedStatusLoaded(root, generation, state))
            },
        )
    }

    pub fn unpublished_status_loaded(
        &mut self,
        root: PathBuf,
        generation: u64,
        state: UnpublishedState,
    ) -> Task<cosmic::Action<Message>> {
        if self.hugo_root.as_ref() != Some(&root) || self.hugo_generation != generation {
            return Task::none();
        }
        self.unpublished = state;
        Task::none()
    }

    pub fn publish_finished(&mut self, outcome: PublishOutcome) -> Task<cosmic::Action<Message>> {
        if self.hugo_root.as_ref() != Some(&outcome.project_root)
            || self.hugo_generation != outcome.generation
            || self.hugo_operation != outcome.operation_id
        {
            return Task::none();
        }
        self.hugo_busy = false;
        self.hugo_output = outcome.output;
        let toast = if outcome.success {
            let msg = match &self.publish_base_url {
                Some(url) => format!("Published successfully! Live site: {url}"),
                None => "Published successfully!".into(),
            };
            self.handle_add_toast(CedillaToast::new(msg))
        } else if outcome.is_git_error {
            self.handle_add_toast(CedillaToast::new(
                "Publish failed in Git. See the output panel for details.",
            ))
        } else {
            self.handle_add_toast(CedillaToast::new("Publish failed. See output panel."))
        };
        Task::batch([toast, self.refresh_unpublished_status()])
    }
}

async fn run_publish_pipeline(
    project_root: PathBuf,
    generation: u64,
    operation_id: u64,
    state: PublishConfirmState,
) -> PublishOutcome {
    let mut log = String::new();
    let config = &state.config;

    // 1. Optional Hugo build step (always aborts publish on failure).
    if config.should_run_hugo_build() {
        let build_args = config.hugo_build_args();
        let build_result = run_step(
            &project_root,
            generation,
            operation_id,
            "hugo",
            build_args,
            &mut log,
        )
        .await;
        if !build_result.success {
            return PublishOutcome {
                project_root,
                generation,
                operation_id,
                success: false,
                output: log,
                is_git_error: false,
            };
        }
    }

    match config.mode {
        PublishMode::None => PublishOutcome {
            project_root,
            generation,
            operation_id,
            success: false,
            output: "Publish workflow is not configured.".into(),
            is_git_error: false,
        },
        PublishMode::Git => {
            let mut paths_to_stage: Vec<OsString> = state
                .git_files
                .iter()
                .filter(|entry| entry.selected)
                .map(|entry| OsString::from(&entry.path))
                .collect();

            if config.git_push_built_files && project_root.join("public").exists() {
                let has_public = paths_to_stage
                    .iter()
                    .any(|p| p == "public" || p.to_string_lossy().starts_with("public/"));
                if !has_public {
                    paths_to_stage.push(OsString::from("public"));
                }
            }

            if !paths_to_stage.is_empty() {
                let mut add_args = vec![OsString::from("add"), OsString::from("--")];
                add_args.extend(paths_to_stage);
                let add_res = run_step(
                    &project_root,
                    generation,
                    operation_id,
                    "git",
                    add_args,
                    &mut log,
                )
                .await;
                if !add_res.success {
                    return PublishOutcome {
                        project_root,
                        generation,
                        operation_id,
                        success: false,
                        output: log,
                        is_git_error: true,
                    };
                }

                // Check if anything is actually staged before committing.
                let diff_res = commands::run(CommandRequest {
                    project_root: project_root.clone(),
                    generation,
                    operation_id,
                    program: "git".into(),
                    args: vec!["diff".into(), "--cached".into(), "--quiet".into()],
                })
                .await;

                if !diff_res.success {
                    let message = if state.commit_message.trim().is_empty() {
                        "Publish site updates".to_string()
                    } else {
                        state.commit_message.trim().to_string()
                    };
                    let commit_res = run_step(
                        &project_root,
                        generation,
                        operation_id,
                        "git",
                        vec![
                            OsString::from("commit"),
                            OsString::from("-m"),
                            message.into(),
                        ],
                        &mut log,
                    )
                    .await;
                    if !commit_res.success {
                        return PublishOutcome {
                            project_root,
                            generation,
                            operation_id,
                            success: false,
                            output: log,
                            is_git_error: true,
                        };
                    }
                } else {
                    log.push_str("No staged changes to commit; pushing existing commits…\n");
                }
            } else {
                log.push_str("No files selected to commit; pushing existing commits…\n");
            }

            let push_res = run_step(
                &project_root,
                generation,
                operation_id,
                "git",
                config.git_push_args(),
                &mut log,
            )
            .await;
            PublishOutcome {
                project_root,
                generation,
                operation_id,
                success: push_res.success,
                output: log,
                is_git_error: !push_res.success,
            }
        }
        PublishMode::HugoDeploy => {
            let deploy_res = run_step(
                &project_root,
                generation,
                operation_id,
                "hugo",
                config.hugo_deploy_args(),
                &mut log,
            )
            .await;
            PublishOutcome {
                project_root,
                generation,
                operation_id,
                success: deploy_res.success,
                output: log,
                is_git_error: false,
            }
        }
        PublishMode::CustomCommand => {
            let program = config.command.trim();
            if program.is_empty() {
                return PublishOutcome {
                    project_root,
                    generation,
                    operation_id,
                    success: false,
                    output: "Custom publish command is empty.".into(),
                    is_git_error: false,
                };
            }
            let args = config.command_args.iter().map(OsString::from).collect();
            let res = run_step(
                &project_root,
                generation,
                operation_id,
                program,
                args,
                &mut log,
            )
            .await;
            PublishOutcome {
                project_root,
                generation,
                operation_id,
                success: res.success,
                output: log,
                is_git_error: false,
            }
        }
    }
}

async fn run_step(
    project_root: &PathBuf,
    generation: u64,
    operation_id: u64,
    program: &str,
    args: Vec<OsString>,
    log: &mut String,
) -> CommandResult {
    let display_args = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    if display_args.is_empty() {
        log.push_str(&format!("$ {program}\n"));
    } else {
        log.push_str(&format!("$ {program} {display_args}\n"));
    }

    let result = commands::run(CommandRequest {
        project_root: project_root.clone(),
        generation,
        operation_id,
        program: program.into(),
        args,
    })
    .await;

    if !result.stdout.trim().is_empty() {
        log.push_str(result.stdout.trim_end());
        log.push('\n');
    }
    if !result.stderr.trim().is_empty() {
        log.push_str(result.stderr.trim_end());
        log.push('\n');
    }
    if let Some(err) = &result.error {
        log.push_str(err);
        log.push('\n');
    }
    if !result.success {
        log.push_str(&format!("Failed (exit {:?})\n", result.status));
    }
    result
}
