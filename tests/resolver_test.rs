use std::{fs, path::Path};

use cgraph::{
    config::{Config, LspConfig, ResolverMode},
    model::{CallResolutionStatus, EdgeKind, EdgeResolver, Language},
    parser,
    resolver::{self, DependencyResolver, HeuristicResolver, LspResolver},
};

#[test]
fn resolves_qualified_calls_across_files_and_deduplicates() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "use crate::b::Bar;\nfn foo() { Bar::baz(); Bar::baz(); }",
    )
    .unwrap();
    fs::write(
        dir.path().join("b.rs"),
        "pub trait Build {}\npub struct Bar;\nimpl Build for Bar {}\nimpl Bar { pub fn baz() {} }",
    )
    .unwrap();
    fs::write(dir.path().join("c.rs"), "pub fn baz() {}").unwrap();
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = HeuristicResolver.resolve(&root, &files).unwrap();
    let calls: Vec<_> = graph
        .edges
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Calls)
        .collect();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].from.0, "a.rs::foo#2");
    assert_eq!(calls[0].to.0, "b.rs::Bar::baz#4");
    assert_eq!(calls[0].confidence, 0.80);
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.kind == EdgeKind::Implements
                && edge.from.0 == "b.rs::Bar#2"
                && edge.to.0 == "b.rs::Build#1")
    );
    assert!(graph.edges.iter().any(|edge| edge.kind == EdgeKind::Imports
        && edge.from.0 == "a.rs::<file>#1"
        && edge.to.0 == "b.rs::<file>#1"));
}

#[test]
fn rust_analyzer_waits_for_workspace_before_resolving_calls() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("space name.rs"),
        "fn baz() {}\nfn foo() {}\n",
    )
    .unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    let config = LspConfig {
        rust: vec![
            "python3".into(),
            script.to_string_lossy().into_owned(),
            "--rust-analyzer".into(),
        ],
        rust_exclude: Some(vec![".toolchain".into(), "tools/local cache".into()]),
        ..LspConfig::default()
    };
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = LspResolver(&config).resolve(&root, &files).unwrap();
    assert_eq!(graph.edges.len(), 1);
    let edge = &graph.edges[0];
    assert_eq!(edge.kind, EdgeKind::Calls);
    assert_eq!(edge.confidence, 1.0);
    assert!(matches!(&edge.resolver, EdgeResolver::Lsp { server } if server == "rust-analyzer"));
    assert_eq!(graph.call_resolution[0].status, CallResolutionStatus::Lsp);
    assert_eq!(
        graph.call_resolution[0].server.as_deref(),
        Some("rust-analyzer")
    );
    assert_eq!(edge.from.0, "space name.rs::foo#2");
    assert_eq!(edge.to.0, "space name.rs::baz#1");
}

#[test]
fn falls_back_by_default_and_preserves_other_language_server_results() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("test.rs"),
        "fn baz() {}\nfn foo() { baz(); }",
    )
    .unwrap();
    fs::write(
        dir.path().join("test.ts"),
        "function baz() {}\nfunction foo() { baz(); }\n",
    )
    .unwrap();
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let mut config = Config::default();
    config.lsp.rust = vec![
        dir.path()
            .join("uninstalled-language-server")
            .display()
            .to_string(),
    ];
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    config.lsp.typescript = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let graph = resolver::resolve(&root, &files, ResolverMode::Lsp, &config).unwrap();
    assert!(
        graph
            .nodes
            .iter()
            .any(|node| node.language == Language::Rust)
    );
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "test.ts::foo#2"
            && matches!(edge.resolver, EdgeResolver::Lsp { .. })
    }));
    assert_eq!(graph.call_resolution[0].language, Language::Rust);
    assert!(graph.call_resolution[0].error.is_some());
    assert_eq!(graph.call_resolution[1].language, Language::Typescript);
    assert_eq!(graph.call_resolution[1].status, CallResolutionStatus::Lsp);

    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "test.rs::foo#2"
            && matches!(edge.resolver, EdgeResolver::Heuristic)
    }));
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls && edge.from.0 == "test.ts::foo#2" && edge.confidence == 1.0
    }));
    assert_eq!(
        graph.call_resolution[0].status,
        CallResolutionStatus::Heuristic
    );
    config.resolver.fallback_heuristic = false;
    let error = resolver::resolve(&root, &files, ResolverMode::Lsp, &config).unwrap_err();
    assert!(error.to_string().contains("check cgraph's PATH"));
}

