//! 筆記與版本的交易式存取。
use async_trait::async_trait;
use lib_app::{lib_http::{ApiError, HttpError, StatusCode}, lib_repo::Db};
use crate::notes::{Note, Pending, Revision, StageOutcome, MAX_REVISIONS, folders::{self, Folder}, metadata::{self, Tag, Related}, links::{self, Reference}, draft::Draft};

#[derive(Debug, Clone)]
pub enum Change {
    Update { title: String, content: String, version: String, new_version: String, now: String },
    Stage { title: String, content: String, source: String, base_revision: Option<i32>, now: String },
    EditPending { title: String, content: String, sequence: i32, now: String },
    Apply { version: String, new_version: String, now: String },
    Restore { revision: i32, version: String, new_version: String, now: String },
    Discard { automatic: bool },
    Delete { version: Option<String> },
}
#[derive(Debug)]
pub struct Changed { pub note: Note, pub removed: bool, pub staged: Option<StageOutcome> }
#[async_trait]
pub trait NoteRepository: Send + Sync {
    async fn create_draft(&self, draft: Draft) -> Result<(Draft, bool), ApiError>;
    async fn list_drafts(&self, space_id: i32, user_id: i32, note_id: Option<i32>, status: &str) -> Result<Vec<Draft>, ApiError>;
    async fn get_draft(&self, space_id: i32, user_id: i32, id: i32) -> Result<Option<Draft>, ApiError>;
    async fn draft_by_source(&self, space_id: i32, user_id: i32, source_ref: &str) -> Result<Option<Draft>, ApiError>;
    async fn save_draft(&self, draft: &Draft, expected_version: &str, delete: bool) -> Result<bool, ApiError>;
    async fn tags(&self, space_id: i32) -> Result<Vec<Tag>, ApiError>;
    async fn note_tags(&self, space_id: i32, id: i32) -> Result<Vec<String>, ApiError>;
    async fn create_tag(&self, space_id: i32, name: &str, color: Option<&str>, now: &str) -> Result<(Tag, bool), ApiError>;
    async fn update_tag(&self, space_id: i32, id: i32, name: &str, color: Option<&str>) -> Result<Tag, ApiError>;
    async fn delete_tag(&self, space_id: i32, id: i32) -> Result<(), ApiError>;
    async fn set_tags(&self, space_id: i32, id: i32, names: &[String], now: &str) -> Result<(), ApiError>;
    async fn related(&self, space_id: i32, id: i32) -> Result<Vec<Related>, ApiError>;
    async fn set_related(&self, space_id: i32, id: i32, other: i32, add: bool, now: &str) -> Result<(), ApiError>;
    async fn sync_links(&self, space_id: i32, id: i32, content: &str, now: &str) -> Result<(), ApiError>;
    async fn links(&self, space_id: i32, id: i32) -> Result<(Vec<Related>, Vec<Related>), ApiError>;
    async fn folders(&self, space_id: i32) -> Result<Vec<Folder>, ApiError>;
    async fn folder_counts(&self, space_id: i32) -> Result<std::collections::HashMap<i32, i64>, ApiError>;
    async fn create_folder(&self, space_id: i32, name: &str, parent: Option<i32>, now: &str) -> Result<Folder, ApiError>;
    async fn update_folder(&self, space_id: i32, id: i32, name: &str, parent: Option<i32>) -> Result<Folder, ApiError>;
    async fn delete_folder(&self, space_id: i32, id: i32) -> Result<(), ApiError>;
    async fn set_folder(&self, space_id: i32, id: i32, folder: Option<i32>) -> Result<(), ApiError>;
    async fn get(&self, space_id: i32, id: i32) -> Result<Option<Note>, ApiError>;
    async fn by_source(&self, space_id: i32, source: &str) -> Result<Option<Note>, ApiError>;
    async fn list(&self, space_id: i32) -> Result<Vec<Note>, ApiError>;
    async fn revisions(&self, space_id: i32, id: i32) -> Result<Vec<Revision>, ApiError>;
    async fn create(&self, note: Note, revision: Option<Revision>) -> Result<(Note, bool), ApiError>;
    async fn change(&self, space_id: i32, id: i32, change: Change) -> Result<Changed, ApiError>;
}

#[derive(sqlx::FromRow)]
struct NoteRow {
    id: i32, space_id: i32, user_id: i32, title: String, content: String, source_key: Option<String>, folder_id: Option<i32>, content_hash: String,
    create_at: String, update_at: String, version: String, revision: i32,
    pending_title: Option<String>, pending_content: Option<String>, pending_source: Option<String>, pending_base_revision: Option<i32>, pending_sequence: i32, pending_update_at: Option<String>,
}
impl From<NoteRow> for Note {
    fn from(r: NoteRow) -> Self {
        let pending = r.pending_content.map(|content| Pending { title: r.pending_title.unwrap_or_else(|| r.title.clone()), content, source: r.pending_source.unwrap_or_default(), base_revision: r.pending_base_revision.unwrap_or(r.revision), sequence: r.pending_sequence, update_at: r.pending_update_at.unwrap_or_else(|| r.update_at.clone()) });
        Self { id: r.id, space_id: r.space_id, user_id: r.user_id, title: r.title, content: r.content, source_key: r.source_key, folder_id: r.folder_id, content_hash: r.content_hash, create_at: r.create_at, update_at: r.update_at, version: r.version, revision: r.revision, pending }
    }
}
const SELECT: &str = "SELECT `ID` id, `SpaceID` space_id, `UserID` user_id, `Title` title, `Content` content, CAST(`SourceKey` AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_general_ci source_key, `FolderID` folder_id, `ContentHash` content_hash, DATE_FORMAT(`CreateAt`, '%Y-%m-%dT%H:%i:%s') create_at, DATE_FORMAT(`UpdateAt`, '%Y-%m-%dT%H:%i:%s') update_at, `Version` version, `Revision` revision, `PendingTitle` pending_title, `PendingContent` pending_content, `PendingSource` pending_source, `PendingBaseRevision` pending_base_revision, `PendingSequence` pending_sequence, DATE_FORMAT(`PendingUpdateAt`, '%Y-%m-%dT%H:%i:%s') pending_update_at FROM `WorkspaceNote`";
const DRAFT_SELECT: &str = "SELECT `ID` id,`SpaceID` space_id,`UserID` user_id,`Question` question,`Answer` answer,`QaItemTypeID` qa_item_type_id,`Source` source,`SourceRef` source_ref,`Status` status,`AcceptedQuestionID` accepted_question_id,`NoteID` note_id,`Version` version,DATE_FORMAT(`CreateAt`, '%Y-%m-%dT%H:%i:%s') create_at,DATE_FORMAT(`ReviewedAt`, '%Y-%m-%dT%H:%i:%s') reviewed_at,`ContentHash` content_hash FROM `KnowledgeDraft`";
const REV_SELECT: &str = "SELECT `Revision` revision, `Title` title, `Content` content, `Source` source, `Kind` kind, DATE_FORMAT(`CreateAt`, '%Y-%m-%dT%H:%i:%s') create_at FROM `WorkspaceNoteRevision`";
#[derive(sqlx::FromRow)]
struct RevisionRow { revision: i32, title: String, content: String, source: String, kind: String, create_at: String }
impl From<RevisionRow> for Revision { fn from(r: RevisionRow) -> Self { Self { revision: r.revision, title: r.title, content: r.content, source: r.source, kind: r.kind, create_at: r.create_at } } }
fn missing() -> ApiError { HttpError::new(StatusCode::NOT_FOUND, "查無此筆記").into() }
fn no_revision() -> ApiError { HttpError::new(StatusCode::NOT_FOUND, "查無這個版本（可能超過保留數量而被清掉）").into() }
fn db_error(e: sqlx::Error) -> ApiError { lib_app::lib_repo::RepoError::from(e).into() }
pub struct MySqlNoteRepository { db: Db }
impl MySqlNoteRepository { pub fn new(db: Db) -> Self { Self { db } } }
async fn add_revision(tx: &mut sqlx::Transaction<'_, sqlx::MySql>, note: &Note, r: &Revision) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO `WorkspaceNoteRevision` (`NoteID`,`SpaceID`,`Revision`,`Title`,`Content`,`Source`,`Kind`,`CreateAt`) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(note.id).bind(note.space_id).bind(r.revision).bind(&r.title).bind(&r.content).bind(&r.source).bind(&r.kind).bind(r.create_at.replace('T', " ")).execute(&mut **tx).await.map_err(db_error)?;
    sqlx::query("DELETE FROM `WorkspaceNoteRevision` WHERE `NoteID` = ? AND `Revision` <= ?").bind(note.id).bind(note.revision - MAX_REVISIONS as i32).execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}
