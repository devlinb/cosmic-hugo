// SPDX-License-Identifier: GPL-3.0

//! Per-project publish configuration (`.cosmic-hugo.toml`), project auto-detection,
//! and Git status/argument helpers.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::app::core::{
    commands::{self, CommandRequest},
    utils::files::canonical,
};

pub const PUBLISH_CONFIG_FILE: &str = ".cosmic-hugo.toml";

const CONFIG_HEADER: &str = "\
# COSMIC Hugo publish workflow configuration.
# Commit this file to share publish settings with collaborators,
# or add `.cosmic-hugo.toml` to `.gitignore` to keep it local.
";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PublishMode {
    #[default]
    None,
    Git,
    HugoDeploy,
    CustomCommand,
}

impl PublishMode {
    pub const ALL: [Self; 4] = [Self::None, Self::Git, Self::HugoDeploy, Self::CustomCommand];

    pub fn labels() -> Vec<String> {
        vec![
            "Not configured".into(),
            "Git commit & push".into(),
            "Hugo deploy (hugo deploy)".into(),
            "Custom script / command".into(),
        ]
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Git => 1,
            Self::HugoDeploy => 2,
            Self::CustomCommand => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::None)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PublishConfig {
    pub mode: PublishMode,
    pub run_hugo_build: bool,
    pub hugo_args: Vec<String>,
    pub git_push_built_files: bool,
    pub git_remote: String,
    pub git_branch: String,
    pub deploy_target: String,
    pub command: String,
    pub command_args: Vec<String>,
}

impl Default for PublishConfig {
    fn default() -> Self {
        Self {
            mode: PublishMode::None,
            run_hugo_build: true,
            hugo_args: vec!["--gc".into(), "--minify".into()],
            git_push_built_files: false,
            git_remote: String::new(),
            git_branch: String::new(),
            deploy_target: String::new(),
            command: String::new(),
            command_args: Vec::new(),
        }
    }
}

impl PublishConfig {
    pub fn is_configured(&self) -> bool {
        match self.mode {
            PublishMode::None => false,
            PublishMode::Git | PublishMode::HugoDeploy => true,
            PublishMode::CustomCommand => !self.command.trim().is_empty(),
        }
    }

    pub fn should_run_hugo_build(&self) -> bool {
        match self.mode {
            PublishMode::None => false,
            PublishMode::Git => self.git_push_built_files,
            PublishMode::HugoDeploy | PublishMode::CustomCommand => self.run_hugo_build,
        }
    }

    pub fn hugo_build_args(&self) -> Vec<OsString> {
        self.hugo_args.iter().map(OsString::from).collect()
    }

    pub fn hugo_deploy_args(&self) -> Vec<OsString> {
        let mut args = vec![OsString::from("deploy")];
        let target = self.deploy_target.trim();
        if !target.is_empty() {
            args.push(OsString::from("--target"));
            args.push(OsString::from(target));
        }
        args
    }

    pub fn git_push_args(&self) -> Vec<OsString> {
        let mut args = vec![OsString::from("push")];
        let remote = self.git_remote.trim();
        let branch = self.git_branch.trim();
        if !remote.is_empty() {
            args.push(OsString::from(remote));
            if !branch.is_empty() {
                args.push(OsString::from(branch));
            }
        }
        args
    }

    /// Human-readable summary of the steps this publish configuration will run.
    pub fn summary_steps(&self) -> Vec<String> {
        let mut steps = Vec::new();
        if self.should_run_hugo_build() {
            let args = format_args(&self.hugo_args);
            if args.is_empty() {
                steps.push("hugo".into());
            } else {
                steps.push(format!("hugo {args}"));
            }
        }
        match self.mode {
            PublishMode::None => {}
            PublishMode::Git => {
                if self.git_push_built_files {
                    steps.push("git add (selected files + public/)".into());
                } else {
                    steps.push("git add (selected files)".into());
                }
                steps.push("git commit -m <message>".into());
                let push_args = self
                    .git_push_args()
                    .into_iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(" ");
                steps.push(format!("git {push_args}"));
            }
            PublishMode::HugoDeploy => {
                let deploy = self
                    .hugo_deploy_args()
                    .into_iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(" ");
                steps.push(format!("hugo {deploy}"));
            }
            PublishMode::CustomCommand => {
                let cmd = self.command.trim();
                let args = format_args(&self.command_args);
                if args.is_empty() {
                    steps.push(cmd.to_string());
                } else {
                    steps.push(format!("{cmd} {args}"));
                }
            }
        }
        steps
    }
}

/// Auto-detected project signals used to suggest a publish workflow.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PublishDetection {
    pub is_git_repo: bool,
    pub has_ci_build: bool,
    pub has_hugo_deployment: bool,
    pub detected_script: Option<String>,
    pub base_url: Option<String>,
}

