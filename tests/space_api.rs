//! 空間：列出、建立、重新命名、目前空間（含空間內容的解析規則）。

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

fn harness_with_spaces() -> (Harness, Spaces) {
    let h = harness();
    let s = h.seed_spaces();
    (h, s)
}

async fn get_current(h: &Harness, user: i32, headers: &[(&str, &str)]) -> Response {
    let t = h.token_for(user);
    h.call("GET", "/api/v1/Space/current", Some(&t), headers, None).await
}

fn error_of(r: &Response) -> String {
    r.json()["error"].as_str().unwrap_or_default().to_owned()
}

// ── 認證 ───────────────────────────────────────────────────────────

#[tokio::test]
async fn unauthenticated_requests_are_401_with_an_error_body_even_with_a_space_hint() {
    let (h, s) = harness_with_spaces();
    let hint = s.default.to_string();
    for token in [None, Some("not-a-jwt")] {
        for path in ["/api/v1/Space/current", "/api/v1/Space"] {
            let r = h.call("GET", path, token, &[("x-space-id", &hint)], None).await;
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{path} {token:?}");
            assert_eq!(error_of(&r), "Unauthorized");
        }
    }
}

#[tokio::test]
async fn the_401_challenge_carries_www_authenticate_bearer() {
    let (h, _) = harness_with_spaces();
    let res = h.get_with("/api/v1/Space", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.headers["www-authenticate"], "Bearer");
}

// ── 空間清單 ───────────────────────────────────────────────────────

#[tokio::test]
async fn the_space_list_contains_only_valid_memberships_in_id_order() {
    let (h, s) = harness_with_spaces();
    let t = h.token_for(1);
    let r = h.call("GET", "/api/v1/Space", Some(&t), &[], None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let ids: Vec<i64> = r.json().as_array().unwrap().iter().map(|v| v["spaceID"].as_i64().unwrap()).collect();
    assert_eq!(ids, [s.default as i64, s.second as i64], "停用的空間、停用的成員資格、未知角色都不列出");
    let first = &r.json()[0];
    let mut keys: Vec<&str> = first.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["isDefault", "key", "name", "role", "spaceID"]);
    assert_eq!((first["key"].as_str(), first["name"].as_str(), first["role"].as_str(), first["isDefault"].as_bool()), (Some("default"), Some("預設空間"), Some("member"), Some(true)));
}

#[tokio::test]
async fn account_endpoints_work_without_any_membership_and_never_leak_other_peoples_spaces() {
    let (h, _) = harness_with_spaces();
    let t = h.token_for(99);
    let r = h.call("GET", "/api/v1/Space", Some(&t), &[], None).await;
    assert_eq!((r.status, r.body.as_str()), (StatusCode::OK, "[]"), "沒有任何空間的使用者：空清單，不是錯誤");
    let r = h.call("GET", "/api/v1/Space", Some(&h.token_for(2)), &[], None).await;
    assert!(!r.body.contains("second") && !r.body.contains("第二個空間"));
}

// ── 目前空間 ───────────────────────────────────────────────────────

