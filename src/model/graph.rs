use serde::{Deserialize, Serialize};

use super::{Language, SymbolDef, SymbolId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Calls,
    UsesType,
    Implements,
    Imports,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: SymbolId,
    pub to: SymbolId,
    pub kind: EdgeKind,
    pub confidence: f32,
    #[serde(default)]
    pub resolver: EdgeResolver,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EdgeResolver {
    #[default]
    Unknown,
    Heuristic,
    Lsp {
        server: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallResolutionStatus {
    Heuristic,
    Lsp,
    Mixed,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallResolution {
    pub language: Language,
    pub status: CallResolutionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeGraph {
    pub root_path: String,
    pub nodes: Vec<SymbolDef>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub call_resolution: Vec<CallResolution>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    In,
    Out,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubgraphQuery {
    pub symbol: String,
    pub depth: usize,
    pub direction: Direction,
}
