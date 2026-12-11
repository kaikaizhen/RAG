use axum::{Json, Router, routing::get};
use lib_app::{App, lib_cors::CorsPolicyOptions};
use serde_json::json;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // 對應 Program.cs：日誌 → CORS → 例外處理（panic 轉 500）→ 路由
    let cors = CorsPolicyOptions {
        allowed_origins: std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        ..Default::default()
    };
    let routes = Router::new().route("/health", get(|| async { Json(json!({ "status": "ok" })) }));
    App::builder()
        .logging()
        .cors(cors)
        .build(routes)
        .serve(&std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8006".into()))
        .await
}
