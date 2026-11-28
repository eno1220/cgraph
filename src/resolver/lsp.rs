use std::{
    collections::{HashMap, HashSet},
    env,
    io::{BufRead, BufReader, ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use url::Url;

use crate::{
    config::LspConfig,
    model::{
        CallResolution, CallResolutionStatus, CodeGraph, Edge, EdgeKind, EdgeResolver, FileSymbols,
        Language, SymbolDef, SymbolId, SymbolKind,
    },
};

use super::{DependencyResolver, HeuristicResolver, deduplicate};

const DEFAULT_STARTUP_TIMEOUT_SECS: u64 = 300;
const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 30;
const DEFAULT_ANALYSIS_TIMEOUT_SECS: u64 = 120;

fn timeout_duration(configured_secs: u64, default_secs: u64) -> Duration {
    Duration::from_secs(if configured_secs == 0 {
        default_secs
    } else {
        configured_secs
    })
}

pub struct LspResolver<'a>(pub &'a LspConfig);

impl DependencyResolver for LspResolver<'_> {
    fn resolve(&self, root: &Path, files: &[FileSymbols]) -> Result<CodeGraph> {
        self.resolve_with_fallback(root, files, false)
    }
}

impl LspResolver<'_> {
    pub(super) fn resolve_with_fallback(
        &self,
        root: &Path,
        files: &[FileSymbols],
        fallback_heuristic: bool,
    ) -> Result<CodeGraph> {
        let mut graph = HeuristicResolver.resolve(root, files)?;
        graph.call_resolution.clear();
        let mut calls = Vec::new();
        let mut queried = HashSet::new();
        let heuristic_callers: HashSet<_> = graph
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::Calls)
            .map(|edge| &edge.from)
            .collect();
        for (key, languages, command) in [
            ("rust", &[Language::Rust][..], &self.0.rust),
            ("cpp", &[Language::C, Language::Cpp][..], &self.0.cpp),
            ("go", &[Language::Go][..], &self.0.go),
            (
                "typescript",
                &[Language::Javascript, Language::Typescript][..],
                &self.0.typescript,
            ),
            ("python", &[Language::Python][..], &self.0.python),
            ("swift", &[Language::Swift][..], &self.0.swift),
            ("kotlin", &[Language::Kotlin][..], &self.0.kotlin),
        ] {
            let nodes: Vec<_> = graph
                .nodes
                .iter()
                .filter(|node| {
                    languages.contains(&node.language)
                        && matches!(node.kind, SymbolKind::Function | SymbolKind::Method)
                })
                .collect();
            if nodes.is_empty() {
                continue;
            }
            let mut server_queried = HashSet::new();
            let result = resolve_calls(root, &nodes, command, self.0, &mut server_queried)
                .and_then(|resolved| {
                    ensure!(
                        !server_queried.is_empty()
                            || !nodes
                                .iter()
                                .any(|node| heuristic_callers.contains(&node.id)),
                        "{} returned no call hierarchy items",
                        command[0]
                    );
                    Ok(resolved)
                });
            let (server, error) = match result {
                Ok((server, edges)) => {
                    calls.extend(edges);
                    (server, None)
                }
                Err(error) if !fallback_heuristic => return Err(error),
                Err(error) => {
                    server_queried.clear();
                    let error = format!("{error:#}");
                    eprintln!(
                        "LSP resolution failed for lsp.{key}: {error}; using heuristic call resolution"
                    );
                    (command_name(command).to_owned(), Some(error))
                }
            };
            for &language in languages {
                if !nodes.iter().any(|node| node.language == language) {
                    continue;
                }
                let has_heuristic_calls = fallback_heuristic
                    && graph.nodes.iter().any(|node| {
                        node.language == language
                            && heuristic_callers.contains(&node.id)
                            && !server_queried.contains(&node.id)
                    });
                let status = match (error.is_some(), has_heuristic_calls) {
                    (true, _) => CallResolutionStatus::Heuristic,
                    (false, true) => CallResolutionStatus::Mixed,
                    _ => CallResolutionStatus::Lsp,
                };
                graph.call_resolution.push(CallResolution {
                    language,
                    status,
                    server: Some(server.clone()),
                    error: error.clone(),
                });
            }
            queried.extend(server_queried);
        }
        graph.call_resolution.sort_by_key(|row| row.language);
        graph.edges.retain(|edge| {
            edge.kind != EdgeKind::Calls || (fallback_heuristic && !queried.contains(&edge.from))
        });
        graph.edges = deduplicate(&graph.nodes, graph.edges.into_iter().chain(calls));
        Ok(graph)
    }
}