#[test]
fn preserves_cpp_class_hierarchy_and_omits_nested_function_bodies() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("example.cpp"),
        r#"
        namespace app {
            struct Base {};
            struct Outer : app::Base {
                struct Nested { int read() { return 7; } };
                int step();
            };
        }
        int app::Outer::step() { return 1; }
        int run(app::Outer &outer) { return outer.step(); }
    "#,
    )
    .unwrap();
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = HeuristicResolver.resolve(&root, &files).unwrap();
    let outer = graph
        .nodes
        .iter()
        .find(|node| node.qualified_name == "app::Outer")
        .unwrap();
    assert!(!outer.signature.contains("return"));
    let step = graph
        .nodes
        .iter()
        .find(|node| node.name == "step" && !node.signature.ends_with(';'))
        .unwrap();
    assert_eq!(step.parent.as_ref(), Some(&outer.id));
    assert_eq!(step.qualified_name, "app::Outer::step");
    assert!(graph.edges.iter().any(|edge| edge.from == outer.id
        && edge.kind == EdgeKind::Implements
        && edge.to.0.contains("app::Base")));
    assert!(graph.edges.iter().any(|edge| edge.kind == EdgeKind::Calls
        && edge.from.0.contains("::run#")
        && edge.to == step.id));
}

#[test]
fn resolves_calls_and_imports_for_added_languages() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (language, caller, callee, imported) in [
        ("javascript", "runJs", "helper", true),
        ("typescript", "runTs", "helper", true),
        ("python", "Base::run", "helper", true),
        ("swift", "View::refresh", "View::render", false),
        ("kotlin", "client::View::render", "support::helper", true),
    ] {
        let (root, files) = parser::scan(&fixtures.join(language), None, None).unwrap();
        let graph = HeuristicResolver.resolve(&root, &files).unwrap();
        let call = graph
            .edges
            .iter()
            .find(|edge| {
                edge.kind == EdgeKind::Calls
                    && graph
                        .nodes
                        .iter()
                        .any(|node| node.id == edge.from && node.qualified_name == caller)
                    && graph
                        .nodes
                        .iter()
                        .any(|node| node.id == edge.to && node.qualified_name == callee)
            })
            .unwrap_or_else(|| panic!("missing {language} call from {caller} to {callee}"));
        if imported {
            assert_eq!(call.confidence, 0.80, "{language}");
            assert!(
                graph
                    .edges
                    .iter()
                    .any(|edge| edge.kind == EdgeKind::Imports),
                "{language}"
            );
        }
        assert!(
            graph
                .edges
                .iter()
                .any(|edge| edge.kind == EdgeKind::Implements),
            "{language}"
        );
    }
}

#[test]
fn resolves_calls_between_javascript_and_typescript() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("main.cjs"),
        "const { load } = require('./data.client.js');\nfunction run() { load(); }",
    )
    .unwrap();
    fs::write(
        dir.path().join("data.client.ts"),
        "export const load = () => 'done';",
    )
    .unwrap();
    fs::write(dir.path().join("other.js"), "export function load() {}").unwrap();
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = HeuristicResolver.resolve(&root, &files).unwrap();
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "main.cjs::run#2"
            && edge.to.0 == "data.client.ts::load#1"
            && edge.confidence == 0.80
    }));
}

