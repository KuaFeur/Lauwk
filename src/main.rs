mod auth;
mod messaging;

use axum::{
    Router,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::Html,
    routing::get,
};
use sqlx::postgres::PgPoolOptions;
use std::{env, net::SocketAddr};
use tower_http::{
    compression::CompressionLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer,
};

const LANDING: &str = include_str!("../web/index.html");
const APP: &str = include_str!("../web/app.html");
const CSS: &str = include_str!("../web/styles.css");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const CRYPTO_CLIENT_JS: &str = include_str!("../web/crypto-client.js");
const CRYPTO_STORAGE_JS: &str = include_str!("../web/crypto-storage.js");
const CRYPTO_WASM_JS: &str = include_str!("../web/crypto-pkg/lauwk_crypto_prototype.js");
const CRYPTO_WASM: &[u8] = include_bytes!("../web/crypto-pkg/lauwk_crypto_prototype_bg.wasm");
const MOTION: &str = include_str!("../web/motion.js");
const LOGO: &str = include_str!("../assets/lauwk-logo.svg");
const FAVICON: &str = include_str!("../assets/favicon.svg");
const APP_ICON: &str = include_str!("../assets/app-icon.svg");
const WEB_MANIFEST: &str = include_str!("../web/manifest.webmanifest");
const LEGAL_CSS: &str = include_str!("../web/legal.css");
const LEGAL_NOTICES: &str = include_str!("../web/mentions-legales.html");
const PRIVACY: &str = include_str!("../web/confidentialite.html");
const TERMS: &str = include_str!("../web/conditions.html");

async fn landing() -> Html<&'static str> {
    Html(LANDING)
}

async fn app_page() -> Html<&'static str> {
    Html(APP)
}

async fn styles() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/css; charset=utf-8"),
        )],
        CSS,
    )
}

async fn app_styles() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/css; charset=utf-8"),
        )],
        APP_CSS,
    )
}

async fn app_script() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/javascript; charset=utf-8"),
        )],
        APP_JS,
    )
}

async fn crypto_client_script() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"))], CRYPTO_CLIENT_JS)
}

async fn crypto_storage_script() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"))], CRYPTO_STORAGE_JS)
}

async fn crypto_wasm_script() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"))], CRYPTO_WASM_JS)
}

async fn crypto_wasm_binary() -> ([(header::HeaderName, header::HeaderValue); 1], Vec<u8>) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("application/wasm"))], CRYPTO_WASM.to_vec())
}

async fn motion() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/javascript; charset=utf-8"),
        )],
        MOTION,
    )
}

async fn logo() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("image/svg+xml"),
        )],
        LOGO,
    )
}

async fn favicon() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("image/svg+xml"),
        )],
        FAVICON,
    )
}

async fn app_icon() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml"))], APP_ICON)
}

async fn web_manifest() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("application/manifest+json; charset=utf-8"))], WEB_MANIFEST)
}

async fn legal_css() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/css; charset=utf-8"),
        )],
        LEGAL_CSS,
    )
}

async fn legal_notices() -> Html<&'static str> {
    Html(LEGAL_NOTICES)
}

async fn privacy() -> Html<&'static str> {
    Html(PRIVACY)
}

async fn terms() -> Html<&'static str> {
    Html(TERMS)
}

async fn health() -> (StatusCode, &'static str) {
    (StatusCode::OK, "ok\n")
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            env::var("RUST_LOG").unwrap_or_else(|_| "lauwk=info,tower_http=info".into()),
        )
        .init();

    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set by the runtime");
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("connect to PostgreSQL");

    let public_origin =
        env::var("PUBLIC_ORIGIN").unwrap_or_else(|_| "https://lauwk.fr".to_owned());
    let secure_cookie = env::var("COOKIE_SECURE")
        .map(|value| !value.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    let data_dir = env::var("DATA_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from("/home/container/.lauwk"));
    let auth_state = auth::initialize(pool.clone(), public_origin.clone(), secure_cookie)
        .await
        .expect("initialize authentication schema");
    let messaging_state = messaging::MessagingState::initialize(pool, public_origin, data_dir)
        .await
        .expect("initialize messaging storage");

    let app = Router::new()
        .route("/", get(landing))
        .route("/app", get(app_page))
        .route("/assets/styles.css", get(styles))
        .route("/assets/app.css", get(app_styles))
        .route("/assets/app.js", get(app_script))
        .route("/assets/crypto-client.js", get(crypto_client_script))
        .route("/assets/crypto-storage.js", get(crypto_storage_script))
        .route("/assets/crypto-pkg/lauwk_crypto_prototype.js", get(crypto_wasm_script))
        .route("/assets/crypto-pkg/lauwk_crypto_prototype_bg.wasm", get(crypto_wasm_binary))
        .route("/assets/motion.js", get(motion))
        .route("/assets/lauwk-logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/assets/app-icon.svg", get(app_icon))
        .route("/manifest.webmanifest", get(web_manifest))
        .route("/assets/legal.css", get(legal_css))
        .route("/mentions-legales", get(legal_notices))
        .route("/confidentialite", get(privacy))
        .route("/conditions", get(terms))
        .route("/healthz", get(health))
        .nest("/api/auth", auth::router(auth_state))
        .nest("/api", messaging::router(messaging_state))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' https://fonts.googleapis.com; font-src https://fonts.gstatic.com; img-src 'self' data:; connect-src 'self'"),
        ))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http());

    let port = env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(6410);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind listener");
    tracing::info!(%addr, "Lauwk web server listening");
    axum::serve(listener, app).await.expect("serve application");
}
