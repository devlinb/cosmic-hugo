// SPDX-License-Identifier: GPL-3.0

use super::{AppModel, DiscardChangesAction, Message, State};
use crate::{
    config::{AppTheme, BoolState, CedillaConfig, CedillaHighlighterTheme, ShowState},
    flags::Flags,
};
use cosmic::Application;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

static TEST_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let id = TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cosmic-hugo-app-test-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create disposable app test directory");
        Self(path)
    }

    fn vault(&self) -> PathBuf {
        let vault = self.0.join("vault");
        fs::create_dir(&vault).expect("create disposable vault");
        vault
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test_config(_vault: &Path) -> CedillaConfig {
    CedillaConfig {
        app_theme: AppTheme::default(),
        hugo_project: None,
        show_helper_header_bar: ShowState::default(),
        show_status_bar: ShowState::default(),
        last_navbar_showstate: ShowState::default(),
        open_last_file: BoolState::No,
        last_open_file: None,
        text_size: 16,
        light_highlighter_theme: CedillaHighlighterTheme::from(
            cosmic::iced::highlighter::Theme::InspiredGitHub,
        ),
        dark_highlighter_theme: CedillaHighlighterTheme::from(
            cosmic::iced::highlighter::Theme::Base16Ocean,
        ),
        linen_highlighter_theme: CedillaHighlighterTheme::from(
            cosmic::iced::highlighter::Theme::InspiredGitHub,
        ),
        selected_font_family: None,
    }
}

fn app_with_vault(vault: &Path) -> AppModel {
    crate::icons::ICON_CACHE.get_or_init(|| Mutex::new(crate::icons::IconCache::new()));

    let flags = Flags {
        config_handler: None,
        config: test_config(vault),
        system_fonts: Vec::new(),
        open_with_file: None,
    };
    let (mut app, init_task) = AppModel::init(cosmic::Core::default(), flags);
    drop(init_task);
    drop(app.update(Message::Startup(None)));
    app
}

fn editor(app: &AppModel) -> &crate::app::core::editor::EditorState {
    let State::Ready { editor, .. } = &app.state else {
        panic!("test app should be ready");
    };
    editor
}

fn editor_mut(app: &mut AppModel) -> &mut crate::app::core::editor::EditorState {
    let State::Ready { editor, .. } = &mut app.state else {
        panic!("test app should be ready");
    };
    editor
}

fn set_editor_text(app: &mut AppModel, text: &str) {
    let editor = editor_mut(app);
    editor.content.replace_text(text);
    editor.is_dirty = editor.needs_confirmation();
}

fn open_result(path: &Path, content: &str) -> Result<(PathBuf, Arc<String>), anywho::Error> {
    Ok((path.to_path_buf(), Arc::new(content.to_owned())))
}

#[test]
fn save_completion_keeps_edits_newer_than_its_snapshot_dirty() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let path = vault.join("post.md");
    fs::write(&path, "original").unwrap();
    let mut app = app_with_vault(&vault);
    drop(app.update(Message::OpenFile(
        app.load_generation,
        open_result(&path, "original"),
    )));
    let generation = app.document_generation;
    set_editor_text(&mut app, "newer in-memory edit");

    drop(app.update(Message::FileSaved(
        generation,
        "older saved snapshot".into(),
        Some(Ok(path.clone())),
    )));

    assert_eq!(editor(&app).path.as_deref(), Some(path.as_path()));
    assert_eq!(editor(&app).saved_content, "older saved snapshot");
    assert_eq!(editor(&app).content.text(), "newer in-memory edit");
    assert!(editor(&app).needs_confirmation());
}

#[test]
fn late_save_after_switch_does_not_replace_new_document_path_or_baseline() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let first = vault.join("first.md");
    let second = vault.join("second.md");
    fs::write(&first, "first on disk").unwrap();
    fs::write(&second, "second on disk").unwrap();
    let mut app = app_with_vault(&vault);
    drop(app.update(Message::OpenFile(
        app.load_generation,
        open_result(&first, "first on disk"),
    )));
    let old_document_generation = app.document_generation;
    drop(app.update(Message::OpenFile(
        app.load_generation,
        open_result(&second, "second on disk"),
    )));

    drop(app.update(Message::FileSaved(
        old_document_generation,
        "late first snapshot".into(),
        Some(Ok(first)),
    )));

    assert_eq!(editor(&app).path.as_deref(), Some(second.as_path()));
    assert_eq!(editor(&app).saved_content, "second on disk");
    assert_eq!(editor(&app).content.text(), "second on disk");
}

