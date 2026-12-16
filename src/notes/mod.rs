//! 筆記正式版、暫存版與歷史版本的狀態規則。
use lib_app::lib_http::{HttpError, StatusCode};
use sha2::{Digest, Sha256};

pub const MAX_REVISIONS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub title: String,
    pub content: String,
    pub source: String,
    pub base_revision: i32,
    pub sequence: i32,
    pub update_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub revision: i32,
    pub title: String,
    pub content: String,
    pub source: String,
    pub kind: String,
    pub create_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: i32,
    pub space_id: i32,
    pub user_id: i32,
    pub title: String,
    pub content: String,
    pub source_key: Option<String>,
    pub folder_id: Option<i32>,
    pub content_hash: String,
    pub create_at: String,
    pub update_at: String,
    pub version: String,
    pub revision: i32,
    pub pending: Option<Pending>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageOutcome { Staged, Unchanged }

fn bad(message: &str) -> HttpError { HttpError::new(StatusCode::BAD_REQUEST, message) }
fn conflict(message: impl Into<String>) -> HttpError { HttpError::new(StatusCode::CONFLICT, message) }
pub fn normalize_title(title: &str) -> Result<String, HttpError> {
    let title = title.trim();
    if title.is_empty() { return Err(bad("標題必填")); }
    Ok(title.into())
}
pub fn normalize_key(key: Option<&str>) -> Result<Option<String>, HttpError> {
    let Some(key) = key.map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    if key.encode_utf16().count() > 200 || key.chars().any(char::is_control) { return Err(bad("sourceKey 最長 200 字，且不可含控制字元")); }
    Ok(Some(key.into()))
}
pub fn content_hash(title: &str, content: &str) -> String {
    let hash = Sha256::digest(format!("{title}\n{content}").as_bytes());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
fn truncate_utf16(value: &str, max: usize) -> String {
    let mut n = 0; value.chars().take_while(|c| { n += c.len_utf16(); n <= max }).collect()
}
impl Note {
    fn clear_pending(&mut self) { self.pending = None; }
    fn promote(&mut self, title: String, content: String, version: String, now: String, kind: &str, source: &str) -> Revision {
        self.content_hash = content_hash(&title, &content);
        self.title = title; self.content = content; self.version = version; self.update_at = now.clone(); self.revision += 1; self.clear_pending();
        Revision { revision: self.revision, title: self.title.clone(), content: self.content.clone(), source: truncate_utf16(source, 100), kind: kind.into(), create_at: now }
    }
    pub fn update(&mut self, title: &str, content: &str, version: &str, new_version: String, now: String) -> Result<Option<Revision>, HttpError> {
        let title = normalize_title(title)?;
        let hash = content_hash(&title, content);
        if hash == self.content_hash && title == self.title { return Ok(None); }
        if version != self.version { return Err(conflict("這篇筆記已被修改過，請重新讀取最新版本後再更新")); }
        Ok(Some(self.promote(title, content.into(), new_version, now, "edit", "web")))
    }
    pub fn stage(&mut self, title: &str, content: &str, source: &str, base_revision: Option<i32>, now: String) -> Result<StageOutcome, HttpError> {
        let title = normalize_title(title)?;
        if self.pending.as_ref().is_some_and(|p| p.title == title && p.content == content) { return Ok(StageOutcome::Unchanged); }
        let base = base_revision.ok_or_else(|| bad("更新既有筆記必須帶 baseRevision（先讀取最新版本，用它的 revision 當基準）"))?;
        if base != self.revision { return Err(conflict(format!("網站上的正式版已經是第 {} 版（你的修改基於第 {} 版）；請重新讀取最新版本，合併後再送，不會覆蓋人工修改", self.revision, base))); }
        if self.pending.as_ref().is_some_and(|p| p.source == "web") { return Err(conflict("暫存版本已被使用者在網站編輯過，不覆蓋；請重新讀取暫存版本，等使用者套用或捨棄後再送")); }
        if content_hash(&title, content) == self.content_hash && title == self.title { self.clear_pending(); return Ok(StageOutcome::Unchanged); }
        let sequence = self.pending.as_ref().map_or(1, |p| p.sequence + 1);
        self.pending = Some(Pending { title, content: content.into(), source: truncate_utf16(source, 100), base_revision: self.revision, sequence, update_at: now });
        Ok(StageOutcome::Staged)
    }
    pub fn edit_pending(&mut self, title: &str, content: &str, sequence: i32, now: String) -> Result<(), HttpError> {
        let pending = self.pending.as_ref().ok_or_else(|| conflict("這篇筆記目前沒有暫存版本（可能剛被套用或捨棄），請重新讀取"))?;
        if sequence != pending.sequence { return Err(conflict("暫存版本剛被自動更新覆寫了，請重新讀取最新的暫存版本再編輯")); }
        let title = normalize_title(title)?;
        if content_hash(&title, content) == self.content_hash && title == self.title { self.clear_pending(); return Ok(()); }
        if pending.title == title && pending.content == content { return Ok(()); }
        let pending = self.pending.as_mut().unwrap();
        pending.title = title; pending.content = content.into(); pending.source = "web".into(); pending.sequence += 1; pending.update_at = now;
        Ok(())
    }
    pub fn apply(&mut self, version: &str, new_version: String, now: String) -> Result<Revision, HttpError> {
        let pending = self.pending.as_ref().ok_or_else(|| conflict("這篇筆記目前沒有暫存版本"))?;
        if version != self.version { return Err(conflict("這篇筆記已被修改過，請重新讀取最新版本後再套用")); }
        if pending.base_revision != self.revision { return Err(conflict("這份暫存版本是基於舊版本寫的，不能直接套用；請捨棄後重新產生")); }
        let pending = pending.clone();
        let source = if pending.source.is_empty() { "web" } else { &pending.source };
        Ok(self.promote(pending.title, pending.content, new_version, now, "apply", source))
    }
    pub fn restore(&mut self, target: &Revision, version: &str, new_version: String, now: String) -> Result<Option<Revision>, HttpError> {
        if version != self.version { return Err(conflict("這篇筆記已被修改過，請重新讀取最新版本後再還原")); }
        if content_hash(&target.title, &target.content) == self.content_hash && target.title == self.title { return Ok(None); }
        Ok(Some(self.promote(target.title.clone(), target.content.clone(), new_version, now, "restore", "web")))
    }
    pub fn discard(&mut self, automatic: bool) -> Result<bool, HttpError> {
        if automatic && self.pending.as_ref().is_some_and(|p| p.source == "web") { return Err(conflict("這份暫存版本已被使用者在網站編輯過，不能由自動更新撤回")); }
        if self.pending.is_none() { return Ok(false); }
        self.clear_pending();
        Ok(self.revision == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note() -> Note {
        Note { id: 1, space_id: 1, user_id: 1, title: "標題".into(), content: "正式內容".into(), source_key: Some("key".into()), folder_id: None, content_hash: content_hash("標題", "正式內容"), create_at: "t1".into(), update_at: "t1".into(), version: "v1".into(), revision: 1, pending: None }
    }
    #[test]
    fn automatic_updates_keep_one_pending_copy_and_user_edits_are_protected() {
        let mut n = note();
        assert_eq!(n.stage("標題", "暫存一", "hook", Some(1), "t2".into()).unwrap(), StageOutcome::Staged);
        assert_eq!(n.stage("標題", "暫存二", "hook", Some(1), "t3".into()).unwrap(), StageOutcome::Staged);
        assert_eq!(n.pending.as_ref().unwrap().sequence, 2);
        assert_eq!(n.content, "正式內容"); assert_eq!(n.version, "v1");
        assert_eq!(n.stage("標題", "暫存二", "hook", None, "t4".into()).unwrap(), StageOutcome::Unchanged);
        assert_eq!(n.edit_pending("標題", "人工暫存", 1, "t4".into()).unwrap_err().status, StatusCode::CONFLICT);
        n.edit_pending("標題", "人工暫存", 2, "t4".into()).unwrap();
        assert_eq!(n.stage("標題", "後續", "hook", Some(1), "t5".into()).unwrap_err().status, StatusCode::CONFLICT);
        assert_eq!(n.discard(true).unwrap_err().status, StatusCode::CONFLICT);
        assert_eq!(n.pending.as_ref().unwrap().content, "人工暫存");
    }
    #[test]
    fn saving_applying_and_restoring_create_new_revisions_without_losing_edits() {
        let mut n = note();
        n.stage("新標題", "暫存", "hook", Some(1), "t2".into()).unwrap();
        assert_eq!(n.apply("stale", "v2".into(), "t3".into()).unwrap_err().status, StatusCode::CONFLICT);
        let snapshot = n.apply("v1", "v2".into(), "t3".into()).unwrap();
        assert_eq!((snapshot.revision, snapshot.kind.as_str(), snapshot.source.as_str()), (2, "apply", "hook"));
        assert!(n.pending.is_none());
        assert!(n.update("新標題", "暫存", "v1", "ignored".into(), "ignored".into()).unwrap().is_none());
        assert_eq!(n.update("x", "x", "v1", "v3".into(), "t4".into()).unwrap_err().status, StatusCode::CONFLICT);
        let old = Revision { revision: 1, title: "標題".into(), content: "正式內容".into(), source: "web".into(), kind: "create".into(), create_at: "t1".into() };
        let restored = n.restore(&old, "v2", "v3".into(), "t4".into()).unwrap().unwrap();
        assert_eq!((restored.revision, restored.kind.as_str(), n.content.as_str()), (3, "restore", "正式內容"));
    }
    #[test]
    fn stale_base_and_deleted_draft_do_not_overwrite_the_formal_note() {
        let mut n = note();
        assert_eq!(n.stage("t", "x", "hook", None, "t".into()).unwrap_err().status, StatusCode::BAD_REQUEST);
        assert_eq!(n.stage("t", "x", "hook", Some(0), "t".into()).unwrap_err().status, StatusCode::CONFLICT);
        n.stage("t", "x", "hook", Some(1), "t".into()).unwrap();
        n.update("人工", "新內容", "v1", "v2".into(), "t".into()).unwrap();
        assert!(n.pending.is_none());
        assert_eq!(n.stage("t", "舊內容", "hook", Some(1), "t".into()).unwrap_err().status, StatusCode::CONFLICT);
        assert_eq!(n.content, "新內容");
        n.revision = 0;
        n.stage("新", "暫存", "hook", Some(0), "t".into()).unwrap();
        assert!(n.discard(false).unwrap());
    }
    #[test]
    fn title_and_source_are_normalized_without_altering_content() {
        assert_eq!(normalize_title("  標題  ").unwrap(), "標題");
        assert_eq!(normalize_title("  ").unwrap_err().status, StatusCode::BAD_REQUEST);
        assert_eq!(normalize_key(Some("  a/b  ")).unwrap().as_deref(), Some("a/b"));
        assert!(normalize_key(Some("a\nb")).is_err());
        assert_ne!(content_hash("t", "a\r\n"), content_hash("t", "a\n"));
        assert_eq!(content_hash("t", "c"), "6291489c3068393bf3a0e0bfd6e1e80ffbc1d514a344f3ba5c8272db0590aa5a");
    }
}
pub mod service;
pub mod folders;
pub mod links;
pub mod metadata;
pub mod draft;
