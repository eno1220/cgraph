mod api;
mod assets;

use std::{
    collections::{BTreeSet, HashMap},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    routing::{get, post},
};
use cap_std::{ambient_authority, fs::Dir};
use tokio::{net::TcpListener, sync::OnceCell};
use tower_http::trace::TraceLayer;
use url::Url;

use crate::{
    cli::{Resolution, ServeView},
    config::{Config, ResolverMode},
    model::{CodeGraph, EdgeKind, EdgeResolver, FileSymbols},
    parser, resolver,
};

struct App {
    root: std::path::PathBuf,
    source: Dir,
    files: Vec<FileSymbols>,
    config: Config,
    heuristic: OnceCell<HeuristicAnalysis>,
    lsp: OnceCell<Arc<CodeGraph>>,
}

struct HeuristicAnalysis {
    graph: Arc<CodeGraph>,
    references: resolver::ReferenceIndex,
}

impl App {
    fn new(root: std::path::PathBuf, files: Vec<FileSymbols>, config: Config) -> Result<Self> {
        let source = Dir::open_ambient_dir(&root, ambient_authority())?;
        Ok(Self {
            root,
            source,
            files,
            config,
            heuristic: OnceCell::new(),
            lsp: OnceCell::new(),
        })
    }

    async fn heuristic(self: &Arc<Self>) -> Result<&HeuristicAnalysis> {
        let app = Arc::clone(self);
        Ok(self
            .heuristic
            .get_or_try_init(|| async move {
                tokio::task::spawn_blocking(move || {
                    let (graph, references) =
                        resolver::HeuristicResolver::with_references(&app.root, &app.files);
                    HeuristicAnalysis {
                        graph: Arc::new(graph),
                        references,
                    }
                })
                .await
            })
            .await?)
    }

    async fn graph(self: &Arc<Self>, mode: ResolverMode) -> Result<Arc<CodeGraph>> {
        if mode == ResolverMode::Heuristic {
            return Ok(Arc::clone(&self.heuristic().await?.graph));
        }
        let app = Arc::clone(self);
        let graph = self
            .lsp
            .get_or_try_init(|| async move {
                tokio::task::spawn_blocking(move || {
                    let graph = resolver::resolve(&app.root, &app.files, mode, &app.config)?;
                    report_used_language_servers(&graph);
                    Ok::<_, anyhow::Error>(Arc::new(graph))
                })
                .await?
            })
            .await?;
        Ok(Arc::clone(graph))
    }
}

fn report_used_language_servers(graph: &CodeGraph) {
    let languages: HashMap<_, _> = graph
        .nodes
        .iter()
        .map(|node| (&node.id, node.language))
        .collect();
    let used: BTreeSet<_> = graph
        .edges
        .iter()
        .filter_map(|edge| match (&edge.kind, &edge.resolver) {
            (EdgeKind::Calls, EdgeResolver::Lsp { server }) => {
                Some((languages[&edge.from], server.as_str()))
            }
            _ => None,
        })
        .collect();
    if used.is_empty() {
        eprintln!("LSP used for calls: none");
    } else {
        let used = used
            .into_iter()
            .map(|(language, server)| format!("{} ({server})", language.label()))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!("LSP used for calls: {used}");
    }
}

fn routes(app: App) -> Router {
    Router::new()
        .route("/api/resolver", get(api::resolver_mode))
        .route("/api/graph", get(api::graph))
        .route("/api/file", get(api::file))
        .route("/api/open-editor", post(api::open_editor))
        .fallback(get(assets::get))
        .layer(TraceLayer::new_for_http())
        .with_state(Arc::new(app))
}

fn relative_path(value: &str) -> Result<&Path> {
    let path = Path::new(value);
    ensure!(
        !value.is_empty()
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "expected a repository-relative file path"
    );
    Ok(path)
}

fn focus_path(source: &Dir, value: &str) -> Result<PathBuf> {
    let path = relative_path(value)?;
    match source.canonicalize(path) {
        Ok(path) => Ok(path),
        // A file absent from the analysis still opens the full graph.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path.components().collect()),
        Err(error) => Err(error.into()),
    }
}

