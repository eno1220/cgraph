use tree_sitter::Node;

use crate::model::SymbolKind;

use super::extractor::{Definition, children, source};

pub(super) fn definition<'a>(node: Node<'a>, text: &str) -> Option<Definition<'a>> {
    use SymbolKind::*;
    let (kind, body, owner) = match node.kind() {
        "package_clause" => {
            return Some(Definition {
                kind: Module,
                name: node.named_child(0)?,
                body: None,
                owner: None,
            });
        }
        "function_declaration" | "method_elem" => {
            (Function, node.child_by_field_name("body"), None)
        }
        "method_declaration" => {
            let receiver = node.child_by_field_name("receiver")?;
            let ty = receiver.named_child(0)?.child_by_field_name("type")?;
            let owner = receiver_name(ty, text);
            (Method, node.child_by_field_name("body"), Some(owner))
        }
        "type_spec" | "type_alias" => {
            let ty = node.child_by_field_name("type")?;
            let kind = match ty.kind() {
                "struct_type" => Struct,
                "interface_type" => Trait,
                _ => TypeAlias,
            };
            (kind, None, None)
        }
        _ => return None,
    };
    Definition::new(node, kind, "name", body).map(|mut def| {
        def.owner = owner;
        def
    })
}

fn receiver_name(node: Node<'_>, text: &str) -> String {
    match node.kind() {
        "pointer_type" => children(node)
            .first()
            .map_or_else(|| source(node, text).into(), |ty| receiver_name(*ty, text)),
        "generic_type" => node
            .child_by_field_name("type")
            .map_or_else(|| source(node, text).into(), |ty| receiver_name(ty, text)),
        _ => source(node, text).into(),
    }
}
