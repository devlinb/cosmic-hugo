// SPDX-License-Identifier: GPL-3.0

use crate::app::core::{
    commands::{self, CommandRequest, CommandResult},
    hugo::{self, PostFilter},
    publish,
    utils::{self, CedillaToast},
};
use crate::app::{AppModel, DiscardChangesAction, Message, State, dialogs};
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
            DiscardChangesAction::PublishSite => self.start_publish_flow(),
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
        self.unpublished = publish::UnpublishedState::default();
        self.load_project_publish_config(&root);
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
        let manager = self.preview_server.clone();
        let stop_old_preview = Task::perform(
            async move {
                if let Some(previous) = previous_root.filter(|previous| previous != &root) {
                    manager.stop_project(&previous).await;
                }
            },
            |()| cosmic::action::app(Message::PreviewStopped),
        );
        Task::batch([
            clear,
            self.refresh_hugo_posts(),
            self.refresh_unpublished_status(),
            stop_old_preview,
        ])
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
        if !list {
            self.hugo_output = format!("Running hugo {}…", args.join(" "));
        }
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
        Task::batch([
            self.hugo_command(vec!["list".into(), "all".into()], true),
            self.refresh_unpublished_status(),
        ])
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
        if let Some(path) = self.hugo_pending_create.take() {
            if result.success {
                self.hugo_output.clear();
                return Task::batch([self.refresh_hugo_posts(), self.open_file_task(path)]);
            }
        }
        self.hugo_output = command_output(&result);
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

    pub fn hugo_navigation(&self) -> Element<'_, Message> {
        let posts = hugo::filtered_posts(&self.hugo_posts, &self.hugo_query, self.hugo_filter);
        let (selected_path, editor_is_dirty) = match &self.state {
            State::Ready { editor, .. } => (editor.path.as_deref(), editor.is_dirty),
            _ => (None, false),
        };
        let mut items = widget::list::list_column().list_item_padding([8, 12]);
        let no_matches = posts.is_empty();
        for post in posts {
            let selected = selected_path == Some(post.path.as_path());
            let unsaved = selected && editor_is_dirty;
            let unpublished =
                publish::post_has_unpublished_changes(&post.path, &self.unpublished.files);
            let short_date = format_post_date(&post.date);
            let mut meta_parts: Vec<&str> = Vec::new();
            if !short_date.is_empty() {
                meta_parts.push(&short_date);
            }
            if post.draft {
                meta_parts.push("Draft");
            }
            if unsaved {
                meta_parts.push("Unsaved");
            }
            if unpublished {
                meta_parts.push("Unpublished");
            }
            let metadata = meta_parts.join(" · ");
            let title_text = if unsaved {
                format!("• {}", post.title)
            } else {
                post.title
            };
            let mut row_items: Vec<Element<Message>> = vec![
                widget::text::body(title_text)
                    .wrapping(cosmic::iced::core::text::Wrapping::WordOrGlyph)
                    .width(Length::Fill)
                    .into(),
            ];
            if !metadata.is_empty() {
                row_items.push(widget::text::caption(metadata).width(Length::Fill).into());
            }
            let content = widget::column::with_children(row_items)
                .spacing(2)
                .width(Length::Fill);
            items = items.add(
                widget::list::button(content)
                    .selected(selected)
                    .on_press(Message::OpenPost(post.path)),
            );
        }
        if no_matches {
            items = items.add(widget::text::caption(if self.hugo_posts.is_empty() {
                "No posts loaded."
            } else {
                "No matching posts."
            }));
        }

        let site_name = self
            .hugo_root
            .as_ref()
            .and_then(|root| root.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Posts".into());
        let full_root = self
            .hugo_root
            .as_ref()
            .map(|root| root.display().to_string())
            .unwrap_or_default();

        let filter_btn = |label: &'static str, filter: PostFilter| {
            let active = self.hugo_filter == filter;
            if active {
                widget::button::suggested(label)
                    .on_press(Message::HugoFilter(filter))
                    .into()
            } else {
                widget::button::standard(label)
                    .on_press(Message::HugoFilter(filter))
                    .into()
            }
        };

        let header_row = widget::row::with_children(vec![
            widget::tooltip(
                widget::text::title4(site_name)
                    .width(Length::Fill)
                    .wrapping(cosmic::iced::core::text::Wrapping::Glyph),
                widget::container(widget::text(full_root)).padding(6),
                widget::tooltip::Position::Bottom,
            )
            .into(),
            widget::tooltip(
                widget::button::icon(widget::icon::from_name("view-refresh-symbolic"))
                    .on_press_maybe((!self.hugo_busy).then_some(Message::RefreshPosts)),
                widget::container(widget::text("Refresh posts")).padding(6),
                widget::tooltip::Position::Bottom,
            )
            .into(),
            widget::tooltip(
                widget::button::suggested("+")
                    .on_press_maybe((!self.hugo_busy).then_some(Message::OpenNewPostDialog)),
                widget::container(widget::text("New post (Ctrl+N)")).padding(6),
                widget::tooltip::Position::Bottom,
            )
            .into(),
        ])
        .align_y(cosmic::iced::Alignment::Center)
        .spacing(4);

        let mut sidebar: Vec<Element<Message>> = vec![
            header_row.into(),
            widget::text_input("Search posts…", &self.hugo_query)
                .on_input(Message::HugoQuery)
                .into(),
            widget::row::with_children(vec![
                filter_btn("All", PostFilter::All),
                filter_btn("Draft", PostFilter::Drafts),
                filter_btn("Published", PostFilter::Published),
            ])
            .spacing(4)
            .into(),
            widget::scrollable(items)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        ];

        if !self.hugo_output.trim().is_empty() {
            sidebar.push(
                widget::container(
                    widget::column::with_children(vec![
                        widget::row::with_children(vec![
                            widget::text::caption("Output").width(Length::Fill).into(),
                            widget::button::text("Dismiss")
                                .on_press(Message::DismissHugoOutput)
                                .into(),
                        ])
                        .align_y(cosmic::iced::Alignment::Center)
                        .into(),
                        widget::scrollable(widget::text::caption(&self.hugo_output))
                            .height(Length::Fixed(110.))
                            .width(Length::Fill)
                            .into(),
                    ])
                    .spacing(4),
                )
                .padding(8)
                .width(Length::Fill)
                .class(cosmic::theme::Container::Card)
                .into(),
            );
        }

        widget::column::with_children(sidebar)
            .spacing(8)
            .padding(10)
            .width(Length::Fixed(300.))
            .height(Length::Fill)
            .into()
    }
}

fn format_post_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 10
        && trimmed.as_bytes()[4] == b'-'
        && trimmed.as_bytes()[7] == b'-'
        && !trimmed.starts_with("0001-")
    {
        trimmed[..10].to_string()
    } else {
        trimmed.to_string()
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
