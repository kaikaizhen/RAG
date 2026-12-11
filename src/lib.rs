//! RAG 後端（Rust 版）。對應 C# 的 `Program.cs`：載入設定、組裝共用函式庫、掛上路由。

use axum::{Json, Router, routing::get};
use lib_app::{
    App,
    lib_config::{self, Configuration},
    lib_cors::CorsPolicyOptions,
    lib_http::ExceptionHandlingOptions,
    lib_logging::LoggingOptions,
};
use serde_json::json;

/// RAG_Server（Python）的位址設定，對應 C# 的 `RagOption`。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct RagOption {
    pub base_url: String,
    pub to_vector_url: String,
    pub ask_url: String,
    pub search_url: String,
    pub delete_url: String,
    pub collection_url: String,
}

impl Default for RagOption {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:8007".into(),
            to_vector_url: "/questionsToVector".into(),
            ask_url: "/ask".into(),
            search_url: "/search".into(),
            delete_url: "/questions/".into(),
            collection_url: "/collections".into(),
        }
    }
}

pub fn routes() -> Router {
    Router::new().route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
}

/// 組裝整個應用程式。設定有誤會回傳錯誤（啟動就失敗，而不是帶病運行）。
pub fn build_app(config: &Configuration, environment: &str) -> Result<App, Box<dyn std::error::Error>> {
    let logging: LoggingOptions = config.bind("Library:Logging")?;
    let cors: CorsPolicyOptions = config.bind("Library:Cors")?;
    let exceptions: ExceptionHandlingOptions = config.bind("Library:ExceptionHandling")?;
    Ok(App::builder()
        .development(lib_config::is_development(environment))
        .logging_with(logging)
        .exception_handling(exceptions)
        .cors(cors)
        .try_build(routes())?)
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    use super::*;

    fn config(json: &str) -> Configuration {
        let mut c = Configuration::new();
        c.add_json_str(json).unwrap();
        c
    }

    async fn get_status(app: lib_app::App, path: &str) -> u16 {
        app.router().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap().status().as_u16()
    }

    #[test]
    fn the_shipped_appsettings_json_is_valid_and_builds_the_app() {
        let c = config(include_str!("../appsettings.json"));
        assert!(build_app(&c, "Production").is_ok());
        let rag: RagOption = c.bind("RagOption").unwrap();
        assert_eq!((rag.base_url.as_str(), rag.ask_url.as_str()), ("http://localhost:8007", "/ask"));
    }

    #[tokio::test]
    async fn health_endpoint_and_unknown_route() {
        let app = build_app(&config("{}"), "Production").unwrap();
        assert_eq!(get_status(app, "/health").await, 200);
        let app = build_app(&config("{}"), "Production").unwrap();
        assert_eq!(get_status(app, "/nope").await, 404);
    }

    #[test]
    fn invalid_configuration_fails_at_startup() {
        // 憑證 + 任意來源（沒列來源）是 CORS 規範禁止的組合
        let bad = config(r#"{"Library":{"Cors":{"AllowCredentials":true}}}"#);
        assert!(build_app(&bad, "Production").is_err());
        assert!(build_app(&config(r#"{"Library":{"Logging":{"ConsoleFormat":"Yaml"}}}"#), "Production").is_err(), "無效的列舉值");
    }

    #[test]
    fn rag_option_has_the_same_defaults_as_csharp_appsettings() {
        let d = RagOption::default();
        assert_eq!((d.to_vector_url.as_str(), d.search_url.as_str(), d.delete_url.as_str(), d.collection_url.as_str()), ("/questionsToVector", "/search", "/questions/", "/collections"));
    }
}
