//! The requests, their tokens and their limits.
use crate::store::{Board, Store, Taken};
use axum::Json;
use axum::Router;
use crate::flood::{Flood, Verdict, out_message};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use ob_infinity::http::Http;
use ob_infinity::records::{Batch, MAX_EVENT_BYTES, MAX_EVENTS, MODES};
use ob_infinity::token::Keyring;
use serde_json::json;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const KEYS_EVERY: Duration = Duration::from_secs(1800);
/// The least time between two fetches of the keys.
const KEYS_GAP: Duration = Duration::from_secs(30);
/// Requests a player may make at once, and how long one takes to come back.
const BURST: f64 = 20.0;
const REFILL: Duration = Duration::from_secs(3);

pub struct App {
    store: Mutex<Store>,
    keys: Keyring,
    /// This server's public address: what the tokens are for.
    url: String,
    buckets: Mutex<HashMap<String, (f64, Instant)>>,
    flood: Arc<Flood>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct No(StatusCode, &'static str);

impl IntoResponse for No {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": {"code": self.1}}))).into_response()
    }
}

impl From<rusqlite::Error> for No {
    fn from(e: rusqlite::Error) -> No {
        log::error!("store: {e}");
        No(StatusCode::INTERNAL_SERVER_ERROR, "STORE")
    }
}

impl App {
    /// With the flood rule watching ([`crate::flood::Mode::Watch`]).
    pub fn new(store: Store, url: &str, identity: &str) -> Arc<App> {
        App::with_flood(store, url, identity, Flood::new(Default::default()))
    }

    /// `flood`: the rule, shared with the meeting server.
    pub fn with_flood(store: Store, url: &str, identity: &str, flood: Arc<Flood>) -> Arc<App> {
        Arc::new(App {
            store: Mutex::new(store),
            keys: Keyring::new(identity),
            url: url.trim().trim_end_matches('/').into(),
            buckets: Mutex::default(),
            flood,
        })
    }

