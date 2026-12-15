use axum::{
    Router,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::Html,
    routing::get,
};
use std::{env, net::SocketAddr};
use tower_http::{
    compression::CompressionLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer,
};

const LANDING: &str = include_str!("../web/index.html");
const APP_PLACEHOLDER: &str = include_str!("../web/app.html");
const CSS: &str = include_str!("../web/styles.css");
const MOTION: &str = include_str!("../web/motion.js");
const LOGO: &str = include_str!("../assets/lauwk-logo.svg");
const FAVICON: &str = include_str!("../assets/favicon.svg");
const LEGAL_CSS: &str = include_str!("../web/legal.css");
const LEGAL_NOTICES: &str = include_str!("../web/mentions-legales.html");
const PRIVACY: &str = include_str!("../web/confidentialite.html");
const TERMS: &str = include_str!("../web/conditions.html");

async fn landing() -> Html<&'static str> {
    Html(LANDING)
}

async fn app_placeholder() -> Html<&'static str> {
    Html(APP_PLACEHOLDER)
}

async fn styles() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("text/css; charset=utf-8"),
        )],
        CSS,
    )
}

async fn motion() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("text/javascript; charset=utf-8"),
        )],
        MOTION,
    )
}

async fn logo() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("image/svg+xml"),
        )],
        LOGO,
    )
}

async fn favicon() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("image/svg+xml"),
        )],
        FAVICON,
    )
}

async fn legal_css() -> ([(header::HeaderName, header::HeaderValue); 1], &'static str) {
    (
        [(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("text/css; charset=utf-8"),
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

    let app = Router::new()
        .route("/", get(landing))
        .route("/app", get(app_placeholder))
        .route("/assets/styles.css", get(styles))
        .route("/assets/motion.js", get(motion))
        .route("/assets/lauwk-logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/assets/legal.css", get(legal_css))
        .route("/mentions-legales", get(legal_notices))
        .route("/confidentialite", get(privacy))
        .route("/conditions", get(terms))
        .route("/healthz", get(health))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http());

    let port = env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(6410);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind listener");
    tracing::info!(%addr, "Lauwk web server listening");
    axum::serve(listener, app).await.expect("serve application");
}
