//! 問題種類（`QaType`，屬於某個空間）與種類底下的細項（`QaItemType`）。

use std::sync::{Arc, Mutex};
use super::question::InMemoryQuestionRepository;

use async_trait::async_trait;
use lib_app::lib_repo::{Db, RepoError};

#[derive(Debug, Clone, PartialEq)]
pub struct QaType {
    pub id: i32,
    pub name_zh: Option<String>,
    pub name_en: Option<String>,
    pub name_other: Option<String>,
    pub is_active: bool,
    pub space_id: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QaItemType {
    pub id: i32,
    pub qa_type_id: i32,
    pub name_zh: Option<String>,
    pub name_en: Option<String>,
    pub name_other: Option<String>,
    pub is_active: bool,
}

/// 三個語言的名稱（缺的語言由其他語言補上，都沒有就是空字串）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub zh: String,
    pub en: String,
    pub other: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteOutcome {
    Deleted,
    /// 找不到，或不屬於這個空間（兩者對外看起來一樣）。
    NotFound,
    /// 仍有問題在使用，拒絕刪除。
    InUse,
}

/// 所有查詢都帶空間：別的空間的資料一律當作不存在。
#[async_trait]
pub trait QaTypeRepository: Send + Sync {
    /// 啟用中的種類，依編號排序。
    async fn types(&self, space_id: i32) -> Result<Vec<QaType>, RepoError>;
    /// 這些空間裡啟用中的種類，依編號排序。
    async fn types_in_spaces(&self, space_ids: &[i32]) -> Result<Vec<QaType>, RepoError>;
    async fn create_type(&self, space_id: i32, names: Names) -> Result<(), RepoError>;
    /// 種類不屬於這個空間就回 `false`；空間欄位不會被改。
    async fn update_type(&self, space_id: i32, id: i32, names: Names, is_active: bool) -> Result<bool, RepoError>;
    /// 連同底下的細項在同一個交易刪除；仍有問題使用就不刪。
    async fn delete_type(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError>;

    /// 啟用中的細項（所屬種類在這個空間），依編號排序。
    async fn items(&self, space_id: i32) -> Result<Vec<QaItemType>, RepoError>;
    async fn type_in_space(&self, space_id: i32, type_id: i32) -> Result<bool, RepoError>;
    /// 細項（不論啟用與否）是否屬於這個空間。
    async fn item_in_space(&self, space_id: i32, item_id: i32) -> Result<bool, RepoError>;
    async fn item_type_id(&self, space_id: i32, item_id: i32) -> Result<Option<i32>, RepoError>;
    async fn create_item(&self, type_id: i32, names: Names) -> Result<(), RepoError>;
    /// 整列更新（含改所屬種類與啟用狀態）；細項不屬於這個空間回 `false`。呼叫端要先確認新的種類也在這個空間。
    async fn update_item(&self, space_id: i32, id: i32, type_id: i32, names: Names, is_active: bool) -> Result<bool, RepoError>;
    async fn delete_item(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError>;
}

type TypeRow = (i32, Option<String>, Option<String>, Option<String>, bool, i32);
type ItemRow = (i32, i32, Option<String>, Option<String>, Option<String>, bool);

fn qa_type(r: TypeRow) -> QaType {
    QaType { id: r.0, name_zh: r.1, name_en: r.2, name_other: r.3, is_active: r.4, space_id: r.5 }
}

fn qa_item(r: ItemRow) -> QaItemType {
    QaItemType { id: r.0, qa_type_id: r.1, name_zh: r.2, name_en: r.3, name_other: r.4, is_active: r.5 }
}

const TYPE_SELECT: &str = "SELECT ID, NameZh, NameEn, NameOther, IsActive, SpaceID FROM QaType";
const ITEM_SELECT: &str = "SELECT i.ID, i.QaTypeID, i.NameZh, i.NameEn, i.NameOther, i.IsActive FROM QaItemType i JOIN QaType t ON t.ID = i.QaTypeID";

pub struct MySqlQaTypeRepository {
    db: Db,
}

impl MySqlQaTypeRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl QaTypeRepository for MySqlQaTypeRepository {
    async fn types(&self, space_id: i32) -> Result<Vec<QaType>, RepoError> {
        let rows: Vec<TypeRow> = sqlx::query_as(&format!("{TYPE_SELECT} WHERE IsActive = 1 AND SpaceID = ? ORDER BY ID")).bind(space_id).fetch_all(self.db.pool()).await?;
        Ok(rows.into_iter().map(qa_type).collect())
    }

    async fn types_in_spaces(&self, space_ids: &[i32]) -> Result<Vec<QaType>, RepoError> {
        if space_ids.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; space_ids.len()].join(", ");
        let sql = format!("{TYPE_SELECT} WHERE IsActive = 1 AND SpaceID IN ({marks}) ORDER BY ID");
        let mut q = sqlx::query_as::<_, TypeRow>(&sql);
        for id in space_ids {
            q = q.bind(*id);
        }
        Ok(q.fetch_all(self.db.pool()).await?.into_iter().map(qa_type).collect())
    }

    async fn create_type(&self, space_id: i32, n: Names) -> Result<(), RepoError> {
        sqlx::query("INSERT INTO QaType (NameZh, NameEn, NameOther, IsActive, SpaceID) VALUES (?, ?, ?, 1, ?)").bind(n.zh).bind(n.en).bind(n.other).bind(space_id).execute(self.db.pool()).await?;
        Ok(())
    }

    async fn update_type(&self, space_id: i32, id: i32, n: Names, is_active: bool) -> Result<bool, RepoError> {
        // 條件帶空間：別的空間的種類不會被改到
        let r = sqlx::query("UPDATE QaType SET NameZh = ?, NameEn = ?, NameOther = ?, IsActive = ? WHERE ID = ? AND SpaceID = ?")
            .bind(n.zh)
            .bind(n.en)
            .bind(n.other)
            .bind(is_active)
            .bind(id)
            .bind(space_id)
            .execute(self.db.pool())
            .await?;
        // MariaDB 預設回報「符合」的列數，所以值沒變也是 1；不符合才是 0
        if r.rows_affected() > 0 {
            return Ok(true);
        }
        let exists: Option<i32> = sqlx::query_scalar("SELECT ID FROM QaType WHERE ID = ? AND SpaceID = ?").bind(id).bind(space_id).fetch_optional(self.db.pool()).await?;
        Ok(exists.is_some())
    }

    async fn delete_type(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError> {
        let mut tx = self.db.begin().await?;
        let found: Option<i32> = sqlx::query_scalar("SELECT ID FROM QaType WHERE ID = ? AND SpaceID = ? FOR UPDATE").bind(id).bind(space_id).fetch_optional(&mut *tx).await?;
        if found.is_none() {
            return Ok(DeleteOutcome::NotFound);
        }
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Questions q JOIN QaItemType i ON i.ID = q.QaItemTypeID WHERE i.QaTypeID = ?").bind(id).fetch_one(&mut *tx).await?;
        if used > 0 {
            return Ok(DeleteOutcome::InUse);
        }
        sqlx::query("DELETE FROM QaItemType WHERE QaTypeID = ?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM QaType WHERE ID = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(DeleteOutcome::Deleted)
    }

    async fn items(&self, space_id: i32) -> Result<Vec<QaItemType>, RepoError> {
        let rows: Vec<ItemRow> = sqlx::query_as(&format!("{ITEM_SELECT} WHERE i.IsActive = 1 AND t.SpaceID = ? ORDER BY i.ID")).bind(space_id).fetch_all(self.db.pool()).await?;
        Ok(rows.into_iter().map(qa_item).collect())
    }

    async fn type_in_space(&self, space_id: i32, type_id: i32) -> Result<bool, RepoError> {
        let found: Option<i32> = sqlx::query_scalar("SELECT ID FROM QaType WHERE ID = ? AND SpaceID = ?").bind(type_id).bind(space_id).fetch_optional(self.db.pool()).await?;
        Ok(found.is_some())
    }

    async fn item_type_id(&self, space_id: i32, item_id: i32) -> Result<Option<i32>, RepoError> {
        Ok(sqlx::query_scalar("SELECT i.`QaTypeID` FROM `QaItemType` i JOIN `QaType` t ON t.`ID` = i.`QaTypeID` WHERE i.`ID` = ? AND t.`SpaceID` = ?").bind(item_id).bind(space_id).fetch_optional(self.db.pool()).await?)
    }

    async fn item_in_space(&self, space_id: i32, item_id: i32) -> Result<bool, RepoError> {
        let found: Option<i32> = sqlx::query_scalar("SELECT i.ID FROM QaItemType i JOIN QaType t ON t.ID = i.QaTypeID WHERE i.ID = ? AND t.SpaceID = ?").bind(item_id).bind(space_id).fetch_optional(self.db.pool()).await?;
        Ok(found.is_some())
    }

    async fn create_item(&self, type_id: i32, n: Names) -> Result<(), RepoError> {
        sqlx::query("INSERT INTO QaItemType (QaTypeID, NameZh, NameEn, NameOther, IsActive) VALUES (?, ?, ?, ?, 1)").bind(type_id).bind(n.zh).bind(n.en).bind(n.other).execute(self.db.pool()).await?;
        Ok(())
    }

    async fn update_item(&self, space_id: i32, id: i32, type_id: i32, n: Names, is_active: bool) -> Result<bool, RepoError> {
        let found: Option<i32> = sqlx::query_scalar("SELECT i.ID FROM QaItemType i JOIN QaType t ON t.ID = i.QaTypeID WHERE i.ID = ? AND t.SpaceID = ?").bind(id).bind(space_id).fetch_optional(self.db.pool()).await?;
        if found.is_none() {
            return Ok(false);
        }
        sqlx::query("UPDATE QaItemType SET QaTypeID = ?, NameZh = ?, NameEn = ?, NameOther = ?, IsActive = ? WHERE ID = ?")
            .bind(type_id)
            .bind(n.zh)
            .bind(n.en)
            .bind(n.other)
            .bind(is_active)
            .bind(id)
            .execute(self.db.pool())
            .await?;
        Ok(true)
    }

    async fn delete_item(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError> {
        let mut tx = self.db.begin().await?;
        let found: Option<i32> = sqlx::query_scalar("SELECT i.ID FROM QaItemType i JOIN QaType t ON t.ID = i.QaTypeID WHERE i.ID = ? AND t.SpaceID = ? FOR UPDATE").bind(id).bind(space_id).fetch_optional(&mut *tx).await?;
        if found.is_none() {
            return Ok(DeleteOutcome::NotFound);
        }
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Questions WHERE QaItemTypeID = ?").bind(id).fetch_one(&mut *tx).await?;
        if used > 0 {
            return Ok(DeleteOutcome::InUse);
        }
        sqlx::query("DELETE FROM QaItemType WHERE ID = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(DeleteOutcome::Deleted)
    }
}

/// 記憶體版，給單元測試與沒有資料庫的情境使用。
#[derive(Default)]
pub struct InMemoryQaTypeRepository {
    types: Mutex<Vec<QaType>>,
    items: Mutex<Vec<QaItemType>>,
    questions: Arc<InMemoryQuestionRepository>,
}

impl InMemoryQaTypeRepository {
    pub fn with_questions(questions: Arc<InMemoryQuestionRepository>) -> Self { Self { questions, ..Default::default() } }

    /// 測試用：直接新增種類，回傳編號。
    pub fn add_type(&self, space_id: i32, name_zh: &str, is_active: bool) -> i32 {
        let mut t = self.types.lock().unwrap();
        let id = t.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        t.push(QaType { id, name_zh: Some(name_zh.into()), name_en: Some(format!("{name_zh}-en")), name_other: None, is_active, space_id });
        id
    }

    /// 測試用：直接新增細項，回傳編號。
    pub fn add_item(&self, type_id: i32, name_zh: &str, is_active: bool) -> i32 {
        let mut i = self.items.lock().unwrap();
        let id = i.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        i.push(QaItemType { id, qa_type_id: type_id, name_zh: Some(name_zh.into()), name_en: None, name_other: None, is_active });
        id
    }

    pub fn type_by_id(&self, id: i32) -> Option<QaType> {
        self.types.lock().unwrap().iter().find(|t| t.id == id).cloned()
    }

    pub fn item_by_id(&self, id: i32) -> Option<QaItemType> {
        self.items.lock().unwrap().iter().find(|t| t.id == id).cloned()
    }

    pub fn all_types(&self) -> Vec<QaType> {
        self.types.lock().unwrap().clone()
    }

    pub fn all_items(&self) -> Vec<QaItemType> {
        self.items.lock().unwrap().clone()
    }

    fn item_space(&self, item: &QaItemType) -> Option<i32> {
        self.types.lock().unwrap().iter().find(|t| t.id == item.qa_type_id).map(|t| t.space_id)
    }
}

#[async_trait]
impl QaTypeRepository for InMemoryQaTypeRepository {
    async fn types(&self, space_id: i32) -> Result<Vec<QaType>, RepoError> {
        self.types_in_spaces(&[space_id]).await
    }

    async fn types_in_spaces(&self, space_ids: &[i32]) -> Result<Vec<QaType>, RepoError> {
        let mut v: Vec<QaType> = self.types.lock().unwrap().iter().filter(|t| t.is_active && space_ids.contains(&t.space_id)).cloned().collect();
        v.sort_by_key(|t| t.id);
        Ok(v)
    }

    async fn create_type(&self, space_id: i32, n: Names) -> Result<(), RepoError> {
        let mut t = self.types.lock().unwrap();
        let id = t.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        t.push(QaType { id, name_zh: Some(n.zh), name_en: Some(n.en), name_other: Some(n.other), is_active: true, space_id });
        Ok(())
    }

    async fn update_type(&self, space_id: i32, id: i32, n: Names, is_active: bool) -> Result<bool, RepoError> {
        let mut t = self.types.lock().unwrap();
        let Some(x) = t.iter_mut().find(|x| x.id == id && x.space_id == space_id) else { return Ok(false) };
        (x.name_zh, x.name_en, x.name_other, x.is_active) = (Some(n.zh), Some(n.en), Some(n.other), is_active);
        Ok(true)
    }

    async fn delete_type(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError> {
        let mut types = self.types.lock().unwrap();
        if !types.iter().any(|t| t.id == id && t.space_id == space_id) {
            return Ok(DeleteOutcome::NotFound);
        }
        let mut items = self.items.lock().unwrap();
        if items.iter().any(|i| i.qa_type_id == id && self.questions.contains_item(i.id)) {
            return Ok(DeleteOutcome::InUse);
        }
        items.retain(|i| i.qa_type_id != id);
        types.retain(|t| t.id != id);
        Ok(DeleteOutcome::Deleted)
    }

    async fn items(&self, space_id: i32) -> Result<Vec<QaItemType>, RepoError> {
        let mut v: Vec<QaItemType> = self.items.lock().unwrap().iter().filter(|i| i.is_active && self.item_space(i) == Some(space_id)).cloned().collect();
        v.sort_by_key(|i| i.id);
        Ok(v)
    }

    async fn type_in_space(&self, space_id: i32, type_id: i32) -> Result<bool, RepoError> {
        Ok(self.types.lock().unwrap().iter().any(|t| t.id == type_id && t.space_id == space_id))
    }

    async fn item_type_id(&self, space_id: i32, item_id: i32) -> Result<Option<i32>, RepoError> {
        let item = self.items.lock().unwrap().iter().find(|i| i.id == item_id).cloned();
        Ok(item.filter(|i| self.item_space(i) == Some(space_id)).map(|i| i.qa_type_id))
    }

    async fn item_in_space(&self, space_id: i32, item_id: i32) -> Result<bool, RepoError> {
        let item = self.items.lock().unwrap().iter().find(|i| i.id == item_id).cloned();
        Ok(item.is_some_and(|i| self.item_space(&i) == Some(space_id)))
    }

    async fn create_item(&self, type_id: i32, n: Names) -> Result<(), RepoError> {
        let mut i = self.items.lock().unwrap();
        let id = i.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        i.push(QaItemType { id, qa_type_id: type_id, name_zh: Some(n.zh), name_en: Some(n.en), name_other: Some(n.other), is_active: true });
        Ok(())
    }

    async fn update_item(&self, space_id: i32, id: i32, type_id: i32, n: Names, is_active: bool) -> Result<bool, RepoError> {
        let current = self.items.lock().unwrap().iter().find(|i| i.id == id).cloned();
        let Some(current) = current.filter(|i| self.item_space(i) == Some(space_id)) else { return Ok(false) };
        let mut items = self.items.lock().unwrap();
        let x = items.iter_mut().find(|i| i.id == current.id).unwrap();
        (x.qa_type_id, x.name_zh, x.name_en, x.name_other, x.is_active) = (type_id, Some(n.zh), Some(n.en), Some(n.other), is_active);
        Ok(true)
    }

    async fn delete_item(&self, space_id: i32, id: i32) -> Result<DeleteOutcome, RepoError> {
        let item = self.items.lock().unwrap().iter().find(|i| i.id == id).cloned();
        let Some(item) = item.filter(|i| self.item_space(i) == Some(space_id)) else { return Ok(DeleteOutcome::NotFound) };
        if self.questions.contains_item(item.id) {
            return Ok(DeleteOutcome::InUse);
        }
        self.items.lock().unwrap().retain(|i| i.id != id);
        Ok(DeleteOutcome::Deleted)
    }
}
