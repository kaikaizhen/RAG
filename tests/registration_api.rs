//! 自行註冊與信箱驗證。

mod common;

use std::sync::atomic::Ordering;

use axum::http::StatusCode;
use common::*;
use serde_json::json;

const PASSWORD: &str = "correct-horse-battery";

#[allow(dead_code)]
mod vectors {
    include!("../src/registration/token_vectors.rs");
}
use vectors::{DISTINCT, EXPIRED, LEGACY_NOW};

fn email() -> String {
    format!("user-{}@example.com", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())
}

async fn register(h: &Harness, account: &str) -> Response {
    h.post("/api/v1/Auth/Register", json!({ "Account": account, "Password": PASSWORD, "NameZh": "小明" })).await
}

async fn verify(h: &Harness, token: &str) -> Response {
    h.post("/api/v1/Auth/VerifyEmail", json!({ "Token": token })).await
}

// ── 註冊：寄驗證信，但還不建立帳號 ─────────────────────────────────────

#[tokio::test]
async fn register_sends_a_verification_mail_but_does_not_create_the_account_yet() {
    let h = registration_harness();
    let e = email();
    let res = register(&h, &e).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!((res.json()["status"].as_str(), res.json()["message"].as_str()), (Some("pending"), Some("若此信箱可以註冊，驗證信已寄出，請到信箱點擊連結完成註冊")));
    assert_eq!(h.mail.count(), 1);
    let mail = h.mail.last();
    assert_eq!((mail.to.clone(), mail.is_html), (vec![e.clone()], true));
    assert!(mail.body.contains("https://web.test/verify-email?token="));
    assert_eq!(h.users.count_by_account(&e), 0, "點連結之前不存在帳號");
    assert_eq!(h.login(&e, PASSWORD).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_verification_mail_is_branded_and_escapes_the_users_name() {
    let h = registration_harness();
    let res = h.post("/api/v1/Auth/Register", json!({ "Account": email(), "Password": PASSWORD, "NameZh": "<b>小明</b>" })).await;
    assert_eq!(res.status, StatusCode::OK);
    let body = h.mail.last().body;
    assert!(body.contains("src=\"https://web.test/logo-mark.png\"") && body.contains("驗證信箱並啟用帳號"));
    assert_eq!(body.matches("https://web.test/verify-email?token=").count(), 2, "按鈕一次、備用網址一次");
    assert!(!body.contains("<b>小明</b>") && body.contains("&lt;b&gt;小明&lt;/b&gt;"));
}

#[tokio::test]
async fn an_already_registered_email_gets_a_login_mail_without_a_verification_link() {
    let mut users = seed();
    users.push(user(9, "owner@example.com", "x", Some("本人"), "free"));
    let h = harness_full(now_secs(), users, Some(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/verify-email" })), true);
    let res = register(&h, "Owner@Example.com").await;
    assert_eq!((res.status, res.json()["status"].as_str()), (StatusCode::OK, Some("pending")), "回應與一般註冊相同");
    assert_eq!(h.mail.count(), 1);
    let mail = h.mail.last();
    assert_eq!(mail.to, vec!["owner@example.com".to_owned()]);
    assert!(mail.body.contains("href=\"https://web.test/login\"") && !mail.body.contains("verify-email") && !mail.body.contains("token="));
    assert_eq!(mail.subject, "此信箱已註冊 RAGence");
    assert_eq!(h.users.count_by_account("owner@example.com"), 1, "沒有建立第二個帳號");
}

#[tokio::test]
async fn registering_an_existing_email_looks_identical_and_never_touches_the_account() {
    let h = registration_harness();
    let e = email();
    register(&h, &e).await;
    verify(&h, &h.mail.last_token()).await;
    let id = h.login(&e, PASSWORD).await.json()["userID"].as_i64().unwrap() as i32;
    let before = h.users.get(id).unwrap();
    // 過了冷卻期之後，同一信箱再註冊（用不同密碼）
    h.clock.fetch_add(61, Ordering::SeqCst);
    let mails = h.mail.count();
    let attempt = h.post("/api/v1/Auth/Register", json!({ "Account": e, "Password": "attacker-password-1" })).await;
    assert_eq!((attempt.status, attempt.json()["status"].as_str()), (StatusCode::OK, Some("pending")), "回應與一般註冊相同，不會洩漏信箱已註冊");
    assert_eq!(h.mail.count(), mails + 1);
    assert!(!h.mail.last().body.contains("verify-email"), "寄的是「已註冊」通知，沒有驗證連結");
    assert_eq!(before.password, h.users.get(id).unwrap().password, "既有帳號完全沒被動到");
    assert_eq!(h.login(&e, "attacker-password-1").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.login(&e, PASSWORD).await.status, StatusCode::OK);
}

// ── 點連結：這時才建立帳號 ─────────────────────────────────────────────

#[tokio::test]
async fn verify_creates_the_account_with_a_hashed_password_and_its_own_space_then_login_works() {
    let h = registration_harness();
    let e = email();
    register(&h, &e).await;
    let res = verify(&h, &h.mail.last_token()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!((res.json()["status"].as_str(), res.json()["message"].as_str()), (Some("verified"), Some("信箱已驗證，帳號已啟用，請登入")));

    let login = h.login(&e, PASSWORD).await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);
    let id = login.json()["userID"].as_i64().unwrap() as i32;
    let user = h.users.get(id).unwrap();
    assert_eq!((user.manage.as_str(), user.is_active, user.account.as_str()), ("free", true, e.as_str()));
    assert!(user.password.starts_with("pbkdf2-sha512$") && !user.password.contains(PASSWORD));
    assert_eq!(login.json()["name"], "小明");

    let spaces = h.users.spaces_of(id);
    assert_eq!(spaces.len(), 1);
    let (space, membership) = &spaces[0];
    assert_eq!((space.key.as_str(), space.name.as_str()), (format!("u-{id}").as_str(), "小明 的空間"));
    assert_eq!((membership.role.as_str(), membership.is_default, membership.is_active), ("owner", true, true));
}

#[tokio::test]
async fn two_registered_users_get_separate_spaces() {
    let h = registration_harness();
    let mut keys = Vec::new();
    for _ in 0..2 {
        let e = email();
        register(&h, &e).await;
        verify(&h, &h.mail.last_token()).await;
        let id = h.login(&e, PASSWORD).await.json()["userID"].as_i64().unwrap() as i32;
        keys.push(h.users.spaces_of(id)[0].0.key.clone());
    }
    assert_ne!(keys[0], keys[1]);
}

#[tokio::test]
async fn verifying_the_same_link_twice_is_harmless() {
    let h = registration_harness();
    let e = email();
    register(&h, &e).await;
    let token = h.mail.last_token();
    assert_eq!(verify(&h, &token).await.status, StatusCode::OK);
    assert_eq!(verify(&h, &token).await.status, StatusCode::OK);
    assert_eq!(h.users.count_by_account(&e), 1);
    let id = h.login(&e, PASSWORD).await.json()["userID"].as_i64().unwrap() as i32;
    assert_eq!(h.users.spaces_of(id).len(), 1, "不會多建空間");
}

#[tokio::test]
async fn names_fall_back_in_order_and_are_trimmed_and_truncated() {
    let cases = [
        (json!({}), ("alice", "alice", "alice")),
        (json!({ "NameEn": "Al" }), ("Al", "Al", "Al")),
        (json!({ "NameOther": "名前" }), ("名前", "名前", "名前")),
        (json!({ "NameZh": " 小明 ", "NameEn": "Ming" }), ("小明", "Ming", "Ming")),
        (json!({ "NameZh": "  ", "NameEn": "", "NameOther": null }), ("alice", "alice", "alice")),
        (json!({ "NameZh": "甲", "NameEn": "A", "NameOther": "B" }), ("甲", "A", "B")),
    ];
    for (names, (zh, en, other)) in cases {
        let h = registration_harness();
        let mut body = json!({ "Account": "alice@example.com", "Password": PASSWORD });
        body.as_object_mut().unwrap().extend(names.as_object().unwrap().clone());
        assert_eq!(h.post("/api/v1/Auth/Register", body).await.status, StatusCode::OK);
        verify(&h, &h.mail.last_token()).await;
        let u = h.users.get(3).unwrap();
        assert_eq!((u.name_zh.as_deref(), u.name_en.as_deref(), u.name_other.as_deref()), (Some(zh), Some(en), Some(other)), "{names}");
    }
    let h = registration_harness();
    let long = "長".repeat(80);
    h.post("/api/v1/Auth/Register", json!({ "Account": "long@example.com", "Password": PASSWORD, "NameZh": long })).await;
    verify(&h, &h.mail.last_token()).await;
    assert_eq!(h.users.get(3).unwrap().name_zh.unwrap().chars().count(), 50, "名稱最多 50 個字");
}

#[tokio::test]
async fn emails_are_normalized_to_lowercase_and_share_one_cooldown() {
    let h = registration_harness();
    assert_eq!(h.post("/api/v1/Auth/Register", json!({ "Account": "  New.User@Example.COM ", "Password": PASSWORD })).await.status, StatusCode::OK);
    assert_eq!(h.mail.last().to, vec!["new.user@example.com".to_owned()]);
    register(&h, "NEW.USER@example.com").await;
    assert_eq!(h.mail.count(), 1, "大小寫不同仍是同一個信箱，冷卻期內只處理一次");
    verify(&h, &h.mail.last_token()).await;
    assert_eq!(h.users.get(3).unwrap().account, "new.user@example.com");
}

// ── 冷卻、寄信失敗 ─────────────────────────────────────────────────────

#[tokio::test]
async fn the_same_email_within_the_cooldown_sends_only_one_mail_and_can_retry_after_it() {
    let h = registration_harness();
    let e = email();
    register(&h, &e).await;
    let again = register(&h, &e).await;
    assert_eq!(again.status, StatusCode::OK, "回應不變，不洩漏有沒有被冷卻");
    assert_eq!(h.mail.count(), 1);
    h.clock.fetch_add(59, Ordering::SeqCst);
    register(&h, &e).await;
    assert_eq!(h.mail.count(), 1, "59 秒還在冷卻");
    h.clock.fetch_add(2, Ordering::SeqCst);
    register(&h, &e).await;
    assert_eq!(h.mail.count(), 2, "冷卻結束可以再寄");
}

#[tokio::test]
async fn a_mail_failure_returns_503_and_does_not_block_a_retry() {
    let h = registration_harness();
    let e = email();
    h.mail.fail.store(true, Ordering::SeqCst);
    let res = register(&h, &e).await;
    assert_eq!(res.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(res.json()["detail"], "驗證信寄送失敗，請稍後再試");
    h.mail.fail.store(false, Ordering::SeqCst);
    assert_eq!(register(&h, &e).await.status, StatusCode::OK, "失敗不佔用冷卻期，馬上可以重試");
    assert_eq!(h.mail.count(), 1);
}

// ── 輸入驗證 ───────────────────────────────────────────────────────────

#[tokio::test]
async fn invalid_input_is_rejected_and_sends_nothing() {
    let h = registration_harness();
    for (account, password) in [
        ("not-an-email", "long-enough-pw"),
        ("a@b", "long-enough-pw"),
        ("使用者@example.com", "long-enough-pw"),
        ("two@example.com, three@example.com", "long-enough-pw"),
        ("Name <n@example.com>", "long-enough-pw"),
        ("", "long-enough-pw"),
        ("   ", "long-enough-pw"),
        ("ok@example.com", "short"),
        ("ok@example.com", ""),
    ] {
        let res = h.post("/api/v1/Auth/Register", json!({ "Account": account, "Password": password })).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{account:?} / {password:?}");
    }
    let too_long_email = format!("{}@example.com", "a".repeat(250));
    assert_eq!(h.post("/api/v1/Auth/Register", json!({ "Account": too_long_email, "Password": PASSWORD })).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.mail.count(), 0);
}

#[tokio::test]
async fn password_length_is_checked_in_utf16_units_with_documented_messages() {
    let h = registration_harness();
    let post = |pw: String| {
        let h = &h;
        async move { h.post("/api/v1/Auth/Register", json!({ "Account": email(), "Password": pw })).await }
    };
    let short = post("1234567".into()).await;
    assert_eq!((short.status, short.json()["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("密碼長度至少需要 8 個字元")));
    assert_eq!(post("12345678".into()).await.status, StatusCode::OK, "剛好 8 個");
    assert_eq!(post("x".repeat(128)).await.status, StatusCode::OK, "剛好 128 個");
    let long = post("x".repeat(129)).await;
    assert_eq!((long.status, long.json()["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("密碼長度不可超過 128 個字元")));
    assert_eq!(post("🌏".repeat(4)).await.status, StatusCode::OK, "4 個 emoji = 8 個單位");
    assert_eq!(post("🌏".repeat(3)).await.status, StatusCode::BAD_REQUEST, "3 個 emoji = 6 個單位");
}

#[tokio::test]
async fn request_bodies_are_validated() {
    let h = registration_harness();
    for body in [json!({}), json!({ "Account": "a@example.com" }), json!({ "Password": PASSWORD }), json!({ "Account": null, "Password": PASSWORD })] {
        assert_eq!(h.post("/api/v1/Auth/Register", body.clone()).await.status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(h.post("/api/v1/Auth/VerifyEmail", json!({})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.mail.count(), 0);
}

// ── 連結 ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn bad_tokens_are_rejected_and_never_create_an_account() {
    let h = registration_harness();
    for token in ["", "garbage", "aaaa.bbbb", &"A".repeat(3000)] {
        let res = verify(&h, token).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{token:?}");
        assert_eq!(res.json()["detail"], "驗證連結無效或已過期，請重新註冊");
    }
    let e = email();
    register(&h, &e).await;
    let token = h.mail.last_token();
    let mut tampered = token.clone();
    let mid = tampered.len() / 2;
    tampered.replace_range(mid..mid + 1, if &token[mid..mid + 1] == "A" { "B" } else { "A" });
    assert_eq!(verify(&h, &tampered).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.users.count_by_account(&e), 0);
}

#[tokio::test]
async fn an_expired_link_is_rejected() {
    let h = registration_harness();
    let e = email();
    register(&h, &e).await;
    let token = h.mail.last_token();
    h.clock.fetch_add(24 * 3600 + 1, Ordering::SeqCst);
    assert_eq!(verify(&h, &token).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.users.count_by_account(&e), 0);
}

#[tokio::test]
async fn links_issued_by_the_legacy_system_before_the_migration_still_work() {
    let h = harness_full(LEGACY_NOW, seed(), Some(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/verify-email" })), true);
    assert_eq!(verify(&h, DISTINCT).await.status, StatusCode::OK);
    let u = h.users.get(3).unwrap();
    assert_eq!((u.account.as_str(), u.name_zh.as_deref(), u.name_en.as_deref(), u.name_other.as_deref()), ("new.user@example.com", Some("小明"), Some("Ming"), Some("명")));
    assert_eq!(u.password, "pbkdf2-sha512$210000$fjH5YQeItpbyM89tY7hZsA==$MYHuuce25PSYfPV1Drubju6u/biQWpcHsOww8grAKX4=");
    assert_eq!(h.login("new.user@example.com", "P@ss 密碼").await.status, StatusCode::OK, "舊系統寄出的連結建立的帳號，密碼照樣能登入");
    assert_eq!(verify(&h, EXPIRED).await.status, StatusCode::BAD_REQUEST, "舊系統寄出的過期連結");
    assert_eq!(h.users.count_by_account("old@example.com"), 0);
}

#[tokio::test]
async fn a_registration_link_is_not_usable_as_an_access_token() {
    let h = registration_harness();
    register(&h, &email()).await;
    assert_eq!(h.me(Some(&h.mail.last_token())).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_verification_link_uses_an_ampersand_when_the_base_url_already_has_a_query() {
    let h = harness_full(now_secs(), seed(), Some(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/verify?lang=zh" })), true);
    register(&h, &email()).await;
    let body = h.mail.last().body;
    assert!(body.contains("https://web.test/verify?lang=zh&amp;token="), "網址在信裡會被 HTML 跳脫，& 變成 &amp;");
    assert!(!body.contains("?lang=zh?token"));
}

// ── 關閉與設定 ─────────────────────────────────────────────────────────

#[tokio::test]
async fn registration_is_closed_unless_explicitly_enabled_and_mail_is_configured() {
    for h in [harness(), harness_full(now_secs(), seed(), Some(json!({ "Enabled": false, "VerifyUrlBase": "https://web.test/v" })), true)] {
        let r = register(&h, &email()).await;
        assert_eq!((r.status, r.json()["detail"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("目前未開放註冊")));
        assert_eq!(verify(&h, "x").await.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(h.mail.count(), 0);
    }
}

#[test]
fn enabling_registration_without_mail_or_with_a_bad_url_fails_at_startup() {
    let build = |registration: serde_json::Value, mailer: bool| {
        let mut config = lib_app::lib_config::Configuration::new();
        config.set("Jwt:SigningKey", KEY);
        config.add_json_str(&json!({ "Registration": registration }).to_string()).unwrap();
        let repo = std::sync::Arc::new(rag::db::user::InMemoryUserRepository::default());
        let mail: Option<std::sync::Arc<dyn rag::registration::mailer::Mailer>> = mailer.then(|| std::sync::Arc::new(FakeMailer::default()) as _);
        rag::build_state(&config, std::path::Path::new("."), rag::Dependencies { users: repo.clone(), spaces: repo, qa: std::sync::Arc::new(rag::db::qa::InMemoryQaTypeRepository::default()), questions: std::sync::Arc::new(rag::db::question::InMemoryQuestionRepository::default()), chats: std::sync::Arc::new(rag::db::chat::InMemoryChatRepository::default()), notes: std::sync::Arc::new(rag::db::note::InMemoryNoteRepository::default()), webhooks: std::sync::Arc::new(rag::webhook::repository::MemoryRepository::default()), webhook_sender: std::sync::Arc::new(rag::webhook::service::HttpSender), api_tokens: std::sync::Arc::new(rag::api_token::repository::MemoryRepository::default()), gateway: std::sync::Arc::new(rag::rag::HttpRagGateway::new(Default::default()).unwrap()), mailer: mail, clock: rag::system_clock() }).map(|_| ())
    };
    assert!(build(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/v" }), true).is_ok());
    assert!(build(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/v" }), false).unwrap_err().to_string().contains("寄信"));
    assert!(build(json!({ "Enabled": true, "VerifyUrlBase": "not a url" }), true).unwrap_err().to_string().contains("VerifyUrlBase"));
    assert!(build(json!({ "Enabled": false }), false).is_ok(), "關閉時不要求其他設定");
}

#[tokio::test]
async fn anonymous_user_creation_through_other_endpoints_stays_closed() {
    let h = registration_harness();
    let res = h.post("/api/v1/User", json!({ "Account": "x@example.com", "Password": PASSWORD })).await;
    assert!(matches!(res.status, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED), "{}", res.status);
    assert_eq!(h.users.count_by_account("x@example.com"), 0);
}

// ── 流量上限 ───────────────────────────────────────────────────────────

#[tokio::test]
async fn register_is_limited_to_30_requests_per_minute_across_all_clients() {
    let h = registration_harness();
    let mut statuses = Vec::new();
    for i in 0..32 {
        // 不同信箱，所以不會被「同信箱冷卻」擋下；這裡測的是全域的流量上限
        statuses.push(h.post("/api/v1/Auth/Register", json!({ "Account": format!("rate-{i}@example.com"), "Password": PASSWORD })).await);
    }
    assert!(statuses[..30].iter().all(|r| r.status == StatusCode::OK));
    assert_eq!(statuses[30].status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(statuses[31].status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(h.mail.count(), 30, "被限制的請求不會寄信");
}
