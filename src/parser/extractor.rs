use std::{collections::HashSet, path::Path};

use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};

use crate::model::{
    EdgeKind, FileSymbols, Language, RawReference, Span, SymbolDef, SymbolId, SymbolKind,
    source_fingerprint,
};

use super::{c, cpp, ecmascript, go, kotlin, python, rust, swift};

pub trait LanguageExtractor {
    fn extract(&self, path: &str, source: &str) -> Result<FileSymbols>;
}

pub(super) struct Grammar(pub Language);

pub(super) struct Definition<'a> {
    pub kind: SymbolKind,
    pub name: Node<'a>,
    pub body: Option<Node<'a>>,
    pub owner: Option<String>,
}

impl<'a> Definition<'a> {
    pub fn new(
        node: Node<'a>,
        kind: SymbolKind,
        name_field: &str,
        body: Option<Node<'a>>,
    ) -> Option<Self> {
        Some(Self {
            kind,
            name: node.child_by_field_name(name_field)?,
            body,
            owner: None,
        })
    }
}

impl LanguageExtractor for Grammar {
    fn extract(&self, path: &str, source: &str) -> Result<FileSymbols> {
        let mut parser = Parser::new();
        let grammar = match self.0 {
            Language::C => tree_sitter_c::LANGUAGE,
            Language::Cpp => tree_sitter_cpp::LANGUAGE,
            Language::Rust => tree_sitter_rust::LANGUAGE,
            Language::Go => tree_sitter_go::LANGUAGE,
            Language::Javascript => tree_sitter_javascript::LANGUAGE,
            Language::Typescript if Path::new(path).extension().is_some_and(|ext| ext == "tsx") => {
                tree_sitter_typescript::LANGUAGE_TSX
            }
            Language::Typescript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            Language::Python => tree_sitter_python::LANGUAGE,
            Language::Swift => tree_sitter_swift::LANGUAGE,
            Language::Kotlin => tree_sitter_kotlin_ng::LANGUAGE,
        };
        parser.set_language(&grammar.into())?;
        let tree = parser
            .parse(source, None)
            .context("tree-sitter did not produce a tree")?;
        let root = tree.root_node();
        let id = SymbolId(format!("{path}::<file>#1"));
        let mut extractor = Extractor {
            source,
            file: FileSymbols {
                file_path: path.into(),
                language: self.0,
                imports: vec![],
                references: vec![],
                source_fingerprint: Some(source_fingerprint(source)),
                symbols: vec![SymbolDef {
                    id,
                    name: path.into(),
                    qualified_name: path.into(),
                    kind: SymbolKind::Module,
                    language: self.0,
                    file_path: path.into(),
                    span: span(root),
                    name_span: None,
                    signature: String::new(),
                    doc_comment: None,
                    parent: None,
                    children: vec![],
                }],
            },
            owners: vec![],
            parents: vec![0],
            references: vec![],
        };
        extractor.walk(root, 0, None);
        extractor.finish();
        Ok(extractor.file)
    }
}

pub(super) struct Extractor<'a> {
    pub(super) source: &'a str,
    file: FileSymbols,
    owners: Vec<(usize, String)>,
    parents: Vec<usize>,
    references: Vec<(usize, String, EdgeKind, Span)>,
}

