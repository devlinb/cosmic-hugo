// SPDX-License-Identifier: GPL-3.0

use anywho::anywho;
use cosmic::dialog::{ashpd::desktop::file_chooser::SelectedFiles, file_chooser::FileFilter};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

pub async fn load_file(path: PathBuf) -> Result<(PathBuf, Arc<String>), anywho::Error> {
    let contents = tokio::fs::read_to_string(&path)
        .await
        .map(Arc::new)
        .map_err(|e| anywho!("{}", e))?;

    Ok((path, contents))
}

pub async fn save_file(path: PathBuf, content: String) -> Result<PathBuf, anywho::Error> {
    let write_path = path.clone();
    tokio::task::spawn_blocking(move || atomic_write(&write_path, content))
        .await
        .map_err(|e| anywho!("File save worker failed: {}", e))??;

    Ok(path)
}

/// Replace a file without exposing a partially written document.
fn atomic_write(path: &Path, content: String) -> Result<(), anywho::Error> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let existing = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(anywho!(
                "Refusing to save through symlink: {}",
                path.display()
            ));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(anywho!("Refusing to replace non-file: {}", path.display()));
        }
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(anywho!("Failed to inspect {}: {}", path.display(), error)),
    };

    let mut temp_path = None;
    let mut temp_file = None;
    for _ in 0..100 {
        let id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".cosmic-hugo-{}-{}.tmp", std::process::id(), id));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => {
                temp_path = Some(candidate);
                temp_file = Some(file);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(anywho!(
                    "Failed to create temporary file beside {}: {}",
                    path.display(),
                    error
                ));
            }
        }
    }
    let temp_path = temp_path.ok_or_else(|| {
        anywho!(
            "Could not allocate a temporary file beside {}",
            path.display()
        )
    })?;
    let mut cleanup = TempFileCleanup(Some(temp_path.clone()));
    let mut temp_file = temp_file.expect("temporary path and file are created together");

    temp_file.write_all(content.as_bytes()).map_err(|e| {
        anywho!(
            "Failed to write temporary file for {}: {}",
            path.display(),
            e
        )
    })?;
    if let Some(metadata) = existing.as_ref() {
        temp_file
            .set_permissions(metadata.permissions())
            .map_err(|e| {
                anywho!(
                    "Failed to preserve permissions for {}: {}",
                    path.display(),
                    e
                )
            })?;
    }
    temp_file.sync_all().map_err(|e| {
        anywho!(
            "Failed to sync temporary file for {}: {}",
            path.display(),
            e
        )
    })?;
    drop(temp_file);

    // Recheck immediately before replacement so a target that became a symlink
    // while the temporary file was being written is rejected too.
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(anywho!(
                "Refusing to save through symlink: {}",
                path.display()
            ));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(anywho!("Refusing to replace non-file: {}", path.display()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(anywho!(
                "Failed to inspect {} before replacement: {}",
                path.display(),
                error
            ));
        }
    }

    fs::rename(&temp_path, path)
        .map_err(|e| anywho!("Failed to replace {}: {}", path.display(), e))?;
    cleanup.0 = None;
    fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|e| {
            anywho!(
                "Saved {} but failed to sync its directory: {}",
                path.display(),
                e
            )
        })?;
    Ok(())
}

struct TempFileCleanup(Option<PathBuf>);

impl Drop for TempFileCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn selected_file_path(uri: &url::Url) -> Option<String> {
    uri.to_file_path()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

pub async fn move_vault(new_path: PathBuf, old_path: PathBuf) -> Result<PathBuf, anywho::Error> {
    if !old_path.exists() {
        return Err(anywho!(
            "Source vault path does not exist: {}",
            old_path.display()
        ));
    }

    if !old_path.is_dir() {
        return Err(anywho!(
            "Source vault path is not a directory: {}",
            old_path.display()
        ));
    }

    // prevent moving the vault into one of its own subdirectories
    if new_path.starts_with(&old_path) {
        return Err(anywho!(
            "Destination '{}' is inside the current vault '{}'. Cannot move a vault into itself.",
            new_path.display(),
            old_path.display()
        ));
    }

    let destination = new_path.join("vault");

    // if destination.exists() {
    //     return Err(anywho!(
    //         "A folder named '{}' already exists at the destination: {}",
    //         vault_name.to_string_lossy(),
    //         new_path.display()
    //     ));
    // }

    tokio::fs::create_dir_all(&new_path)
        .await
        .map_err(|e| anywho!("Failed to create destination directory: {}", e))?;

    if tokio::fs::rename(&old_path, &destination).await.is_ok() {
        return Ok(destination);
    }

    // fall back to recursive copy + delete when different filesystems
    copy_dir_recursive(&old_path, &destination).await?;

    tokio::fs::remove_dir_all(&old_path)
        .await
        .map_err(|e| anywho!("Vault copied but failed to remove old location: {}", e))?;

    Ok(destination)
}

// Recursively copies a directory tree from `src` to `dst`.
async fn copy_dir_recursive(src: &PathBuf, dst: &PathBuf) -> Result<(), anywho::Error> {
    tokio::fs::create_dir_all(dst)
        .await
        .map_err(|e| anywho!("Failed to create directory {}: {}", dst.display(), e))?;

    let mut entries = tokio::fs::read_dir(src)
        .await
        .map_err(|e| anywho!("Failed to read directory {}: {}", src.display(), e))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|e| anywho!("Failed to read directory entry: {}", e))?
    {
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());

