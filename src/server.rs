//! Bundled UI and read-only loopback API. Paths are authorized at launch.
use crate::{Evidence, baseline, codex_session, tool_preview};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderValue, Request, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
};

struct App {
    workspaces: Vec<(PathBuf, Evidence)>,
    sessions: Vec<PathBuf>,
    host: String,
    encoding: Option<String>,
    captures: Mutex<HashMap<usize, Arc<Evidence>>>,
}

#[derive(Serialize)]
struct Catalog<'a> {
    workspaces: Vec<String>,
    sessions: Vec<String>,
    baseline: &'a Evidence,
}

async fn catalog(State(app): State<Arc<App>>) -> Response {
    Json(Catalog {
        workspaces: app
            .workspaces
            .iter()
            .map(|(path, _)| path.to_string_lossy().into_owned())
            .collect(),
        sessions: app
            .sessions
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        baseline: &app.workspaces[0].1,
    })
    .into_response()
}

async fn session(State(app): State<Arc<App>>, Path(index): Path<usize>) -> Response {
    let Some(path) = app.sessions.get(index).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::task::spawn_blocking(move || codex_session(&path)).await {
        Ok(Ok(evidence)) => {
            let evidence = Arc::new(evidence);
            let response = Json(evidence.as_ref()).into_response();
            app.captures
                .lock()
                .expect("capture lock")
                .insert(index, evidence);
            response
        }
        _ => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Session could not be read",
        )
            .into_response(),
    }
}

async fn workspace(State(app): State<Arc<App>>, Path(index): Path<usize>) -> Response {
    match app.workspaces.get(index) {
        Some((_, evidence)) => Json(evidence).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn preview(
    State(app): State<Arc<App>>,
    Path((workspace, index)): Path<(usize, usize)>,
) -> Response {
    let Some(item) = app
        .workspaces
        .get(workspace)
        .and_then(|(_, evidence)| evidence.items.get(index))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match baseline::instruction_preview(item) {
        Ok(Some(text)) => Json(serde_json::json!({ "text": text })).into_response(),
        _ => (
            StatusCode::NOT_FOUND,
            "Preview unavailable or source changed",
        )
            .into_response(),
    }
}

async fn action_preview(
    State(app): State<Arc<App>>,
    Path((session, index)): Path<(usize, usize)>,
) -> Response {
    let capture = app
        .captures
        .lock()
        .expect("capture lock")
        .get(&session)
        .cloned();
    let Some(capture) = capture else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let encoding = app.encoding.clone();
    match tokio::task::spawn_blocking(move || {
        let Some(item) = capture.items.get(index) else {
            return Ok(None);
        };
        tool_preview(item, encoding.as_deref())
    })
    .await
    {
        Ok(Ok(Some(preview))) => Json(preview).into_response(),
        _ => (
            StatusCode::NOT_FOUND,
            "Preview unavailable or source changed",
        )
            .into_response(),
    }
}

async fn guard(
    State(app): State<Arc<App>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    // Exact loopback authority blocks DNS rebinding. Require a same-origin
    // custom header for API reads; a foreign origin cannot preflight it.
    if request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        != Some(app.host.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if request.uri().path().starts_with("/api/")
        && request
            .headers()
            .get("x-context-unfold")
            .and_then(|value| value.to_str().ok())
            != Some("local-ui")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn asset(content_type: &'static str, text: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], text)
}

/// Enumerate filenames only in an explicitly authorized session directory.
/// Session contents are read lazily when the user selects a file.
fn session_files(root: &std::path::Path) -> io::Result<Vec<PathBuf>> {
    let mut pending = vec![root.canonicalize()?];
    let mut sessions = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() && entry.path().extension().is_some_and(|ext| ext == "jsonl") {
                sessions.push(entry.path());
            }
        }
    }
    Ok(sessions)
}

pub async fn serve(
    workspaces: Vec<PathBuf>,
    codex_home: Option<PathBuf>,
    encoding: Option<String>,
    sessions: Vec<PathBuf>,
    session_dirs: Vec<PathBuf>,
) -> io::Result<()> {
    let mut selected = Vec::new();
    for workspace in workspaces {
        let workspace = workspace.canonicalize()?;
        if selected.iter().any(|(path, _)| *path == workspace) {
            continue;
        }
        let baseline = baseline::discover(&workspace, codex_home.as_deref(), encoding.as_deref())?;
        selected.push((workspace, baseline));
    }
    if selected.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "select a workspace",
        ));
    }
    let mut authorized = Vec::new();
    for path in sessions {
        let path = path.canonicalize()?;
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session must be a regular JSONL file",
            ));
        }
        if !authorized.contains(&path) {
            authorized.push(path);
        }
    }
    for dir in session_dirs {
        let mut discovered = session_files(&dir)?;
        discovered.sort_by(|a, b| b.cmp(a));
        for path in discovered {
            if !authorized.contains(&path) {
                authorized.push(path);
            }
        }
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let host = listener.local_addr()?.to_string();
    let app = Arc::new(App {
        workspaces: selected,
        sessions: authorized,
        host: host.clone(),
        encoding,
        captures: Mutex::new(HashMap::new()),
    });
    let router = router(app);
    println!("Context Unfold: http://{host}/");
    axum::serve(listener, router).await
}

