//! Read-only HTTP interface to a pinned index. No access logs, dynamic
//! metric labels, user coordinates or query text in operational diagnostics.
use crate::{
    Index,
    output::collection_bytes,
    query::{Config, Mode, parse_http},
};
use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::{
        StatusCode,
        header::{ACCEPT_LANGUAGE, CACHE_CONTROL, CONTENT_TYPE, RETRY_AFTER},
    },
    response::{IntoResponse, Response},
    routing::get,
};
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore, task::spawn_blocking};

pub struct Options {
    pub import_date: String,
    pub metrics: bool,
    pub query_timeout: Duration,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            import_date: String::new(),
            metrics: false,
            query_timeout: Duration::from_secs(7),
        }
    }
}

#[derive(Default)]
struct Counts {
    success: AtomicU64,
    invalid: AtomicU64,
    overload: AtomicU64,
    timeouts: AtomicU64,
    failures: AtomicU64,
}

struct App {
    index: Index,
    config: Config,
    status: Bytes,
    jobs: usize,
    query_timeout: Duration,
    permits: Arc<Semaphore>,
    counts: Option<Counts>,
}

impl App {
    fn new(index: Index, config: Config, jobs: usize, options: Options) -> Result<Self, String> {
        if jobs == 0 || jobs > Semaphore::MAX_PERMITS {
            return Err("Invalid search concurrency.".into());
        }
        let mut import_date = options.import_date;
        if import_date.ends_with("+00:00") {
            import_date.truncate(import_date.len() - 6);
            import_date.push('Z');
        }
        let status = serde_json::to_vec(&serde_json::json!({
            "status":"Ok",
            "import_date":import_date,
            "version":env!("CARGO_PKG_VERSION"),
            "git_commit":option_env!("GIT_COMMIT").unwrap_or("unknown")
        }))
        .map_err(|e| e.to_string())?;
        Ok(Self {
            index,
            config,
            status: status.into(),
            jobs,
            query_timeout: options.query_timeout,
            permits: Arc::new(Semaphore::new(jobs)),
            counts: options.metrics.then(Counts::default),
        })
    }

    fn execute(
        &self,
        mode: Mode,
        raw: &str,
        lang: Option<&str>,
        active: &dyn Fn() -> bool,
    ) -> Response {
        let query = match parse_http(mode, raw, lang, &self.config) {
            Ok(query) => query,
            Err(error) => {
                return match serde_json::to_vec(&error) {
                    Ok(body) => json(StatusCode::BAD_REQUEST, body),
                    Err(_) => failure(),
                };
            }
        };
        let result = if query.has_no_tokens() {
            Ok(Vec::new())
        } else {
            self.index.search_while(&query, active)
        };
        let docs = match result {
            Ok(docs) => docs,
            // Never reflect storage errors, file paths or debug data.
            Err(reason) => {
                return match reason.as_str() {
                    "search outside supported bounds"
                    | "reverse search area too large"
                    | "search word too long"
                    | "too many query clauses"
                    | "too many excluded terms"
                    | "missing positive search terms"
                    | "too many candidates, refine the search"
                    | "candidate payloads too large" => json(
                        StatusCode::BAD_REQUEST,
                        r#"{"message":"Please refine the search."}"#,
                    ),
                    _ => failure(),
                };
            }
        };
        if !active() {
            return failure();
        }
        match collection_bytes(&query, docs) {
            Ok(body) => json(StatusCode::OK, body),
            Err(_) => failure(),
        }
    }
}

fn json(code: StatusCode, body: impl Into<Bytes>) -> Response {
    (
        code,
        [
            (CONTENT_TYPE, "application/json"),
            (CACHE_CONTROL, "no-store"),
        ],
        body.into(),
    )
        .into_response()
}

fn failure() -> Response {
    json(
        StatusCode::INTERNAL_SERVER_ERROR,
        r#"{"message":"Search unavailable."}"#,
    )
}

async fn search(mode: Mode, State(app): State<Arc<App>>, request: Request) -> Response {
    let worker = app.clone();
    let (language, uri) = {
        let (mut parts, _) = request.into_parts();
        (parts.headers.remove(ACCEPT_LANGUAGE), parts.uri)
    };
    run_job(&app, app.query_timeout, move |active| {
        worker.execute(
            mode,
            uri.query().unwrap_or_default(),
            language.as_ref().and_then(|v| v.to_str().ok()),
            active,
        )
    })
    .await
}

