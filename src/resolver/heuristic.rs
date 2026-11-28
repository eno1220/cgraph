use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

use anyhow::Result;

use crate::model::{
    CallResolution, CallResolutionStatus, CodeGraph, Edge, EdgeKind, EdgeResolver, FileSymbols,
    Language, Span, SymbolDef, SymbolId, SymbolKind,
};

use super::{DependencyResolver, deduplicate};

pub struct HeuristicResolver;

pub(crate) struct ResolvedReference {
    pub span: Span,
    pub target: SymbolId,
}

pub(crate) type ReferenceIndex = HashMap<String, Vec<ResolvedReference>>;

struct Match {
    index: usize,
    confidence: f32,
    linkable: bool,
}

struct Index<'a> {
    nodes: &'a [SymbolDef],
    names: HashMap<&'a str, Vec<usize>>,
    imports: HashMap<&'a str, HashSet<&'a str>>,
    kotlin_packages: HashMap<&'a str, (&'a str, HashSet<&'a str>)>,
}

impl DependencyResolver for HeuristicResolver {
    fn resolve(&self, root: &Path, files: &[FileSymbols]) -> Result<CodeGraph> {
        Ok(Self::resolve_graph(root, files, |_, _| {}))
    }
}

impl HeuristicResolver {
    pub(crate) fn with_references(
        root: &Path,
        files: &[FileSymbols],
    ) -> (CodeGraph, ReferenceIndex) {
        let mut references = ReferenceIndex::new();
        let graph = Self::resolve_graph(root, files, |path, reference| {
            references
                .entry(path.to_owned())
                .or_default()
                .push(reference);
        });
        (graph, references)
    }

    fn resolve_graph(
        root: &Path,
        files: &[FileSymbols],
        mut record: impl FnMut(&str, ResolvedReference),
    ) -> CodeGraph {
        let mut nodes: Vec<_> = files.iter().flat_map(|file| file.symbols.clone()).collect();
        nodes.sort_by(|a, b| {
            (&a.file_path, a.span.start_byte, &a.id).cmp(&(&b.file_path, b.span.start_byte, &b.id))
        });
        let parents: Vec<_> = {
            let index = Index::new(&nodes, files);
            nodes
                .iter()
                .enumerate()
                .filter_map(|(child, node)| {
                    let owner = node.qualified_name.rsplit_once("::")?.0;
                    let current = node.parent.as_ref()?;
                    if !matches!(node.kind, SymbolKind::Method | SymbolKind::Function)
                        || index.nodes[*index.names.get(current.0.as_str())?.first()?]
                            .qualified_name
                            == owner
                    {
                        return None;
                    }
                    index
                        .find(node, owner, EdgeKind::UsesType)
                        .map(|parent| (child, parent.index))
                })
                .collect()
        };
        for (child, parent) in parents {
            let child_id = nodes[child].id.clone();
            let parent_id = nodes[parent].id.clone();
            if let Some(old_parent) = nodes[child].parent.replace(parent_id)
                && let Some(old) = nodes.iter_mut().find(|node| node.id == old_parent)
            {
                old.children.retain(|id| id != &child_id);
            }
            nodes[parent].children.push(child_id);
            if nodes[child].language == Language::Cpp {
                nodes[child].kind = SymbolKind::Method;
            }
        }

        let index = Index::new(&nodes, files);
        let mut edges = Vec::new();
        for file in files {
            for reference in &file.references {
                let Some(&source) = index
                    .names
                    .get(reference.from_symbol.0.as_str())
                    .and_then(|items| items.first())
                else {
                    continue;
                };
                let from = &nodes[source];
                let (from, target) = if reference.kind == EdgeKind::Implements
                    && let Some((owner, target)) = reference.target_name.split_once('|')
                {
                    let Some(owner) = index.find(from, owner, EdgeKind::UsesType) else {
                        continue;
                    };
                    (&nodes[owner.index], target)
                } else {
                    (from, reference.target_name.as_str())
                };
                if let Some(resolved) = index.find(from, target, reference.kind) {
                    let to = &nodes[resolved.index];
                    if reference.kind == EdgeKind::Imports && from.file_path == to.file_path {
                        continue;
                    }
                    if resolved.linkable
                        && matches!(
                            reference.kind,
                            EdgeKind::Calls | EdgeKind::UsesType | EdgeKind::Implements
                        )
                    {
                        record(
                            &file.file_path,
                            ResolvedReference {
                                span: reference.span,
                                target: to.id.clone(),
                            },
                        );
                    }
                    edges.push(Edge {
                        from: from.id.clone(),
                        to: to.id.clone(),
                        kind: reference.kind,
                        confidence: resolved.confidence,
                        resolver: EdgeResolver::Heuristic,
                    });
                }
            }
        }
        let edges = deduplicate(&nodes, edges);
        let call_resolution = files
            .iter()
            .map(|file| file.language)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|language| CallResolution {
                language,
                status: CallResolutionStatus::Heuristic,
                server: None,
                error: None,
            })
            .collect();
        CodeGraph {
            root_path: root.to_string_lossy().into_owned(),
            nodes,
            edges,
            call_resolution,
        }
    }
}