    /// Keeps the Identity Provider's keys fresh, on a thread of its own.
    pub fn watch_keys(self: &Arc<App>, identity: &str) {
        let (app, identity) = (Arc::downgrade(self), identity.to_string());
        std::thread::spawn(move || {
            let http = Http::default();
            let mut due = Instant::now();
            while let Some(app) = app.upgrade() {
                if Instant::now() >= due {
                    let r = ob_infinity::identity::fetch_keys(&http, &identity, &app.keys);
                    if let Err(e) = &r {
                        log::warn!("the Identity Provider's keys: {e}");
                    }
                    due = Instant::now() + if r.is_ok() { KEYS_EVERY } else { KEYS_GAP };
                    app.keys.take_missed();
                    drop(app);
                    std::thread::sleep(KEYS_GAP);
                    continue;
                }
                if app.keys.take_missed() {
                    due = Instant::now();
                }
                drop(app);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    fn allowed(&self, who: &str) -> bool {
        let mut b = lock(&self.buckets);
        let now = Instant::now();
        let grown = |(left, at): (f64, Instant)| (left + (now - at).as_secs_f64() / REFILL.as_secs_f64()).min(BURST);
        if b.len() > 10_000 {
            b.retain(|_, v| grown(*v) < BURST);
        }
        let left = b.get(who).map_or(BURST, |v| grown(*v));
        b.insert(who.into(), (left - if left >= 1.0 { 1.0 } else { 0.0 }, now));
        left >= 1.0
    }

    fn who(&self, h: &HeaderMap) -> Result<String, No> {
        let token = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        let token = token.ok_or(No(StatusCode::UNAUTHORIZED, "TOKEN_REQUIRED"))?;
        self.keys.check(token, &self.url, ob_infinity::unix_now()).map_err(|why| {
            log::info!("token refused: {why}");
            No(StatusCode::UNAUTHORIZED, "TOKEN_INVALID")
        })
    }

    pub fn router(self: Arc<App>) -> Router {
        Router::new()
            .route("/v1/events", post(events).layer(DefaultBodyLimit::max(MAX_EVENTS * MAX_EVENT_BYTES + 1024)))
            .route("/v1/players/{name}", get(player))
            .route("/v1/boards/month", get(month))
            .route("/v1/boards/{mode}/{track}", get(board))
            .route("/v1/health", get(|| async { Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})) }))
            .layer(axum::middleware::from_fn_with_state(self.clone(), counted))
            .with_state(self)
    }
}

/// Serves `app` on `l` until `stop`. Blocks.
pub fn serve(
    app: Arc<App>,
    l: std::net::TcpListener,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    rt.block_on(async {
        l.set_nonblocking(true)?;
        let service = app.router().into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(tokio::net::TcpListener::from_std(l)?, service).with_graceful_shutdown(stop).await
    })
}

/// The player's address: the connection's, or behind the operator's proxy on this machine, the last address its
/// `X-Forwarded-For` names (the one the proxy itself saw). `None`: a local request that names none.
fn address(peer: Option<SocketAddr>, h: &HeaderMap) -> Option<IpAddr> {
    let peer = peer?.ip().to_canonical();
    if !peer.is_loopback() {
        return Some(peer);
    }
    let forwarded = h.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
    let last = forwarded.rsplit(',').map(str::trim).find(|s| !s.is_empty());
    let real = || h.get("x-real-ip").and_then(|v| v.to_str().ok()).map(str::trim);
    last.or_else(real).and_then(|s| s.parse::<IpAddr>().ok()).map(|a| a.to_canonical())
}

/// The flood rule (`crate::flood`), for every request: counted against the player signed in, else the address.
async fn counted(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    let addr = address(peer, req.headers());
    let path = req.uri().path();
    let kind = match path {
        "/v1/events" => "events",
        "/v1/health" => "health",
        "/v1/boards/month" => "month",
        _ if path.starts_with("/v1/boards/") => "board",
        _ if path.starts_with("/v1/players/") => "player",
        _ => "other",
    };
    let name = app.who(req.headers()).ok();
    match app.flood.request(name.as_deref(), addr, kind) {
        Verdict::Pass => next.run(req).await,
        Verdict::Refuse => ([(header::RETRY_AFTER, "1")], No(StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED")).into_response(),
        Verdict::Out { secs } => {
            let body = json!({"error": {"code": "FLOODING", "message": out_message(secs), "retry_after": secs}});
            (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, secs.to_string())], Json(body)).into_response()
        }
    }
}

/// The store's work, off the threads that serve connections.
async fn with_store<T: Send + 'static>(
    app: Arc<App>,
    f: impl FnOnce(&mut Store) -> crate::store::Result<T> + Send + 'static,
) -> Result<T, No> {
    let done = tokio::task::spawn_blocking(move || f(&mut lock(&app.store))).await;
    Ok(done.map_err(|_| No(StatusCode::INTERNAL_SERVER_ERROR, "STORE"))??)
}

async fn events(State(app): State<Arc<App>>, head: HeaderMap, body: axum::body::Bytes) -> Result<Response, No> {
    let who = app.who(&head)?;
    if !app.allowed(&who.to_lowercase()) {
        let wait = [(header::RETRY_AFTER, "10")];
        return Ok((wait, No(StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED")).into_response());
    }
    let batch: Batch = serde_json::from_slice(&body).map_err(|_| No(StatusCode::BAD_REQUEST, "BODY"))?;
    if batch.events.len() > MAX_EVENTS || batch.events.iter().any(|e| e.to_string().len() > MAX_EVENT_BYTES) {
        return Err(No(StatusCode::PAYLOAD_TOO_LARGE, "TOO_MUCH"));
    }
    let version = ob_infinity::clean(&batch.version, 32);
    let name = who.clone();
    let done = with_store(app, move |s| s.take(&name, &version, &batch.events, ob_infinity::unix_now())).await?;
    let refused: Vec<_> = done
        .iter()
        .enumerate()
        .filter_map(|(i, t)| if let Taken::Refused(why) = t { Some(json!({"event": i, "why": why})) } else { None })
        .collect();
    if !refused.is_empty() {
        log::warn!("{who}: refused {}", json!(refused));
    }
    Ok(Json(json!({"taken": done.len() - refused.len(), "refused": refused})).into_response())
}

async fn player(State(app): State<Arc<App>>, Path(name): Path<String>) -> Result<Response, No> {
    let s = with_store(app, move |s| s.stats(&name, ob_infinity::unix_now())).await?;
    s.map(|s| Json(s).into_response()).ok_or(No(StatusCode::NOT_FOUND, "NO_PLAYER"))
}

fn limit(q: &HashMap<String, String>) -> u32 {
    q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(25).clamp(1, 100)
}

/// `?last=1`: last month's.
async fn month(State(app): State<Arc<App>>, Query(q): Query<HashMap<String, String>>) -> Result<Response, No> {
    let (back, n) = (u32::from(q.get("last").is_some_and(|v| v == "1")), limit(&q));
    let lines = with_store(app, move |s| s.months(back, ob_infinity::unix_now(), n)).await?;
    Ok(Json(json!({"lines": lines})).into_response())
}

/// `?by=lap` (the default), `?by=race&laps=N`, `?by=score`; `&reverse=1`.
async fn board(
    State(app): State<Arc<App>>,
    Path((mode, track)): Path<(String, u32)>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, No> {
    let get = |k: &str| q.get(k).map(String::as_str);
    let laps = get("laps").map_or(Some(1), |v| v.parse().ok());
    let by = match (get("by").unwrap_or("lap"), laps) {
        ("lap", _) => Board::Lap,
        ("race", Some(n)) => Board::Race(n),
        ("score", _) => Board::Score,
        _ => return Err(No(StatusCode::BAD_REQUEST, "BOARD")),
    };
    if !MODES.contains(&mode.as_str()) {
        return Err(No(StatusCode::NOT_FOUND, "NO_MODE"));
    }
    let (reverse, n) = (get("reverse") == Some("1"), limit(&q));
    let lines = with_store(app, move |s| s.board(by, &mode, track, reverse, n)).await?;
    Ok(Json(json!({"lines": lines})).into_response())
}