fn unavailable(message: &'static str) -> Response {
    let mut response = json(StatusCode::SERVICE_UNAVAILABLE, message);
    response
        .headers_mut()
        .insert(RETRY_AFTER, axum::http::HeaderValue::from_static("1"));
    response
}

async fn run_job(
    app: &App,
    timeout: Duration,
    job: impl FnOnce(&dyn Fn() -> bool) -> Response + Send + 'static,
) -> Response {
    // Never queue unbounded work on the runtime's blocking pool. Keep the
    // permit inside the closure so client cancellation cannot free a CPU slot
    // while the prior job is still searching or serializing.
    let Ok(permit) = app.permits.clone().try_acquire_owned() else {
        if let Some(counts) = &app.counts {
            counts.overload.fetch_add(1, Relaxed);
        }
        return unavailable(r#"{"message":"Search busy. Please retry."}"#);
    };
    // Only the request future owns a strong reference. Its drop (including
    // timeout or disconnect) signals the CPU worker even if it is detached.
    let request = Arc::new(());
    let signal = Arc::downgrade(&request);
    let mut worker = spawn_blocking(move || {
        let _permit = permit;
        let active = || signal.strong_count() != 0;
        if !active() {
            return failure();
        }
        job(&active)
    });
    let response = match tokio::time::timeout(timeout, &mut worker).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => failure(),
        Err(_) => {
            // Cancels queued work. Already-running blocking jobs retain
            // their permits until the closure exits.
            worker.abort();
            if let Some(counts) = &app.counts {
                counts.timeouts.fetch_add(1, Relaxed);
            }
            return unavailable(r#"{"message":"Search timed out. Please retry."}"#);
        }
    };
    if let Some(counts) = &app.counts {
        let counter = match response.status() {
            StatusCode::OK => &counts.success,
            StatusCode::BAD_REQUEST => &counts.invalid,
            _ => &counts.failures,
        };
        counter.fetch_add(1, Relaxed);
    }
    response
}

async fn status(State(app): State<Arc<App>>) -> Response {
    json(StatusCode::OK, app.status.clone())
}

async fn metrics(State(app): State<Arc<App>>) -> Response {
    let Some(c) = &app.counts else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let body = format!(
        concat!(
            "# TYPE places_documents gauge\nplaces_documents {}\n",
            "# TYPE places_search_in_flight gauge\nplaces_search_in_flight {}\n",
            "# TYPE places_search_success_total counter\nplaces_search_success_total {}\n",
            "# TYPE places_search_invalid_total counter\nplaces_search_invalid_total {}\n",
            "# TYPE places_search_overload_total counter\nplaces_search_overload_total {}\n",
            "# TYPE places_search_timeout_total counter\nplaces_search_timeout_total {}\n",
            "# TYPE places_search_failures_total counter\nplaces_search_failures_total {}\n",
        ),
        app.index.len(),
        app.jobs - app.permits.available_permits(),
        c.success.load(Relaxed),
        c.invalid.load(Relaxed),
        c.overload.load(Relaxed),
        c.timeouts.load(Relaxed),
        c.failures.load(Relaxed),
    );
    (
        [
            (CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

// Preserve the documented 404 problem type for clients which branch on
// it. Echo only the requested path, never a query, header or request body.
async fn not_found(request: Request) -> Response {
    let title = format!(
        "Endpoint {} {} not found",
        request.method(),
        request.uri().path()
    );
    let problem = serde_json::json!({
        "title": title, "status": 404,
        "type":"https://javalin.io/documentation#endpointnotfound",
        "details": {}
    });
    json(StatusCode::NOT_FOUND, problem.to_string())
}

fn router(app: Arc<App>) -> Router {
    let mut routes = Router::new()
        .route("/status", get(status))
        .route("/status/", get(status));
    for (path, mode) in [
        ("/api", Mode::Forward),
        ("/reverse", Mode::Reverse),
        ("/structured", Mode::Structured),
    ] {
        let route = get(move |state, request| search(mode, state, request));
        routes = routes
            .route(path, route.clone())
            .route(&format!("{path}/"), route);
    }
    if app.counts.is_some() {
        routes = routes
            .route("/metrics", get(metrics))
            .route("/metrics/", get(metrics));
    }
    routes
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .with_state(app)
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _=term.recv()=>(),
            _=tokio::signal::ctrl_c()=>(),
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

pub async fn serve(
    index: Index,
    config: Config,
    addr: SocketAddr,
    jobs: usize,
) -> Result<(), String> {
    serve_with_options(index, config, addr, jobs, Options::default()).await
}

pub async fn serve_with_options(
    index: Index,
    config: Config,
    addr: SocketAddr,
    jobs: usize,
    options: Options,
) -> Result<(), String> {
    let app = Arc::new(App::new(index, config, jobs, options)?);
    let listener = TcpListener::bind(addr).await.map_err(|e| e.to_string())?;
    axum::serve(listener, router(app))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Builder, Document};
    use axum::{
        body::{Body, to_bytes},
        http::HeaderMap,
    };
    use serde_json::Value;
    use tower::ServiceExt;

    fn fixture(metrics: bool) -> (tempfile::TempDir, Arc<App>, Router) {
        let dir = tempfile::tempdir().unwrap();
        let mut builder = Builder::create(dir.path(), 30_000_000).unwrap();
        builder
            .add(&Document {
                uid: "1".into(),
                osm_type: "N".into(),
                osm_id: 1,
                osm_key: "place".into(),
                osm_value: "city".into(),
                layer: "city".into(),
                country_code: "ro".into(),
                names: [
                    ("name".into(), "București".into()),
                    ("name:en".into(), "Bucharest".into()),
                ]
                .into(),
                lon: 26.1025,
                lat: 44.4268,
                importance: 0.8,
                ..Document::default()
            })
            .unwrap();
        builder.finish().unwrap();
        let index = Index::open(dir.path()).unwrap();
        let app = Arc::new(
            App::new(
                index,
                Config::default(),
                1,
                Options {
                    metrics,
                    import_date: "2026-01-06T15:53:42+00:00".into(),
                    ..Options::default()
                },
            )
            .unwrap(),
        );
        (dir, app.clone(), router(app))
    }

    async fn request(router: &Router, url: &str) -> (StatusCode, HeaderMap, String) {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(url)
                    .header(ACCEPT_LANGUAGE, "en-GB,en;q=0.9")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        (
            parts.status,
            parts.headers,
            String::from_utf8(body.to_vec()).unwrap(),
        )
    }

    #[tokio::test]
    async fn symbol_only_requests_cannot_become_category_searches() {
        let (_dir, _app, r) = fixture(false);
        for term in ["%C2%A0", "%E2%80%87", "%E2%80%AF", "--", "%E2%98%95"] {
            for filter in ["", "&countrycode=ro", "&layer=city"] {
                let (code, _, body) = request(&r, &format!("/api?q={term}{filter}")).await;
                assert_eq!(code, StatusCode::OK, "{term}{filter}");
                let result: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(result["features"], serde_json::json!([]), "{term}{filter}");
            }
        }
    }

    #[tokio::test]
    async fn unknown_endpoints_never_echo_query_strings() {
        let (_dir, _app, r) = fixture(false);
        for (method, path) in [
            ("GET", "/unknown"),
            ("GET", "/api//"),
            ("OPTIONS", "/api"),
            ("POST", "/reverse"),
            ("DELETE", "/structured"),
        ] {
            let response = r
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("{path}?q=private-text&lat=44&lon=26"))
                        .method(method)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
            assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                serde_json::json!({
                    "title":format!("Endpoint {method} {path} not found"),
                    "status":404, "type":"https://javalin.io/documentation#endpointnotfound","details":{}
                })
            );
        }
    }

    #[tokio::test]
    async fn all_search_routes_and_slashes() {
        let (_dir, _app, r) = fixture(false);
        for (path, params) in [
            ("/api", "q=Bucur"),
            ("/structured", "city=Bucuresti"),
            ("/reverse", "lat=44.4268&lon=26.1025"),
        ] {
            for slash in ["", "/"] {
                let (code, headers, body) = request(&r, &format!("{path}{slash}?{params}")).await;
                assert_eq!(code, StatusCode::OK, "{path} {body}");
                assert_eq!(headers[CONTENT_TYPE], "application/json");
                assert_eq!(headers[CACHE_CONTROL], "no-store");
                let json: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(
                    json["features"][0]["properties"]["name"], "Bucharest",
                    "{path}"
                );
            }
        }
        let (_, _, body) = request(&r, "/api?q=Bucur&lang=default").await;
        assert!(body.contains("București"));
        let (code, _, _) = request(&r, "/metrics").await;
        assert_eq!(code, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn rejects_invalid_and_preserves_structured_errors() {
        let (_dir, _app, r) = fixture(false);
        let (code, _, body) = request(&r, "/api?q=test&limit=oops").await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let json: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["limit"][0]["message"], "TYPE_CONVERSION_FAILED");
        let (code, _, body) = request(&r, "/reverse?lat=44").await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert!(body.contains("Missing parameter 'lon'"));
        let (code, _, _) = request(&r, "/structured?lang=de").await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let (code, _, _) = request(&r, "/reverse?lat=0&lon=0&radius=22000").await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let (code, _, _) = request(&r, "/nominatim-update").await;
        assert_eq!(code, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn dropping_request_signals_running_worker() {
        let (_dir, app, r) = fixture(false);
        let (started, waiting) = tokio::sync::oneshot::channel();
        let (resume, paused) = std::sync::mpsc::channel();
        let (stopped, observed) = tokio::sync::oneshot::channel();
        let worker = app.clone();
        let handle = tokio::spawn(async move {
            run_job(&worker, Duration::from_secs(30), move |active| {
                started.send(active()).unwrap();
                paused.recv_timeout(Duration::from_secs(4)).unwrap();
                stopped.send(!active()).unwrap();
                json(StatusCode::OK, "{}")
            })
            .await
        });
        assert!(waiting.await.unwrap());
        handle.abort();
        assert!(handle.await.unwrap_err().is_cancelled());
        assert_eq!(app.permits.available_permits(), 0);
        resume.send(()).unwrap();
        assert!(observed.await.unwrap());
        drop(
            tokio::time::timeout(Duration::from_secs(2), app.permits.acquire())
                .await
                .unwrap()
                .unwrap(),
        );
        assert_eq!(request(&r, "/api?q=Bucur").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn timeout_cannot_free_a_running_job_slot() {
        let (_dir, app, r) = fixture(true);
        assert_eq!(Options::default().query_timeout, Duration::from_secs(7));
        let (started, waiting) = tokio::sync::oneshot::channel();
        let (resume, paused) = std::sync::mpsc::channel();
        let worker = app.clone();
        let (stopped, observed) = tokio::sync::oneshot::channel();
        let handle = tokio::spawn(async move {
            run_job(&worker, Duration::from_millis(100), move |active| {
                let _ = started.send(());
                let _ = paused.recv_timeout(Duration::from_secs(4));
                stopped.send(!active()).unwrap();
                json(StatusCode::OK, "{}")
            })
            .await
        });
        waiting.await.unwrap();
        let response = handle.await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[RETRY_AFTER], "1");
        assert_eq!(app.permits.available_permits(), 0);
        let (code, _, _) = request(&r, "/api?q=Bucur").await;
        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
        resume.send(()).unwrap();
        assert!(observed.await.unwrap());
        let permit = tokio::time::timeout(Duration::from_secs(2), app.permits.acquire())
            .await
            .unwrap()
            .unwrap();
        drop(permit);
        let (code, _, _) = request(&r, "/api?q=Bucur").await;
        assert_eq!(code, StatusCode::OK);
        let (_, _, metrics) = request(&r, "/metrics").await;
        assert!(metrics.contains("places_search_timeout_total 1"));
    }

    #[tokio::test]
    async fn overload_does_not_queue_or_block_health_and_metrics() {
        let (_dir, app, r) = fixture(true);
        let busy = app.permits.clone().try_acquire_owned().unwrap();
        let (code, headers, body) = request(&r, "/api?q=private-text").await;
        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers[RETRY_AFTER], "1");
        assert!(!body.contains("private-text"));
        let (code, _, body) = request(&r, "/status/").await;
        assert_eq!(code, StatusCode::OK);
        let status: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(status["status"], "Ok");
        assert_eq!(status["import_date"], "2026-01-06T15:53:42Z");
        let (_, _, metrics) = request(&r, "/metrics").await;
        assert!(metrics.contains("places_search_in_flight 1"));
        drop(busy);
        let (code, _, _) = request(&r, "/api?q=private-text").await;
        assert_eq!(code, StatusCode::OK);
        let (_, _, metrics) = request(&r, "/metrics/").await;
        assert!(!metrics.contains("private-text"));
        assert!(metrics.contains("places_search_in_flight 0"));
        assert!(metrics.contains("places_search_overload_total 1"));
        assert!(metrics.contains("places_search_success_total 1"));
    }
}
