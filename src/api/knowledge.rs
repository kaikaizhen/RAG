//! 知識檢索端點。
use axum::{Json, Router, extract::State, routing::post};
use lib_app::lib_http::{ApiError, ApiJson};
use serde::Deserialize;
use crate::{knowledge::search::SearchResult, space::SpaceExecution, state::AppState};

#[derive(Deserialize)]
struct SearchParam { query: String, #[serde(rename = "type")] kind: Option<String>, scope: Option<String> }
pub fn routes() -> Router<AppState> { Router::new().route("/search", post(search)) }
async fn search(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<SearchParam>) -> Result<Json<SearchResult>, ApiError> {
    Ok(Json(s.knowledge_search.search(&ctx.space, &p.query, p.kind.as_deref(), p.scope.as_deref(), &ctx.token.as_ref().map(|t|t.space_ids.clone()).unwrap_or_default()).await?))
}