impl<'a> Index<'a> {
    fn new(nodes: &'a [SymbolDef], files: &'a [FileSymbols]) -> Self {
        let mut names = HashMap::<_, Vec<_>>::new();
        let mut files_by_component = HashMap::<_, Vec<_>>::new();
        for (index, node) in nodes.iter().enumerate() {
            for key in [&node.name, &node.id.0] {
                names.entry(key.as_str()).or_default().push(index);
            }
            if node.parent.is_none() {
                let path = Path::new(&node.file_path);
                for part in path
                    .iter()
                    .filter_map(|part| part.to_str())
                    .chain(path.file_stem().and_then(|part| part.to_str()))
                {
                    files_by_component
                        .entry(part)
                        .or_default()
                        .push(node.file_path.as_str());
                }
            }
        }
        let mut kotlin_packages = HashMap::new();
        for file in files
            .iter()
            .filter(|file| file.language == Language::Kotlin)
        {
            let Some(package) = file
                .symbols
                .get(1)
                .filter(|node| node.kind == SymbolKind::Module)
            else {
                continue;
            };
            let members: HashSet<_> = file
                .symbols
                .iter()
                .filter(|node| node.parent.as_ref() == Some(&package.id))
                .map(|node| node.name.as_str())
                .collect();
            let path = file.file_path.as_str();
            for key in package.name.split('.').chain(members.iter().copied()) {
                files_by_component.entry(key).or_default().push(path);
            }
            kotlin_packages.insert(path, (package.name.as_str(), members));
        }
        let imports = files
            .iter()
            .map(|file| {
                (
                    file.file_path.as_str(),
                    file.imports
                        .iter()
                        .flat_map(|import| {
                            import
                                .split(|ch: char| {
                                    matches!(ch, ':' | '/' | '{' | '}' | ',')
                                        || (ch == '.'
                                            && matches!(
                                                file.language,
                                                Language::Python
                                                    | Language::Swift
                                                    | Language::Kotlin
                                            ))
                                        || ch.is_whitespace()
                                })
                                .chain(match file.language {
                                    Language::Python if import.bytes().all(|byte| byte == b'.') => {
                                        Some("__init__")
                                    }
                                    Language::Javascript | Language::Typescript
                                        if import.ends_with('/') =>
                                    {
                                        Some("index")
                                    }
                                    _ => None,
                                })
                                .flat_map(|part| {
                                    let stem = file
                                        .language
                                        .is_ecmascript()
                                        .then(|| {
                                            Path::new(part)
                                                .file_stem()
                                                .and_then(|stem| stem.to_str())
                                        })
                                        .flatten();
                                    [Some(part), stem].into_iter().flatten().flat_map(|key| {
                                        files_by_component.get(key).into_iter().flatten().copied()
                                    })
                                })
                                .filter(|candidate| {
                                    import_matches(
                                        &file.file_path,
                                        import,
                                        candidate,
                                        file.language,
                                        kotlin_packages.get(candidate),
                                    )
                                })
                        })
                        .collect(),
                )
            })
            .collect();
        Self {
            nodes,
            names,
            imports,
            kotlin_packages,
        }
    }