impl Extractor<'_> {
    fn walk(&mut self, node: Node<'_>, parent: usize, header: Option<Node<'_>>) {
        let definition = match self.file.language {
            Language::C => c::definition(node, self.source),
            Language::Cpp => cpp::definition(node, self.source),
            Language::Rust => rust::definition(node, self.source),
            Language::Go => go::definition(node, self.source),
            Language::Javascript | Language::Typescript => ecmascript::definition(node),
            Language::Python => python::definition(node),
            Language::Swift => swift::definition(node, self.source),
            Language::Kotlin => kotlin::definition(node),
        };
        let mut scope = parent;
        if let Some(def) = definition {
            scope = self.define(node, header.unwrap_or(node), parent, def);
        }
        if self.file.language == Language::Rust
            && node.kind() == "impl_item"
            && let Some(ty) = node.child_by_field_name("type")
        {
            for method in children(node.child_by_field_name("body").unwrap_or(node)) {
                let start = self.file.symbols.len();
                self.walk(method, parent, None);
                if self
                    .file
                    .symbols
                    .get(start)
                    .is_some_and(|def| def.kind == SymbolKind::Function)
                {
                    self.file.symbols[start].kind = SymbolKind::Method;
                    self.owners.push((start, rust::type_name(ty, self.source)));
                }
            }
            if let Some(trait_node) = node.child_by_field_name("trait") {
                // Attribute the edge to the implemented type, including types defined in another file.
                self.reference(
                    parent,
                    format!(
                        "{}|{}",
                        rust::type_name(ty, self.source),
                        rust::type_name(trait_node, self.source)
                    ),
                    EdgeKind::Implements,
                    trait_node,
                );
            }
            return;
        }
        self.references(node, scope);
        for child in children(node) {
            if matches!(
                (self.file.language, child.kind()),
                (Language::Go, "package_clause") | (Language::Kotlin, "package_header")
            ) {
                self.walk(child, scope, None);
                scope = self.file.symbols.len() - 1;
                continue;
            }
            let header = (node.kind() == "template_declaration"
                || (node.kind() == "type_declaration"
                    && node.named_child_count() == 1
                    && !node.child(1).is_some_and(|child| child.kind() == "(")))
            .then_some(node);
            let header = match self.file.language {
                Language::Javascript | Language::Typescript => {
                    ecmascript::header(node, child).map(|wrapper| {
                        if child.kind() == "variable_declarator" {
                            // Keep export and declaration keywords in the binding signature.
                            wrapper
                                .parent()
                                .and_then(|parent| ecmascript::header(parent, wrapper))
                                .unwrap_or(wrapper)
                        } else {
                            wrapper
                        }
                    })
                }
                Language::Python if node.child_by_field_name("definition") == Some(child) => {
                    Some(node)
                }
                _ => header,
            };
            self.walk(child, scope, header);
        }
    }

    fn define(
        &mut self,
        node: Node<'_>,
        header: Node<'_>,
        parent: usize,
        def: Definition<'_>,
    ) -> usize {
        let name = if node.kind() == "companion_object" && def.name.kind() == "companion" {
            "Companion"
        } else {
            source(def.name, self.source).trim()
        };
        let mut kind = def.kind;
        if kind == SymbolKind::Function
            && matches!(
                self.file.symbols[parent].kind,
                SymbolKind::Struct | SymbolKind::Class | SymbolKind::Enum | SymbolKind::Trait
            )
        {
            kind = SymbolKind::Method;
        }
        let qualified = if parent == 0 {
            name.into()
        } else {
            format!("{}::{name}", self.file.symbols[parent].qualified_name)
        };
        let position = span(header);
        let end = def.body.map_or(node.end_byte(), |body| body.start_byte());
        let signature = &self.source[header.start_byte()..end];
        let index = self.file.symbols.len();
        if let Some(owner) = def.owner {
            self.owners.push((index, owner));
        }
        self.file.symbols.push(SymbolDef {
            id: SymbolId(String::new()),
            name: name.into(),
            qualified_name: qualified,
            kind,
            language: self.file.language,
            file_path: self.file.file_path.clone(),
            span: position,
            name_span: Some(span(def.name)),
            signature: signature.trim().into(),
            doc_comment: doc_comment(header, self.source),
            parent: None,
            children: vec![],
        });
        self.parents.push(parent);
        index
    }

    fn references(&mut self, node: Node<'_>, scope: usize) {
        match self.file.language {
            Language::Javascript | Language::Typescript => {
                return self.ecmascript_references(node, scope);
            }
            Language::Python => return self.python_references(node, scope),
            Language::Swift => return self.swift_references(node, scope),
            Language::Kotlin => return self.kotlin_references(node, scope),
            _ => {}
        }
        let import = match node.kind() {
            "preproc_include" | "import_spec" => node.child_by_field_name("path"),
            "use_declaration" => node.child_by_field_name("argument"),
            "mod_item" if node.child_by_field_name("body").is_none() => {
                node.child_by_field_name("name")
            }
            _ => None,
        };
        if let Some(import) = import {
            let name = source(import, self.source)
                .trim_matches(['"', '<', '>', '`'])
                .to_owned();
            self.file.imports.push(name.clone());
            self.reference(
                if node.kind() == "mod_item" {
                    scope
                } else {
                    self.module(scope)
                },
                name,
                EdgeKind::Imports,
                import,
            );
        }
        if matches!(node.kind(), "call_expression" | "macro_invocation")
            && let Some(target) = node
                .child_by_field_name("function")
                .or_else(|| node.child_by_field_name("macro"))
        {
            self.reference(
                scope,
                target_name(target, self.source),
                EdgeKind::Calls,
                reference_token(target),
            );
        }
        if node.kind() == "type_identifier" && !is_definition_name(node) {
            let mut target = node;
            while let Some(parent) = target.parent().filter(|parent| {
                matches!(
                    parent.kind(),
                    "qualified_identifier" | "scoped_type_identifier" | "qualified_type"
                ) && parent.child_by_field_name("name") == Some(target)
            }) {
                target = parent;
            }
            let kind = if target
                .parent()
                .is_some_and(|parent| parent.kind() == "base_class_clause")
            {
                EdgeKind::Implements
            } else {
                EdgeKind::UsesType
            };
            self.reference(scope, source(target, self.source).into(), kind, node);
        }
    }

    pub(super) fn import(&mut self, scope: usize, name: String, node: Node<'_>) {
        self.file.imports.push(name.clone());
        self.reference(self.module(scope), name, EdgeKind::Imports, node);
    }

    pub(super) fn named_reference(&mut self, scope: usize, node: Node<'_>, kind: EdgeKind) {
        if let Some((name, token)) = named_target(node, self.source) {
            self.reference(scope, name, kind, token);
        }
    }

    fn module(&self, mut index: usize) -> usize {
        while self.file.symbols[index].kind != SymbolKind::Module {
            index = self.parents[index];
        }
        index
    }

    pub(super) fn reference(
        &mut self,
        scope: usize,
        target_name: String,
        kind: EdgeKind,
        node: Node<'_>,
    ) {
        self.references.push((scope, target_name, kind, span(node)));
    }

    fn finish(&mut self) {
        let symbols = &mut self.file.symbols;
        for (index, owner) in &self.owners {
            let owner = owner.trim_start_matches("::");
            let leaf = owner.rsplit("::").next().unwrap_or(owner);
            let scope = symbols[*index]
                .qualified_name
                .rsplit_once("::")
                .map_or("", |(prefix, _)| prefix)
                .to_owned();
            let local = if scope.is_empty() {
                owner.into()
            } else {
                format!("{scope}::{owner}")
            };
            let is_owner = |def: &SymbolDef| {
                is_type(def.kind)
                    || (def.language == Language::Cpp
                        && def.kind == SymbolKind::Module
                        && def.file_path != def.qualified_name)
            };
            let parent = [local.as_str(), owner]
                .into_iter()
                .find_map(|qualified| {
                    symbols
                        .iter()
                        .position(|def| is_owner(def) && def.qualified_name == qualified)
                })
                .or_else(|| {
                    let mut matches = symbols
                        .iter()
                        .enumerate()
                        .filter(|(_, def)| is_owner(def) && def.name == leaf);
                    let (index, _) = matches.next()?;
                    matches.next().is_none().then_some(index)
                });
            let owner_name = parent
                .map(|parent| symbols[parent].qualified_name.clone())
                .unwrap_or_else(|| {
                    if scope.is_empty() || owner.contains("::") {
                        owner.into()
                    } else {
                        format!("{scope}::{owner}")
                    }
                });
            if let Some(parent) = parent {
                self.parents[*index] = parent;
                if self.file.language == Language::Cpp && is_type(symbols[parent].kind) {
                    symbols[*index].kind = SymbolKind::Method;
                }
            }
            let symbol = &mut symbols[*index];
            symbol.qualified_name = format!("{owner_name}::{}", symbol.name);
        }

        let mut seen = HashSet::new();
        for def in &mut symbols[1..] {
            let base = format!(
                "{}::{}#{}",
                def.file_path, def.qualified_name, def.span.start_line
            );
            let id = if !seen.insert(base.clone()) {
                format!("{base}:{}", def.span.start_byte)
            } else {
                base
            };
            def.id = SymbolId(id);
        }
        for index in 1..symbols.len() {
            let parent = self.parents[index];
            symbols[index].parent = Some(symbols[parent].id.clone());
            let id = symbols[index].id.clone();
            symbols[parent].children.push(id);
        }
        self.file.references = self
            .references
            .drain(..)
            .map(|(scope, target_name, kind, span)| RawReference {
                from_symbol: symbols[scope].id.clone(),
                target_name,
                kind,
                span,
            })
            .collect();
        symbols[1..].sort_by_key(|def| def.span.start_byte);
        self.file.imports.sort();
        self.file.imports.dedup();
    }
}

