use std::{collections::BTreeSet, sync::{Arc, Mutex}};

use axum::{Json, Router, body::Bytes, extract::{OriginalUri, State}, http::{HeaderMap, Method, StatusCode}, response::IntoResponse, routing::any};
use rag::{RagOption, rag::{HttpRagGateway, RagGateway, RagScope, VectorQuestion}, space::SpaceContext};
use serde_json::{Value, json};

type RequestLog = Arc<Mutex<Vec<(Method, String, HeaderMap, Value)>>>;

async fn record(State(log): State<RequestLog>, method: Method, OriginalUri(uri): OriginalUri, headers: HeaderMap, body: Bytes) -> impl IntoResponse {
    let path = uri.path().to_string();
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    log.lock().unwrap().push((method, uri.to_string(), headers, body));
    let (status, body) = match path.as_str() {
        "/questionsToVector" => (StatusCode::OK, json!({"vectorIds":["v-1"]})),
        "/ask" => (StatusCode::BAD_REQUEST, json!({})),
        "/collections" => (StatusCode::OK, json!({"collections":["questions"]})),
        "/search" => (StatusCode::OK, json!({"hits":[{"reference_id":"3","score":0.8}]})),
        _ => (StatusCode::NOT_FOUND, json!({})),
    };
    (status, Json(body))
}

#[tokio::test]
async fn gateway_sends_authorized_scope_and_maps_responses() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let log = RequestLog::default();
    let app = Router::new().fallback(any(record)).with_state(log.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let gateway = HttpRagGateway::new(RagOption { base_url: format!("http://{address}"), internal_api_key: "test-key".into(), ..Default::default() }).unwrap();
    let context = SpaceContext { user_id: 1, space_id: 7, space_key: "key".into(), space_name: "name".into(), role: "member".into(), permissions: BTreeSet::new() };
    let scope = RagScope::current(&context);
    let question = VectorQuestion { id: 1, reference_id: None, qa_type_id: 2, qa_item_type_id: 3, question: "q".into(), answer: "a".into() };
    assert_eq!(gateway.upsert(&scope, question).await.unwrap(), "v-1");
    assert_eq!(gateway.ask(&scope, "question", None).await.unwrap_err().status, StatusCode::NOT_FOUND);
    let multi = RagScope::for_search(&context, &[9, 7, 9]).unwrap();
    assert_eq!(gateway.search(&multi, "query", 5, Some("2")).await.unwrap()[0].reference_id.as_deref(), Some("3"));
    gateway.delete(&scope, "a/b").await.unwrap();
    assert_eq!(gateway.collections().await.unwrap(), ["questions"]);
    assert!(RagScope::for_search(&context, &[9]).is_none());
    let calls = log.lock().unwrap();
    assert_eq!(calls.len(), 5);
    assert!(calls.iter().all(|call| call.2["X-Internal-Api-Key"] == "test-key"));
    assert_eq!(calls[0].3, json!({"space_id":7,"questions":[{"id":1,"qaTypeId":2,"qaItemTypeId":3,"question":"q","answer":"a"}]}));
    assert_eq!(calls[1].3, json!({"space_id":7,"question":"question","type":null}));
    assert_eq!(calls[2].3, json!({"space_id":7,"space_ids":[7,9],"query":"query","limit":5,"type":"2"}));
    assert_eq!(calls[3].1, "/questions/a%2Fb?space_id=7");
    server.abort();
}
