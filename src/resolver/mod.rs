mod heuristic;
mod lsp;

use std::{collections::HashMap, path::Path};

use anyhow::Result;

use crate::{
    config::{Config, ResolverMode},
    model::{CodeGraph, Edge, FileSymbols, SymbolDef},
};

pub use heuristic::HeuristicResolver;
pub(crate) use heuristic::ReferenceIndex;
pub use lsp::LspResolver;

pub trait DependencyResolver {
    fn resolve(&self, root: &Path, files: &[FileSymbols]) -> Result<CodeGraph>;
}

pub fn resolve(
    root: &Path,
    files: &[FileSymbols],
    mode: ResolverMode,
    config: &Config,
) -> Result<CodeGraph> {
    match mode {
        ResolverMode::Heuristic => HeuristicResolver.resolve(root, files),
        ResolverMode::Lsp => LspResolver(&config.lsp).resolve_with_fallback(
            root,
            files,
            config.resolver.fallback_heuristic,
        ),
    }
}

fn deduplicate(nodes: &[SymbolDef], edges: impl IntoIterator<Item = Edge>) -> Vec<Edge> {
    let positions: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(index, def)| (&def.id, index))
        .collect();
    let mut unique = HashMap::new();
    for edge in edges {
        let key = (positions[&edge.from], positions[&edge.to], edge.kind);
        unique
            .entry(key)
            .and_modify(|existing: &mut Edge| {
                existing.confidence = existing.confidence.max(edge.confidence);
            })
            .or_insert(edge);
    }
    let mut ordered: Vec<_> = unique.into_iter().collect();
    ordered.sort_unstable_by_key(|(key, _)| *key);
    ordered.into_iter().map(|(_, edge)| edge).collect()
}