pub(super) fn is_type(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Struct
            | SymbolKind::Class
            | SymbolKind::Enum
            | SymbolKind::Trait
            | SymbolKind::TypeAlias
    )
}

pub(super) fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

pub(super) fn child_of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|child| child.kind() == kind)
}

pub(super) fn named_target<'a>(node: Node<'a>, text: &str) -> Option<(String, Node<'a>)> {
    let (receiver, token) = match node.kind() {
        "identifier"
        | "simple_identifier"
        | "property_identifier"
        | "private_property_identifier"
        | "type_identifier"
        | "self_expression"
        | "this_expression"
        | "this" => {
            return Some((source(node, text).into(), node));
        }
        "member_expression" => (
            node.child_by_field_name("object"),
            node.child_by_field_name("property"),
        ),
        "attribute" => (
            node.child_by_field_name("object"),
            node.child_by_field_name("attribute"),
        ),
        "member_type" => (
            node.named_child(0),
            node.named_child(node.named_child_count().checked_sub(1)?),
        ),
        "nested_type_identifier" => (
            node.child_by_field_name("module"),
            node.child_by_field_name("name"),
        ),
        "navigation_expression" if node.child_by_field_name("suffix").is_some() => (
            node.child_by_field_name("target"),
            node.child_by_field_name("suffix")?
                .child_by_field_name("suffix"),
        ),
        "navigation_expression" => (node.named_child(0), node.named_child(1)),
        "generic_type" | "subscript" => return named_target(node.named_child(0)?, text),
        "user_type" => {
            let parts: Vec<_> = children(node)
                .into_iter()
                .filter(|child| matches!(child.kind(), "identifier" | "type_identifier"))
                .collect();
            let token = *parts.last()?;
            let name = parts
                .iter()
                .map(|part| source(*part, text))
                .collect::<Vec<_>>()
                .join("::");
            return Some((name, token));
        }
        _ => return None,
    };
    let token = token.filter(|token| {
        matches!(
            token.kind(),
            "identifier"
                | "simple_identifier"
                | "property_identifier"
                | "private_property_identifier"
                | "type_identifier"
        )
    })?;
    let name = source(token, text);
    let qualified = receiver
        .and_then(|receiver| named_target(receiver, text))
        .map_or_else(
            || name.into(),
            |(receiver, _)| format!("{receiver}::{name}"),
        );
    Some((qualified, token))
}

