//! RAG 後端：載入設定、組裝共用函式庫、掛上路由。

pub mod api;
pub mod auth;
pub mod db;
pub mod state;

use std::{path::Path, sync::Arc};

use axum::{Json, Router, routing::get};
use lib_app::{
    App,
    lib_auth::SubjectTokens,
    lib_config::{self, Configuration},
    lib_cors::CorsPolicyOptions,
    lib_http::ExceptionHandlingOptions,
    lib_logging::LoggingOptions,
    lib_password::PasswordHasher,
};
use serde_json::json;

use crate::{db::user::UserRepository, state::AppState};

/// RAG_Server（Python 向量服務）的位址設定，設定檔區段 `RagOption`。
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

pub fn routes(state: AppState) -> Router {
    Router::new().route("/health", get(|| async { Json(json!({ "status": "ok" })) })).merge(api::routes().with_state(state))
}

/// 組裝整個應用程式。設定有誤（金鑰、CORS…）會回傳錯誤：啟動就失敗，而不是帶病運行。
/// `base_dir` 是預設密鑰檔 `encryption_config.json` 所在的目錄。
pub fn build_app(config: &Configuration, environment: &str, base_dir: &Path, users: Arc<dyn UserRepository>) -> Result<App, Box<dyn std::error::Error>> {
    let logging: LoggingOptions = config.bind("Library:Logging")?;
    let cors: CorsPolicyOptions = config.bind("Library:Cors")?;
    let exceptions: ExceptionHandlingOptions = config.bind("Library:ExceptionHandling")?;
    let state = AppState {
        users,
        tokens: Arc::new(SubjectTokens::new(auth::load_subject_options(config, base_dir)?)?),
        hasher: Arc::new(PasswordHasher::default()),
    };
    Ok(App::builder()
        .development(lib_config::is_development(environment))
        .logging_with(logging)
        .exception_handling(exceptions)
        .cors(cors)
        .try_build(routes(state))?)
}
