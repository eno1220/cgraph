use tree_sitter::Node;

use crate::model::SymbolKind;

use super::extractor::{Definition, children, source};

pub(super) fn definition<'a>(node: Node<'a>, text: &str) -> Option<Definition<'a>> {
    use SymbolKind::*;
    match node.kind() {
        "function_definition" | "declaration" | "field_declaration" => {
            let declarator = node.child_by_field_name("declarator")?;
            let mut name = function_name(declarator)?;
            let mut scopes = Vec::new();
            while name.kind() == "qualified_identifier" {
                if let Some(scope) = name.child_by_field_name("scope") {
                    let base = scope
                        .child_by_field_name("name")
                        .filter(|_| scope.kind() == "template_type");
                    scopes.push(source(base.unwrap_or(scope), text));
                }
                name = name.child_by_field_name("name")?;
            }
            let owner = (!scopes.is_empty()).then(|| scopes.join("::"));
            Some(Definition {
                kind: Function,
                name,
                body: node.child_by_field_name("body"),
                owner,
            })
        }
        "struct_specifier" | "union_specifier" | "enum_specifier"
            if node.child_by_field_name("body").is_some() =>
        {
            let kind = if node.kind() == "enum_specifier" {
                Enum
            } else {
                Struct
            };
            Definition::new(node, kind, "name", None)
        }
        "type_definition" => Definition::new(node, TypeAlias, "declarator", None).map(|mut def| {
            def.name = declarator_name(def.name);
            def
        }),
        "preproc_def" | "preproc_function_def" => Definition::new(node, Macro, "name", None),
        _ => None,
    }
}

fn function_name(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node;
    loop {
        let next = inner_declarator(current)?;
        if current.kind() == "function_declarator" {
            if next.kind() == "parenthesized_declarator" {
                let inner = inner_declarator(next)?;
                // A function pointer variable has the pointer inside the function declarator.
                if matches!(inner.kind(), "pointer_declarator" | "reference_declarator") {
                    return function_name(inner);
                }
            }
            return Some(declarator_name(next));
        }
        current = next;
    }
}

fn declarator_name(mut node: Node<'_>) -> Node<'_> {
    while let Some(inner) = inner_declarator(node) {
        node = inner;
    }
    node
}

fn inner_declarator(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("declarator").or_else(|| {
        (node.kind() == "parenthesized_declarator")
            .then(|| children(node).into_iter().next())
            .flatten()
    })
}