        let file_type = entry
            .file_type()
            .await
            .map_err(|e| anywho!("Failed to get file type for {}: {}", src_path.display(), e))?;

        if file_type.is_dir() {
            Box::pin(copy_dir_recursive(&src_path, &dst_path)).await?;
        } else if file_type.is_symlink() {
            let link_target = tokio::fs::read_link(&src_path)
                .await
                .map_err(|e| anywho!("Failed to read symlink {}: {}", src_path.display(), e))?;
            tokio::fs::symlink(link_target, &dst_path)
                .await
                .map_err(|e| anywho!("Failed to create symlink {}: {}", dst_path.display(), e))?;
        } else {
            tokio::fs::copy(&src_path, &dst_path).await.map_err(|e| {
                anywho!(
                    "Failed to copy {} to {}: {}",
                    src_path.display(),
                    dst_path.display(),
                    e
                )
            })?;
        }
    }

    Ok(())
}

/// Open a system dialog to select a markdown file, returns the selected file (if any)
pub async fn open_markdown_file_picker() -> Option<String> {
    let result = SelectedFiles::open_file()
        .title("Select Markdown File")
        .accept_label("Open")
        .modal(true)
        .multiple(false)
        .filter(
            FileFilter::new("Markdown Files")
                .glob("*.md")
                .glob("*.txt")
                .glob("*.MD"),
        )
        .send()
        .await
        .unwrap()
        .response();

    if let Ok(result) = result {
        result
            .uris()
            .iter()
            .filter_map(selected_file_path)
            .collect::<Vec<String>>()
            .first()
            .cloned()
    } else {
        None
    }
}

/// Open a system dialog to select where to save a markdown file, returns the selected file (if any)
pub async fn open_markdown_file_saver(vault_path: String) -> Option<String> {
    let result = SelectedFiles::save_file()
        .title("Save File")
        .accept_label("Save")
        .modal(true)
        .current_folder(vault_path)
        .unwrap_or_default()
        .filter(
            FileFilter::new("Markdown Files")
                .glob("*.md")
                .glob("*.txt")
                .glob("*.MD"),
        )
        .send()
        .await
        .unwrap()
        .response();

    if let Ok(result) = result {
        result
            .uris()
            .iter()
            .filter_map(selected_file_path)
            .collect::<Vec<String>>()
            .first()
            .cloned()
    } else {
        None
    }
}

/// Open a system dialog to select where to save a markdown file, returns the selected file (if any)
pub async fn open_pdf_file_saver() -> Option<String> {
    let result = SelectedFiles::save_file()
        .title("Save File")
        .accept_label("Save")
        .modal(true)
        .filter(FileFilter::new("PDF Files").glob("*.pdf"))
        .send()
        .await
        .unwrap()
        .response();

    if let Ok(result) = result {
        result
            .uris()
            .iter()
            .filter_map(selected_file_path)
            .collect::<Vec<String>>()
            .first()
            .cloned()
    } else {
        None
    }
}

/// Open a system dialog to select a folder
pub async fn open_folder_picker(vault_path: String) -> Option<String> {
    let result = SelectedFiles::open_file()
        .title("Pick Folder")
        .accept_label("Pick")
        .modal(true)
        .directory(true)
        .current_folder(vault_path)
        .unwrap_or_default()
        .send()
        .await
        .unwrap()
        .response();

    if let Ok(result) = result {
        result
            .uris()
            .iter()
            .filter_map(selected_file_path)
            .collect::<Vec<String>>()
            .first()
            .cloned()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::atomic_write;
    use std::{fs, path::PathBuf, sync::atomic::AtomicU64};

    static TEST_DIR_ID: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let id = TEST_DIR_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cosmic-hugo-files-test-{}-{}",
                std::process::id(),
                id
            ));
            fs::create_dir(&path).expect("create disposable test directory");
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn failed_symlink_save_preserves_target_and_cleans_temporary_file() {
        let dir = TestDir::new();
        let original = dir.0.join("original.md");
        let link = dir.0.join("link.md");
        fs::write(&original, "keep this source").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&original, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&original, &link).unwrap();

        assert!(atomic_write(&link, "replacement".to_owned()).is_err());
        assert_eq!(fs::read_to_string(original).unwrap(), "keep this source");
        assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn existing_file_permissions_are_preserved() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TestDir::new();
        let path = dir.0.join("post.md");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        atomic_write(&path, "new".to_owned()).unwrap();

        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn newly_created_file_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TestDir::new();
        let path = dir.0.join("new-post.md");

        atomic_write(&path, "new source".to_owned()).unwrap();

        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn percent_and_unicode_in_path_are_literal() {
        let dir = TestDir::new();
        let path = dir.0.join("100%20-café.md");

        atomic_write(&path, "literal path".to_owned()).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "literal path");
        assert!(!dir.0.join("100 -café.md").exists());
    }

    #[test]
    fn synthetic_hugo_toml_and_footnotes_remain_byte_exact() {
        let dir = TestDir::new();
        let path = dir.0.join("synthetic-post.md");
        let source = "+++\ntitle = \"A 100%20 Story\"\nunknown = { keep = true }\n+++\n\nA shortcode: {{</* note */>}}.\n\nText with a reference[^parents].\n\n[^parents]: First paragraph.\n\n    Second paragraph stays here.\n";

        atomic_write(&path, source.to_owned()).unwrap();

        assert_eq!(fs::read(&path).unwrap(), source.as_bytes());
    }
}