fn router(app: Arc<App>) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async { asset("text/css; charset=utf-8", include_str!("../web/style.css")) }),
        )
        .route("/api/catalog", get(catalog))
        .route("/api/session/{index}", get(session))
        .route("/api/workspace/{index}", get(workspace))
        .route("/api/workspace/{workspace}/preview/{index}", get(preview))
        .route(
            "/api/session/{session}/preview/{index}",
            get(action_preview),
        )
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use tower::ServiceExt;

    #[tokio::test]
    async fn loopback_api_is_read_only_and_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("demo.jsonl");
        std::fs::write(
            &session,
            include_str!("../tests/fixtures/demo-session.jsonl"),
        )
        .unwrap();
        let app = router(Arc::new(App {
            workspaces: vec![(dir.path().into(), Evidence::default())],
            sessions: vec![session],
            host: "127.0.0.1:12345".into(),
            encoding: None,
            captures: Mutex::new(HashMap::new()),
        }));
        for (uri, host, header, status) in [
            ("/", "127.0.0.1:12345", false, StatusCode::OK),
            (
                "/api/catalog",
                "localhost:12345",
                true,
                StatusCode::FORBIDDEN,
            ),
            (
                "/api/catalog",
                "127.0.0.1:12345",
                false,
                StatusCode::FORBIDDEN,
            ),
            ("/api/catalog", "127.0.0.1:12345", true, StatusCode::OK),
            (
                "/api/session/1",
                "127.0.0.1:12345",
                true,
                StatusCode::NOT_FOUND,
            ),
            (
                "/api/session/0/preview/1",
                "127.0.0.1:12345",
                true,
                StatusCode::NOT_FOUND,
            ),
            ("/api/session/0", "127.0.0.1:12345", true, StatusCode::OK),
            (
                "/api/session/0/preview/1",
                "127.0.0.1:12345",
                true,
                StatusCode::OK,
            ),
        ] {
            let mut request = Request::builder().uri(uri).header("host", host);
            if header {
                request = request.header("x-context-unfold", "local-ui");
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{uri}");
            if status == StatusCode::OK {
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
                let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
                if uri == "/api/session/0" {
                    assert!(!String::from_utf8_lossy(&body).contains("hello world"));
                } else if uri == "/api/session/0/preview/1" {
                    assert!(String::from_utf8_lossy(&body).contains("hello world"));
                }
            }
        }
        let request = Request::builder()
            .method("POST")
            .uri("/api/catalog")
            .header("host", "127.0.0.1:12345")
            .header("x-context-unfold", "local-ui")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.oneshot(request).await.unwrap().status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
    }
}