    fn find(&self, from: &SymbolDef, target: &str, kind: EdgeKind) -> Option<Match> {
        if kind == EdgeKind::Imports {
            return self
                .imports
                .get(from.file_path.as_str())?
                .iter()
                .filter(|path| {
                    **path != from.file_path
                        && import_matches(
                            &from.file_path,
                            target,
                            path,
                            from.language,
                            self.kotlin_packages.get(*path),
                        )
                })
                .min_by_key(|path| (distance(&from.file_path, path), **path))
                .and_then(|path| {
                    self.names.get(path).map(|nodes| Match {
                        index: nodes[0],
                        confidence: 0.80,
                        linkable: false,
                    })
                });
        }

        let normalized = normalize(target);
        let (qualifier, leaf) = normalized.rsplit_once("::").unwrap_or(("", &normalized));
        let source_scope = from
            .qualified_name
            .rsplit_once("::")
            .map_or("", |(scope, _)| scope);
        let receiver_is_self = matches!(
            (from.language, qualifier),
            (
                Language::Javascript | Language::Typescript | Language::Kotlin,
                "this"
            ) | (Language::Python, "self" | "cls")
                | (Language::Swift, "self" | "Self")
        ) && from.kind == SymbolKind::Method;
        let receiver_name = receiver_is_self.then(|| format!("{source_scope}::{leaf}"));
        let qualified = receiver_name.as_deref().unwrap_or_else(|| {
            normalized
                .trim_start_matches("crate::")
                .trim_start_matches("self::")
        });
        let mut candidates: Vec<_> = self
            .names
            .get(leaf)?
            .iter()
            .copied()
            .filter(|&index| {
                let node = &self.nodes[index];
                let same_language = from.language == node.language
                    || (from.language.is_ecmascript() && node.language.is_ecmascript())
                    || matches!(
                        (from.language, node.language),
                        (Language::C, Language::Cpp) | (Language::Cpp, Language::C)
                    );
                same_language
                    && match kind {
                        EdgeKind::Calls => matches!(
                            node.kind,
                            SymbolKind::Function | SymbolKind::Method | SymbolKind::Macro
                        ),
                        EdgeKind::UsesType | EdgeKind::Implements => {
                            is_type(node.kind) && node.id != from.id
                        }
                        EdgeKind::Imports => false,
                    }
            })
            .collect();
        let mut explicitly_matched = false;
        if !qualifier.is_empty() && (qualifier != "Self" || receiver_is_self) {
            let explicit: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|&index| {
                    let name = &self.nodes[index].qualified_name;
                    name == qualified
                        || name
                            .strip_suffix(qualified)
                            .is_some_and(|prefix| prefix.ends_with("::"))
                })
                .collect();
            if !explicit.is_empty() {
                explicitly_matched = true;
                candidates = explicit;
            }
        }