#[tokio::test]
async fn no_hint_uses_the_account_default_space() {
    let (h, s) = harness_with_spaces();
    let r = get_current(&h, 1, &[]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let j = r.json();
    assert_eq!((j["spaceID"].as_i64(), j["key"].as_str(), j["role"].as_str()), (Some(s.default as i64), Some("default"), Some("member")));
    assert_eq!(j["permissions"], json!(["knowledge.read", "knowledge.write", "space.read"]), "權限依字串排序");
    assert_eq!((&j["repositoryID"], &j["projectID"]), (&Value::Null, &Value::Null));
}

#[tokio::test]
async fn the_same_account_can_switch_between_membership_spaces() {
    let (h, s) = harness_with_spaces();
    let second = s.second.to_string();
    let r = get_current(&h, 1, &[("X-Space-Id", &second)]).await;
    let j = r.json();
    assert_eq!((j["spaceID"].as_i64(), j["role"].as_str()), (Some(s.second as i64), Some("owner")));
    assert_eq!(j["permissions"], json!(["knowledge.read", "knowledge.write", "space.manage", "space.read"]));
    assert_eq!(get_current(&h, 1, &[]).await.json()["spaceID"], s.default, "不帶標頭仍是預設");
}

#[tokio::test]
async fn a_single_membership_is_used_without_a_hint() {
    let h = harness();
    let only = h.users.add_space("solo", "唯一", true);
    h.users.add_membership(1, only, "viewer", true, false);
    let r = get_current(&h, 1, &[]).await;
    assert_eq!((r.status, r.json()["spaceID"].as_i64(), r.json()["role"].as_str()), (StatusCode::OK, Some(only as i64), Some("viewer")), "即使不是預設也用它");
}

#[tokio::test]
async fn unauthorized_space_selections_are_403() {
    let (h, s) = harness_with_spaces();
    for id in [s.not_member, s.inactive_space, s.inactive_membership, s.unknown_role, 999] {
        let r = get_current(&h, 1, &[("x-space-id", &id.to_string())]).await;
        assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::FORBIDDEN, "Forbidden space"), "{id}");
    }
}

#[tokio::test]
async fn no_membership_returns_403_and_never_falls_back_to_a_default_space() {
    let (h, _) = harness_with_spaces();
    let r = get_current(&h, 99, &[]).await;
    assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::FORBIDDEN, "Forbidden space"));
    let default = h.users.add_space("elsewhere", "x", true);
    h.users.add_membership(2, default, "owner", true, true);
    let r = get_current(&h, 99, &[("x-space-id", &default.to_string())]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "別人的預設空間不能拿來用");
}

#[tokio::test]
async fn multiple_memberships_without_a_unique_default_require_a_selection() {
    let h = harness();
    for key in ["a", "b"] {
        let id = h.users.add_space(key, key, true);
        h.users.add_membership(1, id, "member", true, false);
    }
    let r = get_current(&h, 1, &[]).await;
    assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::FORBIDDEN, "Space selection required"));
}

#[tokio::test]
async fn repository_or_project_selection_is_rejected_without_an_authority_source() {
    let (h, s) = harness_with_spaces();
    let ok = s.default.to_string();
    for headers in [vec![("x-repository-id", "repo-1")], vec![("x-project-id", "proj-1")], vec![("x-space-id", ok.as_str()), ("x-repository-id", "r"), ("x-project-id", "p")]] {
        let r = get_current(&h, 1, &headers).await;
        assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::FORBIDDEN, "Forbidden resource scope"), "{headers:?}");
    }
    assert_eq!(get_current(&h, 1, &[("x-repository-id", ""), ("x-project-id", "")]).await.status, StatusCode::OK, "空字串視為沒指定");
}

#[tokio::test]
async fn malformed_or_repeated_space_hints_are_400() {
    let (h, _) = harness_with_spaces();
    for hint in ["abc", "0", "-1", " 100", "+1", "1.5", ""] {
        let r = get_current(&h, 1, &[("x-space-id", hint)]).await;
        assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::BAD_REQUEST, "Invalid space selection"), "{hint:?}");
    }
    let r = get_current(&h, 1, &[("x-space-id", "1"), ("x-space-id", "2")]).await;
    assert_eq!((r.status, error_of(&r).as_str()), (StatusCode::BAD_REQUEST, "Invalid space selection"));
}

#[tokio::test]
async fn query_and_body_space_ids_cannot_override_the_resolved_context() {
    let (h, s) = harness_with_spaces();
    let t = h.token_for(1);
    let r = h.call("GET", &format!("/api/v1/Space/current?spaceId={}&SpaceID={}", s.second, s.second), Some(&t), &[], None).await;
    assert_eq!(r.json()["spaceID"], s.default, "查詢字串的空間編號被忽略");
    let r = h.call("GET", "/api/v1/Space/current", Some(&t), &[], Some(json!({ "spaceID": s.second }))).await;
    assert_eq!(r.json()["spaceID"], s.default, "請求內容的空間編號被忽略");
}