#[async_trait]
impl NoteRepository for MySqlNoteRepository {
    async fn create_draft(&self, mut draft: Draft) -> Result<(Draft, bool), ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(draft.space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if let Some(note_id) = draft.note_id {
            let found: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `WorkspaceNote` WHERE `SpaceID`=? AND `ID`=? FOR UPDATE").bind(draft.space_id).bind(note_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
            if found.is_none() { return Err(missing()); }
        }
        let query = format!("{DRAFT_SELECT} WHERE `SpaceID`=? AND `UserID`=? AND `ContentHash`=? AND `Status`='Pending' LIMIT 1");
        let existing = sqlx::query_as::<_, Draft>(&query).bind(draft.space_id).bind(draft.user_id).bind(&draft.content_hash).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if let Some(existing) = existing { return Ok((existing, false)); }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `KnowledgeDraft` WHERE `SpaceID`=? AND `UserID`=? AND `Status`='Pending'").bind(draft.space_id).bind(draft.user_id).fetch_one(&mut *tx).await.map_err(db_error)?;
        if count >= 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS,"暫存區已有 200 筆待審，請先審查或拒絕一些再送").into()); }
        draft.id = sqlx::query("INSERT INTO `KnowledgeDraft` (`SpaceID`,`UserID`,`Question`,`Answer`,`QaItemTypeID`,`Source`,`SourceRef`,`ContentHash`,`Status`,`NoteID`,`CreateAt`,`Version`) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)").bind(draft.space_id).bind(draft.user_id).bind(&draft.question).bind(&draft.answer).bind(draft.qa_item_type_id).bind(&draft.source).bind(&draft.source_ref).bind(&draft.content_hash).bind(&draft.status).bind(draft.note_id).bind(draft.create_at.replace('T', " ")).bind(&draft.version).execute(&mut *tx).await.map_err(db_error)?.last_insert_id() as i32;
        tx.commit().await.map_err(db_error)?; Ok((draft, true))
    }
    async fn list_drafts(&self, space_id: i32, user_id: i32, note_id: Option<i32>, status: &str) -> Result<Vec<Draft>, ApiError> {
        Ok(sqlx::query_as::<_, Draft>(&format!("{DRAFT_SELECT} WHERE `SpaceID`=? AND `UserID`=? AND (? IS NULL OR `NoteID`=?) AND `Status`=? ORDER BY `CreateAt` DESC, `ID` DESC LIMIT 200")).bind(space_id).bind(user_id).bind(note_id).bind(note_id).bind(status).fetch_all(self.db.pool()).await.map_err(db_error)?)
    }
    async fn get_draft(&self, space_id: i32, user_id: i32, id: i32) -> Result<Option<Draft>, ApiError> {
        sqlx::query_as(&format!("{DRAFT_SELECT} WHERE `SpaceID`=? AND `UserID`=? AND `ID`=?")).bind(space_id).bind(user_id).bind(id).fetch_optional(self.db.pool()).await.map_err(db_error)
    }
    async fn draft_by_source(&self, space_id: i32, user_id: i32, source_ref: &str) -> Result<Option<Draft>, ApiError> {
        sqlx::query_as(&format!("{DRAFT_SELECT} WHERE `SpaceID`=? AND `UserID`=? AND `Source`<>'web' AND `SourceRef`=? ORDER BY `ID` DESC LIMIT 1")).bind(space_id).bind(user_id).bind(source_ref).fetch_optional(self.db.pool()).await.map_err(db_error)
    }
    async fn save_draft(&self, d: &Draft, expected: &str, delete: bool) -> Result<bool, ApiError> {
        let result = if delete { sqlx::query("DELETE FROM `KnowledgeDraft` WHERE `SpaceID`=? AND `UserID`=? AND `ID`=? AND `Version`=?").bind(d.space_id).bind(d.user_id).bind(d.id).bind(expected).execute(self.db.pool()).await.map_err(db_error)? }
        else { sqlx::query("UPDATE `KnowledgeDraft` SET `Question`=?,`Answer`=?,`QaItemTypeID`=?,`ContentHash`=?,`NoteID`=?,`Status`=?,`AcceptedQuestionID`=?,`ReviewedAt`=?,`Version`=? WHERE `SpaceID`=? AND `UserID`=? AND `ID`=? AND `Version`=?")
            .bind(&d.question).bind(&d.answer).bind(d.qa_item_type_id).bind(&d.content_hash).bind(d.note_id).bind(&d.status).bind(d.accepted_question_id).bind(d.reviewed_at.as_ref().map(|v|v.replace('T'," "))).bind(&d.version).bind(d.space_id).bind(d.user_id).bind(d.id).bind(expected).execute(self.db.pool()).await.map_err(db_error)? };
        Ok(result.rows_affected() == 1)
    }
    async fn related(&self, space_id: i32, id: i32) -> Result<Vec<Related>, ApiError> {
        if self.get(space_id, id).await?.is_none() { return Err(missing()); }
        Ok(sqlx::query_as("SELECT n.`ID` id,n.`Title` title,n.`Revision` revision FROM `WorkspaceNote` n JOIN `NoteRelation` r ON n.`ID`=IF(r.`NoteLowID`=?,r.`NoteHighID`,r.`NoteLowID`) WHERE (r.`NoteLowID`=? OR r.`NoteHighID`=?) AND n.`SpaceID`=? ORDER BY n.`Title`").bind(id).bind(id).bind(id).bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?)
    }
    async fn set_related(&self, space_id: i32, id: i32, other: i32, add: bool, now: &str) -> Result<(), ApiError> {
        if add && id == other { return Err(HttpError::new(StatusCode::BAD_REQUEST, "不能關聯自己").into()); }
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `WorkspaceNote` WHERE `SpaceID`=? AND `ID`=?").bind(space_id).bind(id).fetch_one(&mut *tx).await.map_err(db_error)?;
        if found == 0 { return Err(missing()); }
        let (low, high) = (id.min(other), id.max(other));
        if add {
            let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `WorkspaceNote` WHERE `SpaceID`=? AND `ID`=?").bind(space_id).bind(other).fetch_one(&mut *tx).await.map_err(db_error)?;
            if found == 0 { return Err(missing()); }
            let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `NoteRelation` WHERE `NoteLowID`=? AND `NoteHighID`=?").bind(low).bind(high).fetch_one(&mut *tx).await.map_err(db_error)?;
            if existing == 0 {
                for candidate in [id, other] {
                    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `NoteRelation` WHERE `NoteLowID`=? OR `NoteHighID`=?").bind(candidate).bind(candidate).fetch_one(&mut *tx).await.map_err(db_error)?;
                    if count >= 50 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS, "一篇筆記最多關聯 50 篇").into()); }
                }
                sqlx::query("INSERT INTO `NoteRelation` (`NoteLowID`,`NoteHighID`,`CreateAt`) VALUES (?,?,?)").bind(low).bind(high).bind(now.replace('T', " ")).execute(&mut *tx).await.map_err(db_error)?;
            }
        } else { sqlx::query("DELETE FROM `NoteRelation` WHERE `NoteLowID`=? AND `NoteHighID`=?").bind(low).bind(high).execute(&mut *tx).await.map_err(db_error)?; }
        tx.commit().await.map_err(db_error)?; Ok(())
    }
    async fn sync_links(&self, space_id: i32, id: i32, content: &str, now: &str) -> Result<(), ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let stored: Option<String> = sqlx::query_scalar("SELECT `Content` FROM `WorkspaceNote` WHERE `SpaceID`=? AND `ID`=? AND `Revision`>0 FOR UPDATE").bind(space_id).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if stored.as_deref() != Some(content) { return Ok(()); }
        let notes: Vec<Related> = sqlx::query_as("SELECT `ID` id,`Title` title,`Revision` revision FROM `WorkspaceNote` WHERE `SpaceID`=? AND `Revision`>0 ORDER BY `ID`").bind(space_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        let mut targets = std::collections::HashSet::new();
        for reference in links::parse(content) {
            let target = match reference { Reference::Id(target) => notes.iter().find(|n| n.id == target), Reference::Title(title) => notes.iter().find(|n| n.title.to_lowercase() == title.to_lowercase()) };
            if let Some(target) = target.filter(|n| n.id != id) { targets.insert(target.id); }
        }
        sqlx::query("DELETE FROM `NoteLink` WHERE `SourceNoteID`=?").bind(id).execute(&mut *tx).await.map_err(db_error)?;
        for target in targets { sqlx::query("INSERT INTO `NoteLink` (`SourceNoteID`,`TargetNoteID`,`CreateAt`) VALUES (?,?,?)").bind(id).bind(target).bind(now.replace('T', " ")).execute(&mut *tx).await.map_err(db_error)?; }
        tx.commit().await.map_err(db_error)?; Ok(())
    }
    async fn links(&self, space_id: i32, id: i32) -> Result<(Vec<Related>, Vec<Related>), ApiError> {
        if self.get(space_id, id).await?.is_none() { return Err(missing()); }
        let outward = sqlx::query_as("SELECT n.`ID` id,n.`Title` title,n.`Revision` revision FROM `WorkspaceNote` n JOIN `NoteLink` l ON l.`TargetNoteID`=n.`ID` WHERE l.`SourceNoteID`=? AND n.`SpaceID`=? ORDER BY n.`Title`").bind(id).bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?;
        let inward = sqlx::query_as("SELECT n.`ID` id,n.`Title` title,n.`Revision` revision FROM `WorkspaceNote` n JOIN `NoteLink` l ON l.`SourceNoteID`=n.`ID` WHERE l.`TargetNoteID`=? AND n.`SpaceID`=? ORDER BY n.`Title`").bind(id).bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?;
        Ok((outward, inward))
    }
    async fn tags(&self, space_id: i32) -> Result<Vec<Tag>, ApiError> {
        Ok(sqlx::query_as("SELECT t.`ID` id,t.`Name` name,t.`Color` color,COUNT(l.`NoteID`) note_count FROM `NoteTag` t LEFT JOIN `NoteTagLink` l ON l.`TagID`=t.`ID` WHERE t.`SpaceID`=? GROUP BY t.`ID`,t.`Name`,t.`Color` ORDER BY t.`Name`").bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?)
    }
    async fn note_tags(&self, space_id: i32, id: i32) -> Result<Vec<String>, ApiError> {
        Ok(sqlx::query_scalar("SELECT t.`Name` FROM `NoteTag` t JOIN `NoteTagLink` l ON l.`TagID`=t.`ID` JOIN `WorkspaceNote` n ON n.`ID`=l.`NoteID` WHERE t.`SpaceID`=? AND n.`SpaceID`=? AND n.`ID`=? ORDER BY t.`Name`").bind(space_id).bind(space_id).bind(id).fetch_all(self.db.pool()).await.map_err(db_error)?)
    }
    async fn create_tag(&self, space_id: i32, name: &str, color: Option<&str>, now: &str) -> Result<(Tag, bool), ApiError> {
        let name = metadata::tag_name(name)?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST, "標籤名稱必填"))?; let color = metadata::tag_color(color)?;
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let existing: Option<Tag> = sqlx::query_as("SELECT t.`ID` id,t.`Name` name,t.`Color` color,COUNT(l.`NoteID`) note_count FROM `NoteTag` t LEFT JOIN `NoteTagLink` l ON l.`TagID`=t.`ID` WHERE t.`SpaceID`=? AND t.`Name`=? GROUP BY t.`ID`,t.`Name`,t.`Color`").bind(space_id).bind(&name).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if let Some(tag) = existing { return Ok((tag, false)); }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `NoteTag` WHERE `SpaceID`=?").bind(space_id).fetch_one(&mut *tx).await.map_err(db_error)?;
        if count >= 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS, "這個空間最多 200 個標籤，請先刪除用不到的").into()); }
        let id = sqlx::query("INSERT INTO `NoteTag` (`SpaceID`,`Name`,`Color`,`CreateAt`) VALUES (?,?,?,?)").bind(space_id).bind(&name).bind(&color).bind(now.replace('T', " ")).execute(&mut *tx).await.map_err(db_error)?.last_insert_id() as i32;
        tx.commit().await.map_err(db_error)?; Ok((Tag { id, name, color, note_count: 0 }, true))
    }
    async fn update_tag(&self, space_id: i32, id: i32, name: &str, color: Option<&str>) -> Result<Tag, ApiError> {
        let name = metadata::tag_name(name)?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST, "標籤名稱必填"))?; let color = metadata::tag_color(color)?;
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let found: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `NoteTag` WHERE `SpaceID`=? AND `ID`=?").bind(space_id).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if found.is_none() { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此標籤").into()); }
        let clash: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `NoteTag` WHERE `SpaceID`=? AND `Name`=? AND `ID`<>?").bind(space_id).bind(&name).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if clash.is_some() { return Err(HttpError::new(StatusCode::CONFLICT, "已經有同名的標籤").into()); }
        sqlx::query("UPDATE `NoteTag` SET `Name`=?,`Color`=? WHERE `SpaceID`=? AND `ID`=?").bind(&name).bind(&color).bind(space_id).bind(id).execute(&mut *tx).await.map_err(db_error)?;
        let note_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `NoteTagLink` WHERE `TagID`=?").bind(id).fetch_one(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?; Ok(Tag { id, name, color, note_count })
    }
    async fn delete_tag(&self, space_id: i32, id: i32) -> Result<(), ApiError> {
        let affected = sqlx::query("DELETE FROM `NoteTag` WHERE `SpaceID`=? AND `ID`=?").bind(space_id).bind(id).execute(self.db.pool()).await.map_err(db_error)?.rows_affected();
        if affected == 0 { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此標籤").into()); } Ok(())
    }
    async fn set_tags(&self, space_id: i32, id: i32, names: &[String], now: &str) -> Result<(), ApiError> {
        let names = metadata::normalize_tags(names)?; let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID`=? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let found: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `WorkspaceNote` WHERE `SpaceID`=? AND `ID`=? FOR UPDATE").bind(space_id).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if found.is_none() { return Err(missing()); }
        let mut count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `NoteTag` WHERE `SpaceID`=?").bind(space_id).fetch_one(&mut *tx).await.map_err(db_error)?;
        let mut ids = Vec::new();
        for name in names {
            let existing: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `NoteTag` WHERE `SpaceID`=? AND `Name`=?").bind(space_id).bind(&name).fetch_optional(&mut *tx).await.map_err(db_error)?;
            let tag_id = if let Some(tag_id) = existing { tag_id } else {
                if count >= 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS, "這個空間最多 200 個標籤，請先刪除用不到的").into()); }
                count += 1; sqlx::query("INSERT INTO `NoteTag` (`SpaceID`,`Name`,`CreateAt`) VALUES (?,?,?)").bind(space_id).bind(name).bind(now.replace('T', " ")).execute(&mut *tx).await.map_err(db_error)?.last_insert_id() as i32
            }; ids.push(tag_id);
        }
        sqlx::query("DELETE FROM `NoteTagLink` WHERE `NoteID`=?").bind(id).execute(&mut *tx).await.map_err(db_error)?;
        for tag in ids { sqlx::query("INSERT INTO `NoteTagLink` (`NoteID`,`TagID`) VALUES (?,?)").bind(id).bind(tag).execute(&mut *tx).await.map_err(db_error)?; }
        tx.commit().await.map_err(db_error)?; Ok(())
    }
    async fn folder_counts(&self, space_id: i32) -> Result<std::collections::HashMap<i32, i64>, ApiError> {
        let rows: Vec<(i32, i64)> = sqlx::query_as("SELECT `FolderID`, COUNT(*) FROM `WorkspaceNote` WHERE `SpaceID` = ? AND `FolderID` IS NOT NULL GROUP BY `FolderID`").bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?;
        Ok(rows.into_iter().collect())
    }
    async fn folders(&self, space_id: i32) -> Result<Vec<Folder>, ApiError> {
        Ok(sqlx::query_as("SELECT `ID` id, `ParentID` parent_id, `Name` name FROM `NoteFolder` WHERE `SpaceID` = ? ORDER BY `ID`").bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?)
    }
    async fn create_folder(&self, space_id: i32, name: &str, parent: Option<i32>, now: &str) -> Result<Folder, ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID` = ? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let all: Vec<Folder> = sqlx::query_as("SELECT `ID` id, `ParentID` parent_id, `Name` name FROM `NoteFolder` WHERE `SpaceID` = ?").bind(space_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        let name = folders::validate_create(&all, name, parent)?;
        let id = sqlx::query("INSERT INTO `NoteFolder` (`SpaceID`,`ParentID`,`Name`,`CreateAt`) VALUES (?,?,?,?)").bind(space_id).bind(parent).bind(&name).bind(now.replace('T', " ")).execute(&mut *tx).await.map_err(db_error)?.last_insert_id() as i32;
        tx.commit().await.map_err(db_error)?; Ok(Folder { id, parent_id: parent, name })
    }
    async fn update_folder(&self, space_id: i32, id: i32, name: &str, parent: Option<i32>) -> Result<Folder, ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID` = ? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let all: Vec<Folder> = sqlx::query_as("SELECT `ID` id, `ParentID` parent_id, `Name` name FROM `NoteFolder` WHERE `SpaceID` = ?").bind(space_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        let name = folders::validate_move(&all, id, name, parent)?;
        sqlx::query("UPDATE `NoteFolder` SET `Name` = ?, `ParentID` = ? WHERE `ID` = ? AND `SpaceID` = ?").bind(&name).bind(parent).bind(id).bind(space_id).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?; Ok(Folder { id, parent_id: parent, name })
    }
    async fn delete_folder(&self, space_id: i32, id: i32) -> Result<(), ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID` = ? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let all: Vec<Folder> = sqlx::query_as("SELECT `ID` id, `ParentID` parent_id, `Name` name FROM `NoteFolder` WHERE `SpaceID` = ?").bind(space_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        let parent = folders::validate_delete(&all, id)?;
        sqlx::query("UPDATE `NoteFolder` SET `ParentID` = ? WHERE `SpaceID` = ? AND `ParentID` = ?").bind(parent).bind(space_id).bind(id).execute(&mut *tx).await.map_err(db_error)?;
        sqlx::query("UPDATE `WorkspaceNote` SET `FolderID` = ? WHERE `SpaceID` = ? AND `FolderID` = ?").bind(parent).bind(space_id).bind(id).execute(&mut *tx).await.map_err(db_error)?;
        sqlx::query("DELETE FROM `NoteFolder` WHERE `SpaceID` = ? AND `ID` = ?").bind(space_id).bind(id).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?; Ok(())
    }
    async fn set_folder(&self, space_id: i32, id: i32, folder: Option<i32>) -> Result<(), ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID` = ? FOR UPDATE").bind(space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let note: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `WorkspaceNote` WHERE `SpaceID` = ? AND `ID` = ? FOR UPDATE").bind(space_id).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        if note.is_none() { return Err(missing()); }
        if let Some(folder) = folder {
            let found: Option<i32> = sqlx::query_scalar("SELECT `ID` FROM `NoteFolder` WHERE `SpaceID` = ? AND `ID` = ?").bind(space_id).bind(folder).fetch_optional(&mut *tx).await.map_err(db_error)?;
            if found.is_none() { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此資料夾").into()); }
        }
        sqlx::query("UPDATE `WorkspaceNote` SET `FolderID` = ? WHERE `SpaceID` = ? AND `ID` = ?").bind(folder).bind(space_id).bind(id).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?; Ok(())
    }
    async fn get(&self, space_id: i32, id: i32) -> Result<Option<Note>, ApiError> {
        Ok(sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? AND `ID` = ?")).bind(space_id).bind(id).fetch_optional(self.db.pool()).await.map_err(db_error)?.map(Into::into))
    }
    async fn by_source(&self, space_id: i32, source: &str) -> Result<Option<Note>, ApiError> {
        Ok(sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? AND `SourceKey` = ?")).bind(space_id).bind(source).fetch_optional(self.db.pool()).await.map_err(db_error)?.map(Into::into))
    }
    async fn list(&self, space_id: i32) -> Result<Vec<Note>, ApiError> {
        Ok(sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? ORDER BY `UpdateAt` DESC, `ID` DESC LIMIT 500")).bind(space_id).fetch_all(self.db.pool()).await.map_err(db_error)?.into_iter().map(Into::into).collect())
    }
    async fn revisions(&self, space_id: i32, id: i32) -> Result<Vec<Revision>, ApiError> {
        if self.get(space_id, id).await?.is_none() { return Err(missing()); }
        Ok(sqlx::query_as::<_, RevisionRow>(&format!("{REV_SELECT} WHERE `SpaceID` = ? AND `NoteID` = ? ORDER BY `Revision` DESC")).bind(space_id).bind(id).fetch_all(self.db.pool()).await.map_err(db_error)?.into_iter().map(Into::into).collect())
    }
    async fn create(&self, mut note: Note, revision: Option<Revision>) -> Result<(Note, bool), ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        // 同一空間的建立先鎖定空間列，讓數量限制與重送判斷在並行時仍然有效。
        sqlx::query("SELECT `ID` FROM `Space` WHERE `ID` = ? FOR UPDATE").bind(note.space_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        let existing = if let Some(key) = &note.source_key {
            sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? AND `SourceKey` = ? LIMIT 1")).bind(note.space_id).bind(key).fetch_optional(&mut *tx).await.map_err(db_error)?
        } else {
            sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? AND `SourceKey` IS NULL AND `ContentHash` = ? LIMIT 1")).bind(note.space_id).bind(&note.content_hash).fetch_optional(&mut *tx).await.map_err(db_error)?
        };
        if let Some(existing) = existing {
            let existing: Note = existing.into();
            if revision.is_some() && note.source_key.is_some() && existing.content_hash != note.content_hash {
                return Err(HttpError::new(StatusCode::CONFLICT, format!("sourceKey 已存在（筆記 {}），請改用更新並帶上版本", existing.id)).into());
            }
            return Ok((existing, false));
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `WorkspaceNote` WHERE `SpaceID` = ?").bind(note.space_id).fetch_one(&mut *tx).await.map_err(db_error)?;
        if count >= 2000 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS, "這個空間已有 2000 篇筆記，請先刪除一些").into()); }
        let p = note.pending.as_ref();
        let id = sqlx::query("INSERT INTO `WorkspaceNote` (`SpaceID`,`UserID`,`Title`,`Content`,`SourceKey`,`FolderID`,`ContentHash`,`CreateAt`,`UpdateAt`,`Version`,`Revision`,`PendingTitle`,`PendingContent`,`PendingSource`,`PendingBaseRevision`,`PendingSequence`,`PendingUpdateAt`) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(note.space_id).bind(note.user_id).bind(&note.title).bind(&note.content).bind(&note.source_key).bind(note.folder_id).bind(&note.content_hash).bind(note.create_at.replace('T', " ")).bind(note.update_at.replace('T', " ")).bind(&note.version).bind(note.revision)
            .bind(p.map(|p| &p.title)).bind(p.map(|p| &p.content)).bind(p.map(|p| &p.source)).bind(p.map(|p| p.base_revision)).bind(p.map_or(0, |p| p.sequence)).bind(p.map(|p| p.update_at.replace('T', " ")))
            .execute(&mut *tx).await.map_err(db_error)?.last_insert_id() as i32;
        note.id = id;
        if let Some(r) = revision { add_revision(&mut tx, &note, &r).await?; }
        tx.commit().await.map_err(db_error)?; Ok((note, true))
    }
    async fn change(&self, space_id: i32, id: i32, change: Change) -> Result<Changed, ApiError> {
        let mut tx = self.db.pool().begin().await.map_err(db_error)?;
        let mut note: Note = sqlx::query_as::<_, NoteRow>(&format!("{SELECT} WHERE `SpaceID` = ? AND `ID` = ? FOR UPDATE")).bind(space_id).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or_else(missing)?.into();
        let mut snapshot = None; let mut staged = None; let mut removed = false;
        match change {
            Change::Update { title, content, version, new_version, now } => snapshot = note.update(&title, &content, &version, new_version, now)?,
            Change::Stage { title, content, source, base_revision, now } => staged = Some(note.stage(&title, &content, &source, base_revision, now)?),
            Change::EditPending { title, content, sequence, now } => note.edit_pending(&title, &content, sequence, now)?,
            Change::Apply { version, new_version, now } => snapshot = Some(note.apply(&version, new_version, now)?),
            Change::Discard { automatic } => removed = note.discard(automatic)?,
            Change::Delete { version } => { if version.is_some_and(|v| v != note.version) { return Err(HttpError::new(StatusCode::CONFLICT, "這篇筆記已被修改過，請重新整理後再刪除").into()); } removed = true; },
            Change::Restore { revision, version, new_version, now } => {
                let target: Revision = sqlx::query_as::<_, RevisionRow>(&format!("{REV_SELECT} WHERE `SpaceID` = ? AND `NoteID` = ? AND `Revision` = ?")).bind(space_id).bind(id).bind(revision).fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or_else(no_revision)?.into();
                snapshot = note.restore(&target, &version, new_version, now)?;
            }
        }
        if removed {
            sqlx::query("DELETE FROM `WorkspaceNote` WHERE `ID` = ? AND `SpaceID` = ?").bind(id).bind(space_id).execute(&mut *tx).await.map_err(db_error)?;
        } else {
            let p = note.pending.as_ref();
            sqlx::query("UPDATE `WorkspaceNote` SET `Title`=?,`Content`=?,`ContentHash`=?,`UpdateAt`=?,`Version`=?,`Revision`=?,`PendingTitle`=?,`PendingContent`=?,`PendingSource`=?,`PendingBaseRevision`=?,`PendingSequence`=?,`PendingUpdateAt`=? WHERE `ID`=? AND `SpaceID`=?")
                .bind(&note.title).bind(&note.content).bind(&note.content_hash).bind(note.update_at.replace('T', " ")).bind(&note.version).bind(note.revision)
                .bind(p.map(|p| &p.title)).bind(p.map(|p| &p.content)).bind(p.map(|p| &p.source)).bind(p.map(|p| p.base_revision)).bind(p.map_or(0, |p| p.sequence)).bind(p.map(|p| p.update_at.replace('T', " "))).bind(id).bind(space_id).execute(&mut *tx).await.map_err(db_error)?;
            if let Some(r) = snapshot { add_revision(&mut tx, &note, &r).await?; }
        }
        tx.commit().await.map_err(db_error)?;
        Ok(Changed { note, removed, staged })
    }
}

/// 給服務與 API 測試使用的記憶體資料庫。
#[derive(Default)]
pub struct InMemoryNoteRepository { rows: std::sync::Mutex<Vec<(Note, Vec<Revision>)>>, next: std::sync::atomic::AtomicI32, folders: std::sync::Mutex<Vec<(i32, Folder)>>, next_folder: std::sync::atomic::AtomicI32, metadata: std::sync::Mutex<MemoryMetadata>, next_tag: std::sync::atomic::AtomicI32, drafts: std::sync::Mutex<Vec<Draft>>, next_draft: std::sync::atomic::AtomicI32 }
#[derive(Default)]
struct MemoryMetadata { tags: Vec<(i32, Tag)>, tag_links: std::collections::HashSet<(i32, i32)>, relations: std::collections::HashSet<(i32, i32)>, links: std::collections::HashSet<(i32, i32)> }
#[async_trait]
impl NoteRepository for InMemoryNoteRepository {
    async fn create_draft(&self, mut draft: Draft) -> Result<(Draft, bool), ApiError> {
        let rows = self.rows.lock().unwrap(); if draft.note_id.is_some() && !rows.iter().any(|(n,_)| n.space_id == draft.space_id && Some(n.id) == draft.note_id) { return Err(missing()); }
        let mut drafts = self.drafts.lock().unwrap();
        if let Some(existing) = drafts.iter().find(|d| d.space_id == draft.space_id && d.user_id == draft.user_id && d.content_hash == draft.content_hash && d.status == "Pending") { return Ok((existing.clone(), false)); }
        if drafts.iter().filter(|d| d.space_id == draft.space_id && d.user_id == draft.user_id && d.status == "Pending").count() >= 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS,"暫存區已有 200 筆待審，請先審查或拒絕一些再送").into()); }
        draft.id = self.next_draft.fetch_add(1,std::sync::atomic::Ordering::SeqCst)+1; drafts.push(draft.clone()); Ok((draft, true))
    }
    async fn list_drafts(&self, space_id: i32, user_id: i32, note_id: Option<i32>, status: &str) -> Result<Vec<Draft>, ApiError> {
        let mut out: Vec<_> = self.drafts.lock().unwrap().iter().filter(|d| d.space_id == space_id && d.user_id == user_id && note_id.is_none_or(|id| d.note_id == Some(id)) && d.status == status).cloned().collect(); out.sort_by(|a,b| b.create_at.cmp(&a.create_at).then(b.id.cmp(&a.id))); out.truncate(200); Ok(out)
    }
    async fn tags(&self, space_id: i32) -> Result<Vec<Tag>, ApiError> {
        let meta = self.metadata.lock().unwrap(); let mut out: Vec<_> = meta.tags.iter().filter(|(s, _)| *s == space_id).map(|(_, t)| { let mut t = t.clone(); t.note_count = meta.tag_links.iter().filter(|(_, tag)| *tag == t.id).count() as i64; t }).collect(); out.sort_by_key(|t| t.name.to_lowercase()); Ok(out)
    }
    async fn note_tags(&self, space_id: i32, id: i32) -> Result<Vec<String>, ApiError> {
        let meta = self.metadata.lock().unwrap(); let mut out: Vec<_> = meta.tags.iter().filter(|(s,t)| *s == space_id && meta.tag_links.contains(&(id,t.id))).map(|(_,t)| t.name.clone()).collect(); out.sort_by_key(|v| v.to_lowercase()); Ok(out)
    }
    async fn create_tag(&self, space_id: i32, name: &str, color: Option<&str>, _: &str) -> Result<(Tag, bool), ApiError> {
        let name = metadata::tag_name(name)?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST,"標籤名稱必填"))?; let color = metadata::tag_color(color)?; let mut meta = self.metadata.lock().unwrap();
        if let Some((_, t)) = meta.tags.iter().find(|(s,t)| *s == space_id && t.name.to_lowercase() == name.to_lowercase()) { let mut t = t.clone(); t.note_count = meta.tag_links.iter().filter(|(_, id)| *id == t.id).count() as i64; return Ok((t,false)); }
        if meta.tags.iter().filter(|(s,_)| *s == space_id).count() >= 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS,"這個空間最多 200 個標籤，請先刪除用不到的").into()); }
        let tag = Tag { id:self.next_tag.fetch_add(1,std::sync::atomic::Ordering::SeqCst)+1, name, color, note_count:0 }; meta.tags.push((space_id,tag.clone())); Ok((tag,true))
    }
    async fn update_tag(&self, space_id: i32, id: i32, name: &str, color: Option<&str>) -> Result<Tag, ApiError> {
        let name = metadata::tag_name(name)?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST,"標籤名稱必填"))?; let color = metadata::tag_color(color)?; let mut meta = self.metadata.lock().unwrap();
        let index = meta.tags.iter().position(|(s,t)| *s == space_id && t.id == id).ok_or_else(|| HttpError::new(StatusCode::NOT_FOUND,"查無此標籤"))?;
        if meta.tags.iter().any(|(s,t)| *s == space_id && t.id != id && t.name.to_lowercase() == name.to_lowercase()) { return Err(HttpError::new(StatusCode::CONFLICT,"已經有同名的標籤").into()); }
        let count = meta.tag_links.iter().filter(|(_,t)| *t == id).count() as i64; let tag = &mut meta.tags[index].1; tag.name = name; tag.color = color; tag.note_count = count; Ok(tag.clone())
    }
    async fn delete_tag(&self, space_id: i32, id: i32) -> Result<(), ApiError> {
        let mut meta = self.metadata.lock().unwrap(); let before = meta.tags.len(); meta.tags.retain(|(s,t)| !(*s == space_id && t.id == id));
        if meta.tags.len() == before { return Err(HttpError::new(StatusCode::NOT_FOUND,"查無此標籤").into()); }
        meta.tag_links.retain(|(_,tag)| *tag != id); Ok(())
    }
    async fn set_tags(&self, space_id: i32, id: i32, names: &[String], _: &str) -> Result<(), ApiError> {
        let names = metadata::normalize_tags(names)?; let rows = self.rows.lock().unwrap(); if !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == id) { return Err(missing()); }
        let mut meta = self.metadata.lock().unwrap();
        let additional = names.iter().filter(|name| !meta.tags.iter().any(|(s,t)| *s == space_id && t.name.to_lowercase() == name.to_lowercase())).count();
        if meta.tags.iter().filter(|(s,_)| *s == space_id).count() + additional > 200 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS,"這個空間最多 200 個標籤，請先刪除用不到的").into()); }
        let mut ids = Vec::new(); for name in names {
            let tag = if let Some((_,t)) = meta.tags.iter().find(|(s,t)| *s == space_id && t.name.to_lowercase() == name.to_lowercase()) { t.id } else { let tag = Tag { id:self.next_tag.fetch_add(1,std::sync::atomic::Ordering::SeqCst)+1, name, color:None, note_count:0 }; let id = tag.id; meta.tags.push((space_id,tag)); id }; ids.push(tag);
        }
        meta.tag_links.retain(|(note,_)| *note != id); for tag in ids { meta.tag_links.insert((id,tag)); } Ok(())
    }
    async fn get_draft(&self, space_id:i32,user_id:i32,id:i32)->Result<Option<Draft>,ApiError> { Ok(self.drafts.lock().unwrap().iter().find(|d|d.space_id==space_id&&d.user_id==user_id&&d.id==id).cloned()) }
    async fn draft_by_source(&self,space_id:i32,user_id:i32,source_ref:&str)->Result<Option<Draft>,ApiError> { Ok(self.drafts.lock().unwrap().iter().rev().find(|d|d.space_id==space_id&&d.user_id==user_id&&d.source!="web"&&d.source_ref.as_deref()==Some(source_ref)).cloned()) }
    async fn save_draft(&self,d:&Draft,expected:&str,delete:bool)->Result<bool,ApiError> { let mut rows=self.drafts.lock().unwrap();let Some(i)=rows.iter().position(|x|x.id==d.id&&x.space_id==d.space_id&&x.user_id==d.user_id&&x.version==expected) else{return Ok(false)};if delete {rows.remove(i);} else {rows[i]=d.clone();}Ok(true) }
    async fn related(&self, space_id: i32, id: i32) -> Result<Vec<Related>, ApiError> {
        let rows = self.rows.lock().unwrap(); if !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == id) { return Err(missing()); }
        let meta = self.metadata.lock().unwrap(); let mut out: Vec<_> = rows.iter().filter(|(n,_)| n.space_id == space_id && meta.relations.contains(&(n.id.min(id), n.id.max(id)))).map(|(n,_)| Related { id:n.id,title:n.title.clone(),revision:n.revision }).collect(); out.sort_by_key(|n| n.title.to_lowercase()); Ok(out)
    }
    async fn set_related(&self, space_id: i32, id: i32, other: i32, add: bool, _: &str) -> Result<(), ApiError> {
        if add && id == other { return Err(HttpError::new(StatusCode::BAD_REQUEST,"不能關聯自己").into()); }
        let rows = self.rows.lock().unwrap(); if !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == id) || (add && !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == other)) { return Err(missing()); }
        let mut meta = self.metadata.lock().unwrap(); let pair = (id.min(other),id.max(other));
        if add && !meta.relations.contains(&pair) { for candidate in [id,other] { if meta.relations.iter().filter(|(a,b)| *a == candidate || *b == candidate).count() >= 50 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS,"一篇筆記最多關聯 50 篇").into()); } } meta.relations.insert(pair); } else if !add { meta.relations.remove(&pair); } Ok(())
    }
    async fn sync_links(&self, space_id: i32, id: i32, content: &str, _: &str) -> Result<(), ApiError> {
        let rows = self.rows.lock().unwrap(); if !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == id && n.revision > 0 && n.content == content) { return Ok(()); }
        let mut targets = std::collections::HashSet::new(); for reference in links::parse(content) {
            let target = match reference { Reference::Id(target) => rows.iter().filter(|(n,_)| n.space_id == space_id && n.revision > 0 && n.id == target).map(|(n,_)| n.id).min(), Reference::Title(title) => rows.iter().filter(|(n,_)| n.space_id == space_id && n.revision > 0 && n.title.to_lowercase() == title.to_lowercase()).map(|(n,_)| n.id).min() };
            if let Some(target) = target.filter(|target| *target != id) { targets.insert(target); }
        }
        let mut meta = self.metadata.lock().unwrap(); meta.links.retain(|(source,_)| *source != id); for target in targets { meta.links.insert((id,target)); } Ok(())
    }
    async fn links(&self, space_id: i32, id: i32) -> Result<(Vec<Related>, Vec<Related>), ApiError> {
        let rows = self.rows.lock().unwrap(); if !rows.iter().any(|(n,_)| n.space_id == space_id && n.id == id) { return Err(missing()); }
        let meta = self.metadata.lock().unwrap(); let collect = |outward: bool| { let mut out: Vec<_> = rows.iter().filter(|(n,_)| n.space_id == space_id && if outward { meta.links.contains(&(id,n.id)) } else { meta.links.contains(&(n.id,id)) }).map(|(n,_)| Related { id:n.id,title:n.title.clone(),revision:n.revision }).collect(); out.sort_by_key(|n| n.title.to_lowercase()); out }; Ok((collect(true),collect(false)))
    }
    async fn folder_counts(&self, space_id: i32) -> Result<std::collections::HashMap<i32, i64>, ApiError> {
        let mut counts = std::collections::HashMap::new(); for (note, _) in self.rows.lock().unwrap().iter().filter(|(n, _)| n.space_id == space_id) { if let Some(id) = note.folder_id { *counts.entry(id).or_insert(0) += 1; } } Ok(counts)
    }
    async fn folders(&self, space_id: i32) -> Result<Vec<Folder>, ApiError> { Ok(self.folders.lock().unwrap().iter().filter(|(s, _)| *s == space_id).map(|(_, f)| f.clone()).collect()) }
    async fn create_folder(&self, space_id: i32, name: &str, parent: Option<i32>, _: &str) -> Result<Folder, ApiError> {
        let mut all = self.folders.lock().unwrap();
        let local: Vec<_> = all.iter().filter(|(s, _)| *s == space_id).map(|(_, f)| f.clone()).collect();
        let name = folders::validate_create(&local, name, parent)?;
        let folder = Folder { id: self.next_folder.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1, parent_id: parent, name };
        all.push((space_id, folder.clone())); Ok(folder)
    }
    async fn update_folder(&self, space_id: i32, id: i32, name: &str, parent: Option<i32>) -> Result<Folder, ApiError> {
        let mut all = self.folders.lock().unwrap(); let local: Vec<_> = all.iter().filter(|(s, _)| *s == space_id).map(|(_, f)| f.clone()).collect();
        let name = folders::validate_move(&local, id, name, parent)?;
        let folder = &mut all.iter_mut().find(|(s, f)| *s == space_id && f.id == id).unwrap().1; folder.name = name; folder.parent_id = parent; Ok(folder.clone())
    }
    async fn delete_folder(&self, space_id: i32, id: i32) -> Result<(), ApiError> {
        let mut all = self.folders.lock().unwrap(); let local: Vec<_> = all.iter().filter(|(s, _)| *s == space_id).map(|(_, f)| f.clone()).collect();
        let parent = folders::validate_delete(&local, id)?;
        for (_, folder) in all.iter_mut().filter(|(s, _)| *s == space_id) { if folder.parent_id == Some(id) { folder.parent_id = parent; } }
        all.retain(|(s, f)| !(*s == space_id && f.id == id));
        for (note, _) in self.rows.lock().unwrap().iter_mut().filter(|(n, _)| n.space_id == space_id && n.folder_id == Some(id)) { note.folder_id = parent; } Ok(())
    }
    async fn set_folder(&self, space_id: i32, id: i32, folder: Option<i32>) -> Result<(), ApiError> {
        let all = self.folders.lock().unwrap();
        let mut rows = self.rows.lock().unwrap(); let note = rows.iter_mut().find(|(n, _)| n.space_id == space_id && n.id == id).ok_or_else(missing)?;
        if folder.is_some_and(|id| !all.iter().any(|(s, f)| *s == space_id && f.id == id)) { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此資料夾").into()); }
        note.0.folder_id = folder; Ok(())
    }
    async fn get(&self, space_id: i32, id: i32) -> Result<Option<Note>, ApiError> { Ok(self.rows.lock().unwrap().iter().find(|(n, _)| n.id == id && n.space_id == space_id).map(|(n, _)| n.clone())) }
    async fn by_source(&self, space_id: i32, source: &str) -> Result<Option<Note>, ApiError> { Ok(self.rows.lock().unwrap().iter().find(|(n, _)| n.space_id == space_id && n.source_key.as_deref() == Some(source)).map(|(n, _)| n.clone())) }
    async fn list(&self, space_id: i32) -> Result<Vec<Note>, ApiError> {
        let mut notes: Vec<_> = self.rows.lock().unwrap().iter().filter(|(n, _)| n.space_id == space_id).map(|(n, _)| n.clone()).collect();
        notes.sort_by(|a, b| b.update_at.cmp(&a.update_at).then(b.id.cmp(&a.id))); notes.truncate(500); Ok(notes)
    }
    async fn revisions(&self, space_id: i32, id: i32) -> Result<Vec<Revision>, ApiError> {
        let rows = self.rows.lock().unwrap(); let (_, revisions) = rows.iter().find(|(n, _)| n.space_id == space_id && n.id == id).ok_or_else(missing)?;
        Ok(revisions.iter().rev().cloned().collect())
    }
    async fn create(&self, mut note: Note, revision: Option<Revision>) -> Result<(Note, bool), ApiError> {
        let mut rows = self.rows.lock().unwrap();
        let existing = rows.iter().find(|(n, _)| n.space_id == note.space_id && match &note.source_key {
            Some(key) => n.source_key.as_ref() == Some(key),
            None => n.source_key.is_none() && n.content_hash == note.content_hash,
        });
        if let Some((existing, _)) = existing {
            if revision.is_some() && note.source_key.is_some() && existing.content_hash != note.content_hash {
                return Err(HttpError::new(StatusCode::CONFLICT, format!("sourceKey 已存在（筆記 {}），請改用更新並帶上版本", existing.id)).into());
            }
            return Ok((existing.clone(), false));
        }
        if rows.iter().filter(|(n, _)| n.space_id == note.space_id).count() >= 2000 { return Err(HttpError::new(StatusCode::TOO_MANY_REQUESTS, "這個空間已有 2000 篇筆記，請先刪除一些").into()); }
        note.id = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        rows.push((note.clone(), revision.into_iter().collect())); Ok((note, true))
    }
    async fn change(&self, space_id: i32, id: i32, change: Change) -> Result<Changed, ApiError> {
        let mut rows = self.rows.lock().unwrap();
        let index = rows.iter().position(|(n, _)| n.space_id == space_id && n.id == id).ok_or_else(missing)?;
        let (note, revisions) = &mut rows[index];
        let mut snapshot = None; let mut staged = None; let mut removed = false;
        match change {
            Change::Update { title, content, version, new_version, now } => snapshot = note.update(&title, &content, &version, new_version, now)?,
            Change::Stage { title, content, source, base_revision, now } => staged = Some(note.stage(&title, &content, &source, base_revision, now)?),
            Change::EditPending { title, content, sequence, now } => note.edit_pending(&title, &content, sequence, now)?,
            Change::Apply { version, new_version, now } => snapshot = Some(note.apply(&version, new_version, now)?),
            Change::Restore { revision, version, new_version, now } => {
                let target = revisions.iter().find(|r| r.revision == revision).ok_or_else(no_revision)?;
                snapshot = note.restore(target, &version, new_version, now)?;
            }
            Change::Discard { automatic } => removed = note.discard(automatic)?,
            Change::Delete { version } => { if version.is_some_and(|v| v != note.version) { return Err(HttpError::new(StatusCode::CONFLICT, "這篇筆記已被修改過，請重新整理後再刪除").into()); } removed = true; }
        }
        if let Some(r) = snapshot { revisions.push(r); if revisions.len() > MAX_REVISIONS { revisions.remove(0); } }
        let note = note.clone();
        if removed { rows.remove(index); for draft in self.drafts.lock().unwrap().iter_mut().filter(|d| d.note_id == Some(id)) { draft.note_id = None; } let mut meta = self.metadata.lock().unwrap(); meta.tag_links.retain(|(n,_)| *n != id); meta.relations.retain(|(a,b)| *a != id && *b != id); meta.links.retain(|(a,b)| *a != id && *b != id); }
        Ok(Changed { note, removed, staged })
    }
}