        let rank = |index: usize| {
            let node = &self.nodes[index];
            let scope = node
                .qualified_name
                .rsplit_once("::")
                .map_or("", |(scope, _)| scope);
            let imported = self
                .imports
                .get(from.file_path.as_str())
                .is_some_and(|files| files.contains(node.file_path.as_str()));
            if node.file_path == from.file_path {
                if source_scope == scope || qualifier == scope {
                    0
                } else {
                    1
                }
            } else if imported && is_public(node) {
                2
            } else {
                3
            }
        };
        let &best = candidates.iter().min_by_key(|&&index| {
            let def = &self.nodes[index];
            (
                rank(index),
                is_declaration(def),
                distance(&from.file_path, &def.file_path),
                index,
            )
        })?;
        let best_rank = rank(best);
        let confidence = match best_rank {
            0 | 1 => 0.95,
            2 => 0.80,
            _ if candidates.len() == 1 => 0.65,
            _ => 0.50,
        };
        // Resolve a matching C/C++ prototype to its definition when one is unambiguous.
        let selected = if kind == EdgeKind::Calls
            && is_declaration(&self.nodes[best])
            && matches!(from.language, Language::C | Language::Cpp)
        {
            let prototype = &self.nodes[best];
            let mut definitions = candidates.iter().copied().filter(|&index| {
                let def = &self.nodes[index];
                def.qualified_name == prototype.qualified_name && !is_declaration(def)
            });
            match (definitions.next(), definitions.next()) {
                (Some(definition), None) => definition,
                _ => best,
            }
        } else {
            best
        };
        let destination = &self.nodes[selected];
        let same_owner = from.kind == SymbolKind::Method
            && destination.kind == SymbolKind::Method
            && destination
                .qualified_name
                .rsplit_once("::")
                .is_some_and(|(owner, _)| owner == source_scope);
        let explicit_receiver = matches!(qualifier, "Self" | "self" | "this") && same_owner;
        let bare_name = qualifier.is_empty()
            && (destination.kind != SymbolKind::Method
                || (matches!(
                    from.language,
                    Language::Cpp | Language::Swift | Language::Kotlin
                ) && same_owner));
        let rust_module = from.language == Language::Rust
            && best_rank == 2
            && destination.qualified_name == leaf
            && rust_module_matches(qualifier, &destination.file_path);
        let unique_in_rank = candidates.iter().copied().all(|candidate| {
            let other = &self.nodes[candidate];
            candidate == selected
                || rank(candidate) != best_rank
                || (kind == EdgeKind::Calls
                    && matches!(from.language, Language::C | Language::Cpp)
                    && other.qualified_name == destination.qualified_name
                    && is_declaration(other)
                    && !is_declaration(destination)
                    && other.signature.trim_end_matches(';').trim_end() == destination.signature)
        });
        let linkable = unique_in_rank
            && confidence > 0.50
            && (bare_name || explicitly_matched || explicit_receiver || rust_module)
            && destination.kind != SymbolKind::Macro;
        Some(Match {
            index: selected,
            confidence,
            linkable,
        })
    }
}

fn rust_module_matches(qualifier: &str, file: &str) -> bool {
    let qualifier = qualifier
        .trim_start_matches("crate::")
        .trim_start_matches("self::");
    if qualifier.is_empty() {
        return false;
    }
    let module: PathBuf = qualifier.split("::").collect();
    let file = Path::new(file);
    if file.file_name().is_some_and(|name| name == "mod.rs") {
        file.parent()
            .is_some_and(|parent| parent.ends_with(&module))
    } else {
        file.with_extension("").ends_with(&module)
    }
}

fn is_type(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Struct
            | SymbolKind::Class
            | SymbolKind::Enum
            | SymbolKind::Trait
            | SymbolKind::TypeAlias
    )
}

fn normalize(target: &str) -> String {
    target
        .trim()
        .trim_start_matches("::")
        .replace("->", "::")
        .replace('.', "::")
        .split_whitespace()
        .collect()
}

fn is_public(node: &SymbolDef) -> bool {
    match node.language {
        Language::Go => node.name.chars().next().is_some_and(char::is_uppercase),
        Language::Rust => node.signature.starts_with("pub ") || node.signature.starts_with("pub("),
        Language::C | Language::Cpp => !node
            .signature
            .split_whitespace()
            .any(|word| word == "static"),
        Language::Javascript | Language::Typescript => node.signature.starts_with("export "),
        Language::Python => !node.name.starts_with('_'),
        Language::Swift | Language::Kotlin => !node
            .signature
            .split_whitespace()
            .take_while(|word| {
                !matches!(
                    *word,
                    "func" | "fun" | "class" | "struct" | "object" | "enum"
                )
            })
            .any(|word| matches!(word, "private" | "fileprivate")),
    }
}

