//! 問題端點。

use std::collections::HashMap;
use axum::{Json, Router, extract::{Path, Query, State}, routing::{delete, get}};
use lib_app::lib_http::{ApiError, ApiJson, HttpError, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::{db::question::Question, knowledge::question::QuestionInput, space::SpaceExecution, state::AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateParam {
    #[serde(rename = "qaItemTypeID")]
    qa_item_type_id: i32,
    question: String,
    answer: String,
    status: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateParam {
    id: i32,
    #[serde(rename = "qaItemTypeID")]
    qa_item_type_id: i32,
    question: String,
    answer: String,
    status: Option<String>,
}
impl From<CreateParam> for QuestionInput {
    fn from(p: CreateParam) -> Self { Self { qa_item_type_id: p.qa_item_type_id, question: p.question, answer: p.answer, status: p.status } }
}
fn bad() -> ApiError { HttpError::new(StatusCode::BAD_REQUEST, "查詢參數格式錯誤").into() }
fn success(message: String) -> Json<Value> { Json(json!({"state":"Success", "message":message})) }
pub fn routes() -> Router<AppState> { Router::new().route("/", get(list).post(create).put(update)).route("/{id}", delete(remove)) }
async fn list(State(s): State<AppState>, ctx: SpaceExecution, Query(query): Query<HashMap<String, String>>) -> Result<Json<Vec<Question>>, ApiError> {
    let find = |key: &str| query.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str());
    let id = find("id").map(|v| v.parse().map_err(|_| bad())).transpose()?;
    let kind = match find("type") { None => 0, Some(v) if v.eq_ignore_ascii_case("all") => 0, Some(v) if v.eq_ignore_ascii_case("type") => 1, Some(v) => v.parse().map_err(|_| bad())? };
    Ok(Json(s.questions.list(&ctx.space, kind, id).await?))
}
async fn create(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<CreateParam>) -> Result<Json<Value>, ApiError> {
    s.questions.create(&ctx.space, p.into()).await?;
    Ok(success("Ceate Question Success".into()))
}
async fn update(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<UpdateParam>) -> Result<Json<Value>, ApiError> {
    let id = p.id;
    s.questions.update(&ctx.space, id, QuestionInput { qa_item_type_id: p.qa_item_type_id, question: p.question, answer: p.answer, status: p.status }).await?;
    Ok(success(format!("Update Question{id} Success")))
}
async fn remove(State(s): State<AppState>, ctx: SpaceExecution, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = id.parse().map_err(|_| bad())?;
    s.questions.delete(&ctx.space, id).await?;
    Ok(success(format!("Delete Question{id} Success")))
}
