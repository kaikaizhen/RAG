//! 聊天與 SSE 端點。
use std::{convert::Infallible, time::Duration};
use axum::{Json, Router, body::Body, extract::{Path, State}, http::{StatusCode, header}, response::{IntoResponse, Response}, routing::{get, post}};
use lib_app::lib_http::{ApiError, ApiJson};
use serde::{Deserialize, Serialize};
use serde_json::json;
use crate::{chat::ChatResponse, space::SpaceExecution, state::AppState, streaming};

#[derive(Deserialize)]
struct SendParam { question: String, #[serde(rename = "chatID")] chat_id: Option<String>, #[serde(rename = "type")] kind: Option<String>, scope: Option<String> }
#[derive(Serialize)] struct History { id: String, name: String }
pub fn routes() -> Router<AppState> { Router::new().route("/", get(list).post(send)).route("/ChatStream", post(stream)).route("/{id}", get(logs).delete(remove)) }
async fn run(s: AppState, ctx: SpaceExecution, p: SendParam) -> Result<ChatResponse, ApiError> { s.chat.send(&ctx.space, &p.question, p.chat_id.as_deref(), p.kind.as_deref(), p.scope.as_deref()).await }
async fn send(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<SendParam>) -> Result<Json<ChatResponse>, ApiError> { Ok(Json(run(s, ctx, p).await?)) }
async fn stream(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<SendParam>) -> Result<Response, ApiError> {
    let chat = match run(s, ctx, p).await {
        Ok(chat) => chat,
        Err(ApiError::Http(error)) => return Ok((error.status, Json(json!({"error":error.message}))).into_response()),
        Err(error) => return Err(error),
    };
    let mut events = vec![format!("event: chat\ndata: {}\n\n", chat.chat_id)];
    events.extend(streaming::chunks(&chat.answer, streaming::MAX_EVENTS).iter().map(|chunk| streaming::format_data(chunk)));
    let stream = futures_util::stream::unfold((events.into_iter(), false), |(mut events, delayed)| async move {
        let event = events.next()?;
        if delayed { tokio::time::sleep(Duration::from_millis(streaming::DELAY_MILLISECONDS)).await; }
        Some((Ok::<_, Infallible>(event), (events, true)))
    });
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "text/event-stream")], Body::from_stream(stream)).into_response())
}
async fn list(State(s): State<AppState>, ctx: SpaceExecution) -> Result<Json<Vec<History>>, ApiError> {
    Ok(Json(s.chat.list(&ctx.space).await?.into_iter().map(|c| History { id: c.id.to_string(), name: c.name }).collect()))
}
async fn logs(State(s): State<AppState>, ctx: SpaceExecution, Path(id): Path<String>) -> Result<Json<Vec<crate::db::chat::ChatLog>>, ApiError> { Ok(Json(s.chat.logs(&ctx.space, &id).await?)) }
async fn remove(State(s): State<AppState>, ctx: SpaceExecution, Path(id): Path<String>) -> Result<String, ApiError> { s.chat.delete(&ctx.space, &id).await?; Ok(format!("Delete Chat{id} Success")) }
