mod neovim;
mod zed;

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::config::{EditorConfig, EditorKind};

#[derive(Debug, Serialize)]
pub struct OpenResult {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
}

pub async fn open(
    config: &EditorConfig,
    kind: EditorKind,
    path: &Path,
    line: usize,
    col: usize,
) -> Result<OpenResult> {
    let (uri, command) = match kind {
        EditorKind::Zed => (Some(zed::uri(path, &config.zed_ssh_host, line, col)?), None),
        EditorKind::Neovim => (None, neovim::jump(path, config, line).await?),
    };
    Ok(OpenResult {
        status: "ok",
        uri,
        command,
    })
}