pub(super) fn source<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

fn reference_token(mut node: Node<'_>) -> Node<'_> {
    loop {
        let field = match node.kind() {
            "scoped_identifier" | "qualified_identifier" | "template_function" => "name",
            "selector_expression" | "field_expression" => "field",
            "generic_function" => "function",
            _ => return node,
        };
        let Some(child) = node.child_by_field_name(field) else {
            return node;
        };
        node = child;
    }
}

fn target_name(node: Node<'_>, text: &str) -> String {
    if matches!(node.kind(), "generic_function" | "template_function")
        && let Some(name) = node
            .child_by_field_name("function")
            .or_else(|| node.child_by_field_name("name"))
    {
        return target_name(name, text);
    }
    source(node, text).trim().into()
}

fn is_definition_name(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        parent.child_by_field_name("name") == Some(node)
            && match parent.kind() {
                "struct_specifier" | "union_specifier" | "class_specifier" | "enum_specifier" => {
                    parent.child_by_field_name("body").is_some()
                }
                "struct_item" | "enum_item" | "trait_item" | "type_item" | "type_spec"
                | "type_alias" | "alias_declaration" => true,
                _ => false,
            }
    })
}

fn doc_comment(node: Node<'_>, text: &str) -> Option<String> {
    let mut comments = Vec::new();
    let mut current = node;
    while let Some(prev) = current.prev_named_sibling() {
        if matches!(prev.kind(), "attribute_item" | "attribute_specifier") {
            current = prev;
            continue;
        }
        if !matches!(prev.kind(), "comment" | "line_comment" | "block_comment")
            || current.start_position().row > prev.end_position().row + 1
        {
            break;
        }
        let comment = source(prev, text).trim();
        if !comment.starts_with("//") && !comment.starts_with("/*") && !comment.starts_with('#') {
            break;
        }
        comments.push(comment);
        current = prev;
    }
    comments.reverse();
    (!comments.is_empty()).then(|| comments.join("\n"))
}

fn span(node: Node<'_>) -> Span {
    let start = node.start_position();
    let end = node.end_position();
    Span {
        start_line: start.row + 1,
        start_col: start.column,
        end_line: end.row + 1,
        end_col: end.column,
        start_byte: node.start_byte(),
        end_byte: node.end_byte(),
    }
}
