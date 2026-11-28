use tree_sitter::Node;

use crate::model::{EdgeKind, SymbolKind};

use super::extractor::{Definition, Extractor, children, source};

pub(super) fn definition(node: Node<'_>) -> Option<Definition<'_>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            Function
        }
        "method_definition" | "method_signature" | "abstract_method_signature" => Method,
        "class_declaration" | "abstract_class_declaration" => Class,
        "interface_declaration" => Trait,
        "enum_declaration" => Enum,
        "type_alias_declaration" => TypeAlias,
        "internal_module" | "module" => Module,
        "variable_declarator" | "field_definition" | "public_field_definition" => {
            let value = node.child_by_field_name("value")?;
            let name = node
                .child_by_field_name("name")
                .or_else(|| node.child_by_field_name("property"))
                .filter(|name| {
                    matches!(
                        name.kind(),
                        "identifier" | "property_identifier" | "private_property_identifier"
                    )
                })?;
            let kind = match value.kind() {
                "arrow_function" | "function_expression" | "generator_function" => Function,
                "class" if node.kind() == "variable_declarator" => Class,
                _ => return None,
            };
            return Some(Definition {
                kind,
                name,
                body: value.child_by_field_name("body"),
                owner: None,
            });
        }
        _ => return None,
    };
    Definition::new(node, kind, "name", node.child_by_field_name("body"))
}

pub(super) fn header<'a>(node: Node<'a>, child: Node<'a>) -> Option<Node<'a>> {
    match node.kind() {
        "export_statement" if node.child_by_field_name("declaration") == Some(child) => Some(node),
        "lexical_declaration" | "variable_declaration" if child.kind() == "variable_declarator" => {
            // A declaration with multiple bindings gives each binding its own range.
            let mut cursor = node.walk();
            (node
                .named_children(&mut cursor)
                .filter(|child| child.kind() == "variable_declarator")
                .count()
                == 1)
                .then_some(node)
        }
        _ => None,
    }
}

pub(super) fn imports<'a>(node: Node<'a>, text: &str) -> Option<Node<'a>> {
    match node.kind() {
        "import_statement" | "export_statement" | "import_require_clause" => {
            node.child_by_field_name("source")
        }
        "call_expression" => {
            let function = node.child_by_field_name("function")?;
            if matches!(source(function, text), "import" | "require") {
                node.child_by_field_name("arguments")?
                    .named_child(0)
                    .filter(|arg| arg.kind() == "string")
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn bases(node: Node<'_>) -> Vec<Node<'_>> {
    match node.kind() {
        "class_heritage" => children(node)
            .into_iter()
            .filter(|child| !matches!(child.kind(), "extends_clause" | "implements_clause"))
            .collect(),
        "extends_clause" | "implements_clause" | "extends_type_clause" => children(node)
            .into_iter()
            .filter(|child| !matches!(child.kind(), "type_arguments" | "comment"))
            .collect(),
        _ => vec![],
    }
}

pub(super) fn is_base(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "class_heritage" | "extends_clause" | "implements_clause" | "extends_type_clause"
    )
}

impl Extractor<'_> {
    pub(super) fn ecmascript_references(&mut self, node: Node<'_>, scope: usize) {
        if let Some(import) = imports(node, self.source) {
            self.import(
                scope,
                source(import, self.source).trim_matches(['"', '\'']).into(),
                import,
            );
        } else if node.kind() == "call_expression"
            && let Some(target) = node.child_by_field_name("function")
        {
            self.named_reference(scope, target, EdgeKind::Calls);
        } else if node.kind() == "new_expression"
            && let Some(target) = node.child_by_field_name("constructor")
        {
            self.named_reference(scope, target, EdgeKind::UsesType);
        }
        for base in bases(node) {
            self.named_reference(scope, base, EdgeKind::Implements);
        }
        if matches!(node.kind(), "type_identifier" | "nested_type_identifier")
            && !node.parent().is_some_and(|parent| {
                (parent.child_by_field_name("name") == Some(node)
                    && matches!(
                        parent.kind(),
                        "class"
                            | "class_declaration"
                            | "abstract_class_declaration"
                            | "interface_declaration"
                            | "type_alias_declaration"
                            | "type_parameter"
                    ))
                    || (parent.kind() == "nested_type_identifier")
                    || is_base(parent)
                    || (parent.kind() == "generic_type"
                        && parent.child_by_field_name("name") == Some(node)
                        && parent.parent().is_some_and(is_base))
            })
        {
            self.named_reference(scope, node, EdgeKind::UsesType);
        }
    }
}
