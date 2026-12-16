//! 搜尋範圍、可信內容與證據分級。
mod common;
use axum::http::StatusCode;
use common::*;
use rag::{db::question::QuestionRepository, rag::SearchHit};
use serde_json::{Value, json};

async fn search(h: &Harness, space: i32, body: Value) -> Response {
    h.call("POST", "/api/v1/Knowledge/search", Some(&h.token_for(1)), &[("x-space-id", &space.to_string())], Some(body)).await
}
fn hit(id: i32, score: f64) -> SearchHit { SearchHit { reference_id: Some(id.to_string()), score, question: "不可信".into(), answer: "不可信".into(), ..Default::default() } }

#[tokio::test]
async fn search_uses_authorized_spaces_and_database_content() {
    let h = harness(); let spaces = h.seed_spaces();
    let t = h.qa.add_type(spaces.default, "t", true); let item = h.qa.add_item(t, "i", true);
    let a = h.add_question(item, 1, spaces.default);
    let b = h.add_question(item, 2, spaces.second);
    let secret = h.add_question(item, 2, spaces.not_member);
    *h.gateway.hits.lock().unwrap() = vec![hit(secret, 0.99), hit(a, 0.9), hit(b, 0.85), hit(999, 0.98), hit(a, 0.8)];
    let r = search(&h, spaces.default, json!({"Query":"x","scope":"all","type":"001,2,1","spaceIDs":[spaces.not_member]})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let body = r.json();
    assert_eq!(body["scope"], "all"); assert_eq!(body["searchedSpaceIDs"], json!([spaces.default, spaces.second]));
    assert_eq!(body["status"], "grounded");
    assert_eq!(body["evidence"].as_array().unwrap().iter().map(|v| v["questionID"].as_i64().unwrap()).collect::<Vec<_>>(), [a as i64, b as i64]);
    assert_eq!(body["evidence"][0]["answer"], "a");
    assert_eq!(body["evidence"][1]["spaceID"], spaces.second);
    assert_eq!(h.gateway.searches.lock().unwrap()[0], (spaces.default, vec![spaces.default, spaces.second], Some("1,2".into())));
    let r = search(&h, spaces.default, json!({"query":"x"})).await;
    assert_eq!(r.json()["searchedSpaceIDs"], json!([spaces.default]));
    assert_eq!(r.json()["evidence"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn stale_evidence_is_partial_and_superseded_does_not_raise_threshold() {
    let h = harness(); let spaces = h.seed_spaces(); let t = h.qa.add_type(spaces.default, "t", true); let item = h.qa.add_item(t, "i", true);
    let old = h.add_question(item, 1, spaces.default); let stale = h.add_question(item, 1, spaces.default); let similar = h.add_question(item, 1, spaces.default);
    for (id, status) in [(old, "Superseded"), (stale, "Stale")] {
        let mut q = h.questions.get(id, 1, spaces.default).await.unwrap().unwrap(); q.status = status.into(); h.questions.update(&q).await.unwrap();
    }
    *h.gateway.hits.lock().unwrap() = vec![hit(old, 0.99), hit(stale, 0.72), hit(similar, 0.52)];
    let body = search(&h, spaces.default, json!({"query":"x"})).await.json();
    assert_eq!(body["status"], "partial"); assert_eq!(body["evidence"][0]["questionID"], stale); assert_eq!(body["similar"][0]["questionID"], similar);
    *h.gateway.hits.lock().unwrap() = vec![hit(similar, 0.52)];
    let body = search(&h, spaces.default, json!({"query":"x"})).await.json();
    assert_eq!(body["status"], "insufficient"); assert!(body["notice"].as_str().unwrap().contains("不可當作依據"));
}

#[tokio::test]
async fn invalid_input_never_reaches_the_gateway() {
    let h = harness(); let spaces = h.seed_spaces();
    for body in [json!({"query":"   "}), json!({"query":"x", "scope":"invalid"}), json!({"query":"x", "type":"-1"}), json!({"query":"x".repeat(2001)})] {
        assert_eq!(search(&h, spaces.default, body).await.status, StatusCode::BAD_REQUEST);
    }
    assert!(h.gateway.searches.lock().unwrap().is_empty());
    assert_eq!(h.call("POST", "/api/v1/Knowledge/search", None, &[], Some(json!({"query":"x"}))).await.status, StatusCode::UNAUTHORIZED);
}