#[test]
fn failed_open_preserves_dirty_original_document() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let path = vault.join("post.md");
    fs::write(&path, "original source").unwrap();
    let mut app = app_with_vault(&vault);
    drop(app.update(Message::OpenFile(
        app.load_generation,
        open_result(&path, "original source"),
    )));
    set_editor_text(&mut app, "unsaved source");
    let generation = app.load_generation;

    drop(app.update(Message::OpenFile(
        generation,
        Err(anywho::anywho!("synthetic read failure")),
    )));

    assert_eq!(editor(&app).path.as_deref(), Some(path.as_path()));
    assert_eq!(editor(&app).saved_content, "original source");
    assert_eq!(editor(&app).content.text(), "unsaved source");
    assert!(editor(&app).needs_confirmation());
}

#[test]
fn invalid_project_after_discard_request_preserves_dirty_baseline() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let mut app = app_with_vault(&vault);
    set_editor_text(&mut app, "unsaved source");
    let invalid_project = dir.0.join("not-a-hugo-project");

    drop(
        app.update(Message::DiscardChanges(DiscardChangesAction::OpenProject(
            invalid_project,
        ))),
    );

    assert_eq!(editor(&app).saved_content, "");
    assert_eq!(editor(&app).content.text(), "unsaved source");
    assert!(editor(&app).needs_confirmation());
}

#[test]
fn stale_open_completion_is_ignored_by_update_dispatch() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let old_path = vault.join("old.md");
    let latest_path = vault.join("latest.md");
    fs::write(&old_path, "old").unwrap();
    fs::write(&latest_path, "latest").unwrap();
    let mut app = app_with_vault(&vault);

    drop(app.open_file_task(old_path.clone()));
    let stale_generation = app.load_generation;
    drop(app.open_file_task(latest_path.clone()));
    let latest_generation = app.load_generation;

    drop(app.update(Message::OpenFile(
        stale_generation,
        open_result(&old_path, "stale completion"),
    )));
    assert_eq!(editor(&app).path, None);

    drop(app.update(Message::OpenFile(
        latest_generation,
        open_result(&latest_path, "latest completion"),
    )));
    assert_eq!(editor(&app).path.as_deref(), Some(latest_path.as_path()));
    assert_eq!(editor(&app).saved_content, "latest completion");
}

#[test]
fn creating_new_file_from_dirty_document_opens_confirmation() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let mut app = app_with_vault(&vault);
    set_editor_text(&mut app, "unsaved source");

    drop(app.update(Message::NewFile));

    assert_eq!(editor(&app).content.text(), "unsaved source");
    assert!(editor(&app).needs_confirmation());
    assert!(app.dialog_pages.iter().any(|page| matches!(
        page,
        crate::app::dialogs::DialogPage::ConfirmCloseFile(DiscardChangesAction::NewFile)
    )));
}

#[test]
fn loaded_recovery_record_blocks_recovery_sync_overwrite() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let mut app = app_with_vault(&vault);
    let record = crate::app::core::recovery::RecoveryRecord {
        path: Some(vault.join("post.md")),
        original: "saved source".into(),
        edited: "recovered source".into(),
    };

    drop(app.recovery_loaded(Ok(Some(record.clone()))));
    drop(app.sync_recovery());

    assert_eq!(app.recovery_pending, Some(record.clone()));
    assert_eq!(app.recovery_last, Some(record));
    assert!(!app.recovery_busy);
}

#[test]
fn restoring_recovery_keeps_original_baseline_and_never_writes_disk() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let path = vault.join("post.md");
    fs::write(&path, "original source").unwrap();
    let mut app = app_with_vault(&vault);
    let record = crate::app::core::recovery::RecoveryRecord {
        path: Some(path.clone()),
        original: "original source".into(),
        edited: "recovered edits".into(),
    };
    drop(app.recovery_loaded(Ok(Some(record))));

    drop(app.restore_recovery());

    assert_eq!(editor(&app).path.as_deref(), Some(path.as_path()));
    assert_eq!(editor(&app).saved_content, "original source");
    assert_eq!(editor(&app).content.text(), "recovered edits");
    assert!(editor(&app).needs_confirmation());
    assert_eq!(fs::read_to_string(path).unwrap(), "original source");
}