impl PublishDetection {
    pub fn suggested_config(&self) -> Option<PublishConfig> {
        if self.has_hugo_deployment {
            return Some(PublishConfig {
                mode: PublishMode::HugoDeploy,
                run_hugo_build: true,
                ..PublishConfig::default()
            });
        }
        if let Some(script) = &self.detected_script {
            return Some(PublishConfig {
                mode: PublishMode::CustomCommand,
                run_hugo_build: false,
                command: script.clone(),
                ..PublishConfig::default()
            });
        }
        if self.is_git_repo {
            return Some(PublishConfig {
                mode: PublishMode::Git,
                run_hugo_build: false,
                git_push_built_files: false,
                ..PublishConfig::default()
            });
        }
        None
    }
}

/// One changed or untracked file reported by `git status --porcelain=v1 -z`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitStatusEntry {
    pub status: String,
    pub path: String,
    pub selected: bool,
}

pub fn config_path(project_root: &Path) -> PathBuf {
    project_root.join(PUBLISH_CONFIG_FILE)
}

pub fn load(project_root: &Path) -> Result<Option<PublishConfig>, String> {
    let path = config_path(project_root);
    match fs::read_to_string(&path) {
        Ok(content) => toml::from_str::<PublishConfig>(&content)
            .map(Some)
            .map_err(|err| format!("Could not parse {}: {err}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Could not read {}: {err}", path.display())),
    }
}

pub fn save(project_root: &Path, config: &PublishConfig) -> Result<PathBuf, String> {
    let path = config_path(project_root);
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() {
            return Err(format!("Refusing to overwrite symlink {}", path.display()));
        }
    }
    let body = toml::to_string_pretty(config)
        .map_err(|err| format!("Could not serialize publish config: {err}"))?;
    let content = format!("{CONFIG_HEADER}\n{body}");

    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = project_root.join(format!(
        ".cosmic-hugo.toml.tmp.{}.{}",
        std::process::id(),
        id
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|err| format!("Could not create temp file {}: {err}", temp.display()))?;
    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not write {}: {err}", path.display()));
    }
    drop(file);
    if let Err(err) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not save {}: {err}", path.display()));
    }
    Ok(path)
}

pub fn detect_project(project_root: &Path) -> PublishDetection {
    let is_git_repo = project_root.join(".git").exists();
    let has_ci_build = project_root.join("netlify.toml").is_file()
        || project_root.join("wrangler.toml").is_file()
        || project_root.join("vercel.json").is_file()
        || has_yaml_files(&project_root.join(".github/workflows"))
        || project_root.join(".gitlab-ci.yml").is_file();

    let (has_hugo_deployment, base_url) = inspect_hugo_toml(&project_root.join("hugo.toml"));

    let detected_script = [
        "./publish.sh",
        "./deploy.sh",
        "./scripts/publish.sh",
        "./scripts/deploy.sh",
    ]
    .iter()
    .find(|candidate| {
        let rel = candidate.trim_start_matches("./");
        project_root.join(rel).is_file()
    })
    .map(|s| (*s).to_string());

    PublishDetection {
        is_git_repo,
        has_ci_build,
        has_hugo_deployment,
        detected_script,
        base_url,
    }
}

fn has_yaml_files(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("yml" | "yaml")
            )
    })
}

