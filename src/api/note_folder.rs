//! 筆記資料夾端點。
use axum::{Json, Router, extract::{Path, State}, http::StatusCode, routing::{delete, get, post}};
use lib_app::lib_http::{ApiError, ApiJson};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::{notes::{folders::Folder, service::require}, space::{SpaceExecution, roles::permissions::{KNOWLEDGE_READ, KNOWLEDGE_WRITE}}, state::AppState};
#[derive(Deserialize)]
struct Input { name: String, #[serde(rename = "parentID")] parent_id: Option<i32> }
pub fn routes(limit: lib_app::lib_ratelimit::RateLimitPolicy) -> Router<AppState> {
    use axum::middleware;
    use lib_app::lib_ratelimit::rate_limit;
    Router::new().route("/", get(list).merge(post(create).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/{id}", delete(remove).put(update).route_layer(middleware::from_fn_with_state(limit, rate_limit)))
}
async fn info(s: &AppState, space: i32, folder: &Folder) -> Result<Value, ApiError> {
    let all = s.notes.notes.folders(space).await?; let counts = s.notes.notes.folder_counts(space).await?;
    Ok(json!({"id":folder.id,"parentID":folder.parent_id,"name":folder.name,"noteCount":counts.get(&folder.id).copied().unwrap_or(0),"childCount":all.iter().filter(|f| f.parent_id == Some(folder.id)).count()}))
}
async fn list(State(s): State<AppState>, c: SpaceExecution) -> Result<Json<Vec<Value>>, ApiError> {
    require(&c.space, KNOWLEDGE_READ)?;
    let mut folders = s.notes.notes.folders(c.space.space_id).await?; folders.sort_by_key(|f| f.name.to_lowercase());
    let counts = s.notes.notes.folder_counts(c.space.space_id).await?;
    Ok(Json(folders.iter().map(|f| json!({"id":f.id,"parentID":f.parent_id,"name":f.name,"noteCount":counts.get(&f.id).copied().unwrap_or(0),"childCount":folders.iter().filter(|child| child.parent_id == Some(f.id)).count()})).collect()))
}
async fn create(State(s): State<AppState>, c: SpaceExecution, ApiJson(p): ApiJson<Input>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; let f = s.notes.notes.create_folder(c.space.space_id, &p.name, p.parent_id, &s.notes.timestamp()).await?;
    Ok(Json(info(&s, c.space.space_id, &f).await?))
}
async fn update(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<Input>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; let f = s.notes.notes.update_folder(c.space.space_id, id, &p.name, p.parent_id).await?;
    Ok(Json(info(&s, c.space.space_id, &f).await?))
}
async fn remove(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>) -> Result<StatusCode, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.delete_folder(c.space.space_id, id).await?; Ok(StatusCode::NO_CONTENT)
}
