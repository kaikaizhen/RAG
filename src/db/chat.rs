//! 聊天室與訊息資料存取。
use std::sync::Mutex;
use async_trait::async_trait;
use lib_app::lib_repo::{Db, RepoError};
use serde::Serialize;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Chat { pub id: i32, pub name: String, pub user_id: i32, pub space_id: i32 }
#[derive(Clone, Debug, sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatLog { pub questions: Option<String>, pub answer: Option<String>, pub create_at: Option<String> }
#[async_trait]
pub trait ChatRepository: Send + Sync {
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Chat>, RepoError>;
    async fn list(&self, user: i32, space: i32) -> Result<Vec<Chat>, RepoError>;
    async fn logs(&self, id: i32, user: i32, space: i32) -> Result<Vec<ChatLog>, RepoError>;
    async fn append(&self, chat: Option<i32>, user: i32, space: i32, name: &str, question: &str, answer: &str) -> Result<i32, RepoError>;
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<bool, RepoError>;
}
pub struct MySqlChatRepository { db: Db }
impl MySqlChatRepository { pub fn new(db: Db) -> Self { Self { db } } }
#[async_trait]
impl ChatRepository for MySqlChatRepository {
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Chat>, RepoError> {
        Ok(sqlx::query_as("SELECT `ID` AS id, `Name` AS name, `UserID` AS user_id, `SpaceID` AS space_id FROM `ChatHeader` WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?").bind(id).bind(user).bind(space).fetch_optional(self.db.pool()).await?)
    }
    async fn list(&self, user: i32, space: i32) -> Result<Vec<Chat>, RepoError> {
        Ok(sqlx::query_as("SELECT `ID` AS id, `Name` AS name, `UserID` AS user_id, `SpaceID` AS space_id FROM `ChatHeader` WHERE `UserID` = ? AND `SpaceID` = ? ORDER BY `UpdateAt` DESC, `CreateAt` DESC").bind(user).bind(space).fetch_all(self.db.pool()).await?)
    }
    async fn logs(&self, id: i32, user: i32, space: i32) -> Result<Vec<ChatLog>, RepoError> {
        Ok(sqlx::query_as("SELECT l.`Questions` AS questions, l.`Answer` AS answer, DATE_FORMAT(l.`CreateAt`, '%Y-%m-%dT%H:%i:%s') AS create_at FROM `ChatLog` l JOIN `ChatHeader` h ON h.`ID` = l.`ChatHeaderID` WHERE h.`ID` = ? AND h.`UserID` = ? AND h.`SpaceID` = ? ORDER BY l.`ID`").bind(id).bind(user).bind(space).fetch_all(self.db.pool()).await?)
    }
    async fn append(&self, chat: Option<i32>, user: i32, space: i32, name: &str, question: &str, answer: &str) -> Result<i32, RepoError> {
        let mut tx = self.db.pool().begin().await?;
        let id = if let Some(id) = chat {
            let updated = sqlx::query("UPDATE `ChatHeader` SET `UpdateAt` = CURRENT_TIMESTAMP WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?").bind(id).bind(user).bind(space).execute(&mut *tx).await?;
            if updated.rows_affected() == 0 {
                let exists: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `ChatHeader` WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?").bind(id).bind(user).bind(space).fetch_optional(&mut *tx).await?;
                if exists.is_none() { return Err(RepoError::NotFound); }
            }
            id
        } else {
            sqlx::query("INSERT INTO `ChatHeader` (`Name`, `UserID`, `SpaceID`, `CreateAt`) VALUES (?, ?, ?, CURRENT_TIMESTAMP)").bind(name).bind(user).bind(space).execute(&mut *tx).await?.last_insert_id() as i32
        };
        sqlx::query("INSERT INTO `ChatLog` (`ChatHeaderID`, `Questions`, `Answer`) VALUES (?, ?, ?)").bind(id).bind(question).bind(answer).execute(&mut *tx).await?;
        tx.commit().await?; Ok(id)
    }
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<bool, RepoError> {
        let mut tx = self.db.pool().begin().await?;
        let found: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `ChatHeader` WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ? FOR UPDATE").bind(id).bind(user).bind(space).fetch_optional(&mut *tx).await?;
        if found.is_none() { return Ok(false); }
        sqlx::query("DELETE FROM `ChatLog` WHERE `ChatHeaderID` = ?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM `ChatHeader` WHERE `ID` = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?; Ok(true)
    }
}
#[derive(Default)]
pub struct InMemoryChatRepository { rows: Mutex<Vec<(Chat, Vec<ChatLog>)>> }
#[async_trait]
impl ChatRepository for InMemoryChatRepository {
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Chat>, RepoError> { Ok(self.rows.lock().unwrap().iter().find(|(c, _)| c.id == id && c.user_id == user && c.space_id == space).map(|(c, _)| c.clone())) }
    async fn list(&self, user: i32, space: i32) -> Result<Vec<Chat>, RepoError> { Ok(self.rows.lock().unwrap().iter().rev().filter(|(c, _)| c.user_id == user && c.space_id == space).map(|(c, _)| c.clone()).collect()) }
    async fn logs(&self, id: i32, user: i32, space: i32) -> Result<Vec<ChatLog>, RepoError> { Ok(self.rows.lock().unwrap().iter().find(|(c, _)| c.id == id && c.user_id == user && c.space_id == space).map(|(_, l)| l.clone()).unwrap_or_default()) }
    async fn append(&self, chat: Option<i32>, user: i32, space: i32, name: &str, question: &str, answer: &str) -> Result<i32, RepoError> {
        let mut rows = self.rows.lock().unwrap();
        let id = if let Some(id) = chat { if !rows.iter().any(|(c, _)| c.id == id && c.user_id == user && c.space_id == space) { return Err(RepoError::NotFound); } id } else { let id = rows.iter().map(|(c, _)| c.id).max().unwrap_or(0) + 1; rows.push((Chat { id, name: name.into(), user_id: user, space_id: space }, vec![])); id };
        let row = rows.iter_mut().find(|(c, _)| c.id == id).unwrap();
        row.1.push(ChatLog { questions: Some(question.into()), answer: Some(answer.into()), create_at: Some(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()) }); Ok(id)
    }
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<bool, RepoError> { let mut rows = self.rows.lock().unwrap(); let before = rows.len(); rows.retain(|(c, _)| !(c.id == id && c.user_id == user && c.space_id == space)); Ok(rows.len() != before) }
}
