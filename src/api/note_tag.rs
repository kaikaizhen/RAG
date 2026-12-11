//! 筆記標籤端點。
use axum::{Json, Router, extract::{Path, State}, http::StatusCode, routing::{delete, get, post}};
use lib_app::lib_http::{ApiError, ApiJson};
use serde::Deserialize;
use crate::{notes::{metadata::Tag, service::require}, space::{SpaceExecution, roles::permissions::{KNOWLEDGE_READ, KNOWLEDGE_WRITE}}, state::AppState};
#[derive(Deserialize)]
struct Input { name: String, color: Option<String> }
pub fn routes(limit: lib_app::lib_ratelimit::RateLimitPolicy) -> Router<AppState> {
    use axum::middleware;
    use lib_app::lib_ratelimit::rate_limit;
    Router::new().route("/", get(list).merge(post(create).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/{id}", delete(remove).put(update).route_layer(middleware::from_fn_with_state(limit, rate_limit)))
}
async fn list(State(s): State<AppState>, c: SpaceExecution) -> Result<Json<Vec<Tag>>, ApiError> { require(&c.space, KNOWLEDGE_READ)?; Ok(Json(s.notes.notes.tags(c.space.space_id).await?)) }
async fn create(State(s): State<AppState>, c: SpaceExecution, ApiJson(p): ApiJson<Input>) -> Result<(StatusCode,Json<Tag>), ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; let (tag, created) = s.notes.notes.create_tag(c.space.space_id, &p.name, p.color.as_deref(), &s.notes.timestamp()).await?;
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK },Json(tag)))
}
async fn update(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<Input>) -> Result<Json<Tag>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; Ok(Json(s.notes.notes.update_tag(c.space.space_id, id, &p.name, p.color.as_deref()).await?))
}
async fn remove(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>) -> Result<StatusCode, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.delete_tag(c.space.space_id, id).await?; Ok(StatusCode::NO_CONTENT)
}
