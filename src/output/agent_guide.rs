pub const GUIDE: &str = r#"# cgraph

Map a codebase before reading raw files. Start with definitions and
signatures, then trace the calls around the symbol you need.

1. Run `cgraph skeleton . --no-comments` for modules, types, and signatures.
   Narrow the output with `--target 'src/**' --lang rust`.
2. Run `cgraph subgraph 'module::function' . --depth 2 --direction both`.
   Use `in` for callers and `out` for callees. Partial names also work.
3. Read the reported file and line ranges for the relevant definitions.

Use the default Tree-sitter-based heuristic resolver for routine agent work.
It can miss symbols or calls from macro expansions or template instantiations.
LSP startup is slow. Reserve `--resolver lsp` for cases that need semantic resolution.

Both commands accept `--format json`. Skeleton JSON is an array of definitions.
Subgraph JSON includes `root_path`, `nodes`, `edges`, and `call_resolution`. Definitions include `id`, `kind`,
`qualified_name`, `file_path`, `span`, `signature`, and parent/child IDs.
Spans use one-based lines and zero-based byte columns. Edges include
`from`, `to`, `kind`, `confidence`, and `resolver`.

Run `cgraph serve . --open` for the browser graph and source viewer.
Run `cgraph agent-guide` to print this guide.
"#;
