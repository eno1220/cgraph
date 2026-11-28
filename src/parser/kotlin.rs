use tree_sitter::Node;

use crate::model::{EdgeKind, SymbolKind};

use super::extractor::{Definition, Extractor, child_of_kind, source};

pub(super) fn definition(node: Node<'_>) -> Option<Definition<'_>> {
    use SymbolKind::*;
    let (kind, body) = match node.kind() {
        "package_header" => {
            return Some(Definition {
                kind: Module,
                name: node.named_child(0)?,
                body: None,
                owner: None,
            });
        }
        "function_declaration" => (Function, child_of_kind(node, "function_body")),
        "class_declaration" | "object_declaration" | "companion_object" => {
            let body = child_of_kind(node, "class_body")
                .or_else(|| child_of_kind(node, "enum_class_body"));
            let kind = if child_of_kind(node, "interface").is_some() {
                Trait
            } else if child_of_kind(node, "enum_class_body").is_some()
                || child_of_kind(node, "modifiers").is_some_and(|modifiers| {
                    child_of_kind(modifiers, "class_modifier")
                        .is_some_and(|modifier| child_of_kind(modifier, "enum").is_some())
                })
            {
                Enum
            } else {
                Class
            };
            if node.kind() == "companion_object" && node.child_by_field_name("name").is_none() {
                return Some(Definition {
                    kind,
                    name: child_of_kind(node, "companion")?,
                    body,
                    owner: None,
                });
            }
            (kind, body)
        }
        "secondary_constructor" => {
            return Some(Definition {
                kind: Method,
                name: child_of_kind(node, "constructor")?,
                body: child_of_kind(node, "block"),
                owner: None,
            });
        }
        "type_alias" => return Definition::new(node, TypeAlias, "type", None),
        _ => return None,
    };
    Definition::new(node, kind, "name", body)
}

pub(super) fn import(node: Node<'_>) -> Option<Node<'_>> {
    (node.kind() == "import")
        .then(|| node.named_child(0))
        .flatten()
}

impl Extractor<'_> {
    pub(super) fn kotlin_references(&mut self, node: Node<'_>, scope: usize) {
        if let Some(import) = import(node) {
            let name = source(import, self.source);
            let name = if child_of_kind(node, "*").is_some() {
                format!("{name}.*")
            } else {
                name.into()
            };
            self.import(scope, name, import);
        }
        if node.kind() == "call_expression"
            && let Some(target) = node.named_child(0)
        {
            self.named_reference(scope, target, EdgeKind::Calls);
        }
        if node.kind() == "user_type" {
            let is_base = node.parent().is_some_and(|parent| {
                matches!(
                    parent.kind(),
                    "constructor_invocation" | "explicit_delegation" | "delegation_specifier"
                )
            });
            let kind = if is_base {
                EdgeKind::Implements
            } else {
                EdgeKind::UsesType
            };
            self.named_reference(scope, node, kind);
        }
    }
}
