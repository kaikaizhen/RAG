//! 筆記服務：驗證權限與輸入，交由資料庫交易保護版本。
use std::sync::Arc;
use lib_app::lib_http::{ApiError, HttpError, StatusCode};
use crate::{db::{note::{Change, NoteRepository}, qa::QaTypeRepository}, notes::{Note, Pending, Revision, StageOutcome, content_hash, normalize_key, normalize_title}, space::{SpaceContext, roles::permissions::{KNOWLEDGE_READ, KNOWLEDGE_WRITE}}};

pub struct NoteService { pub notes: Arc<dyn NoteRepository>, pub qa: Arc<dyn QaTypeRepository>, pub clock: Arc<dyn Fn() -> i64 + Send + Sync> }
pub fn require(space: &SpaceContext, permission: &str) -> Result<(), ApiError> {
    if space.has_permission(permission) { Ok(()) } else { Err(HttpError::new(StatusCode::FORBIDDEN, "Forbidden").into()) }
}
fn missing() -> ApiError { HttpError::new(StatusCode::NOT_FOUND, "查無此筆記").into() }
fn now(clock: &dyn Fn() -> i64) -> String {
    chrono::DateTime::from_timestamp(clock(), 0).unwrap_or_default().format("%Y-%m-%dT%H:%M:%S").to_string()
}
fn new_version() -> Result<String, ApiError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ApiError::Internal("無法產生版本識別".into()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn validate_content(title: &str, content: &str) -> Result<String, ApiError> {
    let title = normalize_title(title)?;
    if title.encode_utf16().count() > 200 || content.encode_utf16().count() > 200_000 {
        return Err(HttpError::new(StatusCode::BAD_REQUEST, "筆記標題或內容過長").into());
    }
    Ok(title)
}
impl NoteService {
    pub async fn create_draft(&self, space: &SpaceContext, note_id: i32, question: &str, answer: &str, item: Option<i32>, source: &str) -> Result<(crate::notes::draft::Draft, bool), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let note = self.get(space, note_id).await?;
        let question = question.trim(); let answer = answer.trim();
        if question.is_empty() || answer.is_empty() { return Err(HttpError::new(StatusCode::BAD_REQUEST, "問題與答案都必填").into()); }
        if question.encode_utf16().count() > 500 || answer.encode_utf16().count() > 20_000 { return Err(HttpError::new(StatusCode::BAD_REQUEST, "問題或答案過長").into()); }
        if let Some(item) = item { if !self.qa.item_in_space(space.space_id, item).await? { return Err(HttpError::new(StatusCode::BAD_REQUEST, "查無此問題種類細項").into()); } }
        let draft = crate::notes::draft::Draft { id: 0, space_id: space.space_id, user_id: space.user_id, question: question.into(), answer: answer.into(), qa_item_type_id: item, source: source.into(), source_ref: Some(note.source_key.unwrap_or_else(|| format!("note:{}", note.id))), status: "Pending".into(), accepted_question_id: None, note_id: Some(note_id), version: new_version()?, create_at: self.timestamp(), reviewed_at: None, content_hash: content_hash(question, answer) };
        self.notes.create_draft(draft).await
    }
    pub async fn list_drafts(&self, space: &SpaceContext, note_id: i32, status: &str) -> Result<Vec<crate::notes::draft::Draft>, ApiError> {
        self.get(space, note_id).await?;
        if !matches!(status, "Pending" | "Accepting" | "Accepted" | "Rejected") { return Err(HttpError::new(StatusCode::BAD_REQUEST, "不支援的草稿狀態").into()); }
        self.notes.list_drafts(space.space_id, space.user_id, Some(note_id), status).await
    }
    pub async fn ensure_path(&self, space: &SpaceContext, path: Option<&str>) -> Result<Option<i32>, ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let mut parent = None;
        for part in path.unwrap_or_default().split('/').map(str::trim).filter(|p| !p.is_empty()) {
            let folders = self.notes.folders(space.space_id).await?;
            if let Some(folder) = folders.iter().find(|f| f.parent_id == parent && f.name.to_lowercase() == part.to_lowercase()) { parent = Some(folder.id); }
            else { parent = Some(self.notes.create_folder(space.space_id, part, parent, &self.timestamp()).await?.id); }
        }
        Ok(parent)
    }
    pub async fn list(&self, space: &SpaceContext) -> Result<Vec<Note>, ApiError> {
        require(space, KNOWLEDGE_READ)?; self.notes.list(space.space_id).await
    }
    pub async fn get(&self, space: &SpaceContext, id: i32) -> Result<Note, ApiError> {
        require(space, KNOWLEDGE_READ)?; self.notes.get(space.space_id, id).await?.ok_or_else(missing)
    }
    pub async fn by_source(&self, space: &SpaceContext, key: &str) -> Result<Note, ApiError> {
        require(space, KNOWLEDGE_READ)?;
        let key = normalize_key(Some(key))?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST, "sourceKey 必填"))?;
        self.notes.by_source(space.space_id, &key).await?.ok_or_else(missing)
    }
    pub async fn create(&self, space: &SpaceContext, title: &str, content: &str, source_key: Option<&str>) -> Result<(Note, bool), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let title = validate_content(title, content)?;
        let key = normalize_key(source_key)?;
        let time = now(&*self.clock);
        let note = Note { id: 0, space_id: space.space_id, user_id: space.user_id, content_hash: content_hash(&title, content), title: title.clone(), content: content.into(), source_key: key, folder_id: None, create_at: time.clone(), update_at: time.clone(), version: new_version()?, revision: 1, pending: None };
        let revision = Revision { revision: 1, title, content: content.into(), source: "web".into(), kind: "create".into(), create_at: time };
        let (note, created) = self.notes.create(note, Some(revision)).await?;
        if created { self.notes.sync_links(space.space_id, note.id, &note.content, &self.timestamp()).await?; }
        Ok((note, created))
    }
    pub async fn stage(&self, space: &SpaceContext, key: &str, title: &str, content: &str, source: &str, base_revision: Option<i32>) -> Result<(Note, bool, Option<StageOutcome>), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let key = normalize_key(Some(key))?.ok_or_else(|| HttpError::new(StatusCode::BAD_REQUEST, "sourceKey 必填"))?;
        let title = validate_content(title, content)?;
        let mut existing = self.notes.by_source(space.space_id, &key).await?;
        if existing.is_none() {
            if base_revision.is_some() { return Err(HttpError::new(StatusCode::CONFLICT, "這篇筆記已在網站上被刪除，不會重新建立；請重新讀取後再決定").into()); }
            let time = now(&*self.clock);
            let source: String = source.chars().scan(0, |n, c| { *n += c.len_utf16(); (*n <= 100).then_some(c) }).collect();
            let note = Note { id: 0, space_id: space.space_id, user_id: space.user_id, title: title.clone(), content: String::new(), source_key: Some(key), folder_id: None, content_hash: String::new(), create_at: time.clone(), update_at: time.clone(), version: new_version()?, revision: 0, pending: Some(Pending { title: title.clone(), content: content.into(), source: source.clone(), base_revision: 0, sequence: 1, update_at: time }) };
            let (note, created) = self.notes.create(note, None).await?;
            if created { return Ok((note, true, None)); }
            existing = Some(note);
        }
        let change = Change::Stage { title, content: content.into(), source: source.into(), base_revision, now: now(&*self.clock) };
        let changed = self.notes.change(space.space_id, existing.unwrap().id, change).await?;
        Ok((changed.note, false, changed.staged))
    }
    pub async fn change(&self, space: &SpaceContext, id: i32, change: Change) -> Result<Note, ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        let changed = self.notes.change(space.space_id, id, change).await?;
        if !changed.removed && changed.note.revision > 0 { self.notes.sync_links(space.space_id, id, &changed.note.content, &self.timestamp()).await?; }
        Ok(changed.note)
    }
    pub async fn revisions(&self, space: &SpaceContext, id: i32) -> Result<Vec<Revision>, ApiError> {
        require(space, KNOWLEDGE_READ)?; self.notes.revisions(space.space_id, id).await
    }
    pub fn timestamp(&self) -> String { now(&*self.clock) }
    pub fn version(&self) -> Result<String, ApiError> { new_version() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::note::InMemoryNoteRepository, space::roles::permissions};
    fn context(id: i32, writable: bool) -> SpaceContext {
        let mut permissions = std::collections::BTreeSet::new();
        permissions.insert(permissions::KNOWLEDGE_READ);
        if writable { permissions.insert(permissions::KNOWLEDGE_WRITE); }
        SpaceContext { user_id: 1, space_id: id, space_key: "key".into(), space_name: "空間".into(), role: "member".into(), permissions }
    }
    #[tokio::test]
    async fn create_is_idempotent_and_space_isolated() {
        let service = NoteService { notes: Arc::new(InMemoryNoteRepository::default()), qa: Arc::new(crate::db::qa::InMemoryQaTypeRepository::default()), clock: Arc::new(|| 1_700_000_000) };
        let a = context(1, true);
        let (first, created) = service.create(&a, "  標題 ", "a\r\n", Some(" key ")).await.unwrap();
        assert!(created); assert_eq!(first.title, "標題"); assert_eq!(first.content, "a\r\n");
        let (repeat, created) = service.create(&a, "標題", "a\r\n", Some("key")).await.unwrap();
        assert!(!created); assert_eq!(repeat.id, first.id);
        assert!(service.create(&a, "標題", "different", Some("key")).await.is_err());
        assert!(service.get(&context(2, true), first.id).await.is_err());
        assert!(service.create(&context(1, false), "x", "x", None).await.is_err());
    }
    #[tokio::test]
    async fn newly_staged_notes_require_user_promotion_and_stale_updates_are_refused() {
        let service = NoteService { notes: Arc::new(InMemoryNoteRepository::default()), qa: Arc::new(crate::db::qa::InMemoryQaTypeRepository::default()), clock: Arc::new(|| 1_700_000_000) };
        let ctx = context(1, true);
        let (n, created, _) = service.stage(&ctx, "src", "標題", "草稿", "hook", None).await.unwrap();
        assert!(created); assert_eq!(n.revision, 0); assert_eq!(n.content, "");
        let updated = service.change(&ctx, n.id, Change::Apply { version: n.version, new_version: "next".into(), now: service.timestamp() }).await.unwrap();
        assert_eq!(updated.revision, 1); assert_eq!(updated.content, "草稿");
        assert!(service.stage(&ctx, "src", "標題", "舊草稿", "hook", Some(0)).await.is_err());
        assert_eq!(service.revisions(&ctx, n.id).await.unwrap()[0].kind, "apply");
    }
}
