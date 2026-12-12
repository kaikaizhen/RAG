//! 問題資料存取。

use std::sync::{Arc, Mutex, atomic::{AtomicI32, Ordering}};

use async_trait::async_trait;
use lib_app::lib_repo::{Db, RepoError};
use serde::Serialize;

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: i32,
    #[serde(rename = "qaItemTypeID")]
    pub qa_item_type_id: i32,
    #[serde(rename = "userID")]
    pub user_id: i32,
    #[serde(skip)]
    pub space_id: i32,
    pub question: Option<String>,
    pub answer: Option<String>,
    #[serde(skip)]
    pub vector_id: Option<String>,
    pub status: String,
    pub create_at: String,
    pub update_at: Option<String>,
}

#[async_trait]
pub trait QuestionTransaction: Send {
    async fn insert(&mut self, question: &Question) -> Result<i32, RepoError>;
    async fn set_vector(&mut self, id: i32, vector_id: &str) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

#[async_trait]
pub trait QuestionRepository: Send + Sync {
    async fn begin(&self) -> Result<Box<dyn QuestionTransaction>, RepoError>;
    async fn for_user(&self,user:i32)->Result<Vec<Question>,RepoError>;
    async fn in_spaces(&self, ids: &[i32], spaces: &[i32]) -> Result<Vec<Question>, RepoError>;
    async fn list(&self, user: i32, space: i32, item: Option<i32>) -> Result<Vec<Question>, RepoError>;
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Question>, RepoError>;
    async fn update(&self, question: &Question) -> Result<(), RepoError>;
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<(), RepoError>;
}

const SELECT: &str = "SELECT `ID` AS id, `QaItemTypeID` AS qa_item_type_id, `UserID` AS user_id, `SpaceID` AS space_id, `Question` AS question, `Answer` AS answer, `VectorID` AS vector_id, `Status` AS status, DATE_FORMAT(`CreateAt`, '%Y-%m-%dT%H:%i:%s') AS create_at, DATE_FORMAT(`UpdateAt`, '%Y-%m-%dT%H:%i:%s') AS update_at FROM `Questions`";

pub struct MySqlQuestionRepository { db: Db }
impl MySqlQuestionRepository { pub fn new(db: Db) -> Self { Self { db } } }
struct MySqlQuestionTransaction { tx: sqlx::Transaction<'static, sqlx::MySql> }

#[async_trait]
impl QuestionTransaction for MySqlQuestionTransaction {
    async fn insert(&mut self, q: &Question) -> Result<i32, RepoError> {
        let result = sqlx::query("INSERT INTO `Questions` (`QaItemTypeID`, `UserID`, `SpaceID`, `Question`, `Answer`, `Status`) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(q.qa_item_type_id).bind(q.user_id).bind(q.space_id).bind(&q.question).bind(&q.answer).bind(&q.status).execute(&mut *self.tx).await?;
        Ok(result.last_insert_id() as i32)
    }
    async fn set_vector(&mut self, id: i32, vector_id: &str) -> Result<(), RepoError> {
        sqlx::query("UPDATE `Questions` SET `VectorID` = ? WHERE `ID` = ?").bind(vector_id).bind(id).execute(&mut *self.tx).await?;
        Ok(())
    }
    async fn commit(self: Box<Self>) -> Result<(), RepoError> { self.tx.commit().await?; Ok(()) }
}

#[async_trait]
impl QuestionRepository for MySqlQuestionRepository {
    async fn for_user(&self,user:i32)->Result<Vec<Question>,RepoError>{Ok(sqlx::query_as(&format!("{SELECT} WHERE `UserID`=? ORDER BY `ID`")).bind(user).fetch_all(self.db.pool()).await?)}
    async fn in_spaces(&self, ids: &[i32], spaces: &[i32]) -> Result<Vec<Question>, RepoError> {
        if ids.is_empty() || spaces.is_empty() { return Ok(vec![]); }
        let mut query = sqlx::QueryBuilder::<sqlx::MySql>::new(SELECT);
        query.push(" WHERE `ID` IN (");
        { let mut list = query.separated(","); for id in ids { list.push_bind(id); } }
        query.push(") AND `SpaceID` IN (");
        { let mut list = query.separated(","); for id in spaces { list.push_bind(id); } }
        query.push(")");
        Ok(query.build_query_as().fetch_all(self.db.pool()).await?)
    }
    async fn begin(&self) -> Result<Box<dyn QuestionTransaction>, RepoError> {
        Ok(Box::new(MySqlQuestionTransaction { tx: self.db.pool().begin().await? }))
    }
    async fn list(&self, user: i32, space: i32, item: Option<i32>) -> Result<Vec<Question>, RepoError> {
        Ok(sqlx::query_as(&format!("{SELECT} WHERE `UserID` = ? AND `SpaceID` = ? AND (? IS NULL OR `QaItemTypeID` = ?) ORDER BY `ID`"))
            .bind(user).bind(space).bind(item).bind(item).fetch_all(self.db.pool()).await?)
    }
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Question>, RepoError> {
        Ok(sqlx::query_as(&format!("{SELECT} WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?"))
            .bind(id).bind(user).bind(space).fetch_optional(self.db.pool()).await?)
    }
    async fn update(&self, q: &Question) -> Result<(), RepoError> {
        sqlx::query("UPDATE `Questions` SET `QaItemTypeID` = ?, `Question` = ?, `Answer` = ?, `VectorID` = ?, `Status` = ?, `UpdateAt` = CURRENT_TIMESTAMP WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?")
            .bind(q.qa_item_type_id).bind(&q.question).bind(&q.answer).bind(&q.vector_id).bind(&q.status).bind(q.id).bind(q.user_id).bind(q.space_id).execute(self.db.pool()).await?;
        Ok(())
    }
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<(), RepoError> {
        sqlx::query("DELETE FROM `Questions` WHERE `ID` = ? AND `UserID` = ? AND `SpaceID` = ?").bind(id).bind(user).bind(space).execute(self.db.pool()).await?;
        Ok(())
    }
}

#[derive(Default)]
pub struct InMemoryQuestionRepository {
    rows: Arc<Mutex<Vec<Question>>>,
    next: Arc<AtomicI32>,
}
impl InMemoryQuestionRepository {
    pub fn add(&self, mut q: Question) -> i32 {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        q.id = id;
        self.rows.lock().unwrap().push(q);
        id
    }
    pub fn contains_item(&self, item_id: i32) -> bool { self.rows.lock().unwrap().iter().any(|q| q.qa_item_type_id == item_id) }
}
struct InMemoryQuestionTransaction { rows: Arc<Mutex<Vec<Question>>>, next: Arc<AtomicI32>, pending: Option<Question> }
#[async_trait]
impl QuestionTransaction for InMemoryQuestionTransaction {
    async fn insert(&mut self, question: &Question) -> Result<i32, RepoError> {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let mut q = question.clone(); q.id = id;
        let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        q.create_at = now.clone(); q.update_at = Some(now); self.pending = Some(q); Ok(id)
    }
    async fn set_vector(&mut self, id: i32, vector_id: &str) -> Result<(), RepoError> {
        if let Some(q) = self.pending.as_mut().filter(|q| q.id == id) { q.vector_id = Some(vector_id.into()); }
        Ok(())
    }
    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        if let Some(q) = self.pending { self.rows.lock().unwrap().push(q); } Ok(())
    }
}
#[async_trait]
impl QuestionRepository for InMemoryQuestionRepository {
    async fn for_user(&self,user:i32)->Result<Vec<Question>,RepoError>{Ok(self.rows.lock().unwrap().iter().filter(|q|q.user_id==user).cloned().collect())}
    async fn in_spaces(&self, ids: &[i32], spaces: &[i32]) -> Result<Vec<Question>, RepoError> {
        Ok(self.rows.lock().unwrap().iter().filter(|q| ids.contains(&q.id) && spaces.contains(&q.space_id)).cloned().collect())
    }
    async fn begin(&self) -> Result<Box<dyn QuestionTransaction>, RepoError> { Ok(Box::new(InMemoryQuestionTransaction { rows: self.rows.clone(), next: self.next.clone(), pending: None })) }
    async fn list(&self, user: i32, space: i32, item: Option<i32>) -> Result<Vec<Question>, RepoError> {
        Ok(self.rows.lock().unwrap().iter().filter(|q| q.user_id == user && q.space_id == space && item.is_none_or(|id| id == q.qa_item_type_id)).cloned().collect())
    }
    async fn get(&self, id: i32, user: i32, space: i32) -> Result<Option<Question>, RepoError> {
        Ok(self.rows.lock().unwrap().iter().find(|q| q.id == id && q.user_id == user && q.space_id == space).cloned())
    }
    async fn update(&self, q: &Question) -> Result<(), RepoError> {
        if let Some(old) = self.rows.lock().unwrap().iter_mut().find(|old| old.id == q.id && old.user_id == q.user_id && old.space_id == q.space_id) { *old = q.clone(); old.update_at = Some(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()); } Ok(())
    }
    async fn delete(&self, id: i32, user: i32, space: i32) -> Result<(), RepoError> {
        self.rows.lock().unwrap().retain(|q| !(q.id == id && q.user_id == user && q.space_id == space)); Ok(())
    }
}
