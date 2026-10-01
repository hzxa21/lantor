use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::SqlitePool;
use tokio::io::AsyncReadExt;

const PREVIEW_LIMIT: u64 = 256 * 1024;

#[derive(Serialize)]
pub(crate) struct FilePreview {
    path: String,
    name: String,
    content: Option<String>,
    truncated: bool,
}

// Use the same roots for previews and downloads. Never infer a root from a
// requested path, and canonicalize both sides to reject symlink escapes.
pub(crate) async fn allowed_roots(pool: &SqlitePool) -> Result<Vec<PathBuf>, String> {
    let workspaces: Vec<String> = sqlx::query_scalar(
        "select working_directory from agents where trim(working_directory) <> ''",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    let mut roots: Vec<PathBuf> = workspaces.into_iter().map(PathBuf::from).collect();
    if let Ok(cwd) = std::env::current_dir() {
        // A service started at / must not expose the entire filesystem.
        if cwd.parent().is_some() {
            roots.push(cwd);
        }
    }
    if let Some(paths) = std::env::var_os("LANTOR_FILE_ROOTS") {
        roots.extend(std::env::split_paths(&paths).filter(|p| p.is_absolute()));
    }
    Ok(roots)
}

pub(crate) async fn open_allowed_file(
    path: &str,
    roots: &[PathBuf],
) -> Result<(PathBuf, tokio::fs::File), String> {
    let requested = Path::new(path);
    if !requested.is_absolute() {
        return Err("File path must be absolute".into());
    }
    let canonical = tokio::fs::canonicalize(requested)
        .await
        .map_err(|_| "File is unavailable or no longer exists".to_owned())?;
    let mut allowed = false;
    for root in roots {
        if let Ok(root) = tokio::fs::canonicalize(root).await {
            if root.parent().is_some() && canonical.starts_with(root) {
                allowed = true;
                break;
            }
        }
    }
    if !allowed {
        return Err("File is outside the allowed workspaces and project directories. Configure LANTOR_FILE_ROOTS on the server or share the file as an attachment.".into());
    }
    // Check before opening so FIFOs/devices cannot block a request.
    if !tokio::fs::metadata(&canonical)
        .await
        .map_err(|e| e.to_string())?
        .is_file()
    {
        return Err("Path is not a regular file".into());
    }
    let file = tokio::fs::File::open(&canonical)
        .await
        .map_err(|_| "File cannot be read".to_owned())?;
    Ok((canonical, file))
}

pub(crate) async fn preview(path: PathBuf, file: tokio::fs::File) -> Result<FilePreview, String> {
    let mut bytes = Vec::new();
    file.take(PREVIEW_LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    let truncated = bytes.len() > PREVIEW_LIMIT as usize;
    bytes.truncate(PREVIEW_LIMIT as usize);
    let content = if bytes.contains(&0) {
        None
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => Some(text),
            Err(error) if truncated && error.utf8_error().error_len().is_none() => {
                let valid = error.utf8_error().valid_up_to();
                Some(
                    String::from_utf8(error.into_bytes()[..valid].to_vec())
                        .expect("valid UTF-8 prefix"),
                )
            }
            Err(_) => None,
        }
    };
    Ok(FilePreview {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: path.to_string_lossy().into_owned(),
        content,
        truncated,
    })
}

#[cfg(test)]
#[path = "tests/local_files.rs"]
mod tests;
