// SPDX-License-Identifier: GPL-3.0

use crate::app::core::{
    commands::{self, CommandRequest, CommandResult},
    hugo::{self, PostFilter},
    utils::{self, CedillaToast},
};
use crate::app::{AppModel, DiscardChangesAction, Message, PreviewState, State, dialogs};
use cosmic::cosmic_config::ConfigSet;
use cosmic::iced::Length;
use cosmic::{prelude::*, widget};
use std::path::PathBuf;

impl AppModel {
    pub fn select_hugo_project(&mut self) -> Task<cosmic::Action<Message>> {
        let start = self
            .hugo_root
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        Task::perform(
            async move {
                utils::files::open_folder_picker(start)
                    .await
                    .map(PathBuf::from)
            },
            |path| cosmic::action::app(Message::ProjectSelected(path)),
        )
    }

    pub fn project_selected(&mut self, path: Option<PathBuf>) -> Task<cosmic::Action<Message>> {
        let Some(path) = path else {
            return Task::none();
        };
        self.request_hugo_action(DiscardChangesAction::OpenProject(path))
    }

    pub fn request_hugo_action(
        &mut self,
        action: DiscardChangesAction,
    ) -> Task<cosmic::Action<Message>> {
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }
        if let State::Ready { editor, .. } = &self.state {
            if editor.needs_confirmation() {
                return self.handle_dialog_action(
                    dialogs::DialogAction::OpenConfirmCloseFileDialog(action),
                );
            }
        }
        match action {
            DiscardChangesAction::OpenProject(path) => self.activate_hugo_project(path),
            DiscardChangesAction::BuildSite => self.start_hugo_build(),
            DiscardChangesAction::CreatePost(slug) => self.create_hugo_post(slug),
            other => self.handle_discard_changes(other),
        }
    }

    pub fn activate_hugo_project(&mut self, path: PathBuf) -> Task<cosmic::Action<Message>> {
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }
        let root = match path.canonicalize() {
            Ok(root) if root.join("hugo.toml").is_file() && root.join("content/posts").is_dir() => {
                root
            }
            _ => {
                return self.handle_add_toast(CedillaToast::new(
                    "Select a Hugo folder with hugo.toml and content/posts.",
                ));
            }
        };
        let posts_root = root.join("content/posts").canonicalize();
        if !posts_root
            .as_ref()
            .is_ok_and(|posts| posts.starts_with(&root))
        {
            return self.handle_add_toast(CedillaToast::new(
                "The posts directory must resolve inside the selected project.",
            ));
        }
        // Opening a site changes only application state, never its filesystem layout.
        self.hugo_generation = self.hugo_generation.wrapping_add(1);
        let previous_root = self.hugo_root.replace(root.clone());
        self.browser_request = None;
        self.hugo_posts.clear();
        self.hugo_query.clear();
        self.hugo_pending_create = None;
        self.config.hugo_project = Some(root.clone());
        if let Some(handler) = &self.config_handler {
            // Write explicitly: the in-memory path is already updated, so the
            // generated change-only setter would skip persistence here.
            if let Err(error) = handler.set("hugo_project", &self.config.hugo_project) {
                self.hugo_output = format!("Could not remember project: {error}");
            }
        }
        self.core.nav_bar_set_toggled(true);
        if let State::Ready { editor, .. } = &mut self.state {
            editor.saved_content = editor.content.text();
        }
        let clear = self.handle_new_file();
        if let State::Ready {
            preview_state,
            preview,
            ..
        } = &mut self.state
        {
            *preview_state = PreviewState::Hidden;
            preview.enabled = false;
        }
        let manager = self.preview_server.clone();
        let stop_old_preview = Task::perform(
            async move {
                if let Some(previous) = previous_root.filter(|previous| previous != &root) {
                    manager.stop_project(&previous).await;
                }
            },
            |()| cosmic::action::app(Message::PreviewStopped),
        );
        Task::batch([clear, self.refresh_hugo_posts(), stop_old_preview])
    }

    fn hugo_command(&mut self, args: Vec<String>, list: bool) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        if self.hugo_busy {
            return Task::none();
        }
        self.hugo_busy = true;
        self.hugo_operation = self.hugo_operation.wrapping_add(1);
        self.hugo_output = format!("Running hugo {}…", args.join(" "));
        let request = CommandRequest {
            project_root: root,
            generation: self.hugo_generation,
            operation_id: self.hugo_operation,
            program: "hugo".into(),
            args: args.into_iter().map(Into::into).collect(),
        };
        Task::perform(commands::run(request), move |result| {
            cosmic::action::app(if list {
                Message::PostsListed(result)
            } else {
                Message::HugoFinished(result)
            })
        })
    }

    pub fn refresh_hugo_posts(&mut self) -> Task<cosmic::Action<Message>> {
        self.hugo_command(vec!["list".into(), "all".into()], true)
    }

    fn current_hugo_result(&self, result: &CommandResult) -> bool {
        self.hugo_root.as_ref() == Some(&result.project_root)
            && self.hugo_generation == result.generation
            && self.hugo_operation == result.operation_id
    }

    pub fn posts_listed(&mut self, result: CommandResult) -> Task<cosmic::Action<Message>> {
        if !self.current_hugo_result(&result) {
            return Task::none();
        }
        self.hugo_busy = false;
        if result.success {
            match hugo::parse_posts(&result.project_root, &result.stdout) {
                Ok(posts) => {
                    self.hugo_output = format!("{} posts loaded", posts.len());
                    self.hugo_posts = posts;
                }
                Err(error) => {
                    self.hugo_posts.clear();
                    self.hugo_output = error;
                }
            }
        } else {
            self.hugo_posts.clear();
            self.hugo_output = command_output(&result);
        }
        Task::none()
    }

    pub fn start_hugo_build(&mut self) -> Task<cosmic::Action<Message>> {
        self.hugo_command(Vec::new(), false)
    }

    pub fn create_hugo_post(&mut self, slug: String) -> Task<cosmic::Action<Message>> {
        if self.hugo_busy || self.save_in_flight {
            return self.handle_add_toast(CedillaToast::new(
                "Wait for the current operation to finish.",
            ));
        }
        if let Err(error) = hugo::validate_slug(&slug) {
            self.hugo_output = error;
            return Task::none();
        }
        let Some(root) = &self.hugo_root else {
            return Task::none();
        };
        if !root
            .join("content/posts")
            .canonicalize()
            .as_ref()
            .is_ok_and(|posts| posts.starts_with(root))
        {
            self.hugo_output = "Posts directory resolves outside the project.".into();
            return Task::none();
        }
        let relative = format!("posts/{slug}/index.md");
        let destination = root.join("content").join(&relative);
        // Refuse an existing directory too: it may be a different post layout.
        if std::fs::symlink_metadata(root.join("content/posts").join(&slug)).is_ok() {
            self.hugo_output = "That post path already exists. Choose another slug.".into();
            return Task::none();
        }
        self.hugo_pending_create = Some(destination);
        self.hugo_command(vec!["new".into(), "content".into(), relative], false)
    }

    pub fn hugo_finished(&mut self, result: CommandResult) -> Task<cosmic::Action<Message>> {
        if !self.current_hugo_result(&result) {
            return Task::none();
        }
        self.hugo_busy = false;
        self.hugo_output = command_output(&result);
        if let Some(path) = self.hugo_pending_create.take() {
            if result.success {
                self.hugo_slug.clear();
                return Task::batch([self.refresh_hugo_posts(), self.open_file_task(path)]);
            }
        }
        Task::none()
    }

    pub fn open_browser_preview(&mut self) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        if self.browser_request.is_some() {
            return Task::none();
        }
        let generation = self.hugo_generation;
        self.browser_request = Some(generation);
        self.hugo_output = "Starting Hugo preview of saved files…".into();
        let manager = self.preview_server.clone();
        Task::perform(
            async move { manager.ensure_running(root).await },
            move |result| cosmic::action::app(Message::PreviewReady(generation, result)),
        )
    }

    pub fn preview_ready(
        &mut self,
        generation: u64,
        result: Result<String, String>,
    ) -> Task<cosmic::Action<Message>> {
        if self.browser_request != Some(generation) || generation != self.hugo_generation {
            return Task::none();
        }
        self.browser_request = None;
        match result {
            Ok(url) => {
                self.hugo_output = format!(
                    "Preview ready at {url} (saved files). Save edits to refresh the preview."
                );
                self.handle_launch_url(url)
            }
            Err(error) => {
                self.hugo_output = error.clone();
                self.handle_add_toast(CedillaToast::new(error))
            }
        }
    }

    pub fn open_project_terminal(&mut self) -> Task<cosmic::Action<Message>> {
        let Some(root) = self.hugo_root.clone() else {
            return Task::none();
        };
        self.hugo_output = format!(
            "Project: {}\nIn the terminal:\ngit status\ngit diff\ngit add -- <path>\ngit commit\ngit push\nhugo server --buildDrafts\nOpen http://localhost:1313 after starting Hugo.",
            root.display()
        );
        Task::perform(
            async move {
                // COSMIC Terminal supports this working-directory argument. No shell string.
                tokio::process::Command::new("cosmic-term").arg("--working-directory").arg(root).spawn()
                .map(|_| ()).map_err(|error| format!("Could not open cosmic-term: {error}. Open your terminal in the project folder and run Git or hugo server --buildDrafts."))
            },
            |result| cosmic::action::app(Message::TerminalFinished(result)),
        )
    }

    pub fn hugo_navigation(&self) -> Element<'_, Message> {
        let posts = hugo::filtered_posts(&self.hugo_posts, &self.hugo_query, self.hugo_filter);
        let selected_path = match &self.state {
            State::Ready { editor, .. } => editor.path.as_deref(),
            _ => None,
        };
        let mut items = widget::list::list_column().list_item_padding([10, 12]);
        let no_matches = posts.is_empty();
        for post in posts {
            let selected = selected_path == Some(post.path.as_path());
            let metadata = format!("{}{}", post.date, if post.draft { " · Draft" } else { "" });
            let content = widget::column::with_children(vec![
                widget::text::body(post.title)
                    .wrapping(cosmic::iced::core::text::Wrapping::WordOrGlyph)
                    .width(Length::Fill)
                    .into(),
                widget::text::caption(metadata).width(Length::Fill).into(),
            ])
            .spacing(4)
            .width(Length::Fill);
            items = items.add(
                widget::list::button(content)
                    .selected(selected)
                    .on_press(Message::OpenPost(post.path)),
            );
        }
        if no_matches {
            items = items.add(widget::text(if self.hugo_posts.is_empty() {
                "No posts loaded."
            } else {
                "No matching posts."
            }));
        }
        let root = self
            .hugo_root
            .as_ref()
            .map(|root| root.display().to_string())
            .unwrap_or_default();
        widget::column::with_children(vec![
            widget::text::title4("Posts").into(),
            widget::text::caption(root)
                .width(Length::Fill)
                .wrapping(cosmic::iced::core::text::Wrapping::WordOrGlyph)
                .into(),
            widget::text_input("Search posts", &self.hugo_query)
                .on_input(Message::HugoQuery)
                .into(),
            widget::row::with_children(vec![
                widget::button::standard("All")
                    .on_press(Message::HugoFilter(PostFilter::All))
                    .into(),
                widget::button::standard("Draft")
                    .on_press(Message::HugoFilter(PostFilter::Drafts))
                    .into(),
                widget::button::standard("Published")
                    .on_press(Message::HugoFilter(PostFilter::Published))
                    .into(),
            ])
            .spacing(4)
            .into(),
            widget::button::standard("Refresh")
                .on_press_maybe((!self.hugo_busy).then_some(Message::RefreshPosts))
                .into(),
            widget::text_input("new-post-slug", &self.hugo_slug)
                .on_input(Message::HugoSlug)
                .into(),
            widget::button::standard("New post")
                .on_press_maybe((!self.hugo_busy).then_some(Message::NewPost))
                .into(),
            widget::scrollable(items)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            widget::scrollable(widget::text(&self.hugo_output))
                .height(Length::Fixed(150.))
                .into(),
        ])
        .spacing(8)
        .padding(10)
        .width(Length::Fixed(320.))
        .height(Length::Fill)
        .into()
    }
}

fn command_output(result: &CommandResult) -> String {
    format!(
        "{} (exit {:?})\n{}\n{}\n{}",
        if result.success {
            "Completed"
        } else {
            "Failed"
        },
        result.status,
        result.stdout,
        result.stderr,
        result.error.as_deref().unwrap_or("")
    )
}