fn inspect_hugo_toml(path: &Path) -> (bool, Option<String>) {
    let Ok(content) = fs::read_to_string(path) else {
        return (false, None);
    };
    let Ok(value) = toml::from_str::<toml::Value>(&content) else {
        return (false, None);
    };
    let has_deployment = value.get("deployment").is_some();
    let base_url = value
        .get("baseURL")
        .or_else(|| value.get("baseurl"))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        .map(ToOwned::to_owned);
    (has_deployment, base_url)
}

/// Parse a space-separated argument string with basic single/double quote support.
/// Returns arguments as separate strings (no shell execution).
pub fn parse_args(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            '\\' if in_double => {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    return Err("Trailing backslash in arguments.".into());
                }
                has_token = true;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }

    if in_single || in_double {
        return Err("Unclosed quote in arguments.".into());
    }
    if has_token {
        args.push(current);
    }
    Ok(args)
}

pub fn format_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.chars().any(char::is_whitespace) || arg.contains('"') {
                format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `git status --porcelain=v1 -z` output.
/// When `include_public` is false, entries under `public/` are unchecked by default.
pub fn parse_git_status_porcelain_z(output: &str, include_public: bool) -> Vec<GitStatusEntry> {
    let mut entries = Vec::new();
    let mut parts = output.split('\0').peekable();

    while let Some(record) = parts.next() {
        if record.len() < 4 {
            continue;
        }
        let status = record[..2].to_string();
        let path = record[3..].to_string();
        // Renames/copies (`R` or `C` in X or Y) emit a second NUL-terminated original path.
        if status.starts_with('R')
            || status.starts_with('C')
            || status.ends_with('R')
            || status.ends_with('C')
        {
            let _ = parts.next();
        }
        let is_public = path == "public" || path.starts_with("public/");
        let selected = include_public || !is_public;
        entries.push(GitStatusEntry {
            status,
            path,
            selected,
        });
    }

    entries
}

pub fn default_commit_message(current_post_title: Option<&str>) -> String {
    match current_post_title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => format!("Publish: {title}"),
        None => "Publish site updates".into(),
    }
}

/// Git-derived unpublished state for the open Hugo project.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UnpublishedState {
    /// Canonical paths of files with uncommitted or unpushed Git changes.
    pub files: HashSet<PathBuf>,
    /// True if there is any uncommitted change (excluding `public/` unless configured)
    /// or any unpushed commit ahead of upstream.
    pub has_any: bool,
}

/// Inspect uncommitted and unpushed Git changes off the UI thread.
/// Non-Git projects return an empty [`UnpublishedState`] without errors.
pub async fn detect_unpublished(
    project_root: PathBuf,
    generation: u64,
    include_public: bool,
) -> (PathBuf, u64, UnpublishedState) {
    if !project_root.join(".git").exists() {
        return (project_root, generation, UnpublishedState::default());
    }

    let mut state = UnpublishedState::default();

    let status_res = commands::run(CommandRequest {
        project_root: project_root.clone(),
        generation,
        operation_id: 0,
        program: "git".into(),
        args: vec![
            "status".into(),
            "--porcelain=v1".into(),
            "-z".into(),
            "--untracked-files=all".into(),
        ],
    })
    .await;

    if status_res.success {
        for entry in parse_git_status_porcelain_z(&status_res.stdout, include_public) {
            if entry.selected {
                state.has_any = true;
            }
            let is_public = entry.path == "public" || entry.path.starts_with("public/");
            if include_public || !is_public {
                state
                    .files
                    .insert(canonical(&project_root.join(&entry.path)));
            }
        }
    }

    let unpushed_res = commands::run(CommandRequest {
        project_root: project_root.clone(),
        generation,
        operation_id: 0,
        program: "git".into(),
        args: vec![
            "diff".into(),
            "--name-only".into(),
            "-z".into(),
            "@{u}..HEAD".into(),
        ],
    })
    .await;

    if unpushed_res.success {
        for rel in unpushed_res.stdout.split('\0').filter(|s| !s.is_empty()) {
            state.has_any = true;
            state.files.insert(canonical(&project_root.join(rel)));
        }
    }

    (project_root, generation, state)
}

