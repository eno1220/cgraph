use tree_sitter::Node;

use crate::model::{EdgeKind, SymbolKind};

use super::extractor::{Definition, Extractor, children, source};

pub(super) fn definition(node: Node<'_>) -> Option<Definition<'_>> {
    let kind = match node.kind() {
        "function_definition" => SymbolKind::Function,
        "class_definition" => SymbolKind::Class,
        "type_alias_statement" => {
            let name = node.child_by_field_name("left")?.named_child(0)?;
            let name = match name.kind() {
                "identifier" => name,
                "generic_type" => name.named_child(0)?,
                _ => return None,
            };
            return Some(Definition {
                kind: SymbolKind::TypeAlias,
                name,
                body: None,
                owner: None,
            });
        }
        _ => return None,
    };
    Definition::new(node, kind, "name", node.child_by_field_name("body"))
}

pub(super) fn imports(node: Node<'_>) -> Vec<Node<'_>> {
    match node.kind() {
        "import_statement" => {
            let mut cursor = node.walk();
            node.children_by_field_name("name", &mut cursor)
                .filter_map(|name| match name.kind() {
                    "aliased_import" => name.child_by_field_name("name"),
                    _ => Some(name),
                })
                .collect()
        }
        "import_from_statement" => node
            .child_by_field_name("module_name")
            .into_iter()
            .collect(),
        _ => vec![],
    }
}

pub(super) fn bases(node: Node<'_>) -> Vec<Node<'_>> {
    node.child_by_field_name("superclasses")
        .map(children)
        .unwrap_or_default()
}

impl Extractor<'_> {
    pub(super) fn python_references(&mut self, node: Node<'_>, scope: usize) {
        for import in imports(node) {
            let name = source(import, self.source);
            self.import(scope, name.into(), import);
            if name.ends_with('.') || node.kind() == "import_from_statement" {
                // A from-import may refer to a submodule instead of an attribute.
                let mut cursor = node.walk();
                for item in node.children_by_field_name("name", &mut cursor) {
                    let item = item.child_by_field_name("name").unwrap_or(item);
                    let separator = if name.ends_with('.') { "" } else { "." };
                    self.import(
                        scope,
                        format!("{name}{separator}{}", source(item, self.source)),
                        item,
                    );
                }
            }
        }
        if node.kind() == "call"
            && let Some(target) = node.child_by_field_name("function")
        {
            self.named_reference(scope, target, EdgeKind::Calls);
        }
        for base in bases(node) {
            self.named_reference(scope, base, EdgeKind::Implements);
        }
        if node.kind() == "type"
            && !node
                .parent()
                .is_some_and(|parent| parent.child_by_field_name("left") == Some(node))
            && let Some(target) = node.named_child(0)
        {
            self.named_reference(scope, target, EdgeKind::UsesType);
        }
    }
}
