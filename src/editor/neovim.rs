use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use crate::config::EditorConfig;

pub(super) async fn jump(
    path: &Path,
    config: &EditorConfig,
    line: usize,
) -> Result<Option<String>> {
    let command = config.nvim_command.trim();
    let command = if command.is_empty() { "nvim" } else { command };
    let configured_socket = config.nvim_socket.trim();
    let socket = if !configured_socket.is_empty() {
        Some(PathBuf::from(configured_socket))
    } else if let Some(socket) = std::env::var_os("NVIM").filter(|socket| !socket.is_empty()) {
        Some(PathBuf::from(socket))
    } else {
        let dirs = config.nvim_socket_dirs.clone();
        tokio::task::spawn_blocking(move || latest_socket(&dirs)).await?
    };

    let path = path.to_str().context("Neovim requires a UTF-8 path")?;
    let Some(socket) = socket else {
        return Ok(Some(format!(
            "{command} +{line} '{}'",
            path.replace('\'', "'\\''")
        )));
    };
    // Encode the filename as data so it cannot introduce Ex syntax or remote key notation.
    let points = path
        .chars()
        .map(|ch| (ch as u32).to_string())
        .collect::<Vec<_>>()
        .join(",");
    let keys =
        format!(r"<C-\><C-n>:execute 'edit +{line} ' .. fnameescape(list2str([{points}]))<CR>");
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new(command)
            .arg("--server")
            .arg(socket)
            .arg("--remote-send")
            .arg(keys)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("timed out contacting Neovim")?
    .with_context(|| format!("cannot start {command}"))?;
    ensure!(
        result.status.success(),
        "Neovim reported: {}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(None)
}

#[cfg(unix)]
fn socket_search_dirs(configured_dirs: &[String]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_dir = |path: PathBuf| {
        if !path.as_os_str().is_empty() && seen.insert(path.clone()) {
            dirs.push(path);
        }
    };
    if !configured_dirs.is_empty() {
        for dir in configured_dirs {
            push_dir(PathBuf::from(dir));
        }
        return dirs;
    }
    if let Some(dir) = std::env::var_os("TMPDIR") {
        push_dir(PathBuf::from(dir));
    }
    push_dir(std::env::temp_dir());
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        push_dir(PathBuf::from(dir));
    }
    push_dir(PathBuf::from("/tmp"));
    dirs
}

#[cfg(unix)]
fn latest_socket(configured_dirs: &[String]) -> Option<PathBuf> {
    use std::os::unix::fs::FileTypeExt;

    socket_search_dirs(configured_dirs)
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let kind = entry.file_type().ok()?;
            if !name.starts_with("nvim") || !name.ends_with(".sock") || !kind.is_socket() {
                return None;
            }
            let changed = entry.metadata().ok()?.modified().ok()?;
            Some((changed, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

#[cfg(not(unix))]
fn latest_socket(_configured_dirs: &[String]) -> Option<PathBuf> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn finds_latest_socket_in_configured_directory() {
        let temp = tempfile::tempdir().unwrap();
        let socket_path = temp.path().join("nvim.test.sock");
        let _listener = UnixListener::bind(&socket_path).unwrap();
        let found = latest_socket(&[temp.path().to_string_lossy().into_owned()]);
        assert_eq!(found, Some(socket_path));
    }
}
