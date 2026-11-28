use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Write,
};

use anyhow::{Result, ensure};

use crate::{
    cli::Format,
    model::{
        CallResolutionStatus, CodeGraph, Direction, EdgeKind, EdgeResolver, SubgraphQuery, SymbolId,
    },
};

pub fn extract(graph: CodeGraph, query: &SubgraphQuery) -> Result<CodeGraph> {
    ensure!(!query.symbol.is_empty(), "symbol query must not be empty");
    let exact: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.qualified_name == query.symbol || node.id.0 == query.symbol)
        .collect();
    let roots: Vec<_> = if exact.is_empty() {
        graph
            .nodes
            .iter()
            .filter(|node| node.qualified_name.contains(&query.symbol))
            .collect()
    } else {
        exact
    };
    ensure!(!roots.is_empty(), "no symbol matches {:?}", query.symbol);
    let roots: Vec<_> = roots.into_iter().map(|node| &node.id).collect();
    let mut incoming = HashMap::<_, Vec<_>>::new();
    let mut outgoing = HashMap::<_, Vec<_>>::new();
    for edge in graph
        .edges
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Calls)
    {
        incoming.entry(&edge.to).or_default().push(&edge.from);
        outgoing.entry(&edge.from).or_default().push(&edge.to);
    }

    let mut selected = HashSet::new();
    if matches!(query.direction, Direction::In | Direction::Both) {
        selected.extend(reachable(&incoming, &roots, query.depth));
    }
    if matches!(query.direction, Direction::Out | Direction::Both) {
        selected.extend(reachable(&outgoing, &roots, query.depth));
    }
    let selected: HashSet<_> = selected.into_iter().cloned().collect();
    let mut nodes = graph.nodes;
    nodes.retain(|node| selected.contains(&node.id));
    for node in &mut nodes {
        if node
            .parent
            .as_ref()
            .is_some_and(|parent| !selected.contains(parent))
        {
            node.parent = None;
        }
        node.children.retain(|child| selected.contains(child));
    }
    let mut edges = graph.edges;
    edges.retain(|edge| selected.contains(&edge.from) && selected.contains(&edge.to));
    let languages: HashSet<_> = nodes.iter().map(|node| node.language).collect();
    let mut call_resolution = graph.call_resolution;
    call_resolution.retain(|row| languages.contains(&row.language));
    Ok(CodeGraph {
        root_path: graph.root_path,
        nodes,
        edges,
        call_resolution,
    })
}

fn reachable<'a>(
    map: &HashMap<&'a SymbolId, Vec<&'a SymbolId>>,
    roots: &[&'a SymbolId],
    depth: usize,
) -> HashSet<&'a SymbolId> {
    let mut visited: HashSet<_> = roots.iter().copied().collect();
    let mut queue: VecDeque<_> = roots.iter().map(|&id| (id, 0)).collect();
    while let Some((node, distance)) = queue.pop_front() {
        if distance == depth {
            continue;
        }
        for &neighbor in map.get(node).into_iter().flatten() {
            if visited.insert(neighbor) {
                queue.push_back((neighbor, distance + 1));
            }
        }
    }
    visited
}

pub fn write(mut out: impl Write, graph: &CodeGraph, format: Format) -> Result<()> {
    match format {
        Format::Json => {
            serde_json::to_writer(&mut out, graph)?;
            writeln!(out)?;
        }
        Format::Text => {
            for row in &graph.call_resolution {
                let server = row.server.as_deref().unwrap_or("language server");
                let outcome = match row.status {
                    CallResolutionStatus::Heuristic if row.error.is_some() => {
                        format!("heuristic ({server} failed)")
                    }
                    CallResolutionStatus::Heuristic => "heuristic".into(),
                    CallResolutionStatus::Lsp => server.into(),
                    CallResolutionStatus::Mixed => format!("{server} and heuristic"),
                    CallResolutionStatus::Unavailable => format!("unresolved ({server})"),
                };
                writeln!(out, "{} calls  {outcome}", row.language.label())?;
            }
            for def in &graph.nodes {
                writeln!(
                    out,
                    "{}  {}:{}-{}",
                    def.qualified_name, def.file_path, def.span.start_line, def.span.end_line
                )?;
            }
            let names: HashMap<_, _> = graph
                .nodes
                .iter()
                .map(|def| (&def.id, &def.qualified_name))
                .collect();
            for edge in &graph.edges {
                let resolver = match &edge.resolver {
                    EdgeResolver::Unknown => "unknown",
                    EdgeResolver::Heuristic => "heuristic",
                    EdgeResolver::Lsp { server } => server,
                };
                writeln!(
                    out,
                    "{} -> {}  {:?} {:.2}  {resolver}",
                    names[&edge.from], names[&edge.to], edge.kind, edge.confidence
                )?;
            }
        }
    }
    Ok(())
}