pub async fn serve(
    path: &Path,
    host: &str,
    port: u16,
    browser: bool,
    resolution: &Resolution,
    view: &ServeView,
) -> Result<()> {
    let (root, files) = parser::scan(path, None, None)?;
    let mut config = Config::load(&root)?;
    resolution.apply(&mut config);
    let app = App::new(root, files, config)?;
    let focus_file = view
        .focus_file
        .as_deref()
        .map(|value| {
            focus_path(&app.source, value)
                .with_context(|| format!("invalid --focus-file {value:?}"))
        })
        .transpose()?;
    let app = routes(app);
    let listener = TcpListener::bind((host, port))
        .await
        .with_context(|| format!("cannot listen on {host}:{port}"))?;
    let addr = listener.local_addr()?;
    let browser_ip = match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let addr = SocketAddr::new(browser_ip, addr.port());
    let mut url = Url::parse(&format!("http://{addr}"))?;
    if view.graph_only || focus_file.is_some() {
        let mut query = url.query_pairs_mut();
        if view.graph_only {
            query.append_pair("graph-only", "true");
        }
        if let Some(file) = focus_file {
            query.append_pair("focus-file", &file.to_string_lossy());
            if let Some(line) = view.focus_line {
                query.append_pair("focus-line", &line.to_string());
            }
        }
    }
    println!("cgraph listening on {url}");
    if browser && let Err(error) = open::that_detached(url.as_str()) {
        eprintln!("Cannot open browser: {error}");
    }
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    async fn get(app: &Router, uri: &str) -> axum::response::Response {
        app.clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn json_body(response: axum::response::Response) -> Value {
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn returns_the_lsp_error_to_the_graph_view() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("main.swift"),
            "func baz() {}\nfunc foo() { baz() }\n",
        )
        .unwrap();
        let (root, files) = parser::scan(temp.path(), None, None).unwrap();
        let mut config = Config::default();
        config.resolver.default = ResolverMode::Lsp;
        config.resolver.fallback_heuristic = false;
        config.lsp.swift = vec![
            "python3".into(),
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mock_lsp.py").into(),
            "swift=swift".into(),
            "--empty".into(),
        ];
        let app = routes(App::new(root, files, config).unwrap());
        let response = get(&app, "/api/graph").await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let error = json_body(response).await;
        assert!(
            error["error"]
                .as_str()
                .unwrap()
                .contains("returned no call hierarchy items"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn serves_graph_source_and_zed_uri() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("main.rs"),
            "fn helper() {}\nfn main() { helper(); }\n",
        )
        .unwrap();
        let (root, files) = parser::scan(temp.path(), None, None).unwrap();
        let mut config = Config::default();
        config.resolver.default = ResolverMode::Lsp;
        let lsp_app = routes(App::new(root.clone(), files.clone(), config).unwrap());
        let app = routes(App::new(root, files, Config::default()).unwrap());
        assert_eq!(
            json_body(get(&app, "/api/resolver").await).await,
            json!("heuristic")
        );
        assert_eq!(
            json_body(get(&lsp_app, "/api/resolver").await).await,
            json!("lsp")
        );

        let asset = get(&app, "/").await;
        assert_eq!(asset.status(), StatusCode::OK);
        assert!(
            asset.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );

        let graph = json_body(get(&app, "/api/graph?resolver=heuristic").await).await;
        assert_eq!(graph["edges"][0]["kind"], "calls");
        assert_eq!(graph["edges"][0]["to"], "main.rs::helper#1");

        let file = json_body(get(&app, "/api/file?path=main.rs&start=2&end=2").await).await;
        assert_eq!(file["content"], "fn main() { helper(); }\n");
        assert_eq!(file["total_lines"], 2);

        let request = Request::post("/api/open-editor")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"path": "main.rs", "line": 2, "col": 4, "editor": "zed"}).to_string(),
            ))
            .unwrap();
        let editor = json_body(app.oneshot(request).await.unwrap()).await;
        assert_eq!(editor["status"], "ok");
        assert!(editor["uri"].as_str().unwrap().ends_with("/main.rs:2:4"));
    }

    #[tokio::test]
    async fn source_links_keep_each_occurrence_and_omit_ambiguous_or_stale_references() {
        let temp = tempfile::tempdir().unwrap();
        let source = concat!(
            "mod helper;\r\n",
            "use helper::Item;\r\n",
            "fn run(i: &Item) { /* 日本語 😀 */ helper::read(i); helper::read(i); missing(); }\r\n",
            "mod a { pub fn duplicate() {} }\r\n",
            "mod b { pub fn duplicate() {} }\r\n",
            "fn unrelated() { duplicate(); unrelated::run(); }\r\n",
        );
        let path = temp.path().join("main.rs");
        std::fs::write(&path, source).unwrap();
        std::fs::write(
            temp.path().join("helper.rs"),
            "pub struct Item;\npub fn read(_: &Item) {}\n",
        )
        .unwrap();
        let (root, files) = parser::scan(temp.path(), None, None).unwrap();
        let app = routes(App::new(root, files, Config::default()).unwrap());

        let uri = "/api/file?path=main.rs&references=true";
        let file = json_body(get(&app, uri).await).await;
        assert_eq!(file["analysis_current"], true);
        let links = |file: &Value, field: &str| {
            let text: Vec<_> = file["content"].as_str().unwrap().encode_utf16().collect();
            file[field]
                .as_array()
                .unwrap()
                .iter()
                .map(|link| {
                    let start = link["start"].as_u64().unwrap() as usize;
                    let end = link["end"].as_u64().unwrap() as usize;
                    (
                        String::from_utf16(&text[start..end]).unwrap(),
                        link["target"].as_str().unwrap().to_owned(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let expected = [
            ("Item".into(), "helper.rs::Item#1".into()),
            ("read".into(), "helper.rs::read#2".into()),
            ("read".into(), "helper.rs::read#2".into()),
        ];
        assert_eq!(links(&file, "references"), expected);
        assert_eq!(
            links(&file, "definitions"),
            [
                ("helper".into(), "main.rs::helper#1".into()),
                ("run".into(), "main.rs::run#3".into()),
                ("a".into(), "main.rs::a#4".into()),
                ("duplicate".into(), "main.rs::a::duplicate#4".into()),
                ("b".into(), "main.rs::b#5".into()),
                ("duplicate".into(), "main.rs::b::duplicate#5".into()),
                ("unrelated".into(), "main.rs::unrelated#6".into()),
            ]
        );
        let sliced = json_body(get(&app, &format!("{uri}&start=3&end=3")).await).await;
        assert_eq!(links(&sliced, "references"), expected);
        assert_eq!(
            links(&sliced, "definitions"),
            [("run".into(), "main.rs::run#3".into())]
        );
        let plain = json_body(get(&app, "/api/file?path=main.rs").await).await;
        assert!(plain.get("references").is_none());
        assert!(plain.get("definitions").is_none());
        let graph = json_body(get(&app, "/api/graph").await).await;
        assert!(graph.get("references").is_none());
        assert_eq!(
            graph["edges"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|edge| edge["to"] == "helper.rs::read#2")
                .count(),
            1
        );

        std::fs::write(path, format!("// Updated\n{source}")).unwrap();
        let stale = json_body(get(&app, uri).await).await;
        assert_eq!(stale["analysis_current"], false);
        assert!(links(&stale, "references").is_empty());
        assert!(links(&stale, "definitions").is_empty());
    }

    #[tokio::test]
    async fn rejects_source_paths_outside_the_root() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let root = temp.path().canonicalize().unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.join("outside.rs")).unwrap();

        let app = routes(App::new(root, vec![], Config::default()).unwrap());
        for uri in [
            "/api/file?path=%2e%2e%2fsecret.rs",
            "/api/file?path=%2Fetc%2Fhosts",
        ] {
            assert_eq!(get(&app, uri).await.status(), StatusCode::BAD_REQUEST);
        }
        #[cfg(unix)]
        {
            assert_eq!(
                get(&app, "/api/file?path=outside.rs").await.status(),
                StatusCode::FORBIDDEN
            );
            let request = Request::post("/api/open-editor")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"path":"outside.rs","line":1,"col":1}"#))
                .unwrap();
            assert_eq!(
                app.oneshot(request).await.unwrap().status(),
                StatusCode::FORBIDDEN
            );
        }
    }
}
