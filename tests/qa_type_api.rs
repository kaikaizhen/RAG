//! 問題種類與細項：權限、空間隔離、名稱補齊、刪除限制、跨空間可讀清單。

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

/// 預設空間：使用者 1 是 member（可讀寫）。另有 viewer 與別人的空間。
struct World {
    h: Harness,
    s: Spaces,
    viewer_space: i32,
}

fn world() -> World {
    let h = harness();
    let s = h.seed_spaces();
    let viewer_space = h.users.add_space("viewer-space", "唯讀空間", true);
    h.users.add_membership(1, viewer_space, "viewer", true, false);
    World { h, s, viewer_space }
}

impl World {
    async fn call(&self, method: &str, path: &str, space: i32, body: Option<Value>) -> Response {
        let t = self.h.token_for(1);
        self.h.call(method, path, Some(&t), &[("x-space-id", &space.to_string())], body).await
    }
}

fn error_of(r: &Response) -> String {
    r.json()["error"].as_str().unwrap_or_default().to_owned()
}

fn detail_of(r: &Response) -> String {
    let j = r.json();
    j["detail"].as_str().or(j["title"].as_str()).unwrap_or_default().to_owned()
}

// ── 認證與權限 ──────────────────────────────────────────────────────

#[tokio::test]
async fn every_endpoint_requires_a_login() {
    let w = world();
    for (m, p) in [("GET", "/api/v1/QaType"), ("GET", "/api/v1/QaType/readable"), ("POST", "/api/v1/QaType"), ("PUT", "/api/v1/QaType"), ("DELETE", "/api/v1/QaType/1"), ("GET", "/api/v1/QaTypeItem"), ("POST", "/api/v1/QaTypeItem"), ("PUT", "/api/v1/QaTypeItem"), ("DELETE", "/api/v1/QaTypeItem/1")] {
        let r = w.h.call(m, p, None, &[], Some(json!({}))).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{m} {p}");
    }
}