#[test]
fn restore_recovery_refuses_to_replace_a_dirty_current_editor() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let mut app = app_with_vault(&vault);
    set_editor_text(&mut app, "current unsaved writing");
    let record = crate::app::core::recovery::RecoveryRecord {
        path: None,
        original: "older saved source".into(),
        edited: "older recovered edits".into(),
    };
    app.recovery_pending = Some(record.clone());

    drop(app.restore_recovery());

    assert_eq!(app.recovery_pending, Some(record));
    assert_eq!(editor(&app).content.text(), "current unsaved writing");
    assert!(editor(&app).needs_confirmation());
}

#[test]
fn recovery_completion_schedules_a_newer_edit_snapshot() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let mut app = app_with_vault(&vault);
    set_editor_text(&mut app, "latest edit");
    app.recovery_ready = true;
    let completed = crate::app::core::recovery::RecoveryRecord {
        path: None,
        original: String::new(),
        edited: "older edit".into(),
    };

    drop(app.recovery_written(Some(completed.clone()), Ok(())));

    assert_eq!(app.recovery_last, Some(completed));
    assert!(app.recovery_busy);
}

#[test]
fn force_save_starts_for_an_unchanged_buffer_after_external_change() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let path = vault.join("post.md");
    fs::write(&path, "external disk version").unwrap();
    let mut app = app_with_vault(&vault);
    drop(app.update(Message::OpenFile(
        app.load_generation,
        open_result(&path, "saved editor version"),
    )));
    assert!(!editor(&app).needs_confirmation());

    drop(app.update(Message::ForceSaveFile));

    assert!(app.save_in_flight);
    assert_eq!(app.saving_content.as_deref(), Some("saved editor version"));
    assert_eq!(fs::read_to_string(path).unwrap(), "external disk version");
}

#[cfg(unix)]
#[test]
fn hugo_project_with_posts_symlink_escape_is_rejected() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let project = dir.0.join("site");
    let outside_posts = dir.0.join("outside-posts");
    fs::create_dir_all(project.join("content")).unwrap();
    fs::create_dir(&outside_posts).unwrap();
    fs::write(
        project.join("hugo.toml"),
        "baseURL = \"https://example.test/\"\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside_posts, project.join("content/posts")).unwrap();
    let mut app = app_with_vault(&vault);

    drop(app.activate_hugo_project(project));

    assert_eq!(app.hugo_root, None);
    assert!(app.hugo_posts.is_empty());
}

#[test]
fn hugo_busy_guard_does_not_start_a_queued_project_action() {
    let dir = TestDir::new();
    let vault = dir.vault();
    let project = dir.0.join("site");
    fs::create_dir_all(project.join("content/posts")).unwrap();
    fs::write(
        project.join("hugo.toml"),
        "baseURL = \"https://example.test/\"\n",
    )
    .unwrap();
    let mut app = app_with_vault(&vault);
    app.hugo_busy = true;

    drop(app.request_hugo_action(DiscardChangesAction::OpenProject(project)));

    assert_eq!(app.hugo_root, None);
    assert_eq!(app.hugo_operation, 0);
    assert!(app.hugo_busy);
}

fn synthetic_project(dir: &TestDir) -> (PathBuf, PathBuf) {
    let root = dir.0.join("hugo site");
    fs::create_dir_all(root.join("content/posts")).unwrap();
    fs::write(root.join("hugo.toml"), "title = 'Test blog'\n").unwrap();
    let file = root.join("content/posts/post.md");
    fs::write(&file, "+++\ntitle = 'Remembered post'\n+++\n\nArticle\n").unwrap();
    (root, file)
}

#[test]
fn opening_project_persists_even_when_memory_already_has_same_path() {
    use cosmic::cosmic_config::{Config, ConfigGet};
    let dir = TestDir::new();
    let (root, _) = synthetic_project(&dir);
    let root = root.canonicalize().unwrap();
    let handler = Config::with_custom_path("test.CosmicHugo", 1, dir.0.join("config")).unwrap();
    let mut app = app_with_vault(&dir.vault());
    app.config.hugo_project = Some(root.clone());
    app.config_handler = Some(handler);

    drop(app.activate_hugo_project(root.clone()));

    let saved: Option<PathBuf> = app
        .config_handler
        .as_ref()
        .unwrap()
        .get("hugo_project")
        .unwrap();
    assert_eq!(saved, Some(root));
}