fn command_name(command: &[String]) -> &str {
    command
        .first()
        .and_then(|program| Path::new(program).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("language server")
}

fn resolve_calls<'a>(
    root: &Path,
    nodes: &[&'a SymbolDef],
    command: &[String],
    config: &LspConfig,
    queried: &mut HashSet<&'a SymbolId>,
) -> Result<(String, Vec<Edge>)> {
    let root_uri = Url::from_directory_path(root)
        .ok()
        .context("invalid workspace URI")?;
    let startup_timeout =
        timeout_duration(config.startup_timeout_secs, DEFAULT_STARTUP_TIMEOUT_SECS);
    let request_timeout =
        timeout_duration(config.request_timeout_secs, DEFAULT_REQUEST_TIMEOUT_SECS);
    let analysis_timeout =
        timeout_duration(config.analysis_timeout_secs, DEFAULT_ANALYSIS_TIMEOUT_SECS);
    let mut rpc = Rpc::start(root, command, startup_timeout, request_timeout)?;
    let mut params = json!({
        "processId": std::process::id(),
        "rootUri": root_uri.as_str(),
        "workspaceFolders": [{"uri": root_uri.as_str(), "name": root.file_name().unwrap_or_default().to_string_lossy()}],
        "capabilities": {
            "general": {"positionEncodings": ["utf-16"]},
            "textDocument": {"callHierarchy": {"dynamicRegistration": false}}
        }
    });
    let language = nodes[0].language;
    match language {
        Language::Rust => {
            params["capabilities"]["experimental"] = json!({"serverStatusNotification": true});
            params["initializationOptions"] = json!({
                "cachePriming": {"enable": false},
                "checkOnSave": false
            });
            if let Some(paths) = config.rust_exclude.as_deref() {
                params["initializationOptions"]["files"] = json!({"exclude": paths});
            }
        }
        Language::Javascript | Language::Typescript => {
            let tsserver = config
                .tsserver_path
                .as_deref()
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    typescript_server_on_path()
                        .and_then(|path| path.into_os_string().into_string().ok())
                });
            if let Some(path) = tsserver {
                params["initializationOptions"] = json!({"tsserver": {"fallbackPath": path}});
            }
        }
        _ => {}
    }
    let init = Rpc::result(
        "initialize",
        rpc.exchange("initialize", params, rpc.deadline)?,
    )?;
    ensure!(
        init.pointer("/capabilities/callHierarchyProvider")
            .is_some_and(|value| value == true || value.is_object()),
        "language server does not support call hierarchy"
    );
    rpc.notify("initialized", json!({}))?;

    let mut by_uri: HashMap<Url, Vec<&SymbolDef>> = HashMap::new();
    let mut sources = HashMap::new();
    for &node in nodes {
        let path = root.join(&node.file_path);
        let uri = Url::from_file_path(&path)
            .ok()
            .context("invalid source URI")?;
        by_uri.entry(uri.clone()).or_default().push(node);
        if let std::collections::hash_map::Entry::Vacant(entry) =
            sources.entry(node.file_path.as_str())
        {
            let source = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let language_id = match node.language {
                Language::C => "c",
                Language::Cpp => "cpp",
                Language::Rust => "rust",
                Language::Go => "go",
                Language::Javascript if node.file_path.ends_with(".jsx") => "javascriptreact",
                Language::Javascript => "javascript",
                Language::Typescript if node.file_path.ends_with(".tsx") => "typescriptreact",
                Language::Typescript => "typescript",
                Language::Python => "python",
                Language::Swift => "swift",
                Language::Kotlin => "kotlin",
            };
            rpc.notify("textDocument/didOpen", json!({
                "textDocument": {"uri": uri.as_str(), "languageId": language_id, "version": 1, "text": source}
            }))?;
            entry.insert(source);
        }
    }

    let server_info = init.pointer("/serverInfo/name").and_then(Value::as_str);
    if server_info == Some("rust-analyzer") {
        rpc.wait_for_rust_analyzer()?;
    }
    if language == Language::Swift {
        rpc.wait_for_swift_index(&init)?;
    }
    rpc.deadline = Instant::now() + analysis_timeout;
    let server = server_info
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| command_name(command));

    let mut calls = Vec::new();
    for &node in nodes {
        let uri = Url::from_file_path(root.join(&node.file_path))
            .ok()
            .context("invalid source URI")?;
        let source = &sources[node.file_path.as_str()];
        let (line, character) = symbol_position(source, node);
        let location = || format!("resolving {} in {}:{}", node.name, node.file_path, line + 1);
        let items = rpc
            .request(
                "textDocument/prepareCallHierarchy",
                json!({
                    "textDocument": {"uri": uri.as_str()},
                    "position": {"line": line, "character": character}
                }),
            )
            .with_context(location)?;
        for item in items.as_array().into_iter().flatten() {
            queried.insert(&node.id);
            let outgoing = rpc
                .request("callHierarchy/outgoingCalls", json!({"item": item}))
                .with_context(location)?;
            for call in outgoing.as_array().into_iter().flatten() {
                if let Some(to) = call
                    .get("to")
                    .and_then(|to| map_item(to, &by_uri, &sources))
                {
                    calls.push(Edge {
                        from: node.id.clone(),
                        to: to.id.clone(),
                        kind: EdgeKind::Calls,
                        confidence: 1.0,
                        resolver: EdgeResolver::Lsp {
                            server: server.into(),
                        },
                    });
                }
            }
        }
    }
    Ok((server.into(), calls))
}