#[tokio::test]
async fn a_forged_token_for_a_user_without_spaces_gets_403_not_data() {
    let (h, _) = harness_with_spaces();
    let r = get_current(&h, 1000, &[]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ── 建立 ───────────────────────────────────────────────────────────

#[tokio::test]
async fn creating_a_space_makes_the_creator_its_owner_without_changing_the_default() {
    let (h, s) = harness_with_spaces();
    let t = h.token_for(1);
    let r = h.call("POST", "/api/v1/Space", Some(&t), &[], Some(json!({ "name": "  研究筆記  " }))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let j = r.json();
    assert_eq!((j["name"].as_str(), j["role"].as_str(), j["isDefault"].as_bool()), (Some("研究筆記"), Some("owner"), Some(false)));
    assert!(j["key"].as_str().unwrap().starts_with("t-"));
    let list = h.call("GET", "/api/v1/Space", Some(&t), &[], None).await.json();
    assert_eq!(list.as_array().unwrap().len(), 3);
    let defaults: Vec<i64> = list.as_array().unwrap().iter().filter(|v| v["isDefault"] == true).map(|v| v["spaceID"].as_i64().unwrap()).collect();
    assert_eq!(defaults, [s.default as i64]);
}

#[tokio::test]
async fn the_new_space_is_usable_and_isolated_from_other_users() {
    let (h, _) = harness_with_spaces();
    let created = h.call("POST", "/api/v1/Space", Some(&h.token_for(1)), &[], Some(json!({ "name": "團隊" }))).await.json();
    let id = created["spaceID"].as_i64().unwrap().to_string();
    let r = get_current(&h, 1, &[("x-space-id", &id)]).await;
    assert_eq!((r.status, r.json()["role"].as_str()), (StatusCode::OK, Some("owner")));
    assert_eq!(get_current(&h, 2, &[("x-space-id", &id)]).await.status, StatusCode::FORBIDDEN, "別的使用者不是成員");
    assert!(!h.call("GET", "/api/v1/Space", Some(&h.token_for(2)), &[], None).await.body.contains("團隊"));
}

#[tokio::test]
async fn space_names_are_validated() {
    let (h, _) = harness_with_spaces();
    let t = h.token_for(1);
    for name in ["", "   ", &"a".repeat(101)] {
        let r = h.call("POST", "/api/v1/Space", Some(&t), &[], Some(json!({ "name": name }))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{name:?}");
        assert_eq!(r.json()["detail"], "空間名稱必須是 1–100 個字");
    }
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&t), &[], Some(json!({ "name": "a".repeat(100) }))).await.status, StatusCode::OK);
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&t), &[], Some(json!({}))).await.status, StatusCode::BAD_REQUEST, "缺少 name");
}

#[tokio::test]
async fn each_user_can_own_a_limited_number_of_spaces() {
    let h = harness_full(now_secs(), seed(), None, false);
    for i in 0..10 {
        let id = h.users.add_space(&format!("seed-{i}"), &format!("s{i}"), true);
        h.users.add_membership(1, id, "owner", true, false);
    }
    let r = h.call("POST", "/api/v1/Space", Some(&h.token_for(1)), &[], Some(json!({ "name": "超過上限" }))).await;
    assert_eq!((r.status, r.json()["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("最多只能擁有 10 個空間")));
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&h.token_for(2)), &[], Some(json!({ "name": "B 的空間" }))).await.status, StatusCode::OK, "別人的額度不受影響");
}

