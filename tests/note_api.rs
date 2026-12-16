//! 筆記正式版本、暫存與歷史。
mod common;
use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};
async fn call(h: &Harness, method: &str, path: &str, space: i32, body: Option<Value>) -> Response {
    h.call(method, path, Some(&h.token_for(1)), &[("x-space-id", &space.to_string())], body).await
}
#[tokio::test]
async fn note_crud_preserves_markdown_and_versions() {
    let h = harness(); let s = h.seed_spaces();
    let markdown = "# 標題\r\n\t內容  \r\n👍🏽";
    let created = call(&h, "POST", "/api/v1/Note", s.default, Some(json!({"Title":"  筆記  ","Content":markdown,"SourceKey":"docs/a"}))).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let note = created.json(); let id = note["id"].as_i64().unwrap(); let version = note["version"].as_str().unwrap();
    assert_eq!(note["title"], "筆記"); assert_eq!(note["content"], markdown); assert_eq!(note["revision"], 1);
    let repeated = call(&h, "POST", "/api/v1/Note", s.default, Some(json!({"title":"筆記","content":markdown,"sourceKey":"docs/a"}))).await;
    assert_eq!(repeated.status, StatusCode::OK); assert_eq!(repeated.json()["id"], id);
    assert_eq!(call(&h, "GET", &format!("/api/v1/Note/{id}"), s.second, None).await.status, StatusCode::NOT_FOUND);
    let changed = call(&h, "PUT", &format!("/api/v1/Note/{id}"), s.default, Some(json!({"title":"改","content":"新文","version":version}))).await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.body); let after = changed.json();
    assert_eq!(after["revision"], 2); assert_ne!(after["version"], version);
    let stale = call(&h, "PUT", &format!("/api/v1/Note/{id}"), s.default, Some(json!({"title":"x","content":"x","version":version}))).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    let history = call(&h, "GET", &format!("/api/v1/Note/{id}/revisions"), s.default, None).await.json();
    assert_eq!(history[0]["revision"], 2); assert_eq!(history[1]["revision"], 1);
    let restored = call(&h, "POST", &format!("/api/v1/Note/{id}/revisions/1/restore"), s.default, Some(json!({"version":after["version"]}))).await;
    assert_eq!(restored.status, StatusCode::OK, "{}", restored.body); assert_eq!(restored.json()["content"], markdown); assert_eq!(restored.json()["revision"], 3);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Note/{id}?version={version}"), s.default, None).await.status, StatusCode::CONFLICT);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Note/{id}"), s.default, None).await.status, StatusCode::NO_CONTENT);
    assert_eq!(call(&h, "GET", &format!("/api/v1/Note/{id}"), s.default, None).await.status, StatusCode::NOT_FOUND);
    assert!(h.gateway.upserts.lock().unwrap().is_empty());
}
#[tokio::test]
async fn pending_note_requires_matching_version_and_sequence() {
    let h = harness(); let s = h.seed_spaces();
    let staged = call(&h, "PUT", "/api/v1/Note/by-source", s.default, Some(json!({"sourceKey":"k","title":"草稿","content":"第一版"}))).await;
    assert_eq!(staged.status, StatusCode::CREATED, "{}", staged.body);
    let n = staged.json(); let id = n["id"].as_i64().unwrap(); let version = n["version"].as_str().unwrap();
    assert_eq!(n["revision"], 0); assert_eq!(n["pending"]["sequence"], 1);
    let stale = call(&h, "PUT", &format!("/api/v1/Note/{id}/pending"), s.default, Some(json!({"title":"草稿","content":"人工","sequence":2}))).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    let edited = call(&h, "PUT", &format!("/api/v1/Note/{id}/pending"), s.default, Some(json!({"title":"草稿","content":"人工","sequence":1}))).await;
    assert_eq!(edited.status, StatusCode::OK); assert_eq!(edited.json()["pending"]["sequence"], 2);
    let applied = call(&h, "POST", &format!("/api/v1/Note/{id}/pending/apply"), s.default, Some(json!({"version":version}))).await;
    assert_eq!(applied.status, StatusCode::OK, "{}", applied.body); assert_eq!(applied.json()["content"], "人工"); assert_eq!(applied.json()["revision"], 1);
}
#[tokio::test]
async fn folders_form_a_tree_and_deleting_moves_notes_to_the_parent() {
    let h = harness(); let s = h.seed_spaces();
    let first = call(&h, "POST", "/api/v1/NoteFolder", s.default, Some(json!({"name":"工作"}))).await;
    assert_eq!(first.status, StatusCode::OK); let root = first.json()["id"].as_i64().unwrap();
    let second = call(&h, "POST", "/api/v1/NoteFolder", s.default, Some(json!({"name":"專案","parentID":root}))).await;
    assert_eq!(second.status, StatusCode::OK); let child = second.json()["id"].as_i64().unwrap();
    let created = call(&h, "POST", "/api/v1/Note", s.default, Some(json!({"title":"t","content":"c","folderID":child}))).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body); let id = created.json()["id"].as_i64().unwrap();
    assert_eq!(created.json()["folderPath"], "工作 / 專案");
    assert_eq!(call(&h, "GET", &format!("/api/v1/Note?folderId={root}"), s.default, None).await.json().as_array().unwrap().len(), 1);
    assert!(call(&h, "GET", &format!("/api/v1/Note?folderId={root}&subfolders=false"), s.default, None).await.json().as_array().unwrap().is_empty());
    assert_eq!(call(&h, "PUT", &format!("/api/v1/NoteFolder/{root}"), s.default, Some(json!({"name":"工作","parentID":child}))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/NoteFolder/{child}"), s.default, None).await.status, StatusCode::NO_CONTENT);
    let note = call(&h, "GET", &format!("/api/v1/Note/{id}"), s.default, None).await.json();
    assert_eq!(note["folderID"], root); assert_eq!(note["folderPath"], "工作");
    assert_eq!(call(&h, "PUT", &format!("/api/v1/Note/{id}/folder"), s.second, Some(json!({"folderID":root}))).await.status, StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn tags_relations_and_references_are_scoped_and_updated() {
    let h = harness(); let s = h.seed_spaces();
    let a = call(&h,"POST","/api/v1/Note",s.default,Some(json!({"title":"資料表設計","content":"a","tags":["後端","重要"]}))).await;
    assert_eq!(a.status,StatusCode::CREATED,"{}",a.body); let a = a.json(); let aid = a["id"].as_i64().unwrap();
    let b = call(&h,"POST","/api/v1/Note",s.default,Some(json!({"title":"總覽","content":format!("[[#{aid}|表]] `[[不存在]]` [[資料表設計]]"),"tags":["後端"]}))).await;
    assert_eq!(b.status,StatusCode::CREATED,"{}",b.body); let b = b.json(); let bid = b["id"].as_i64().unwrap();
    assert_eq!(b["references"].as_array().unwrap().len(),1); assert_eq!(b["references"][0]["id"],aid);
    assert_eq!(call(&h,"GET",&format!("/api/v1/Note/{aid}"),s.default,None).await.json()["backlinks"][0]["id"],bid);
    let filtered = call(&h,"GET","/api/v1/Note?tag=後端&tag=重要",s.default,None).await;
    assert_eq!(filtered.status,StatusCode::OK,"{}",filtered.body); assert_eq!(filtered.json().as_array().unwrap().len(),1);
    let relation = call(&h,"PUT",&format!("/api/v1/Note/{aid}/related/{bid}"),s.default,None).await;
    assert_eq!(relation.status,StatusCode::OK,"{}",relation.body); assert_eq!(relation.json()["related"][0]["id"],bid);
    assert_eq!(call(&h,"GET",&format!("/api/v1/Note/{bid}"),s.default,None).await.json()["related"][0]["id"],aid);
    let tags = call(&h,"GET","/api/v1/NoteTag",s.default,None).await.json();
    let tag = tags.as_array().unwrap().iter().find(|t| t["name"] == "後端").unwrap(); assert_eq!(tag["noteCount"],2); let tag_id = tag["id"].as_i64().unwrap();
    let renamed = call(&h,"PUT",&format!("/api/v1/NoteTag/{tag_id}"),s.default,Some(json!({"name":"後端開發","color":"#12ab34"}))).await;
    assert_eq!(renamed.status,StatusCode::OK); assert_eq!(renamed.json()["color"],"#12AB34");
    assert_eq!(call(&h,"DELETE",&format!("/api/v1/NoteTag/{tag_id}"),s.second,None).await.status,StatusCode::NOT_FOUND);
    assert_eq!(call(&h,"DELETE",&format!("/api/v1/Note/{aid}"),s.default,None).await.status,StatusCode::NO_CONTENT);
    let remaining = call(&h,"GET",&format!("/api/v1/Note/{bid}"),s.default,None).await.json();
    assert!(remaining["references"].as_array().unwrap().is_empty()); assert!(remaining["related"].as_array().unwrap().is_empty());
}
#[tokio::test]
async fn discarding_a_new_pending_note_returns_success_and_removes_it() {
    let h = harness(); let s = h.seed_spaces();
    let created = call(&h,"PUT","/api/v1/Note/by-source",s.default,Some(json!({"sourceKey":"new","title":"t","content":"draft"}))).await;
    let id = created.json()["id"].as_i64().unwrap();
    let discarded = call(&h,"DELETE",&format!("/api/v1/Note/{id}/pending"),s.default,None).await;
    assert_eq!(discarded.status,StatusCode::OK,"{}",discarded.body); assert!(discarded.json()["pending"].is_null());
    assert_eq!(call(&h,"GET",&format!("/api/v1/Note/{id}"),s.default,None).await.status,StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn viewer_may_read_notes_but_cannot_change_them() {
    let h = harness(); let s = h.seed_spaces();
    let viewer = h.users.add_space("viewer-note", "唯讀", true); h.users.add_membership(1,viewer,"viewer",true,false);
    let owner = h.users.add_space("owner-note", "寫入", true); h.users.add_membership(1,owner,"owner",true,false);
    assert_eq!(call(&h,"GET","/api/v1/Note",viewer,None).await.status,StatusCode::OK);
    assert_eq!(call(&h,"POST","/api/v1/Note",viewer,Some(json!({"title":"x","content":"x"}))).await.status,StatusCode::FORBIDDEN);
    assert_eq!(call(&h,"POST","/api/v1/NoteFolder",viewer,Some(json!({"name":"x"}))).await.status,StatusCode::FORBIDDEN);
    assert_eq!(call(&h,"POST","/api/v1/NoteTag",viewer,Some(json!({"name":"x"}))).await.status,StatusCode::FORBIDDEN);
    let _ = (s, owner);
}
#[tokio::test]
async fn note_drafts_are_owned_by_the_creator_and_do_not_index() {
    let h = harness(); let s = h.seed_spaces();
    let note = call(&h,"POST","/api/v1/Note",s.default,Some(json!({"title":"t","content":"c","sourceKey":"docs/a"}))).await.json();
    let id = note["id"].as_i64().unwrap();
    let draft = call(&h,"POST",&format!("/api/v1/Note/{id}/drafts"),s.default,Some(json!({"question":" 問題？ ","answer":" 答案 "}))).await;
    assert_eq!(draft.status,StatusCode::OK,"{}",draft.body); assert_eq!(draft.json()["question"],"問題？"); assert_eq!(draft.json()["sourceRef"],"docs/a");
    let repeated = call(&h,"POST",&format!("/api/v1/Note/{id}/drafts"),s.default,Some(json!({"question":"問題？","answer":"答案"}))).await;
    assert_eq!(repeated.json()["id"],draft.json()["id"]);
    assert_eq!(call(&h,"GET",&format!("/api/v1/Note/{id}/drafts"),s.default,None).await.json().as_array().unwrap().len(),1);
    let other = h.call("GET",&format!("/api/v1/Note/{id}/drafts"),Some(&h.token_for(2)),&[("x-space-id",&s.default.to_string())],None).await;
    assert_eq!(other.status,StatusCode::OK); assert!(other.json().as_array().unwrap().is_empty());
    assert_eq!(call(&h,"POST",&format!("/api/v1/Note/{id}/drafts"),s.default,Some(json!({"question":"q","answer":"a","qaItemTypeID":999}))).await.status,StatusCode::BAD_REQUEST);
    assert!(h.gateway.upserts.lock().unwrap().is_empty());
}
#[tokio::test]
async fn note_writes_share_a_per_user_limit_while_reads_remain_available() {
    let h = harness(); let s = h.seed_spaces();
    for _ in 0..59 {
        let r = call(&h, "POST", "/api/v1/Note", s.default, Some(json!({"title":"rate", "content":"body", "sourceKey":"rate"}))).await;
        assert!(r.status.is_success(), "{}", r.body);
    }
    assert!(call(&h, "POST", "/api/v1/NoteFolder", s.default, Some(json!({"name":"folder"}))).await.status.is_success());
    assert_eq!(call(&h, "POST", "/api/v1/NoteTag", s.default, Some(json!({"name":"tag"}))).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(call(&h, "GET", "/api/v1/Note", s.default, None).await.status, StatusCode::OK);
}
