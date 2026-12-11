//! 問題的權限、隔離與向量同步。
mod common;
use std::sync::atomic::Ordering;
use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

async fn call(h: &Harness, method: &str, path: &str, user: i32, space: i32, body: Option<Value>) -> Response {
    h.call(method, path, Some(&h.token_for(user)), &[("x-space-id", &space.to_string())], body).await
}
fn input(item: i32) -> Value { json!({"QaItemTypeID":item,"Question":"問題","Answer":"答案"}) }

#[tokio::test]
async fn create_update_and_delete_sync_the_vector_and_question() {
    let h = harness(); let s = h.seed_spaces();
    let t = h.qa.add_type(s.default, "種類", true); let item = h.qa.add_item(t, "細項", true);
    let r = call(&h, "POST", "/api/v1/Question", 1, s.default, Some(input(item))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json()["message"], "Ceate Question Success");
    let r = call(&h, "GET", "/api/v1/Question", 1, s.default, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let q = &r.json()[0]; let id = q["id"].as_i64().unwrap();
    assert_eq!(q["qaItemTypeID"], item); assert_eq!(q["userID"], 1); assert_eq!(q["status"], "Verified");
    assert_eq!(h.gateway.upserts.lock().unwrap()[0].qa_type_id, t);
    let r = call(&h, "PUT", "/api/v1/Question", 1, s.default, Some(json!({"ID":id,"QaItemTypeID":item,"Question":"新問題","Answer":"新答案","Status":"Stale"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    { let sent = h.gateway.upserts.lock().unwrap(); assert_eq!(sent[1].question, "新問題"); assert_eq!(sent[1].reference_id.as_deref(), Some("vector-1")); }
    let r = call(&h, "GET", &format!("/api/v1/Question?type=1&id={item}"), 1, s.default, None).await;
    assert_eq!(r.json()[0]["status"], "Stale");
    let r = call(&h, "DELETE", &format!("/api/v1/Question/{id}"), 1, s.default, None).await;
    assert_eq!(r.status, StatusCode::OK); assert_eq!(h.gateway.deletes.lock().unwrap().as_slice(), ["vector-1"]);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 1, s.default, None).await.json(), json!([]));
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/QaTypeItem/{item}"), 1, s.default, None).await.status, StatusCode::OK);
}

#[tokio::test]
async fn question_access_is_scoped_to_user_space_and_permissions() {
    let h = harness(); let s = h.seed_spaces();
    let t = h.qa.add_type(s.default, "t", true); let item = h.qa.add_item(t, "i", true);
    let id = h.add_question(item, 1, s.default);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 2, s.default, None).await.json(), json!([]));
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Question/{id}"), 2, s.default, None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 1, s.second, None).await.json(), json!([]));
    assert_eq!(call(&h, "POST", "/api/v1/Question", 1, s.second, Some(input(item))).await.status, StatusCode::BAD_REQUEST);
    let viewer = h.users.add_space("viewer", "viewer", true); h.users.add_membership(1, viewer, "viewer", true, false);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 1, viewer, None).await.status, StatusCode::OK);
    assert_eq!(call(&h, "POST", "/api/v1/Question", 1, viewer, Some(input(item))).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.call("GET", "/api/v1/Question", None, &[], None).await.status, StatusCode::UNAUTHORIZED);
    assert!(h.gateway.upserts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn failures_keep_database_rows_consistent_and_status_is_validated() {
    let h = harness(); let s = h.seed_spaces(); let t = h.qa.add_type(s.default, "t", true); let item = h.qa.add_item(t, "i", true);
    let r = call(&h, "POST", "/api/v1/Question", 1, s.default, Some(json!({"qaItemTypeID":item,"question":"q","answer":"a","status":"bad"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST); assert!(h.gateway.upserts.lock().unwrap().is_empty());
    h.gateway.fail_upsert.store(true, Ordering::SeqCst);
    assert_eq!(call(&h, "POST", "/api/v1/Question", 1, s.default, Some(input(item))).await.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 1, s.default, None).await.json(), json!([]));
    h.gateway.fail_upsert.store(false, Ordering::SeqCst);
    let id = h.add_question(item, 1, s.default); h.gateway.fail_delete.store(true, Ordering::SeqCst);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Question/{id}"), 1, s.default, None).await.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(call(&h, "GET", "/api/v1/Question", 1, s.default, None).await.json().as_array().unwrap().len(), 1);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/QaTypeItem/{item}"), 1, s.default, None).await.status, StatusCode::CONFLICT);
    assert_eq!(call(&h, "GET", "/api/v1/Question?type=1", 1, s.default, None).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(call(&h, "GET", "/api/v1/Question?type=8", 1, s.default, None).await.status, StatusCode::BAD_REQUEST);
}