#[test]
fn startup_restores_persisted_project_and_its_last_article() {
    use cosmic::cosmic_config::{Config, ConfigGet, ConfigSet};
    let dir = TestDir::new();
    let (root, file) = synthetic_project(&dir);
    let vault = dir.vault();
    let handler = Config::with_custom_path("test.CosmicHugo", 1, dir.0.join("config")).unwrap();
    let mut first_app = app_with_vault(&vault);
    first_app.config_handler = Some(handler);
    drop(first_app.activate_hugo_project(root.clone()));
    let handler = first_app.config_handler.take().unwrap();
    handler.set("last_open_file", &Some(file.clone())).unwrap();

    let mut restarted = app_with_vault(&vault);
    restarted.config.hugo_project = handler.get("hugo_project").unwrap();
    restarted.config.last_open_file = handler.get("last_open_file").unwrap();
    restarted.config.open_last_file = BoolState::Yes;
    drop(restarted.handle_startup(None));
    assert_eq!(restarted.hugo_root, Some(root.canonicalize().unwrap()));
    assert!(restarted.hugo_busy); // The post list is refreshed as part of restoration.
    let generation = restarted.load_generation;
    drop(restarted.update(Message::OpenFile(generation, open_result(&file, "Article"))));
    assert_eq!(editor(&restarted).path, Some(file.canonicalize().unwrap()));
}

#[test]
fn startup_recovers_missing_project_setting_from_last_article() {
    let dir = TestDir::new();
    let (root, file) = synthetic_project(&dir);
    let mut app = app_with_vault(&dir.vault());
    app.config.open_last_file = BoolState::Yes;
    app.config.last_open_file = Some(file);
    drop(app.handle_startup(None));
    assert_eq!(app.hugo_root, Some(root.canonicalize().unwrap()));
}

#[test]
fn startup_restores_project_even_when_last_article_was_removed() {
    let dir = TestDir::new();
    let (root, file) = synthetic_project(&dir);
    fs::remove_file(&file).unwrap();
    let mut app = app_with_vault(&dir.vault());
    app.config.hugo_project = Some(root.clone());
    app.config.open_last_file = BoolState::Yes;
    app.config.last_open_file = Some(file);
    drop(app.handle_startup(None));
    assert_eq!(app.hugo_root, Some(root.canonicalize().unwrap()));
    assert_eq!(editor(&app).path, None);
}

#[test]
fn browser_click_tracks_one_startup_request() {
    let dir = TestDir::new();
    let (root, _) = synthetic_project(&dir);
    let mut app = app_with_vault(&dir.vault());
    drop(app.activate_hugo_project(root));
    drop(app.open_browser_preview());
    assert_eq!(app.browser_request, Some(app.hugo_generation));
    drop(app.open_browser_preview());
    assert_eq!(app.browser_request, Some(app.hugo_generation));
}

#[test]
fn stale_preview_completion_cannot_open_browser_for_old_project() {
    let dir = TestDir::new();
    let mut app = app_with_vault(&dir.vault());
    app.hugo_generation = 2;
    app.browser_request = Some(2);
    app.hugo_output = "Starting current project".into();
    drop(app.preview_ready(1, Ok("http://127.0.0.1:1313/".into())));
    assert_eq!(app.browser_request, Some(2));
    assert_eq!(app.hugo_output, "Starting current project");
}

#[test]
fn preview_failure_clears_busy_state_and_exposes_error() {
    let dir = TestDir::new();
    let mut app = app_with_vault(&dir.vault());
    app.browser_request = Some(app.hugo_generation);
    drop(app.preview_ready(app.hugo_generation, Err("Hugo template error".into())));
    assert_eq!(app.browser_request, None);
    assert_eq!(app.hugo_output, "Hugo template error");
}

#[test]
fn escape_closes_search_box_and_keeps_cursor_at_match() {
    use crate::app::core::utils::search::SearchAction;
    use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};

    let dir = TestDir::new();
    let mut app = app_with_vault(&dir.vault());
    set_editor_text(&mut app, "first line\nhello world here\nthird line");

    drop(app.update(Message::Search(SearchAction::ToggleSearch)));
    assert!(editor(&app).search.show_search_box);

    drop(app.update(Message::Search(SearchAction::UpdateSearchValue(
        "world".into(),
    ))));
    assert_eq!(editor(&app).search.matches.len(), 1);
    let cursor_before_escape = editor(&app).content.cursor();
    assert_eq!(cursor_before_escape.position.line, 1);
    assert_eq!(cursor_before_escape.position.column, 11);
    assert_eq!(
        cursor_before_escape.selection.map(|p| (p.line, p.column)),
        Some((1, 6))
    );

    drop(app.update(Message::Key(Modifiers::empty(), Key::Named(Named::Escape))));
    assert!(!editor(&app).search.show_search_box);
    assert_eq!(editor(&app).content.cursor(), cursor_before_escape);
}
