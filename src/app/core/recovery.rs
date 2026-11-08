// SPDX-License-Identifier: GPL-3.0

//! Single-slot crash recovery storage for an edited source document.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const APP_STATE_DIRECTORY: &str = "io.github.devlinb.CosmicHugo";
const RECOVERY_FILE: &str = "recovery.toml";

/// One unsaved document snapshot. `original` is retained for disk comparison.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecoveryRecord {
    pub path: Option<PathBuf>,
    pub original: String,
    pub edited: String,
}

/// Return the application's recovery directory, preferring the state location.
pub fn recovery_directory() -> PathBuf {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_STATE_DIRECTORY)
}

/// Atomically store the one recovery record in `dir`.
pub async fn store(dir: PathBuf, record: RecoveryRecord) -> Result<(), String> {
    ensure_private_directory(&dir).await?;
    let serialized = toml::to_string(&record)
        .map_err(|error| format!("Could not encode recovery data: {error}"))?;
    let path = dir.join(RECOVERY_FILE);
    crate::app::core::utils::files::save_file(path.clone(), serialized)
        .await
        .map_err(|error| format!("Could not save recovery data: {error}"))?;
    set_private_file_permissions(&path).await?;
    Ok(())
}

/// Load the current recovery record, if a slot has been written.
pub async fn load(dir: PathBuf) -> Result<Option<RecoveryRecord>, String> {
    ensure_existing_directory(&dir).await?;
    let path = dir.join(RECOVERY_FILE);
    let metadata = match tokio::fs::symlink_metadata(&path).await {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not inspect recovery data at {}: {error}",
                path.display()
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "Refusing to read recovery data from a non-regular file: {}",
            path.display()
        ));
    }
    let contents = tokio::fs::read_to_string(&path).await.map_err(|error| {
        format!(
            "Could not read recovery data at {}: {error}",
            path.display()
        )
    })?;
    toml::from_str(&contents).map(Some).map_err(|error| {
        format!(
            "Could not parse recovery data at {}: {error}",
            path.display()
        )
    })
}

/// Remove the recovery slot. Clearing a missing slot succeeds.
pub async fn clear(dir: PathBuf) -> Result<(), String> {
    ensure_existing_directory(&dir).await?;
    let path = dir.join(RECOVERY_FILE);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not clear recovery data at {}: {error}",
            path.display()
        )),
    }
}

async fn ensure_private_directory(dir: &Path) -> Result<(), String> {
    tokio::fs::create_dir_all(dir).await.map_err(|error| {
        format!(
            "Could not create recovery directory {}: {error}",
            dir.display()
        )
    })?;
    ensure_directory(dir).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .await
            .map_err(|error| {
                format!(
                    "Could not restrict recovery directory {} to mode 0700: {error}",
                    dir.display()
                )
            })?;
    }
    Ok(())
}

async fn ensure_existing_directory(dir: &Path) -> Result<(), String> {
    match tokio::fs::symlink_metadata(dir).await {
        Ok(_) => ensure_directory(dir).await,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not inspect recovery directory {}: {error}",
            dir.display()
        )),
    }
}

async fn ensure_directory(dir: &Path) -> Result<(), String> {
    let metadata = tokio::fs::symlink_metadata(dir).await.map_err(|error| {
        format!(
            "Could not inspect recovery directory {}: {error}",
            dir.display()
        )
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "Recovery path is not a real directory: {}",
            dir.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
async fn set_private_file_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .await
        .map_err(|error| {
            format!(
                "Could not restrict recovery file {} to mode 0600: {error}",
                path.display()
            )
        })
}

#[cfg(not(unix))]
async fn set_private_file_permissions(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{RecoveryRecord, clear, load, store};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cosmic-hugo-recovery-test-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create disposable recovery test directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn round_trips_unicode_and_markdown_footnotes() {
        let root = TempDir::new();
        let dir = root.path().join("app state");
        let record = RecoveryRecord {
            path: Some(PathBuf::from("content/posts/café.md")),
            original: "# Café\n\n[^note]: first paragraph\n\n    second paragraph\n".into(),
            edited:
                "# Café ✨\n\n[^note]: first paragraph\n\n    second paragraph\n\n[link][^note]\n"
                    .into(),
        };

        store(dir.clone(), record.clone()).await.unwrap();
        assert_eq!(load(dir.clone()).await.unwrap(), Some(record));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(dir.join("recovery.toml"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[tokio::test]
    async fn missing_slot_and_clear_are_clean() {
        let root = TempDir::new();
        let dir = root.path().join("not-created-yet");
        assert_eq!(load(dir.clone()).await.unwrap(), None);
        clear(dir.clone()).await.unwrap();
        assert!(!dir.exists());

        store(
            dir.clone(),
            RecoveryRecord {
                path: None,
                original: "old".into(),
                edited: "new".into(),
            },
        )
        .await
        .unwrap();
        clear(dir.clone()).await.unwrap();
        assert_eq!(load(dir).await.unwrap(), None);
    }
}