#[tokio::test]
async fn only_a_login_session_can_create_or_rename_spaces() {
    let (h, s) = harness_with_spaces();
    for token in [None, Some("not-a-jwt"), Some("rag_pat_0123456789abcdef")] {
        let create = h.call("POST", "/api/v1/Space", token, &[], Some(json!({ "name": "x" }))).await;
        assert_eq!(create.status, StatusCode::UNAUTHORIZED, "{token:?}");
        let rename = h.call("PUT", &format!("/api/v1/Space/{}", s.default), token, &[], Some(json!({ "name": "x" }))).await;
        assert_eq!(rename.status, StatusCode::UNAUTHORIZED, "{token:?}");
    }
    // refresh token 也不是登入權杖
    let (_, refresh) = h.tokens.issue("1").unwrap();
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&refresh), &[], Some(json!({ "name": "x" }))).await.status, StatusCode::UNAUTHORIZED);
}

// ── 重新命名 ───────────────────────────────────────────────────────

#[tokio::test]
async fn only_the_owner_can_rename_and_other_peoples_spaces_look_nonexistent() {
    let (h, _) = harness_with_spaces();
    let (a, b) = (h.token_for(1), h.token_for(2));
    let mine = h.call("POST", "/api/v1/Space", Some(&a), &[], Some(json!({ "name": "舊名" }))).await.json()["spaceID"].as_i64().unwrap();
    let renamed = h.call("PUT", &format!("/api/v1/Space/{mine}"), Some(&a), &[], Some(json!({ "name": "新名" }))).await;
    assert_eq!((renamed.status, renamed.json()["name"].as_str(), renamed.json()["role"].as_str()), (StatusCode::OK, Some("新名"), Some("owner")));
    assert_eq!(h.call("PUT", &format!("/api/v1/Space/{mine}"), Some(&b), &[], Some(json!({ "name": "被改" }))).await.status, StatusCode::NOT_FOUND, "不是成員：不知道這個空間存在");
    h.users.add_membership(2, mine as i32, "member", true, false);
    let r = h.call("PUT", &format!("/api/v1/Space/{mine}"), Some(&b), &[], Some(json!({ "name": "被改" }))).await;
    assert_eq!((r.status, r.json()["detail"].as_str()), (StatusCode::FORBIDDEN, Some("只有空間的擁有者可以重新命名")));
    assert_eq!(h.users.space(mine as i32).unwrap().name, "新名");
}

