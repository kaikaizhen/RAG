mod common;

use common::harness;
use serde_json::json;

#[tokio::test]
async fn api_routes_ignore_literal_case_and_keep_parameters_and_authorization() {
    let h = harness();
    let spaces = h.seed_spaces();
    let token = h.token_for(1);
    let headers = [("x-space-id", spaces.default.to_string())];
    let headers_ref = [(headers[0].0, headers[0].1.as_str())];
    let created = h.call("POST", "/API/V1/nOtEfOlDeR", Some(&token), &headers_ref, Some(json!({"name":"資料夾"}))).await;
    assert_eq!(created.status, 200, "{}", created.body);
    let list = h.call("GET", "/api/V1/notefolder", Some(&token), &headers_ref, None).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json()[0]["name"], "資料夾");
    let denied = h.get_with("/API/V1/NoTe", None).await;
    assert_eq!(denied.status, 401);
    let unknown = h.get_with("/api/v1/no-such-route", None).await;
    assert_eq!(unknown.status, 404);
}

#[tokio::test]
async fn chat_identifier_is_not_lowercased() {
    let h = harness();
    let spaces = h.seed_spaces();
    let token = h.token_for(1);
    let space = spaces.default.to_string();
    let headers = [("x-space-id", space.as_str())];
    let created = h.call("POST", "/api/v1/Chat", Some(&token), &headers, Some(json!({"question":"question"}))).await;
    assert_eq!(created.status, 200, "{}", created.body);
    let id = created.json()["chatID"].as_str().unwrap().to_owned();
    let result = h.call("GET", &format!("/API/V1/cHaT/{id}"), Some(&token), &headers, None).await;
    assert_eq!(result.status, 200, "{}", result.body);
    assert!(!result.json().as_array().unwrap().is_empty());
}