fn typescript_server_on_path() -> Option<PathBuf> {
    // npm tools installed separately can expose TypeScript beside their node_modules/.bin.
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.ends_with("node_modules/.bin"))
        .find_map(|dir| {
            dir.join("../typescript/lib/tsserver.js")
                .canonicalize()
                .ok()
        })
}

fn symbol_position(source: &str, node: &SymbolDef) -> (usize, usize) {
    if let Some(span) = node.name_span
        && let Some(prefix) = source.get(..span.start_byte)
    {
        let line_prefix = prefix.rsplit('\n').next().unwrap_or("");
        return (span.start_line - 1, line_prefix.encode_utf16().count());
    }
    let start = node.span.start_byte;
    let signature = &node.signature;
    let offset = signature
        .match_indices(&node.name)
        .find(|&(offset, name)| {
            let is_ident = |ch: char| ch.is_alphanumeric() || ch == '_';
            let before = signature[..offset].chars().next_back();
            let after = &signature[offset + name.len()..];
            !before.is_some_and(is_ident)
                && !after.chars().next().is_some_and(is_ident)
                && after.trim_start().starts_with(['(', '<', '['])
        })
        .map_or(0, |(offset, _)| offset);
    let prefix = source.get(..start.saturating_add(offset)).unwrap_or("");
    let line = node.span.start_line.saturating_sub(1)
        + signature
            .get(..offset)
            .unwrap_or("")
            .bytes()
            .filter(|&c| c == b'\n')
            .count();
    let character = prefix
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .encode_utf16()
        .count();
    (line, character)
}

fn map_item<'a>(
    item: &Value,
    by_uri: &HashMap<Url, Vec<&'a SymbolDef>>,
    sources: &HashMap<&str, String>,
) -> Option<&'a SymbolDef> {
    let uri = Url::parse(item.get("uri")?.as_str()?).ok()?;
    let line = item
        .pointer("/selectionRange/start/line")
        .or_else(|| item.pointer("/range/start/line"))?
        .as_u64()? as usize;
    let character = item
        .pointer("/selectionRange/start/character")
        .or_else(|| item.pointer("/range/start/character"))?
        .as_u64()? as usize;
    let name = item.get("name")?.as_str()?;
    by_uri
        .get(&uri)?
        .iter()
        .copied()
        .filter(|node| node.span.start_line <= line + 1 && line < node.span.end_line)
        .min_by_key(|node| {
            let (node_line, node_col) = symbol_position(&sources[node.file_path.as_str()], node);
            (
                node.name != name,
                node_line.abs_diff(line),
                node_col.abs_diff(character),
                node.span.end_byte - node.span.start_byte,
            )
        })
}