fn is_declaration(node: &SymbolDef) -> bool {
    node.signature.ends_with(';')
}

fn distance(from: &str, to: &str) -> usize {
    let from = Path::new(from).parent().unwrap_or(Path::new(""));
    let to = Path::new(to).parent().unwrap_or(Path::new(""));
    let common = from
        .components()
        .zip(to.components())
        .take_while(|(a, b)| a == b)
        .count();
    from.components().count() + to.components().count() - 2 * common
}

fn import_matches(
    source: &str,
    import: &str,
    candidate: &str,
    language: Language,
    kotlin_package: Option<&(&str, HashSet<&str>)>,
) -> bool {
    let candidate = Path::new(candidate);
    let directory = Path::new(source).parent().unwrap_or(Path::new(""));
    match language {
        Language::C | Language::Cpp => {
            candidate == normalize_path(&directory.join(import)) || candidate.ends_with(import)
        }
        Language::Go => candidate.parent().is_some_and(|directory| {
            !directory.as_os_str().is_empty() && Path::new(import).ends_with(directory)
        }),
        Language::Rust => {
            let stem = candidate
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("");
            let module = if stem == "mod" {
                candidate
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .unwrap_or("")
            } else {
                stem
            };
            import
                .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .any(|part| part == module)
        }
        Language::Javascript | Language::Typescript => {
            if !import.starts_with("./") && !import.starts_with("../") {
                return false;
            }
            let relative = normalize_path(&directory.join(import));
            let Some(ext) = candidate.extension().and_then(|part| part.to_str()) else {
                return false;
            };
            if !matches!(
                ext,
                "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts"
            ) {
                return false;
            }
            let stem = candidate.with_extension("");
            let source_extension = relative.extension().and_then(|part| part.to_str());
            candidate == relative
                || stem == relative
                || stem == relative.join("index")
                || (stem == relative.with_extension("")
                    && matches!(
                        (source_extension, ext),
                        (Some("js"), "ts" | "tsx")
                            | (Some("jsx"), "tsx")
                            | (Some("mjs"), "mts")
                            | (Some("cjs"), "cts")
                    ))
        }
        Language::Python => {
            if !candidate
                .extension()
                .is_some_and(|ext| ext == "py" || ext == "pyi")
            {
                return false;
            }
            let stem = candidate.with_extension("");
            let module = if stem.file_name().is_some_and(|part| part == "__init__") {
                stem.parent().unwrap_or(Path::new(""))
            } else {
                &stem
            };
            let parts = import.trim_start_matches('.');
            let path: PathBuf = parts.split('.').filter(|part| !part.is_empty()).collect();
            let level = import.len() - parts.len();
            if level == 0 {
                !path.as_os_str().is_empty() && module.ends_with(path)
            } else {
                directory
                    .ancestors()
                    .nth(level - 1)
                    .is_some_and(|base| module == base.join(path))
            }
        }
        Language::Swift => {
            let module = import.split('.').next().unwrap_or(import);
            candidate.extension().is_some_and(|ext| ext == "swift")
                && candidate.starts_with(Path::new("Sources").join(module))
        }
        Language::Kotlin => {
            let Some((package, members)) = kotlin_package else {
                return false;
            };
            import
                .strip_prefix(package)
                .and_then(|rest| rest.strip_prefix('.'))
                .is_some_and(|member| member == "*" || members.contains(member))
        }
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut relative = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if relative.as_os_str().is_empty() || relative.ends_with("..") {
                    relative.push(part);
                } else {
                    relative.pop();
                }
            }
            _ => relative.push(part),
        }
    }
    relative
}
