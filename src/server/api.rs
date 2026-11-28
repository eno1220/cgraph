use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use crate::{
    config::{EditorKind, ResolverMode},
    editor,
    model::{CodeGraph, Span, SymbolId, source_fingerprint},
};

use super::{App, relative_path};

#[derive(Debug)]
pub(super) struct ApiError(StatusCode, String);

impl ApiError {
    fn bad(message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }

    fn io(error: io::Error) -> Self {
        let status = match error.kind() {
            io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
            io::ErrorKind::PermissionDenied => StatusCode::FORBIDDEN,
            io::ErrorKind::InvalidData => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self(status, error.to_string())
    }

    fn internal(error: impl std::fmt::Display) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({"error": self.1}))).into_response()
    }
}

#[derive(Deserialize)]
pub(super) struct GraphQuery {
    resolver: Option<ResolverMode>,
}

pub(super) async fn resolver_mode(State(app): State<Arc<App>>) -> Json<ResolverMode> {
    Json(app.config.resolver.default)
}

pub(super) async fn graph(
    State(app): State<Arc<App>>,
    Query(query): Query<GraphQuery>,
) -> Result<Json<Arc<CodeGraph>>, ApiError> {
    let mode = query.resolver.unwrap_or(app.config.resolver.default);
    app.graph(mode).await.map(Json).map_err(ApiError::internal)
}

#[derive(Deserialize)]
pub(super) struct FileQuery {
    path: String,
    start: Option<usize>,
    end: Option<usize>,
    #[serde(default)]
    references: bool,
}

#[derive(Serialize)]
pub(super) struct FileContent {
    path: String,
    content: String,
    total_lines: usize,
    start_line: usize,
    end_line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    references: Option<Vec<SourceLink>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    definitions: Option<Vec<SourceLink>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    analysis_current: Option<bool>,
}

#[derive(Serialize)]
struct SourceLink {
    // UTF-16 offsets relative to the returned content, for browser DOM ranges.
    start: usize,
    end: usize,
    target: SymbolId,
}

pub(super) async fn file(
    State(app): State<Arc<App>>,
    Query(query): Query<FileQuery>,
) -> Result<Json<FileContent>, ApiError> {
    let start = query.start.unwrap_or(1);
    if start == 0 || query.end.is_some_and(|end| end < start) {
        return Err(ApiError::bad("line range must be one-based and ordered"));
    }
    let relative = relative_path(&query.path)
        .map_err(|error| ApiError::bad(error.to_string()))?
        .to_owned();
    let reader = Arc::clone(&app);
    let (source, fingerprint) = tokio::task::spawn_blocking(move || {
        let metadata = reader.source.metadata(&relative).map_err(ApiError::io)?;
        if !metadata.is_file() {
            return Err(ApiError::bad("path must refer to a regular file"));
        }
        let mut source = String::new();
        reader
            .source
            .open(relative)
            .map_err(ApiError::io)?
            .read_to_string(&mut source)
            .map_err(ApiError::io)?;
        let fingerprint = query.references.then(|| source_fingerprint(&source));
        Ok((source, fingerprint))
    })
    .await
    .map_err(ApiError::internal)??;
    let total = source.lines().count();
    let end = query.end.unwrap_or(total).min(total);
    let (offset, content) = if query.start.is_none() && query.end.is_none() {
        (0, source.as_str())
    } else {
        let mut lines = source.split_inclusive('\n');
        let offset = lines.by_ref().take(start - 1).map(str::len).sum::<usize>();
        let length = lines
            .take(end.saturating_add(1).saturating_sub(start))
            .map(str::len)
            .sum::<usize>();
        (offset, &source[offset..offset + length])
    };
    let analyzed_file = fingerprint.and_then(|_| {
        let index = app
            .files
            .binary_search_by(|file| file.file_path.cmp(&query.path))
            .ok()?;
        Some(&app.files[index])
    });
    let analysis_current = analyzed_file.and_then(|file| {
        file.source_fingerprint
            .map(|expected| Some(expected) == fingerprint)
    });
    let mut references = query.references.then(Vec::new);
    let mut definitions = query.references.then(Vec::new);
    if let Some(file) = analyzed_file.filter(|_| analysis_current == Some(true)) {
        let analysis = app.heuristic().await.map_err(ApiError::internal)?;
        let resolved = analysis
            .references
            .get(&query.path)
            .into_iter()
            .flatten()
            .map(|reference| (reference.span, &reference.target));
        references = Some(source_links(content, offset, resolved));
        let names = file
            .symbols
            .iter()
            .filter_map(|symbol| Some((symbol.name_span?, &symbol.id)));
        definitions = Some(source_links(content, offset, names));
    }
    Ok(Json(FileContent {
        path: query.path,
        content: content.into(),
        total_lines: total,
        start_line: start,
        end_line: end,
        references,
        definitions,
        analysis_current,
    }))
}

fn source_links<'a>(
    content: &str,
    offset: usize,
    spans: impl Iterator<Item = (Span, &'a SymbolId)>,
) -> Vec<SourceLink> {
    let mut spans: Vec<_> = spans
        .filter(|(span, _)| {
            span.start_byte >= offset
                && span.end_byte <= offset + content.len()
                && span.start_byte < span.end_byte
        })
        .collect();
    spans.sort_unstable_by_key(|(span, target)| (span.start_byte, span.end_byte, *target));
    spans.dedup();
    let mut links = Vec::new();
    let mut previous_byte = 0;
    let mut previous_end = 0;
    for matches in spans.chunk_by(|(a, _), (b, _)| a.start_byte == b.start_byte) {
        let [(span, target)] = matches else { continue };
        let start_byte = span.start_byte - offset;
        let end_byte = span.end_byte - offset;
        let (Some(prefix), Some(token)) = (
            content.get(previous_byte..start_byte),
            content.get(start_byte..end_byte),
        ) else {
            continue;
        };
        let start = previous_end + prefix.encode_utf16().count();
        let end = start + token.encode_utf16().count();
        links.push(SourceLink {
            start,
            end,
            target: (*target).clone(),
        });
        previous_byte = end_byte;
        previous_end = end;
    }
    links
}

#[derive(Deserialize)]
pub(super) struct EditorRequest {
    path: String,
    line: usize,
    col: usize,
    editor: Option<EditorKind>,
}

pub(super) async fn open_editor(
    State(app): State<Arc<App>>,
    Json(request): Json<EditorRequest>,
) -> Result<Json<editor::OpenResult>, ApiError> {
    if request.line == 0 || request.col == 0 {
        return Err(ApiError::bad("line and column must be one-based"));
    }
    let relative =
        relative_path(&request.path).map_err(|error| ApiError::bad(error.to_string()))?;
    let path = canonical_file(&app, relative).await?;
    editor::open(
        &app.config.editor,
        request.editor.unwrap_or(app.config.editor.kind),
        &path,
        request.line,
        request.col,
    )
    .await
    .map(Json)
    .map_err(ApiError::internal)
}

async fn canonical_file(app: &App, path: &Path) -> Result<PathBuf, ApiError> {
    let path = tokio::fs::canonicalize(app.root.join(path))
        .await
        .map_err(ApiError::io)?;
    if !path.starts_with(&app.root) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "path is outside the repository".into(),
        ));
    }
    if !tokio::fs::metadata(&path)
        .await
        .map_err(ApiError::io)?
        .is_file()
    {
        return Err(ApiError::bad("path must refer to a regular file"));
    }
    Ok(path)
}
