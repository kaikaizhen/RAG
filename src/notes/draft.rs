//! 筆記產生的問答草稿。
use serde::Serialize;
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub id: i32,
    #[serde(rename = "spaceID")] pub space_id: i32,
    #[serde(skip)] pub user_id: i32,
    pub question: String,
    pub answer: String,
    #[serde(rename = "qaItemTypeID")] pub qa_item_type_id: Option<i32>,
    pub source: String,
    pub source_ref: Option<String>,
    pub status: String,
    #[serde(rename = "acceptedQuestionID")] pub accepted_question_id: Option<i32>,
    #[serde(rename = "noteID")] pub note_id: Option<i32>,
    pub version: String,
    pub create_at: String,
    pub reviewed_at: Option<String>,
    #[serde(skip)] pub content_hash: String,
}
