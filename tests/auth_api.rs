//! 登入、換發與目前使用者的行為。

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::json;

// 既有系統簽發的真實資料（金鑰見 `common::KEY`）
const LEGACY_HASH_FOR_PASSWORD: &str = "pbkdf2-sha512$210000$fjH5YQeItpbyM89tY7hZsA==$MYHuuce25PSYfPV1Drubju6u/biQWpcHsOww8grAKX4=";
const LEGACY_PASSWORD: &str = "P@ss 密碼";
const LEGACY_ACCESS: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJodHRwOi8vc2NoZW1hcy54bWxzb2FwLm9yZy93cy8yMDA1LzA1L2lkZW50aXR5L2NsYWltcy9uYW1laWRlbnRpZmllciI6IjQyIiwianRpIjoiNTM3NWE3ZTctZTlkNS00OWEzLTk5NTEtNDM1Y2M4NjEwM2I1IiwidG9rZW5fdXNlIjoiYWNjZXNzIiwibmJmIjoxNzk3MDA4NDQzLCJleHAiOjE3OTcwMTkyNDMsImlzcyI6IkthaWthaSIsImF1ZCI6IkF1ZGllbmNlIn0.rzf7pFfkg18CeUmPHtQdpSrsOdHhegiUF8RmgeqmKI8";
const LEGACY_REFRESH: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJodHRwOi8vc2NoZW1hcy54bWxzb2FwLm9yZy93cy8yMDA1LzA1L2lkZW50aXR5L2NsYWltcy9uYW1laWRlbnRpZmllciI6IjQyIiwianRpIjoiYjIyN2FmM2MtNjZiYi00MjgxLWFjOTctNmY0ODhjMTQzZjczIiwidG9rZW5fdXNlIjoicmVmcmVzaCIsIm5iZiI6MTc5NzAwODQ0MywiZXhwIjoxNzk5NjAwNDQzLCJpc3MiOiJLYWlrYWkiLCJhdWQiOiJBdWRpZW5jZSJ9.Lp8P12RYgb5Wn-xsW_4xptrGd1yCgiw7hoGX_jzm8iQ";
const LEGACY_NBF: i64 = 1_797_008_443;

// ── 登入 ────────────────────────────────────────────────────────────

#[tokio::test]
async fn login_is_anonymous_and_issues_a_usable_access_token_but_not_a_usable_refresh_token() {
    let h = harness();
    let res = h.login("userA", "passA").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let j = res.json();
    // 回應欄位名稱與型別：userID、name、accessToken、refreshToken、manage
    assert_eq!((j["userID"].as_i64(), j["name"].as_str(), j["manage"].as_str()), (Some(1), Some("甲"), Some("free")));
    let (access, refresh) = (j["accessToken"].as_str().unwrap(), j["refreshToken"].as_str().unwrap());
    assert_eq!(h.me(Some(access)).await.status, StatusCode::OK);
    assert_eq!(h.me(Some(refresh)).await.status, StatusCode::UNAUTHORIZED, "refresh token 不能當 access token");
    assert_eq!(h.me(Some(access)).await.body, "1");
    let mut keys: Vec<&str> = j.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["accessToken", "manage", "name", "refreshToken", "userID"]);
}

#[tokio::test]
async fn login_with_the_wrong_password_or_unknown_account_is_401_with_the_same_message() {
    let h = harness();
    let wrong = h.login("userA", "nope").await;
    let unknown = h.login("nobody", "passA").await;
    for r in [&wrong, &unknown] {
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert_eq!(r.content_type.as_deref(), Some("application/problem+json"));
        assert_eq!(r.json()["detail"], "登入失敗");
    }
    assert_eq!(wrong.json()["detail"], unknown.json()["detail"], "不能讓人從訊息分辨帳號是否存在");
    assert_eq!(h.login("userA", "").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.login("", "").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.login("userA", &"x".repeat(129)).await.status, StatusCode::UNAUTHORIZED, "過長的密碼直接拒絕");
}