#[tokio::test]
async fn rename_validates_the_name_and_the_id() {
    let (h, s) = harness_with_spaces();
    let t = h.token_for(1);
    let path = format!("/api/v1/Space/{}", s.second);
    assert_eq!(h.call("PUT", &path, Some(&t), &[], Some(json!({ "name": "" }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.call("PUT", "/api/v1/Space/abc", Some(&t), &[], Some(json!({ "name": "x" }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.call("PUT", "/api/v1/Space/99999", Some(&t), &[], Some(json!({ "name": "x" }))).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.users.space(s.second).unwrap().name, "第二個空間", "失敗的請求不改名稱");
}

// ── 流量上限 ───────────────────────────────────────────────────────

#[tokio::test]
async fn creating_spaces_is_rate_limited_per_user() {
    let h = harness_full(now_secs(), seed(), None, false);
    let (a, b) = (h.token_for(1), h.token_for(2));
    for i in 0..5 {
        let r = h.call("POST", "/api/v1/Space", Some(&a), &[], Some(json!({ "name": format!("a{i}") }))).await;
        assert_eq!(r.status, StatusCode::OK, "第 {} 個", i + 1);
    }
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&a), &[], Some(json!({ "name": "a6" }))).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(h.call("POST", "/api/v1/Space", Some(&b), &[], Some(json!({ "name": "b1" }))).await.status, StatusCode::OK, "每個使用者各自計數");
    // 只限制建立；列出與重新命名不受影響
    assert_eq!(h.call("GET", "/api/v1/Space", Some(&a), &[], None).await.status, StatusCode::OK);
}

#[tokio::test]
async fn the_create_limit_can_be_configured() {
    let mut config = lib_app::lib_config::Configuration::new();
    config.set("Jwt:SigningKey", KEY);
    config.set("SpaceManagement:CreatePerMinute", "2");
    let repo = std::sync::Arc::new(rag::db::user::InMemoryUserRepository::with(seed()));
    let state = rag::build_state(&config, std::path::Path::new("."), rag::Dependencies { users: repo.clone(), spaces: repo, qa: std::sync::Arc::new(rag::db::qa::InMemoryQaTypeRepository::default()), questions: std::sync::Arc::new(rag::db::question::InMemoryQuestionRepository::default()), chats: std::sync::Arc::new(rag::db::chat::InMemoryChatRepository::default()), notes: std::sync::Arc::new(rag::db::note::InMemoryNoteRepository::default()), webhooks: std::sync::Arc::new(rag::webhook::repository::MemoryRepository::default()), webhook_sender: std::sync::Arc::new(rag::webhook::service::HttpSender), api_tokens: std::sync::Arc::new(rag::api_token::repository::MemoryRepository::default()), gateway: std::sync::Arc::new(rag::rag::HttpRagGateway::new(Default::default()).unwrap()), mailer: None, clock: rag::system_clock() }).unwrap();
    let t = state.tokens.issue("1").unwrap().0;
    let app = rag::routes(state);
    let post = |name: &'static str| {
        let (app, t) = (app.clone(), t.clone());
        async move {
            let req = axum::http::Request::post("/api/v1/Space").header("authorization", format!("Bearer {t}")).header("content-type", "application/json").body(axum::body::Body::from(json!({ "name": name }).to_string())).unwrap();
            tower::ServiceExt::oneshot(app, req).await.unwrap().status()
        }
    };
    assert_eq!((post("1").await, post("2").await, post("3").await), (StatusCode::OK, StatusCode::OK, StatusCode::TOO_MANY_REQUESTS));
}

#[tokio::test]
async fn the_create_limit_rejects_invalid_configuration_at_startup() {
    let mut config = lib_app::lib_config::Configuration::new();
    config.set("Jwt:SigningKey", KEY);
    for bad in ["abc", "0", "-1"] {
        config.set("SpaceManagement:CreatePerMinute", bad);
        let repo = std::sync::Arc::new(rag::db::user::InMemoryUserRepository::default());
        assert!(rag::build_state(&config, std::path::Path::new("."), rag::Dependencies { users: repo.clone(), spaces: repo, qa: std::sync::Arc::new(rag::db::qa::InMemoryQaTypeRepository::default()), questions: std::sync::Arc::new(rag::db::question::InMemoryQuestionRepository::default()), chats: std::sync::Arc::new(rag::db::chat::InMemoryChatRepository::default()), notes: std::sync::Arc::new(rag::db::note::InMemoryNoteRepository::default()), webhooks: std::sync::Arc::new(rag::webhook::repository::MemoryRepository::default()), webhook_sender: std::sync::Arc::new(rag::webhook::service::HttpSender), api_tokens: std::sync::Arc::new(rag::api_token::repository::MemoryRepository::default()), gateway: std::sync::Arc::new(rag::rag::HttpRagGateway::new(Default::default()).unwrap()), mailer: None, clock: rag::system_clock() }).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_user_registered_through_the_email_flow_can_see_their_personal_space() {
    let h = registration_harness();
    h.post("/api/v1/Auth/Register", json!({ "Account": "new@example.com", "Password": "correct-horse-battery", "NameZh": "新人" })).await;
    h.post("/api/v1/Auth/VerifyEmail", json!({ "Token": h.mail.last_token() })).await;
    let login = h.login("new@example.com", "correct-horse-battery").await.json();
    let list = h.call("GET", "/api/v1/Space", login["accessToken"].as_str(), &[], None).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!((list[0]["name"].as_str(), list[0]["role"].as_str(), list[0]["isDefault"].as_bool()), (Some("新人 的空間"), Some("owner"), Some(true)));
    let current = h.call("GET", "/api/v1/Space/current", login["accessToken"].as_str(), &[], None).await.json();
    assert_eq!(current["key"].as_str().unwrap(), format!("u-{}", login["userID"]));
}
