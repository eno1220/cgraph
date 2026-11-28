use tree_sitter::Node;

use crate::model::SymbolKind;

use super::{
    c,
    extractor::{Definition, children},
};

pub(super) fn definition<'a>(node: Node<'a>, text: &str) -> Option<Definition<'a>> {
    let body = node.child_by_field_name("body");
    match node.kind() {
        "namespace_definition" => Definition::new(node, SymbolKind::Module, "name", body),
        "alias_declaration" => Definition::new(node, SymbolKind::TypeAlias, "name", None),
        "struct_specifier" | "class_specifier" if body.is_some() => {
            let kind = if node.kind() == "class_specifier" {
                SymbolKind::Class
            } else {
                SymbolKind::Struct
            };
            Definition::new(
                node,
                kind,
                "name",
                body.filter(|body| contains_inline_function(*body)),
            )
        }
        _ => c::definition(node, text),
    }
}

fn contains_inline_function(node: Node<'_>) -> bool {
    node.kind() == "function_definition" || children(node).into_iter().any(contains_inline_function)
}
