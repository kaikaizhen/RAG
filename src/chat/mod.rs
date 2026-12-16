//! 聊天室權限與回答記錄。
use std::{collections::HashSet, sync::Arc};
use lib_app::lib_http::{ApiError, HttpError, StatusCode};
use serde::Serialize;
use crate::{db::{chat::{Chat, ChatLog, ChatRepository}, space::SpaceRepository}, knowledge::type_filter, rag::{RagGateway, RagScope}, space::{SpaceContext, roles::permissions::KNOWLEDGE_READ, scope}};

pub struct ChatService { pub chats: Arc<dyn ChatRepository>, pub spaces: Arc<dyn SpaceRepository>, pub gateway: Arc<dyn RagGateway> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponse { pub answer: String, pub related: Vec<String>, #[serde(rename = "chatID")] pub chat_id: String }
fn missing(code: StatusCode) -> ApiError { HttpError::new(code, "ChatID Not Found").into() }
impl ChatService {
    pub async fn send(&self, space: &SpaceContext, question: &str, chat_id: Option<&str>, kind: Option<&str>, requested_scope: Option<&str>) -> Result<ChatResponse, ApiError> {
        if !space.has_permission(KNOWLEDGE_READ) { return Err(HttpError::new(StatusCode::FORBIDDEN, "Forbidden").into()); }
        let existing = chat_id.filter(|s| !s.is_empty()).and_then(|s| s.trim().parse::<i32>().ok());
        if let Some(id) = existing { if self.chats.get(id, space.user_id, space.space_id).await?.is_none() { return Err(missing(StatusCode::NOT_FOUND)); } }
        let scope_name = scope::validate(requested_scope)?;
        let memberships = self.spaces.active_memberships(space.user_id).await?;
        let spaces = scope::resolve(space, &memberships, scope_name, &HashSet::new());
        let ids: Vec<_> = spaces.iter().map(|s| s.space_id).collect();
        let kind = type_filter::normalize(kind)?;
        let scope = RagScope::for_search(space, &ids).expect("已解析的空間範圍有效");
        let answer = self.gateway.ask(&scope, question, kind.as_deref()).await?;
        let name = if existing.is_some() { "" } else { answer.related.first().ok_or_else(|| HttpError::new(StatusCode::INTERNAL_SERVER_ERROR, "Ask API Error"))?.as_str() };
        let id = self.chats.append(existing, space.user_id, space.space_id, name, question, &answer.answer).await?;
        Ok(ChatResponse { answer: answer.answer, related: answer.related, chat_id: id.to_string() })
    }
    pub async fn list(&self, space: &SpaceContext) -> Result<Vec<Chat>, ApiError> { Ok(self.chats.list(space.user_id, space.space_id).await?) }
    pub async fn logs(&self, space: &SpaceContext, raw: &str) -> Result<Vec<ChatLog>, ApiError> {
        let id = raw.trim().parse().map_err(|_| missing(StatusCode::BAD_REQUEST))?;
        if self.chats.get(id, space.user_id, space.space_id).await?.is_none() { return Err(missing(StatusCode::NOT_FOUND)); }
        Ok(self.chats.logs(id, space.user_id, space.space_id).await?)
    }
    pub async fn delete(&self, space: &SpaceContext, raw: &str) -> Result<(), ApiError> {
        let id = raw.trim().parse().map_err(|_| missing(StatusCode::BAD_REQUEST))?;
        if !self.chats.delete(id, space.user_id, space.space_id).await? { return Err(missing(StatusCode::NOT_FOUND)); }
        Ok(())
    }
}