#[tokio::test]
async fn legacy_plaintext_passwords_are_upgraded_to_a_hash_on_the_first_successful_login() {
    let h = harness();
    assert_eq!(h.users.get(1).unwrap().password, "passA");
    assert_eq!(h.login("userA", "wrong").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.users.get(1).unwrap().password, "passA", "登入失敗不升級");
    assert_eq!(h.login("userA", "passA").await.status, StatusCode::OK);
    let upgraded = h.users.get(1).unwrap().password;
    assert!(upgraded.starts_with("pbkdf2-sha512$210000$"), "{upgraded}");
    assert_eq!(h.users.get(2).unwrap().password, "passB", "別人的密碼不動");
    // 升級之後用同一組密碼仍能登入，而且不會再次改寫
    assert_eq!(h.login("userA", "passA").await.status, StatusCode::OK);
    assert_eq!(h.users.get(1).unwrap().password, upgraded);
    assert_eq!(h.login("userA", "passB").await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn hashes_written_by_the_legacy_system_verify_and_are_left_alone() {
    let h = harness_at(now_secs(), vec![user(7, "legacy@example.com", LEGACY_HASH_FOR_PASSWORD, None, "free")]);
    let res = h.login("legacy@example.com", LEGACY_PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.json()["name"], "", "沒有中文名稱時是空字串");
    assert_eq!(h.users.get(7).unwrap().password, LEGACY_HASH_FOR_PASSWORD, "已是目前格式，不重寫");
    assert_eq!(h.login("legacy@example.com", "other").await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn accounts_match_case_insensitively_like_the_database_collation() {
    let h = harness();
    assert_eq!(h.login("USERA", "passA").await.status, StatusCode::OK);
}

#[tokio::test]
async fn request_bodies_are_validated_and_field_names_are_case_insensitive() {
    let h = harness();
    assert_eq!(h.post("/api/v1/Auth/Login", json!({ "account": "userA", "password": "passA" })).await.status, StatusCode::OK, "小寫欄位名稱");
    assert_eq!(h.post("/api/v1/Auth/Login", json!({ "ACCOUNT": "userA", "PASSWORD": "passA" })).await.status, StatusCode::OK);
    for body in [json!({}), json!({ "account": "userA" }), json!({ "account": null, "password": "x" }), json!({ "account": 1, "password": "x" }), json!([])] {
        assert_eq!(h.post("/api/v1/Auth/Login", body.clone()).await.status, StatusCode::BAD_REQUEST, "{body}");
    }
    let r = h.send(axum::http::Request::post("/api/v1/Auth/Login").header("content-type", "text/plain").body(axum::body::Body::from("x")).unwrap()).await;
    assert_eq!(r.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(h.get_with("/api/v1/Auth/Login", None).await.status, StatusCode::METHOD_NOT_ALLOWED);
}

// ── 換發 ────────────────────────────────────────────────────────────

#[tokio::test]
async fn refresh_is_anonymous_and_issues_a_new_usable_session() {
    let h = harness();
    let first = h.login("userA", "passA").await.json();
    h.clock.fetch_add(60, std::sync::atomic::Ordering::SeqCst);
    let res = h.refresh(first["refreshToken"].as_str().unwrap()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let again = res.json();
    assert_eq!((again["userID"].as_i64(), again["name"].as_str()), (Some(1), Some("甲")));
    assert_ne!(again["accessToken"], first["accessToken"]);
    assert_eq!(h.me(again["accessToken"].as_str()).await.status, StatusCode::OK);
    // 換發出來的 refresh token 還能再換發（滑動視窗）
    assert_eq!(h.refresh(again["refreshToken"].as_str().unwrap()).await.status, StatusCode::OK);
}

#[tokio::test]
async fn an_access_token_cannot_be_used_as_a_refresh_token() {
    let h = harness();
    let session = h.login("userA", "passA").await.json();
    assert_eq!(h.refresh(session["accessToken"].as_str().unwrap()).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn forged_or_malformed_refresh_tokens_are_401() {
    let h = harness();
    let now = h.now();
    let other_key = "another-key-another-key-another-key-xx";
    let unsigned = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJleHAiOjk5OTk5OTk5OTl9.";
    for token in ["not-a-jwt", "", "   ", unsigned] {
        assert_eq!(h.refresh(token).await.status, StatusCode::UNAUTHORIZED, "{token:?}");
    }
    let forged = forge(claims(Some("1"), Some("refresh"), now, now, now + 600), other_key);
    assert_eq!(h.refresh(&forged).await.status, StatusCode::UNAUTHORIZED, "金鑰不對");
    let ok = forge(claims(Some("1"), Some("refresh"), now, now, now + 600), KEY);
    assert_eq!(h.refresh(&ok).await.status, StatusCode::OK, "對照組：用對的金鑰簽就會成功");
}

#[tokio::test]
async fn an_expired_refresh_token_is_401() {
    let h = harness();
    let now = h.now();
    let token = forge(claims(Some("1"), Some("refresh"), now, now - 9 * 3600, now - 1), KEY);
    assert_eq!(h.refresh(&token).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refresh_for_a_deleted_account_or_invalid_subject_is_401() {
    let h = harness();
    let now = h.now();
    for subject in ["999", "0", "-1", "abc"] {
        let token = forge(claims(Some(subject), Some("refresh"), now, now, now + 600), KEY);
        assert_eq!(h.refresh(&token).await.status, StatusCode::UNAUTHORIZED, "{subject}");
    }
}

#[tokio::test]
async fn refresh_requests_are_validated() {
    let h = harness();
    assert_eq!(h.post("/api/v1/Auth/Refresh", json!({})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.post("/api/v1/Auth/Refresh", json!({ "refreshToken": null })).await.status, StatusCode::BAD_REQUEST);
}

// ── 既有系統簽發的 token 在這裡仍然有效（遷移時使用者不必重新登入）─────────────

#[tokio::test]
async fn sessions_issued_by_the_legacy_system_keep_working() {
    let h = harness_at(LEGACY_NBF + 60, vec![user(42, "legacy-user", "x", Some("舊"), "free")]);
    assert_eq!(h.me(Some(LEGACY_ACCESS)).await.body, "42");
    assert_eq!(h.me(Some(LEGACY_REFRESH)).await.status, StatusCode::UNAUTHORIZED);
    let res = h.refresh(LEGACY_REFRESH).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!((res.json()["userID"].as_i64(), res.json()["name"].as_str()), (Some(42), Some("舊")));
    assert_eq!(h.refresh(LEGACY_ACCESS).await.status, StatusCode::UNAUTHORIZED, "access 不能換發");
}

// ── 目前使用者（每個受保護端點共用的規則）──────────────────────────────────

#[tokio::test]
async fn missing_or_malformed_tokens_are_401_on_protected_endpoints() {
    let h = harness();
    assert_eq!(h.me(None).await.status, StatusCode::UNAUTHORIZED);
    for t in ["abc", "a.b.c", "", "Bearer"] {
        assert_eq!(h.me(Some(t)).await.status, StatusCode::UNAUTHORIZED, "{t:?}");
    }
    let now = h.now();
    let bad_key = forge(claims(Some("1"), Some("access"), now, now, now + 600), "wrong-key-wrong-key-wrong-key-wrong-key");
    assert_eq!(h.me(Some(&bad_key)).await.status, StatusCode::UNAUTHORIZED);
    // 沒有 Bearer 前綴也不行
    let ok = forge(claims(Some("1"), Some("access"), now, now, now + 600), KEY);
    let r = h.send(axum::http::Request::get("/api/v1/Test/Me").header("authorization", ok.clone()).body(axum::body::Body::empty()).unwrap()).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.me(Some(&ok)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn wrong_issuer_audience_or_expired_tokens_are_401() {
    let h = harness();
    let now = h.now();
    let mut wrong_issuer = claims(Some("1"), Some("access"), now, now, now + 600);
    wrong_issuer["iss"] = "someone-else".into();
    let mut wrong_audience = claims(Some("1"), Some("access"), now, now, now + 600);
    wrong_audience["aud"] = "other".into();
    let expired = claims(Some("1"), Some("access"), now, now - 7200, now - 1);
    let future = claims(Some("1"), Some("access"), now, now + 3600, now + 7200);
    for (name, c) in [("issuer", wrong_issuer), ("audience", wrong_audience), ("expired", expired), ("not yet valid", future)] {
        assert_eq!(h.me(Some(&forge(c, KEY))).await.status, StatusCode::UNAUTHORIZED, "{name}");
    }
}

#[tokio::test]
async fn a_token_without_a_valid_numeric_subject_is_401() {
    let h = harness();
    let now = h.now();
    for subject in [None, Some("abc"), Some("0"), Some("-1"), Some("+1"), Some("1.5"), Some(" 1"), Some("")] {
        let token = forge(claims(subject, Some("access"), now, now, now + 600), KEY);
        assert_eq!(h.me(Some(&token)).await.status, StatusCode::UNAUTHORIZED, "{subject:?}");
    }
}

#[tokio::test]
async fn non_access_tokens_are_401() {
    let h = harness();
    let now = h.now();
    for use_ in [Some("refresh"), None, Some("other")] {
        let token = forge(claims(Some("1"), use_, now, now, now + 600), KEY);
        assert_eq!(h.me(Some(&token)).await.status, StatusCode::UNAUTHORIZED, "{use_:?}");
    }
}

#[tokio::test]
async fn a_valid_token_reaches_the_protected_endpoint_and_carries_the_user_id() {
    let h = harness();
    let now = h.now();
    let token = forge(claims(Some("123"), Some("access"), now, now, now + 600), KEY);
    let r = h.me(Some(&token)).await;
    assert_eq!((r.status, r.body.as_str()), (StatusCode::OK, "123"), "即使這個使用者不存在，驗證只看 token（存在與否由各端點自己決定）");
}

#[tokio::test]
async fn unversioned_and_unknown_routes_do_not_exist() {
    let h = harness();
    for path in ["/api/Auth/Login", "/api/v2/Auth/Login", "/Auth/Login", "/api/v1/Auth/Nope"] {
        let r = h.post(path, json!({ "account": "userA", "password": "passA" })).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn health_is_public() {
    let h = harness();
    assert_eq!(h.get_with("/health", None).await.status, StatusCode::OK);
}
