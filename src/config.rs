use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub resolver: ResolverConfig,
    pub lsp: LspConfig,
    pub editor: EditorConfig,
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Deserialize,
    serde::Serialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum ResolverMode {
    #[default]
    Heuristic,
    Lsp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ResolverConfig {
    pub default: ResolverMode,
    pub fallback_heuristic: bool,
}

impl Default for ResolverConfig {
    fn default() -> Self {
        Self {
            default: ResolverMode::Heuristic,
            fallback_heuristic: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LspConfig {
    pub rust: Vec<String>,
    pub rust_exclude: Option<Vec<String>>,
    pub cpp: Vec<String>,
    pub go: Vec<String>,
    pub typescript: Vec<String>,
    pub tsserver_path: Option<String>,
    pub python: Vec<String>,
    pub swift: Vec<String>,
    pub kotlin: Vec<String>,
    pub startup_timeout_secs: u64,
    pub request_timeout_secs: u64,
    pub analysis_timeout_secs: u64,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            rust: vec!["rust-analyzer".into()],
            rust_exclude: None,
            cpp: vec!["clangd".into()],
            go: vec!["gopls".into()],
            typescript: vec!["typescript-language-server".into(), "--stdio".into()],
            tsserver_path: None,
            python: vec!["pyright-langserver".into(), "--stdio".into()],
            swift: vec!["sourcekit-lsp".into()],
            kotlin: vec!["kotlin-lsp".into(), "--stdio".into()],
            startup_timeout_secs: 300,
            request_timeout_secs: 30,
            analysis_timeout_secs: 120,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditorKind {
    #[default]
    Zed,
    Neovim,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorConfig {
    #[serde(rename = "type")]
    pub kind: EditorKind,
    pub zed_ssh_host: String,
    pub nvim_command: String,
    pub nvim_socket: String,
    pub nvim_socket_dirs: Vec<String>,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            kind: EditorKind::default(),
            zed_ssh_host: String::new(),
            nvim_command: "nvim".into(),
            nvim_socket: String::new(),
            nvim_socket_dirs: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(root: &Path) -> Result<Self, ConfigError> {
        let user_dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        let user = user_dir.map(|dir| dir.join("cgraph/config.toml"));
        Self::load_paths(user.as_deref(), &root.join(".cgraph.toml"))
    }

    fn load_paths(user: Option<&Path>, project: &Path) -> Result<Self, ConfigError> {
        let mut merged = toml::Table::new();
        for path in user.into_iter().chain([project]) {
            let input = match std::fs::read_to_string(path) {
                Ok(input) => input,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    return Err(ConfigError::Read {
                        path: path.into(),
                        source,
                    });
                }
            };
            let table: toml::Table = input.parse().map_err(|source| ConfigError::Parse {
                path: path.into(),
                source,
            })?;
            // Validate each source separately so config errors identify the right file.
            let _: Self = table
                .clone()
                .try_into()
                .map_err(|source| ConfigError::Parse {
                    path: path.into(),
                    source,
                })?;
            for (section, value) in table {
                match (merged.get_mut(&section), value) {
                    (Some(toml::Value::Table(base)), toml::Value::Table(overrides)) => {
                        base.extend(overrides)
                    }
                    (_, value) => {
                        merged.insert(section, value);
                    }
                }
            }
        }
        merged.try_into().map_err(|source| ConfigError::Parse {
            path: project.into(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_project_over_user_over_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.toml");
        let project = temp.path().join(".cgraph.toml");
        std::fs::write(
            &user,
            "[resolver]\ndefault = 'lsp'\nfallback_heuristic = false\n[lsp]\nrust_exclude = ['cache']\nstartup_timeout_secs = 180\n[editor]\nnvim_command = 'nvim-qt'",
        )
        .unwrap();
        std::fs::write(
            &project,
            "[resolver]\ndefault = 'heuristic'\n[lsp]\nrust_exclude = []\ntsserver_path = '/custom/tsserver.js'\n[editor]\nnvim_socket_dirs = ['/run/user/1000']",
        )
        .unwrap();
        let config = Config::load_paths(Some(&user), &project).unwrap();
        assert_eq!(config.resolver.default, ResolverMode::Heuristic);
        assert!(!config.resolver.fallback_heuristic);
        assert_eq!(config.lsp.go, ["gopls"]);
        assert_eq!(config.lsp.rust_exclude, Some(Vec::new()));
        assert_eq!(config.lsp.startup_timeout_secs, 180);
        assert_eq!(config.lsp.request_timeout_secs, 30);
        assert_eq!(config.lsp.analysis_timeout_secs, 120);
        assert_eq!(
            config.lsp.tsserver_path.as_deref(),
            Some("/custom/tsserver.js")
        );
        assert_eq!(config.editor.nvim_command, "nvim-qt");
        assert_eq!(config.editor.nvim_socket_dirs, ["/run/user/1000"]);
    }

    #[test]
    fn defaults_when_no_config_files_exist() {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::load_paths(None, &temp.path().join("missing.toml")).unwrap();
        assert_eq!(config.editor.nvim_command, "nvim");
        assert!(config.editor.nvim_socket_dirs.is_empty());
        assert_eq!(config.lsp.startup_timeout_secs, 300);
        assert_eq!(config.lsp.request_timeout_secs, 30);
        assert_eq!(config.lsp.analysis_timeout_secs, 120);
        assert!(config.lsp.tsserver_path.is_none());
    }
}