struct Rpc {
    child: Child,
    input: Sender<Vec<u8>>,
    written: Receiver<std::io::Result<()>>,
    output: Receiver<Result<Value>>,
    next_id: u64,
    deadline: Instant,
    request_timeout: Duration,
}

impl Rpc {
    fn start(
        root: &Path,
        command: &[String],
        startup_timeout: Duration,
        request_timeout: Duration,
    ) -> Result<Self> {
        let (program, args) = command
            .split_first()
            .context("empty language server command")?;
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                let context = if error.kind() == ErrorKind::NotFound {
                    format!(
                        "cannot start {program}; check cgraph's PATH or the executable path and its interpreter"
                    )
                } else {
                    format!("cannot start {program}")
                };
                anyhow::Error::new(error).context(context)
            })?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let (input, pending) = mpsc::channel::<Vec<u8>>();
        let (ack, written) = mpsc::channel();
        thread::spawn(move || {
            for body in pending {
                let result = write!(stdin, "Content-Length: {}\r\n\r\n", body.len())
                    .and_then(|()| stdin.write_all(&body))
                    .and_then(|()| stdin.flush());
                let done = result.is_err();
                if ack.send(result).is_err() || done {
                    break;
                }
            }
        });
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let message = read_message(&mut reader);
                let done = message.is_err();
                if tx.send(message).is_err() || done {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            written,
            output,
            next_id: 0,
            deadline: Instant::now() + startup_timeout,
            request_timeout,
        })
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let deadline = self.deadline.min(Instant::now() + self.request_timeout);
        let response = self.exchange(method, params, deadline)?;
        Self::result(method, response)
    }

    fn exchange(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let message = self
                .receive(deadline)
                .with_context(|| format!("waiting for {method}"))?;
            if message["id"] == id {
                return Ok(message);
            }
        }
    }

    fn wait_for_swift_index(&mut self, init: &Value) -> Result<()> {
        const SYNCHRONIZE: &str = "sourcekit/workspace/synchronize";
        let method = if init["capabilities"]["experimental"]
            .get(SYNCHRONIZE)
            .is_some()
        {
            SYNCHRONIZE
        } else {
            // Older Xcode releases implement the original method without advertising it.
            "workspace/synchronize"
        };
        let response = self
            .exchange(method, json!({"index": true}), self.deadline)
            .context("waiting for SourceKit-LSP to synchronize the index")?;
        if response["error"]["code"].as_i64() != Some(-32601) {
            Self::result(method, response)?;
        }
        Ok(())
    }

    fn result(method: &str, mut response: Value) -> Result<Value> {
        ensure!(
            response.get("error").is_none(),
            "{method}: {}",
            response["error"]
        );
        response
            .as_object_mut()
            .and_then(|fields| fields.remove("result"))
            .context("missing JSON-RPC result")
    }

    fn wait_for_rust_analyzer(&mut self) -> Result<()> {
        loop {
            let message = self
                .receive(self.deadline)
                .context("waiting for rust-analyzer to finish loading the workspace")?;
            if message["method"] == "experimental/serverStatus"
                && message["params"]["quiescent"] == true
            {
                return Ok(());
            }
        }
    }

    fn receive(&mut self, deadline: Instant) -> Result<Value> {
        loop {
            ensure!(
                Instant::now() < deadline,
                "language server response timed out"
            );
            let message = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))??;
            if let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) {
                let result = match method {
                    "workspace/configuration" => json!(vec![
                        Value::Null;
                        message["params"]["items"]
                            .as_array()
                            .map_or(0, Vec::len)
                    ]),
                    _ => Value::Null,
                };
                self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))?;
            } else {
                return Ok(message);
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn send(&mut self, message: &Value) -> Result<()> {
        self.input
            .send(serde_json::to_vec(message)?)
            .context("language server stdin is closed")?;
        let timeout = self
            .deadline
            .saturating_duration_since(Instant::now())
            .min(self.request_timeout);
        self.written
            .recv_timeout(timeout)
            .context("writing to language server")??;
        Ok(())
    }
}

impl Drop for Rpc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_message(reader: &mut impl BufRead) -> Result<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        ensure!(
            reader.read_line(&mut line)? > 0,
            "language server closed stdout"
        );
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse::<usize>()?);
        }
    }
    let length = length.context("missing Content-Length")?;
    ensure!(
        length <= 32 * 1024 * 1024,
        "language server message is too large"
    );
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}
