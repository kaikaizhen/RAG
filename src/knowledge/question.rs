//! 問題權限、資料一致性與向量服務的協調。

use std::sync::Arc;
use lib_app::lib_http::{ApiError, HttpError, StatusCode};
use crate::{db::{qa::QaTypeRepository, question::{Question, QuestionRepository}}, rag::{RagGateway, RagScope, VectorQuestion}, space::{SpaceContext, roles::permissions::{KNOWLEDGE_READ, KNOWLEDGE_WRITE}}};

#[derive(Clone)]
pub struct QuestionInput { pub qa_item_type_id: i32, pub question: String, pub answer: String, pub status: Option<String> }
pub struct QuestionService { pub questions: Arc<dyn QuestionRepository>, pub qa: Arc<dyn QaTypeRepository>, pub gateway: Arc<dyn RagGateway> }
fn error(code: StatusCode, message: &str) -> ApiError { HttpError::new(code, message).into() }
fn require(space: &SpaceContext, permission: &str) -> Result<(), ApiError> {
    if space.has_permission(permission) { Ok(()) } else { Err(error(StatusCode::FORBIDDEN, "Forbidden")) }
}
fn status(value: Option<String>, fallback: &str) -> Result<String, ApiError> {
    match value { None => Ok(fallback.into()), Some(s) if matches!(s.as_str(), "Verified" | "Stale" | "Inferred" | "Superseded") => Ok(s), _ => Err(error(StatusCode::BAD_REQUEST, "不支援的知識狀態")) }
}
fn vector(q: &Question, type_id: i32, reference_id: Option<String>) -> VectorQuestion {
    VectorQuestion { id: q.id, reference_id, qa_type_id: type_id, qa_item_type_id: q.qa_item_type_id, question: q.question.clone().unwrap_or_default(), answer: q.answer.clone().unwrap_or_default() }
}
impl QuestionService {
    async fn type_id(&self, space: &SpaceContext, item: i32) -> Result<i32, ApiError> {
        self.qa.item_type_id(space.space_id, item).await?.ok_or_else(|| error(StatusCode::BAD_REQUEST, "查無此問題種類細項"))
    }
    pub async fn list(&self, space: &SpaceContext, kind: i32, id: Option<i32>) -> Result<Vec<Question>, ApiError> {
        require(space, KNOWLEDGE_READ)?;
        let item = match kind { 0 => None, 1 => Some(id.ok_or_else(|| error(StatusCode::BAD_REQUEST, "使用種類查詢功能，請帶入Id"))?), _ => return Err(error(StatusCode::BAD_REQUEST, "不支援查詢類型")) };
        Ok(self.questions.list(space.user_id, space.space_id, item).await?)
    }
    pub async fn create(&self, space: &SpaceContext, input: QuestionInput) -> Result<(), ApiError> {
        self.create_id(space, input).await.map(|_| ())
    }
    pub async fn create_id(&self, space: &SpaceContext, input: QuestionInput) -> Result<i32, ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let type_id = self.type_id(space, input.qa_item_type_id).await?;
        let mut q = Question { id: 0, qa_item_type_id: input.qa_item_type_id, user_id: space.user_id, space_id: space.space_id, question: Some(input.question), answer: Some(input.answer), vector_id: None, status: status(input.status, "Verified")?, create_at: String::new(), update_at: None };
        let mut tx = self.questions.begin().await?;
        q.id = tx.insert(&q).await?;
        let scope = RagScope::current(space);
        let id = self.gateway.upsert(&scope, vector(&q, type_id, None)).await?;
        let result = match tx.set_vector(q.id, &id).await { Ok(()) => tx.commit().await, Err(e) => Err(e) };
        if let Err(e) = result {
            if self.gateway.delete(&scope, &id).await.is_err() { tracing::error!("問題向量補償刪除失敗"); }
            return Err(e.into());
        }
        Ok(q.id)
    }
    pub async fn update(&self, space: &SpaceContext, id: i32, input: QuestionInput) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let mut q = self.questions.get(id, space.user_id, space.space_id).await?.ok_or_else(|| error(StatusCode::NOT_FOUND, "查無問題"))?;
        let type_id = self.type_id(space, input.qa_item_type_id).await?;
        q.qa_item_type_id = input.qa_item_type_id;
        q.question = Some(input.question); q.answer = Some(input.answer); q.status = status(input.status, &q.status)?;
        q.vector_id = Some(self.gateway.upsert(&RagScope::current(space), vector(&q, type_id, q.vector_id.clone())).await?);
        self.questions.update(&q).await?;
        Ok(())
    }
    pub async fn delete(&self, space: &SpaceContext, id: i32) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let q = self.questions.get(id, space.user_id, space.space_id).await?.ok_or_else(|| error(StatusCode::NOT_FOUND, "查無問題"))?;
        if let Some(vector_id) = q.vector_id.filter(|id| !id.is_empty()) { self.gateway.delete(&RagScope::current(space), &vector_id).await?; }
        self.questions.delete(id, space.user_id, space.space_id).await?;
        Ok(())
    }
}