#[test]
fn ecmascript_lsp_opens_jsx_and_tsx_in_the_same_session() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("client.jsx"),
        "export function foo() { return baz(); }",
    )
    .unwrap();
    fs::write(
        dir.path().join("view.tsx"),
        "export function baz() { return <span />; }",
    )
    .unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    let config = LspConfig {
        typescript: vec![
            "python3".into(),
            script.to_string_lossy().into_owned(),
            "jsx=javascriptreact".into(),
            "tsx=typescriptreact".into(),
        ],
        ..LspConfig::default()
    };
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = LspResolver(&config).resolve(&root, &files).unwrap();
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "client.jsx::foo#1"
            && edge.to.0 == "view.tsx::baz#1"
            && edge.confidence == 1.0
    }));
}

#[test]
fn resolves_swift_imports_and_extension_methods_across_files() {
    let dir = tempfile::tempdir().unwrap();
    let sources = dir.path().join("Sources");
    fs::create_dir_all(sources.join("Tools")).unwrap();
    fs::create_dir_all(sources.join("App")).unwrap();
    fs::write(
        sources.join("Tools/Source.swift"),
        "public protocol Worker {}\npublic struct Tool {}\npublic func helper() {}",
    )
    .unwrap();
    fs::write(
        sources.join("App/Source.swift"),
        "import Tools\nextension Tool: Worker {\n    func refresh() { helper() }\n}",
    )
    .unwrap();

    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = HeuristicResolver.resolve(&root, &files).unwrap();
    let tool = graph.nodes.iter().find(|node| node.name == "Tool").unwrap();
    let method = graph
        .nodes
        .iter()
        .find(|node| node.name == "refresh")
        .unwrap();
    assert_eq!(method.parent.as_ref(), Some(&tool.id));
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.kind == EdgeKind::Implements && edge.from == tool.id)
    );
    assert!(graph.edges.iter().any(|edge| edge.kind == EdgeKind::Calls
        && edge.from == method.id
        && edge.confidence == 0.80));
}

#[test]
fn falls_back_when_a_language_server_has_no_call_hierarchy_items() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("main.swift"),
        "func baz() {}\nfunc foo() { baz() }\n",
    )
    .unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    let mut config = Config::default();
    config.lsp.swift = vec![
        "python3".into(),
        script.to_string_lossy().into_owned(),
        "swift=swift".into(),
        "--empty".into(),
    ];
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = resolver::resolve(&root, &files, ResolverMode::Lsp, &config).unwrap();
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "main.swift::foo#2"
            && edge.to.0 == "main.swift::baz#1"
            && edge.confidence == 0.95
    }));
    config.resolver.fallback_heuristic = false;
    let error = resolver::resolve(&root, &files, ResolverMode::Lsp, &config).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("returned no call hierarchy items")
    );
}

#[test]
fn sourcekit_waits_for_index_before_resolving_calls() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("main.swift"),
        "func baz() {}\nfunc foo() { baz() }\n",
    )
    .unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    for server in ["--sourcekit", "--sourcekit-legacy"] {
        let config = LspConfig {
            swift: vec![
                "python3".into(),
                script.to_string_lossy().into_owned(),
                server.into(),
            ],
            ..LspConfig::default()
        };
        let graph = LspResolver(&config).resolve(&root, &files).unwrap();
        assert!(graph.edges.iter().any(|edge| {
            edge.kind == EdgeKind::Calls
                && edge.from.0 == "main.swift::foo#2"
                && edge.to.0 == "main.swift::baz#1"
                && edge.confidence == 1.0
        }));
    }
}

#[test]
fn kotlin_lsp_accepts_source_and_script_extensions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Functions.kt"), "fun baz() {}").unwrap();
    fs::write(dir.path().join("Build.kts"), "fun foo() { baz() }").unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mock_lsp.py");
    let config = LspConfig {
        kotlin: vec![
            "python3".into(),
            script.to_string_lossy().into_owned(),
            "kt=kotlin".into(),
            "kts=kotlin".into(),
        ],
        ..LspConfig::default()
    };
    let (root, files) = parser::scan(dir.path(), None, None).unwrap();
    let graph = LspResolver(&config).resolve(&root, &files).unwrap();
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Calls
            && edge.from.0 == "Build.kts::foo#1"
            && edge.to.0 == "Functions.kt::baz#1"
            && edge.confidence == 1.0
    }));
}