#[tokio::test]
async fn a_viewer_can_read_but_not_write_and_a_non_member_space_is_rejected() {
    let w = world();
    let t = w.h.qa.add_type(w.viewer_space, "唯讀種類", true);
    let item = w.h.qa.add_item(t, "細項", true);
    assert_eq!(w.call("GET", "/api/v1/QaType", w.viewer_space, None).await.status, StatusCode::OK);
    assert_eq!(w.call("GET", "/api/v1/QaTypeItem", w.viewer_space, None).await.status, StatusCode::OK);
    let writes = [
        ("POST", "/api/v1/QaType".to_string(), json!({ "nameZh": "x" })),
        ("PUT", "/api/v1/QaType".to_string(), json!({ "id": t, "isActive": true })),
        ("DELETE", format!("/api/v1/QaType/{t}"), json!(null)),
        ("POST", "/api/v1/QaTypeItem".to_string(), json!({ "qaTypeID": t, "nameZh": "x" })),
        ("PUT", "/api/v1/QaTypeItem".to_string(), json!({ "id": item, "qaTypeID": t })),
        ("DELETE", format!("/api/v1/QaTypeItem/{item}"), json!(null)),
    ];
    for (m, p, b) in writes {
        let r = w.call(m, &p, w.viewer_space, Some(b)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{m} {p}");
        assert_eq!(detail_of(&r), "Forbidden", "{m} {p}");
    }
    // 沒有任何異動
    assert_eq!(w.h.qa.all_types().len(), 1);
    assert_eq!(w.h.qa.all_items().len(), 1);
    // 不是成員的空間：連讀都不行
    let r = w.call("GET", "/api/v1/QaType", w.s.not_member, None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert!(!error_of(&r).is_empty());
}

// ── 種類 ────────────────────────────────────────────────────────────

#[tokio::test]
async fn listing_returns_only_active_types_of_the_current_space_in_id_order() {
    let w = world();
    w.h.qa.add_type(w.s.default, "乙", true);
    w.h.qa.add_type(w.s.default, "停用", false);
    w.h.qa.add_type(w.s.second, "別的空間", true);
    w.h.qa.add_type(w.s.default, "甲", true);
    let r = w.call("GET", "/api/v1/QaType", w.s.default, None).await;
    assert_eq!(r.status, StatusCode::OK);
    let names: Vec<String> = r.json().as_array().unwrap().iter().map(|t| t["nameZh"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["乙", "甲"]);
    // 欄位名稱與大小寫
    let first = &r.json()[0];
    assert_eq!(first["id"], 1);
    assert_eq!(first["nameEn"], "乙-en");
    assert_eq!(first["nameOther"], "", "沒有值就是空字串，不是 null");
}

#[tokio::test]
async fn creating_a_type_fills_missing_names_from_the_other_languages() {
    let w = world();
    let cases = [
        (json!({ "nameEn": "Billing" }), ("Billing", "Billing", "Billing")),
        (json!({ "nameOther": "Facturación" }), ("Facturación", "Facturación", "Facturación")),
        (json!({ "nameZh": "帳務", "nameOther": "Cuenta" }), ("帳務", "Cuenta", "Cuenta")),
        (json!({ "nameZh": "", "nameEn": "E" }), ("E", "E", "E")),
        (json!({}), ("", "", "")),
    ];
    for (i, (body, (zh, en, other))) in cases.into_iter().enumerate() {
        let r = w.call("POST", "/api/v1/QaType", w.s.default, Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_eq!(r.json(), json!({ "state": "Success", "message": "Ceate QaType Success" }));
        let t = w.h.qa.type_by_id(i as i32 + 1).unwrap();
        assert_eq!((t.name_zh.as_deref(), t.name_en.as_deref(), t.name_other.as_deref()), (Some(zh), Some(en), Some(other)), "case {i}");
        assert!(t.is_active);
        assert_eq!(t.space_id, w.s.default, "種類屬於目前的空間");
    }
}

#[tokio::test]
async fn request_field_names_are_case_insensitive() {
    let w = world();
    let r = w.call("POST", "/api/v1/QaType", w.s.default, Some(json!({ "NameZh": "大寫開頭" }))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(w.h.qa.type_by_id(1).unwrap().name_zh.as_deref(), Some("大寫開頭"));
}

#[tokio::test]
async fn updating_a_type_changes_names_and_state_but_never_its_space() {
    let w = world();
    let id = w.h.qa.add_type(w.s.default, "舊名", true);
    let r = w.call("PUT", "/api/v1/QaType", w.s.default, Some(json!({ "id": id, "nameEn": "New", "isActive": false }))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json(), json!({ "state": "Success", "message": format!("Update QaType{id} Success") }));
    let t = w.h.qa.type_by_id(id).unwrap();
    assert_eq!((t.name_zh.as_deref(), t.name_en.as_deref(), t.is_active, t.space_id), (Some("New"), Some("New"), false, w.s.default));
}

#[tokio::test]
async fn updating_or_deleting_a_type_of_another_space_or_a_missing_one_is_400_and_changes_nothing() {
    let w = world();
    let other = w.h.qa.add_type(w.s.second, "別人的", true);
    for id in [other, 999] {
        let r = w.call("PUT", "/api/v1/QaType", w.s.default, Some(json!({ "id": id, "nameZh": "改", "isActive": false }))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{id}");
        assert_eq!(detail_of(&r), "查無問題種類");
        let r = w.call("DELETE", &format!("/api/v1/QaType/{id}"), w.s.default, None).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{id}");
    }
    let t = w.h.qa.type_by_id(other).unwrap();
    assert_eq!((t.name_zh.as_deref(), t.is_active), (Some("別人的"), true));
}

#[tokio::test]
async fn a_required_field_missing_from_the_update_body_is_a_400() {
    let w = world();
    let id = w.h.qa.add_type(w.s.default, "x", true);
    for body in [json!({ "id": id }), json!({ "isActive": true }), json!({ "id": "abc", "isActive": true })] {
        let r = w.call("PUT", "/api/v1/QaType", w.s.default, Some(body.clone())).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn deleting_a_type_removes_its_items_too() {
    let w = world();
    let keep = w.h.qa.add_type(w.s.default, "留", true);
    let keep_item = w.h.qa.add_item(keep, "留的細項", true);
    let gone = w.h.qa.add_type(w.s.default, "刪", true);
    w.h.qa.add_item(gone, "a", true);
    w.h.qa.add_item(gone, "b", false);
    let r = w.call("DELETE", &format!("/api/v1/QaType/{gone}"), w.s.default, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json(), json!({ "state": "Success", "message": format!("Delete QaType{gone} Success") }));
    assert!(w.h.qa.type_by_id(gone).is_none());
    assert_eq!(w.h.qa.all_items().iter().map(|i| i.id).collect::<Vec<_>>(), [keep_item]);
}

#[tokio::test]
async fn a_type_whose_items_are_used_by_questions_cannot_be_deleted() {
    let w = world();
    let t = w.h.qa.add_type(w.s.default, "t", true);
    w.h.qa.add_item(t, "free", true);
    let used = w.h.qa.add_item(t, "used", true);
    w.h.add_question(used, 1, w.s.default);
    let r = w.call("DELETE", &format!("/api/v1/QaType/{t}"), w.s.default, None).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(detail_of(&r), "仍有問題使用此問題種類，無法刪除");
    assert!(w.h.qa.type_by_id(t).is_some());
    assert_eq!(w.h.qa.all_items().len(), 2, "拒絕時不能刪到任何細項");
}

// ── 細項 ────────────────────────────────────────────────────────────

#[tokio::test]
async fn listing_items_returns_only_active_items_of_types_in_the_current_space() {
    let w = world();
    let mine = w.h.qa.add_type(w.s.default, "mine", true);
    let theirs = w.h.qa.add_type(w.s.second, "theirs", true);
    w.h.qa.add_item(mine, "A", true);
    w.h.qa.add_item(mine, "停用", false);
    w.h.qa.add_item(theirs, "B", true);
    let r = w.call("GET", "/api/v1/QaTypeItem", w.s.default, None).await;
    assert_eq!(r.status, StatusCode::OK);
    let items = r.json();
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0], json!({ "id": 1, "qaTypeID": mine, "nameZh": "A", "nameEn": "", "nameOther": "", "isActive": true }));
}

#[tokio::test]
async fn creating_an_item_requires_a_type_of_the_current_space() {
    let w = world();
    let mine = w.h.qa.add_type(w.s.default, "mine", true);
    let theirs = w.h.qa.add_type(w.s.second, "theirs", true);
    let r = w.call("POST", "/api/v1/QaTypeItem", w.s.default, Some(json!({ "qaTypeID": mine, "nameEn": "Refund" }))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json(), json!({ "state": "Success", "message": "Ceate QaTypeItem Success" }));
    let i = w.h.qa.item_by_id(1).unwrap();
    assert_eq!((i.qa_type_id, i.name_zh.as_deref(), i.is_active), (mine, Some("Refund"), true));
    for bad in [theirs, 999] {
        let r = w.call("POST", "/api/v1/QaTypeItem", w.s.default, Some(json!({ "qaTypeID": bad, "nameZh": "x" }))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(detail_of(&r), "查無問題種類");
    }
    assert_eq!(w.h.qa.all_items().len(), 1);
}

#[tokio::test]
async fn updating_an_item_can_move_it_only_to_a_type_of_the_same_space() {
    let w = world();
    let a = w.h.qa.add_type(w.s.default, "a", true);
    let b = w.h.qa.add_type(w.s.default, "b", true);
    let foreign = w.h.qa.add_type(w.s.second, "f", true);
    let item = w.h.qa.add_item(a, "舊", true);
    let r = w.call("PUT", "/api/v1/QaTypeItem", w.s.default, Some(json!({ "id": item, "qaTypeID": b, "nameZh": "新", "isActive": true }))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json(), json!({ "state": "Success", "message": format!("Update QaTypeItem{item} Success") }));
    let i = w.h.qa.item_by_id(item).unwrap();
    assert_eq!((i.qa_type_id, i.name_zh.as_deref()), (b, Some("新")));
    // 搬去別的空間的種類：拒絕，原本的細項不變
    let r = w.call("PUT", "/api/v1/QaTypeItem", w.s.default, Some(json!({ "id": item, "qaTypeID": foreign, "nameZh": "搬走" }))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(detail_of(&r), "查無問題種類");
    assert_eq!(w.h.qa.item_by_id(item).unwrap().qa_type_id, b);
}

#[tokio::test]
async fn an_item_that_is_missing_or_in_another_space_is_reported_before_the_target_type() {
    let w = world();
    let mine = w.h.qa.add_type(w.s.default, "mine", true);
    let theirs = w.h.qa.add_type(w.s.second, "theirs", true);
    let foreign_item = w.h.qa.add_item(theirs, "別人的", true);
    for id in [foreign_item, 999] {
        let r = w.call("PUT", "/api/v1/QaTypeItem", w.s.default, Some(json!({ "id": id, "qaTypeID": 12345, "nameZh": "x" }))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{id}");
        assert_eq!(detail_of(&r), "查無此問題種類細項", "{id}");
        let r = w.call("DELETE", &format!("/api/v1/QaTypeItem/{id}"), w.s.default, None).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{id}");
        assert_eq!(detail_of(&r), "查無此問題種類細項");
    }
    assert_eq!(w.h.qa.item_by_id(foreign_item).unwrap().name_zh.as_deref(), Some("別人的"));
    let _ = mine;
}

#[tokio::test]
async fn deleting_an_item_used_by_a_question_is_a_409_and_an_unused_one_is_removed() {
    let w = world();
    let t = w.h.qa.add_type(w.s.default, "t", true);
    let used = w.h.qa.add_item(t, "used", true);
    let free = w.h.qa.add_item(t, "free", true);
    w.h.add_question(used, 1, w.s.default);
    let r = w.call("DELETE", &format!("/api/v1/QaTypeItem/{used}"), w.s.default, None).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(detail_of(&r), "仍有問題使用此問題種類細項，無法刪除");
    assert!(w.h.qa.item_by_id(used).is_some());
    let r = w.call("DELETE", &format!("/api/v1/QaTypeItem/{free}"), w.s.default, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json(), json!({ "state": "Success", "message": format!("Delete QaTypeItem{free} Success") }));
    assert!(w.h.qa.item_by_id(free).is_none());
}

#[tokio::test]
async fn put_with_an_id_in_the_path_is_not_a_route() {
    let w = world();
    assert_eq!(w.call("PUT", "/api/v1/QaType/1", w.s.default, Some(json!({}))).await.status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn a_non_numeric_id_in_the_path_is_a_400() {
    let w = world();
    assert_eq!(w.call("DELETE", "/api/v1/QaType/abc", w.s.default, None).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(w.call("DELETE", "/api/v1/QaTypeItem/abc", w.s.default, None).await.status, StatusCode::BAD_REQUEST);
}

// ── 跨空間可讀清單 ──────────────────────────────────────────────────

#[tokio::test]
async fn readable_lists_types_of_every_readable_space_with_the_current_one_first() {
    let w = world();
    w.h.qa.add_type(w.s.second, "Z第二", true);
    w.h.qa.add_type(w.s.default, "b預設", true);
    w.h.qa.add_type(w.viewer_space, "唯讀", true);
    w.h.qa.add_type(w.s.default, "A預設", true);
    w.h.qa.add_type(w.s.not_member, "別人的", true);
    w.h.qa.add_type(w.s.inactive_space, "停用空間", true);
    w.h.qa.add_type(w.s.unknown_role, "未知角色", true);
    w.h.qa.add_type(w.s.default, "停用種類", false);
    let r = w.call("GET", "/api/v1/QaType/readable", w.s.second, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let rows: Vec<(String, i64, bool)> = r.json().as_array().unwrap().iter().map(|t| (t["nameZh"].as_str().unwrap().to_owned(), t["spaceID"].as_i64().unwrap(), t["isCurrentSpace"].as_bool().unwrap())).collect();
    // 目前空間（second）最前面；其餘依空間編號；同一個空間內不分大小寫依名稱
    assert_eq!(
        rows,
        [("Z第二".to_owned(), w.s.second as i64, true), ("A預設".to_owned(), w.s.default as i64, false), ("b預設".to_owned(), w.s.default as i64, false), ("唯讀".to_owned(), w.viewer_space as i64, false)]
    );
    assert_eq!(r.json()[0]["spaceName"], "第二個空間");
    assert_eq!(r.json()[1]["spaceName"], "預設空間");
}

#[tokio::test]
async fn readable_is_rejected_for_a_space_the_user_is_not_a_member_of() {
    let w = world();
    // 使用者 2 不是 second 的成員
    let t = w.h.token_for(2);
    let r = w.h.call("GET", "/api/v1/QaType/readable", Some(&t), &[("x-space-id", &w.s.second.to_string())], None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn without_a_space_header_the_default_space_is_used() {
    let w = world();
    w.h.qa.add_type(w.s.default, "預設", true);
    w.h.qa.add_type(w.s.second, "第二", true);
    let t = w.h.token_for(1);
    let r = w.h.call("GET", "/api/v1/QaType", Some(&t), &[], None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json().as_array().unwrap().len(), 1);
    assert_eq!(r.json()[0]["nameZh"], "預設");
}
