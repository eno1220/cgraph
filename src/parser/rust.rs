use tree_sitter::Node;

use crate::model::SymbolKind;

use super::extractor::{Definition, source};

pub(super) fn definition<'a>(node: Node<'a>, _: &str) -> Option<Definition<'a>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "function_item" | "function_signature_item" => Function,
        "struct_item" => Struct,
        "enum_item" => Enum,
        "trait_item" => Trait,
        "mod_item" => Module,
        "type_item" => TypeAlias,
        "macro_definition" => Macro,
        _ => return None,
    };
    let body = match kind {
        Function | Trait | Module => node.child_by_field_name("body"),
        _ => None,
    };
    Definition::new(node, kind, "name", body)
}

pub(super) fn type_name(node: Node<'_>, text: &str) -> String {
    source(node.child_by_field_name("type").unwrap_or(node), text).into()
}
