//! 聊天室隔離、歷史紀錄與串流。
mod common;
use common::*;
use axum::http::StatusCode;
use serde_json::{Value, json};
async fn call(h: &Harness, method: &str, path: &str, user: i32, space: i32, body: Option<Value>) -> Response {
    h.call(method, path, Some(&h.token_for(user)), &[("x-space-id", &space.to_string())], body).await
}
#[tokio::test]
async fn chat_history_and_messages_are_owned_by_user_and_space() {
    let h = harness(); let s = h.seed_spaces();
    let r = call(&h, "POST", "/api/v1/Chat", 1, s.default, Some(json!({"question":"你好","scope":"all"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let id = r.json()["chatID"].as_str().unwrap().to_owned();
    assert_eq!(r.json()["answer"], "答案");
    assert_eq!(h.gateway.answers.lock().unwrap()[0], (s.default, vec![s.default, s.second]));
    assert_eq!(call(&h, "GET", "/api/v1/Chat", 1, s.default, None).await.json()[0]["id"], id);
    assert_eq!(call(&h, "GET", "/api/v1/Chat", 2, s.default, None).await.json(), json!([]));
    assert_eq!(call(&h, "GET", &format!("/api/v1/Chat/{id}"), 1, s.default, None).await.json()[0]["questions"], "你好");
    assert_eq!(call(&h, "POST", "/api/v1/Chat", 1, s.second, Some(json!({"question":"q","chatID":id}))).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.gateway.answers.lock().unwrap().len(), 1);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Chat/{id}"), 2, s.default, None).await.status, StatusCode::NOT_FOUND);
    h.gateway.no_related.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(call(&h, "POST", "/api/v1/Chat", 1, s.default, Some(json!({"question":"追問","chatID":id}))).await.status, StatusCode::OK);
    assert_eq!(call(&h, "GET", &format!("/api/v1/Chat/{id}"), 1, s.default, None).await.json().as_array().unwrap().len(), 2);
    assert_eq!(call(&h, "DELETE", &format!("/api/v1/Chat/{id}"), 1, s.default, None).await.status, StatusCode::OK);
    assert_eq!(call(&h, "GET", &format!("/api/v1/Chat/{id}"), 1, s.default, None).await.status, StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn stream_reconstructs_newlines_and_emojis_and_reports_errors() {
    let h = harness(); let s = h.seed_spaces();
    let answer = "第一行\n\n第三行  \r\n👍🏽 與 👨‍👩‍👧‍👦\n";
    *h.gateway.answer.lock().unwrap() = Some(answer.into());
    let r = call(&h, "POST", "/api/v1/Chat/ChatStream", 1, s.default, Some(json!({"question":"q"}))).await;
    assert_eq!(r.status, StatusCode::OK); assert!(r.content_type.unwrap().starts_with("text/event-stream"));
    let mut blocks = r.body.split("\n\n").filter(|b| !b.is_empty());
    assert!(blocks.next().unwrap().starts_with("event: chat\ndata: "));
    let text: String = blocks.map(|block| block.split('\n').map(|l| l.strip_prefix("data: ").unwrap()).collect::<Vec<_>>().join("\n")).collect();
    assert_eq!(text, answer.replace("\r\n", "\n"));
    let r = call(&h, "POST", "/api/v1/Chat/ChatStream", 1, s.second, Some(json!({"question":"q","chatID":"1"}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND); assert_eq!(r.json(), json!({"error":"ChatID Not Found"}));
}
