use tree_sitter::Node;

use crate::model::{EdgeKind, SymbolKind};

use super::extractor::{Definition, Extractor, child_of_kind, named_target, source};

pub(super) fn definition<'a>(node: Node<'a>, text: &str) -> Option<Definition<'a>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "function_declaration" | "protocol_function_declaration" | "init_declaration" => Function,
        "class_declaration" => match node.child_by_field_name("declaration_kind")?.kind() {
            "struct" => Struct,
            "enum" => Enum,
            "extension" => return None,
            _ => Class,
        },
        "protocol_declaration" => Trait,
        "typealias_declaration" => TypeAlias,
        _ => return None,
    };
    let mut def = Definition::new(node, kind, "name", node.child_by_field_name("body"))?;
    if kind == Function
        && let Some(extension) = node.parent().and_then(|body| body.parent())
        && let Some(owner) = extension_owner(extension, text)
    {
        def.kind = Method;
        def.owner = Some(owner);
    }
    Some(def)
}

pub(super) fn extension_owner(node: Node<'_>, text: &str) -> Option<String> {
    let kind = node.child_by_field_name("declaration_kind")?;
    if kind.kind() != "extension" {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    Some(source(name, text).replace('.', "::"))
}

pub(super) fn import(node: Node<'_>) -> Option<Node<'_>> {
    (node.kind() == "import_declaration")
        .then(|| child_of_kind(node, "identifier"))
        .flatten()
}

impl Extractor<'_> {
    pub(super) fn swift_references(&mut self, node: Node<'_>, scope: usize) {
        if let Some(import) = import(node) {
            self.import(scope, source(import, self.source).into(), import);
        }
        if matches!(node.kind(), "call_expression" | "constructor_expression")
            && let Some(target) = node.named_child(0)
        {
            let kind = if target.kind() == "user_type" {
                EdgeKind::UsesType
            } else {
                EdgeKind::Calls
            };
            self.named_reference(scope, target, kind);
        }
        if node.kind() == "user_type" {
            if node
                .parent()
                .is_some_and(|parent| parent.child_by_field_name("name") == Some(node))
            {
                return;
            }
            if let Some(parent) = node
                .parent()
                .filter(|parent| parent.kind() == "inheritance_specifier")
            {
                if let Some(owner) = parent
                    .parent()
                    .and_then(|extension| extension_owner(extension, self.source))
                {
                    if let Some((name, token)) = named_target(node, self.source) {
                        self.reference(
                            scope,
                            format!("{owner}|{name}"),
                            EdgeKind::Implements,
                            token,
                        );
                    }
                } else {
                    self.named_reference(scope, node, EdgeKind::Implements);
                }
            } else {
                self.named_reference(scope, node, EdgeKind::UsesType);
            }
        }
    }
}