/// Returns true if `post_path` (or any asset in its leaf bundle directory) is in `unpublished`.
pub fn post_has_unpublished_changes(post_path: &Path, unpublished: &HashSet<PathBuf>) -> bool {
    if unpublished.is_empty() {
        return false;
    }
    if unpublished.contains(post_path) {
        return true;
    }
    if post_path.file_name().and_then(|n| n.to_str()) == Some("index.md") {
        if let Some(bundle_dir) = post_path.parent() {
            return unpublished.iter().any(|path| path.starts_with(bundle_dir));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cosmic-hugo-publish-test-{}-{label}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn saves_and_loads_dotfile_roundtrip() {
        let dir = TempDir::new("roundtrip");
        assert_eq!(load(&dir.0).unwrap(), None);

        let cfg = PublishConfig {
            mode: PublishMode::Git,
            run_hugo_build: true,
            hugo_args: vec!["--gc".into(), "--minify".into()],
            git_push_built_files: true,
            git_remote: "origin".into(),
            git_branch: "main".into(),
            deploy_target: String::new(),
            command: String::new(),
            command_args: Vec::new(),
        };
        let saved = save(&dir.0, &cfg).unwrap();
        assert_eq!(saved, dir.0.join(".cosmic-hugo.toml"));
        assert_eq!(load(&dir.0).unwrap(), Some(cfg));
    }

    #[test]
    fn detects_git_ci_deployment_script_and_base_url() {
        let dir = TempDir::new("detect");
        fs::create_dir_all(dir.0.join(".git")).unwrap();
        fs::create_dir_all(dir.0.join(".github/workflows")).unwrap();
        fs::write(dir.0.join(".github/workflows/pages.yml"), "name: Pages").unwrap();
        fs::write(
            dir.0.join("hugo.toml"),
            "baseURL = 'https://example.org/'\n[deployment]\n[[deployment.targets]]\nname = 'prod'\n",
        )
        .unwrap();
        fs::write(dir.0.join("publish.sh"), "#!/bin/sh\n").unwrap();

        let detected = detect_project(&dir.0);
        assert!(detected.is_git_repo);
        assert!(detected.has_ci_build);
        assert!(detected.has_hugo_deployment);
        assert_eq!(detected.detected_script.as_deref(), Some("./publish.sh"));
        assert_eq!(detected.base_url.as_deref(), Some("https://example.org/"));
    }

    #[test]
    fn parses_and_formats_args_with_quotes() {
        let parsed = parse_args("--gc --minify --destination \"my site/out\" 'foo bar'").unwrap();
        assert_eq!(
            parsed,
            vec![
                "--gc",
                "--minify",
                "--destination",
                "my site/out",
                "foo bar"
            ]
        );
        let formatted = format_args(&parsed);
        assert_eq!(parse_args(&formatted).unwrap(), parsed);
        assert!(parse_args("--flag \"unclosed").is_err());
    }

    #[test]
    fn parses_porcelain_z_and_handles_public_and_renames() {
        let raw = " M content/posts/hello world.md\0?? public/index.html\0R  content/posts/new.md\0content/posts/old.md\0?? notes.md\0";
        let source_only = parse_git_status_porcelain_z(raw, false);
        assert_eq!(source_only.len(), 4);
        assert!(source_only[0].selected);
        assert_eq!(source_only[0].path, "content/posts/hello world.md");
        assert!(!source_only[1].selected);
        assert_eq!(source_only[1].path, "public/index.html");
        assert!(source_only[2].selected);
        assert_eq!(source_only[2].path, "content/posts/new.md");
        assert!(source_only[3].selected);

        let with_public = parse_git_status_porcelain_z(raw, true);
        assert!(with_public[1].selected);
    }

    #[test]
    fn matches_unpublished_post_and_leaf_bundle_assets() {
        let mut set = HashSet::new();
        set.insert(PathBuf::from("/site/content/posts/standalone.md"));
        set.insert(PathBuf::from("/site/content/posts/bundle/photo.png"));

        assert!(post_has_unpublished_changes(
            Path::new("/site/content/posts/standalone.md"),
            &set
        ));
        assert!(post_has_unpublished_changes(
            Path::new("/site/content/posts/bundle/index.md"),
            &set
        ));
        assert!(!post_has_unpublished_changes(
            Path::new("/site/content/posts/other.md"),
            &set
        ));
    }
}
