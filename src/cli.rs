use std::{num::NonZeroUsize, path::PathBuf};

use clap::{Parser, Subcommand, ValueEnum};

use crate::{
    config::ResolverMode,
    model::{Direction, Language},
};

#[derive(Parser)]
#[command(
    version,
    about = "Explore the structure and dependencies of C, C++, Rust and Go code"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Serve the interactive dependency graph and source viewer.
    Serve {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 3000)]
        port: u16,
        #[arg(long)]
        open: bool,
        #[command(flatten)]
        view: ServeView,
        #[command(flatten)]
        resolution: Resolution,
    },
    /// Print definitions and signatures without function bodies.
    Skeleton {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        lang: Option<Language>,
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
        #[arg(long)]
        no_comments: bool,
    },
    /// Trace callers and callees around a symbol.
    Subgraph {
        symbol: String,
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = 2)]
        depth: usize,
        #[arg(long, value_enum, default_value = "both")]
        direction: Direction,
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
        #[command(flatten)]
        resolution: Resolution,
    },
    /// Print a compact guide for coding agents.
    AgentGuide,
}

#[derive(clap::Args)]
pub struct ServeView {
    /// Show the graph without the source pane, with a link to Zed.
    #[arg(long)]
    pub graph_only: bool,
    /// Select a file relative to the analysis root when the graph opens.
    #[arg(long, value_name = "PATH")]
    pub focus_file: Option<String>,
    /// Select the innermost definition at this one-based line.
    #[arg(long, value_name = "LINE", requires = "focus_file")]
    pub focus_line: Option<NonZeroUsize>,
}

#[derive(clap::Args)]
pub struct Resolution {
    #[arg(long, value_enum)]
    pub resolver: Option<ResolverMode>,
    /// Enable heuristic fallback, or pass false to require LSP for every language
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    pub fallback_heuristic: Option<bool>,
}

impl Resolution {
    pub fn apply(&self, config: &mut crate::config::Config) {
        if let Some(mode) = self.resolver {
            config.resolver.default = mode;
        }
        if let Some(fallback) = self.fallback_heuristic {
            config.resolver.fallback_heuristic = fallback;
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    Text,
    Json,
}
