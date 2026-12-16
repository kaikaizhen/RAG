//! 對真實 MariaDB 的整合測試。預設跳過；要執行請設定 `RAG_TEST_MYSQL`（用完即丟的測試資料庫，**不要指向正式資料庫**，
//! 測試會刪除並重建 `UserCache`、`Space`、`AccountSpace`、`QaType`、`QaItemType`、`Questions`）：
//!
//! ```sh
//! RAG_TEST_MYSQL='Server=127.0.0.1;Port=13306;Database=librs_test;User=root;Password=testpw;CharSet=utf8mb4;' cargo test --test mariadb
//! ```

mod common;

use std::sync::Arc;

use axum::{Router, body::Body, http::Request};
use common::{FakeMailer, KEY};
use lib_app::{
    lib_http::{self, ExceptionHandlingOptions},
    lib_repo::{Db, DbOptions, RepoError},
};
use rag::{
    Dependencies,
    db::{
        qa::{DeleteOutcome, MySqlQaTypeRepository, Names, QaTypeRepository},
        space::MySqlSpaceRepository,
        user::{CreateOutcome, MySqlUserRepository, NewUser, UserRepository},
    },
    registration::mailer::Mailer,
};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn run_script(db: &Db, sql: &str) {
    for statement in sql.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        // 去掉整行註解再執行
        let sql: String = statement.lines().filter(|l| !l.trim_start().starts_with("--")).collect::<Vec<_>>().join("\n");
        if !sql.trim().is_empty() {
            sqlx::query(&sql).execute(db.pool()).await.unwrap();
        }
    }
}

/// 這些測試共用同一組資料表（每個測試開頭都會刪除重建），所以一次只能跑一個。
static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn connect() -> Option<(Db, tokio::sync::MutexGuard<'static, ()>)> {
    let Ok(cs) = std::env::var("RAG_TEST_MYSQL") else {
        eprintln!("略過：未設定 RAG_TEST_MYSQL");
        return None;
    };
    let guard = GATE.lock().await;
    let db = Db::connect(&DbOptions::from_connection_string(&cs).unwrap()).await.unwrap();
    // 先刪有外鍵的表，再重建
    for t in ["ApiToken", "WebhookDelivery", "Webhook", "KnowledgeDraft", "WorkspaceNoteRevision", "NoteLink", "NoteRelation", "NoteTagLink", "NoteTag", "WorkspaceNote", "NoteFolder", "ChatLog", "ChatHeader", "Questions", "QaItemType", "QaType", "AccountSpace", "Space", "UserCache"] {
        sqlx::query(&format!("DROP TABLE IF EXISTS `{t}`")).execute(db.pool()).await.unwrap();
    }
    run_script(&db, include_str!("schema/user_cache.sql")).await;
    run_script(&db, include_str!("schema/space.sql")).await;
    run_script(&db, include_str!("schema/qa.sql")).await;
    run_script(&db, include_str!("schema/chat.sql")).await;
    run_script(&db, include_str!("schema/notes.sql")).await;
    run_script(&db, include_str!("schema/webhooks.sql")).await;
    run_script(&db, include_str!("schema/api_token.sql")).await;
    Some((db, guard))
}

async fn insert(db: &Db, account: &str, password: &str, name_zh: Option<&str>) -> i32 {
    let r = sqlx::query("INSERT INTO UserCache (Account, Password, NameZh, IsActive, Manage) VALUES (?, ?, ?, 1, 'free')")
        .bind(account)
        .bind(password)
        .bind(name_zh)
        .execute(db.pool())
        .await
        .unwrap();
    r.last_insert_id() as i32
}

async fn stored_password(db: &Db, id: i32) -> String {
    sqlx::query_scalar("SELECT Password FROM UserCache WHERE ID = ?").bind(id).fetch_one(db.pool()).await.unwrap()
}

async fn count(db: &Db, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT COUNT(*) FROM `{table}`")).fetch_one(db.pool()).await.unwrap()
}

struct App {
    router: Router,
    mail: Arc<FakeMailer>,
}

fn app(db: &Db, registration: bool) -> App {
    let mail = Arc::new(FakeMailer::default());
    let mut config = lib_app::lib_config::Configuration::new();
    config.set("Jwt:SigningKey", KEY);
    if registration {
        config.add_json_str(r#"{"Registration":{"Enabled":true,"VerifyUrlBase":"https://web.test/verify-email"}}"#).unwrap();
    }
    let state = rag::build_state(
        &config,
        std::path::Path::new("."),
        Dependencies { users: Arc::new(MySqlUserRepository::new(db.clone())), spaces: Arc::new(MySqlSpaceRepository::new(db.clone())), qa: Arc::new(rag::db::qa::MySqlQaTypeRepository::new(db.clone())), questions: Arc::new(rag::db::question::MySqlQuestionRepository::new(db.clone())), chats: Arc::new(rag::db::chat::MySqlChatRepository::new(db.clone())), notes: Arc::new(rag::db::note::MySqlNoteRepository::new(db.clone())), webhooks: Arc::new(rag::webhook::repository::MySqlRepository::new(db.clone())), webhook_sender: Arc::new(rag::webhook::service::HttpSender), api_tokens: Arc::new(rag::api_token::repository::MySqlRepository::new(db.clone())), gateway: Arc::new(rag::rag::HttpRagGateway::new(Default::default()).unwrap()), mailer: registration.then(|| mail.clone() as Arc<dyn Mailer>), clock: rag::system_clock() },
    )
    .unwrap();
    let router = rag::routes(state)
        .layer(lib_http::catch_panic_layer())
        .layer(axum::middleware::from_fn_with_state(Arc::new(ExceptionHandlingOptions::default()), lib_http::exception_handling));
    App { router, mail }
}

impl App {
    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let res = self.router.clone().oneshot(Request::post(path).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = res.status().as_u16();
        (status, serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap_or(Value::Null))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn user_repository_and_the_login_flow_against_real_mariadb() {
    let Some((db, _gate)) = connect().await else { return };
    let repo = MySqlUserRepository::new(db.clone());

    let a = insert(&db, "userA", "passA", Some("甲")).await;
    let b = insert(&db, "userB", "passB", None).await;

    // ── 資料存取 ──
    let user = repo.get_by_account("userA").await.unwrap().unwrap();
    assert_eq!((user.id, user.account.as_str(), user.name_zh.as_deref(), user.manage.as_str(), user.is_active), (a, "userA", Some("甲"), "free", true));
    assert_eq!(repo.get_by_account("USERA").await.unwrap().unwrap().id, a, "帳號比對不分大小寫（資料表的定序）");
    assert!(repo.get_by_account("nobody").await.unwrap().is_none());
    assert_eq!(repo.get_by_id(b).await.unwrap().unwrap().account, "userB");
    assert!(repo.get_by_id(987_654).await.unwrap().is_none());
    assert!(matches!(repo.set_password(987_654, "x").await, Err(RepoError::NotFound)));
    repo.set_password(b, "changed").await.unwrap();
    assert_eq!(stored_password(&db, b).await, "changed");
    assert_eq!(repo.get_by_id(b).await.unwrap().unwrap().name_zh, None, "只改密碼，其他欄位不動");
    assert_eq!(stored_password(&db, a).await, "passA", "別人的密碼不動");
    assert!(sqlx::query("INSERT INTO UserCache (Account, Password, IsActive, Manage) VALUES ('usera', 'x', 1, 'free')").execute(db.pool()).await.is_err(), "帳號不可重複");
    assert!(repo.account_exists("USERA").await.unwrap() && !repo.account_exists("nobody").await.unwrap());

    // ── 整個登入流程（真實資料庫 + 真實的 HTTP 路由）──
    let app = app(&db, false);
    let (status, session) = app.post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passA" })).await;
    assert_eq!((status, session["userID"].as_i64(), session["name"].as_str()), (200, Some(a as i64), Some("甲")), "{session}");
    let upgraded = stored_password(&db, a).await;
    assert!(upgraded.starts_with("pbkdf2-sha512$210000$"), "登入成功後資料庫裡的舊明文被升級: {upgraded}");
    assert_eq!(app.post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passA" })).await.0, 200, "升級後仍可登入");
    assert_eq!(stored_password(&db, a).await, upgraded, "不再重寫");
    assert_eq!(app.post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passB" })).await.0, 401);
    assert_eq!(app.post("/api/v1/Auth/Login", json!({ "Account": "nobody", "Password": "x" })).await.0, 401);
    let (status, again) = app.post("/api/v1/Auth/Refresh", json!({ "RefreshToken": session["refreshToken"] })).await;
    assert_eq!((status, again["userID"].as_i64()), (200, Some(a as i64)));
    sqlx::query("DELETE FROM UserCache WHERE ID = ?").bind(a).execute(db.pool()).await.unwrap();
    assert_eq!(app.post("/api/v1/Auth/Refresh", json!({ "RefreshToken": session["refreshToken"] })).await.0, 401, "帳號被刪除後換發失敗");

    // 非 ASCII 的中文名稱在 latin1 預設的資料表裡也能正確往返（NameZh 欄位是 utf8mb4）
    let c = insert(&db, "userC", "passC", Some("哈囉 🌏")).await;
    assert_eq!(repo.get_by_id(c).await.unwrap().unwrap().name_zh.as_deref(), Some("哈囉 🌏"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn registration_creates_user_space_and_membership_in_one_transaction() {
    let Some((db, _gate)) = connect().await else { return };
    let repo = MySqlUserRepository::new(db.clone());
    let new_user = |account: &str| NewUser { account: account.into(), password_hash: "pbkdf2-sha512$1000$AA==$AA==".into(), name_zh: "小明".into(), name_en: "Ming".into(), name_other: "명".into() };

    // ── 建立：三張表一起寫入 ──
    let CreateOutcome::Created(id) = repo.create_with_personal_space(new_user("new@example.com")).await.unwrap() else { panic!("應該建立成功") };
    let (key, name, active, created): (String, String, bool, String) =
        sqlx::query_as("SELECT s.`Key`, s.Name, s.IsActive, CAST(s.CreateAt AS CHAR) FROM Space s JOIN AccountSpace a ON a.SpaceID = s.ID WHERE a.UserID = ?").bind(id).fetch_one(db.pool()).await.unwrap();
    assert_eq!((key.as_str(), name.as_str(), active), (format!("u-{id}").as_str(), "小明 的空間", true));
    assert!(created.starts_with("20"), "CreateAt 由資料表預設值填入: {created}");
    let (role, default, member_active): (String, bool, bool) = sqlx::query_as("SELECT Role, IsDefault, IsActive FROM AccountSpace WHERE UserID = ?").bind(id).fetch_one(db.pool()).await.unwrap();
    assert_eq!((role.as_str(), default, member_active), ("owner", true, true));
    let u = repo.get_by_id(id).await.unwrap().unwrap();
    // NameEn 與 NameOther 在正式資料庫是 latin1 欄位，非 latin1 的字元（例如韓文）寫入時會變成 `?`；舊版後端面對同一張表也是如此。
    // NameZh 是 utf8mb4，中文名稱不受影響。
    assert_eq!((u.manage.as_str(), u.is_active, u.name_zh.as_deref(), u.name_en.as_deref(), u.name_other.as_deref()), ("free", true, Some("小明"), Some("Ming"), Some("?")));

    // ── 帳號已存在：不留下半套資料 ──
    assert_eq!(repo.create_with_personal_space(new_user("NEW@example.com")).await.unwrap(), CreateOutcome::AlreadyExists, "不分大小寫");
    assert_eq!((count(&db, "UserCache").await, count(&db, "Space").await, count(&db, "AccountSpace").await), (1, 1, 1));

    // ── 交易中途失敗：整個回復，連使用者都不留 ──
    let next: u64 = sqlx::query_scalar("SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'UserCache'").fetch_one(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES (?, 'blocker', 1)").bind(format!("u-{next}")).execute(db.pool()).await.unwrap();
    assert!(repo.create_with_personal_space(new_user("rollback@example.com")).await.is_err(), "空間代號衝突，整個建立失敗");
    assert!(!repo.account_exists("rollback@example.com").await.unwrap(), "使用者也被回復");
    assert_eq!((count(&db, "UserCache").await, count(&db, "AccountSpace").await), (1, 1));
    sqlx::query("DELETE FROM Space WHERE Name = 'blocker'").execute(db.pool()).await.unwrap();

    // ── 同時被建立兩次：只有一組資料，輸的那個得到 AlreadyExists ──
    let results = futures_join(vec![
        tokio::spawn({
            let r = MySqlUserRepository::new(db.clone());
            let u = new_user("race@example.com");
            async move { r.create_with_personal_space(u).await }
        }),
        tokio::spawn({
            let r = MySqlUserRepository::new(db.clone());
            let u = new_user("race@example.com");
            async move { r.create_with_personal_space(u).await }
        }),
    ])
    .await;
    let created = results.iter().filter(|r| matches!(r, Ok(CreateOutcome::Created(_)))).count();
    assert_eq!((created, results.iter().filter(|r| matches!(r, Ok(CreateOutcome::AlreadyExists))).count()), (1, 1), "{results:?}");
    let race_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM UserCache WHERE Account = 'race@example.com'").fetch_one(db.pool()).await.unwrap();
    assert_eq!(race_users, 1);
    assert_eq!((count(&db, "Space").await, count(&db, "AccountSpace").await), (2, 2), "兩個帳號各一個空間，沒有多出來的");

    // 名稱很長時，空間名稱被截斷在欄位長度內
    let long = NewUser { name_zh: "長".repeat(50), ..new_user("long@example.com") };
    let CreateOutcome::Created(long_id) = repo.create_with_personal_space(long).await.unwrap() else { panic!() };
    let space_name: String = sqlx::query_scalar("SELECT s.Name FROM Space s WHERE s.`Key` = ?").bind(format!("u-{long_id}")).fetch_one(db.pool()).await.unwrap();
    assert_eq!(space_name.chars().count(), 54, "50 個字 + ' 的空間'");

    // ── 刪除帳號時成員資格一併移除（外鍵 CASCADE），空間仍在 ──
    sqlx::query("DELETE FROM UserCache WHERE ID = ?").bind(id).execute(db.pool()).await.unwrap();
    let memberships: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM AccountSpace WHERE UserID = ?").bind(id).fetch_one(db.pool()).await.unwrap();
    assert_eq!(memberships, 0);
}

async fn futures_join<T: Send + 'static>(handles: Vec<tokio::task::JoinHandle<T>>) -> Vec<T> {
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_whole_registration_flow_against_real_mariadb() {
    let Some((db, _gate)) = connect().await else { return };
    let app = app(&db, true);

    let (status, body) = app.post("/api/v1/Auth/Register", json!({ "Account": "Flow@Example.com", "Password": "correct-horse-battery", "NameZh": "流程" })).await;
    assert_eq!((status, body["status"].as_str()), (200, Some("pending")));
    assert_eq!(count(&db, "UserCache").await, 0, "點連結之前資料庫裡沒有帳號");
    let token = app.mail.last_token();

    assert_eq!(app.post("/api/v1/Auth/VerifyEmail", json!({ "Token": token })).await.0, 200);
    assert_eq!(app.post("/api/v1/Auth/VerifyEmail", json!({ "Token": token })).await.0, 200, "同一個連結點兩次無害");
    assert_eq!((count(&db, "UserCache").await, count(&db, "Space").await, count(&db, "AccountSpace").await), (1, 1, 1));

    let (status, session) = app.post("/api/v1/Auth/Login", json!({ "Account": "flow@example.com", "Password": "correct-horse-battery" })).await;
    assert_eq!((status, session["name"].as_str(), session["manage"].as_str()), (200, Some("流程"), Some("free")), "{session}");
    let stored: String = sqlx::query_scalar("SELECT Password FROM UserCache WHERE Account = 'flow@example.com'").fetch_one(db.pool()).await.unwrap();
    assert!(stored.starts_with("pbkdf2-sha512$210000$") && !stored.contains("correct-horse"), "{stored}");
    assert_eq!(app.post("/api/v1/Auth/Login", json!({ "Account": "flow@example.com", "Password": "wrong-password" })).await.0, 401);

    // 同時點兩次連結（真的並行）：仍然只有一個帳號與一個空間
    let (status, _) = app.post("/api/v1/Auth/Register", json!({ "Account": "race2@example.com", "Password": "correct-horse-battery" })).await;
    assert_eq!(status, 200);
    let token = app.mail.last_token();
    let (a, b) = tokio::join!(app.post("/api/v1/Auth/VerifyEmail", json!({ "Token": token })), app.post("/api/v1/Auth/VerifyEmail", json!({ "Token": token })));
    assert_eq!((a.0, b.0), (200, 200));
    let race: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM UserCache WHERE Account = 'race2@example.com'").fetch_one(db.pool()).await.unwrap();
    assert_eq!((race, count(&db, "Space").await), (1, 2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn space_repository_against_real_mariadb() {
    use rag::{
        db::space::{CreateSpaceOutcome, RenameOutcome, SpaceRepository},
        space::management::{MAX_OWNED_SPACES, SpaceManagement},
    };
    let Some((db, _gate)) = connect().await else { return };
    let repo = Arc::new(MySqlSpaceRepository::new(db.clone()));
    let a = insert(&db, "a@example.com", "x", Some("甲")).await;
    let b = insert(&db, "b@example.com", "x", Some("乙")).await;

    async fn space(db: &Db, key: &str, name: &str, active: bool) -> i32 {
        sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES (?, ?, ?)").bind(key).bind(name).bind(active).execute(db.pool()).await.unwrap().last_insert_id() as i32
    }
    async fn member(db: &Db, user: i32, space: i32, role: &str, active: bool, default: bool) {
        sqlx::query("INSERT INTO AccountSpace (UserID, SpaceID, Role, IsActive, IsDefault) VALUES (?, ?, ?, ?, ?)").bind(user).bind(space).bind(role).bind(active).bind(default).execute(db.pool()).await.unwrap();
    }

    // ── 成員資格：只列有效的，依空間編號排序 ──
    let first = space(&db, "first", "第一個 🌏", true).await;
    let second = space(&db, "second", "第二個", true).await;
    let off = space(&db, "off", "停用", false).await;
    let others = space(&db, "others", "別人的", true).await;
    member(&db, a, second, "owner", true, false).await;
    member(&db, a, first, "member", true, true).await;
    member(&db, a, off, "member", true, false).await;
    member(&db, b, others, "owner", true, true).await;
    let list = repo.active_memberships(a).await.unwrap();
    let shown: Vec<_> = list.iter().map(|m| (m.space_id, m.space_key.as_str(), m.space_name.as_str(), m.role.as_str(), m.is_default)).collect();
    assert_eq!(shown, [(first, "first", "第一個 🌏", "member", true), (second, "second", "第二個", "owner", false)], "停用的空間不列出；依編號排序；emoji 往返正確");
    assert!(repo.active_memberships(987_654).await.unwrap().is_empty());
    sqlx::query("UPDATE AccountSpace SET IsActive = 0 WHERE UserID = ? AND SpaceID = ?").bind(a).bind(first).execute(db.pool()).await.unwrap();
    assert_eq!(repo.active_memberships(a).await.unwrap().len(), 1, "成員資格停用後不列出");

    // ── 重新命名 ──
    assert!(matches!(repo.rename_space(a, second, "新名字 🌏").await.unwrap(), RenameOutcome::Renamed(m) if m.space_name == "新名字 🌏" && m.role == "owner"));
    let stored: String = sqlx::query_scalar("SELECT Name FROM Space WHERE ID = ?").bind(second).fetch_one(db.pool()).await.unwrap();
    assert_eq!(stored, "新名字 🌏");
    assert_eq!(repo.rename_space(b, second, "被改").await.unwrap(), RenameOutcome::NotFound, "不是成員");
    assert_eq!(repo.rename_space(a, off, "x").await.unwrap(), RenameOutcome::NotFound, "停用的空間");
    assert_eq!(repo.rename_space(a, first, "x").await.unwrap(), RenameOutcome::NotFound, "停用的成員資格");
    member(&db, b, second, "viewer", true, false).await;
    assert_eq!(repo.rename_space(b, second, "被改").await.unwrap(), RenameOutcome::NotOwner);
    let stored: String = sqlx::query_scalar("SELECT Name FROM Space WHERE ID = ?").bind(second).fetch_one(db.pool()).await.unwrap();
    assert_eq!(stored, "新名字 🌏", "沒有權限就完全沒動");

    // ── 建立：owner、非預設、隨機 key；原本的預設不變 ──
    let CreateSpaceOutcome::Created(created) = repo.create_owned_space(b, "團隊", MAX_OWNED_SPACES).await.unwrap() else { panic!() };
    assert!(created.space_key.starts_with("t-") && created.space_key.len() == 14 && created.role == "owner" && !created.is_default, "{created:?}");
    let created_at: String = sqlx::query_scalar("SELECT CAST(CreateAt AS CHAR) FROM Space WHERE ID = ?").bind(created.space_id).fetch_one(db.pool()).await.unwrap();
    assert!(created_at.starts_with("20"), "CreateAt 由資料表預設值填入");
    let defaults: Vec<i32> = repo.active_memberships(b).await.unwrap().into_iter().filter(|m| m.is_default).map(|m| m.space_id).collect();
    assert_eq!(defaults, [others], "預設空間不變");

    // ── 上限：同一個人同時建立很多個，也不能超過 ──
    let manage = Arc::new(SpaceManagement::new(repo.clone()));
    let mut tasks = Vec::new();
    for _ in 0..30 {
        let m = manage.clone();
        tasks.push(tokio::spawn(async move { m.create(a, "並行").await.is_ok() }));
    }
    let mut ok = 0;
    for t in tasks {
        ok += usize::from(t.await.unwrap());
    }
    // a 本來就擁有 1 個（second）
    assert_eq!(ok, MAX_OWNED_SPACES - 1, "並行建立不能突破上限（靠資料列鎖序列化）");
    let owned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM AccountSpace a JOIN Space s ON s.ID = a.SpaceID WHERE a.UserID = ? AND a.Role = 'owner' AND a.IsActive = 1 AND s.IsActive = 1").bind(a).fetch_one(db.pool()).await.unwrap();
    assert_eq!(owned, MAX_OWNED_SPACES as i64);
    assert_eq!(repo.create_owned_space(a, "再一個", MAX_OWNED_SPACES).await.unwrap(), CreateSpaceOutcome::LimitReached);
    let keys: i64 = sqlx::query_scalar("SELECT COUNT(DISTINCT `Key`) FROM Space").fetch_one(db.pool()).await.unwrap();
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Space").fetch_one(db.pool()).await.unwrap();
    assert_eq!(keys, total, "key 都不重複");
    // 失敗（超過上限）的請求沒有留下孤兒空間
    let orphans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Space s WHERE s.Name = '再一個' OR s.Name = '並行' AND NOT EXISTS (SELECT 1 FROM AccountSpace a WHERE a.SpaceID = s.ID)").fetch_one(db.pool()).await.unwrap();
    assert_eq!(orphans, 0);
}

fn names(zh: &str, en: &str, other: &str) -> Names {
    Names { zh: zh.into(), en: en.into(), other: other.into() }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn qa_type_repository_against_real_mariadb() {
    let Some((db, _gate)) = connect().await else { return };
    let repo = MySqlQaTypeRepository::new(db.clone());
    let user = insert(&db, "userA", "passA", Some("甲")).await;
    let space_a = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('a', 'A', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let space_b = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('b', 'B', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;

    // 新增、列出（只有啟用的、只有這個空間的、依編號）
    repo.create_type(space_a, names("帳務", "Billing", "Facturación")).await.unwrap();
    repo.create_type(space_a, names("乙", "B", "B")).await.unwrap();
    repo.create_type(space_b, names("別人", "X", "X")).await.unwrap();
    let types = repo.types(space_a).await.unwrap();
    assert_eq!(types.iter().map(|t| t.name_zh.as_deref().unwrap()).collect::<Vec<_>>(), ["帳務", "乙"]);
    assert!(types.iter().all(|t| t.is_active && t.space_id == space_a));
    assert_eq!(types[0].name_zh.as_deref(), Some("帳務"), "中文名稱以 utf8mb4 儲存");
    let b_type = repo.types(space_b).await.unwrap()[0].id;
    assert_eq!(repo.types_in_spaces(&[space_a, space_b]).await.unwrap().len(), 3);
    assert!(repo.types_in_spaces(&[]).await.unwrap().is_empty());

    // 更新：只動自己空間的；沒變動的更新也算成功；別的空間或不存在回 false
    let a1 = types[0].id;
    assert!(repo.update_type(space_a, a1, names("帳務", "Billing", "Facturación"), true).await.unwrap(), "值完全一樣也要算找到");
    assert!(repo.update_type(space_a, a1, names("改", "Changed", "Cambiado"), false).await.unwrap());
    assert!(!repo.update_type(space_a, b_type, names("搶", "x", "x"), true).await.unwrap(), "別的空間的種類不能改");
    assert!(!repo.update_type(space_a, 987_654, names("x", "x", "x"), true).await.unwrap());
    assert_eq!(repo.types(space_a).await.unwrap().len(), 1, "停用後不再列出");
    assert_eq!(repo.types(space_b).await.unwrap()[0].name_zh.as_deref(), Some("別人"));

    // 名稱超過 20 個字：資料庫是寬鬆模式，會被截斷而不是報錯（與既有行為一致）
    repo.create_type(space_a, names(&"長".repeat(25), &"e".repeat(25), "o")).await.unwrap();
    let long = repo.types(space_a).await.unwrap().into_iter().find(|t| t.name_en.as_deref().is_some_and(|n| n.starts_with("eee"))).unwrap();
    assert_eq!((long.name_zh.unwrap().chars().count(), long.name_en.unwrap().len()), (20, 20));

    // 細項
    let t1 = repo.types(space_a).await.unwrap()[0].id;
    assert!(repo.type_in_space(space_a, t1).await.unwrap() && !repo.type_in_space(space_a, b_type).await.unwrap());
    repo.create_item(t1, names("退款", "Refund", "Reembolso")).await.unwrap();
    repo.create_item(t1, names("發票", "Invoice", "Factura")).await.unwrap();
    repo.create_item(b_type, names("別人的細項", "x", "x")).await.unwrap();
    let items = repo.items(space_a).await.unwrap();
    assert_eq!(items.iter().map(|i| i.name_zh.as_deref().unwrap()).collect::<Vec<_>>(), ["退款", "發票"]);
    let (i1, i2) = (items[0].id, items[1].id);
    let foreign_item = repo.items(space_b).await.unwrap()[0].id;
    assert!(repo.item_in_space(space_a, i1).await.unwrap() && !repo.item_in_space(space_a, foreign_item).await.unwrap());
    assert!(!repo.update_item(space_a, foreign_item, t1, names("搶", "x", "x"), true).await.unwrap());
    assert!(repo.update_item(space_a, i1, t1, names("退貨", "Return", "Devolución"), false).await.unwrap());
    assert_eq!(repo.items(space_a).await.unwrap().len(), 1, "停用的細項不再列出");
    assert!(repo.item_in_space(space_a, i1).await.unwrap(), "停用的細項仍屬於這個空間");

    // 刪除：有問題在用就拒絕且什麼都不刪；沒有才刪（種類連同細項）
    sqlx::query("INSERT INTO Questions (QaItemTypeID, UserID, SpaceID, Question, Answer) VALUES (?, ?, ?, 'q', 'a')").bind(i2).bind(user).bind(space_a).execute(db.pool()).await.unwrap();
    assert_eq!(repo.delete_item(space_a, i2).await.unwrap(), DeleteOutcome::InUse);
    assert_eq!(repo.delete_type(space_a, t1).await.unwrap(), DeleteOutcome::InUse);
    assert_eq!(count(&db, "QaItemType").await, 3, "拒絕時不能刪到任何細項");
    assert_eq!(repo.delete_item(space_a, foreign_item).await.unwrap(), DeleteOutcome::NotFound, "別的空間的細項");
    assert_eq!(repo.delete_type(space_a, b_type).await.unwrap(), DeleteOutcome::NotFound, "別的空間的種類");
    assert_eq!(repo.delete_item(space_a, i1).await.unwrap(), DeleteOutcome::Deleted);
    sqlx::query("DELETE FROM Questions").execute(db.pool()).await.unwrap();
    assert_eq!(repo.delete_type(space_a, t1).await.unwrap(), DeleteOutcome::Deleted);
    assert_eq!(count(&db, "QaItemType").await, 1, "只剩別的空間的那一個細項");
    assert!(!repo.type_in_space(space_a, t1).await.unwrap());
    assert_eq!(repo.delete_type(space_a, t1).await.unwrap(), DeleteOutcome::NotFound);
}

#[tokio::test]
async fn question_repository_transactions_and_space_isolation_against_real_mariadb() {
    use rag::db::question::{MySqlQuestionRepository, Question, QuestionRepository};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "q-user", "pass", None).await;
    let other = insert(&db, "q-other", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('q-space', 'Q', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let qa = MySqlQaTypeRepository::new(db.clone());
    qa.create_type(space, names("t", "t", "t")).await.unwrap();
    let kind = qa.types(space).await.unwrap()[0].id;
    qa.create_item(kind, names("i", "i", "i")).await.unwrap();
    let item = qa.items(space).await.unwrap()[0].id;
    assert_eq!(qa.item_type_id(space, item).await.unwrap(), Some(kind));
    let q = Question { id: 0, qa_item_type_id: item, user_id: user, space_id: space, question: Some("問題".into()), answer: Some("答案".into()), vector_id: None, status: "Verified".into(), create_at: String::new(), update_at: None };
    let repo = MySqlQuestionRepository::new(db.clone());
    let mut tx = repo.begin().await.unwrap();
    tx.insert(&q).await.unwrap();
    drop(tx);
    assert_eq!(count(&db, "Questions").await, 0);
    let mut tx = repo.begin().await.unwrap();
    let id = tx.insert(&q).await.unwrap();
    tx.set_vector(id, "v-1").await.unwrap();
    tx.commit().await.unwrap();
    let mut stored = repo.get(id, user, space).await.unwrap().unwrap();
    assert_eq!(stored.vector_id.as_deref(), Some("v-1"));
    assert_eq!(stored.question.as_deref(), Some("問題"));
    assert!(stored.create_at.contains('T'));
    assert!(repo.get(id, other, space).await.unwrap().is_none());
    assert!(repo.list(user, space, Some(item + 1)).await.unwrap().is_empty());
    assert_eq!(repo.list(user, space, None).await.unwrap().len(), 1);
    assert_eq!(repo.in_spaces(&[id], &[space]).await.unwrap().len(), 1);
    assert!(repo.in_spaces(&[id], &[space + 100]).await.unwrap().is_empty());
    assert!(repo.in_spaces(&[], &[space]).await.unwrap().is_empty());
    assert_eq!(qa.delete_item(space, item).await.unwrap(), DeleteOutcome::InUse);
    stored.question = Some("x".repeat(70_000)); stored.status = "Stale".into();
    repo.update(&stored).await.unwrap();
    let updated = repo.get(id, user, space).await.unwrap().unwrap();
    assert_eq!(updated.status, "Stale");
    assert_eq!(updated.question.unwrap().len(), 65_535);
    repo.delete(id, other, space).await.unwrap();
    assert_eq!(count(&db, "Questions").await, 1);
    repo.delete(id, user, space).await.unwrap();
    assert_eq!(qa.delete_item(space, item).await.unwrap(), DeleteOutcome::Deleted);
}

#[tokio::test]
async fn question_creation_compensates_vector_when_database_update_fails() {
    use rag::{db::question::MySqlQuestionRepository, knowledge::question::{QuestionInput, QuestionService}, space::{SpaceContext, roles::permissions::KNOWLEDGE_WRITE}};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "q-user", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('q-space', 'Q', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let qa = Arc::new(MySqlQaTypeRepository::new(db.clone()));
    qa.create_type(space, names("t", "t", "t")).await.unwrap();
    let kind = qa.types(space).await.unwrap()[0].id;
    qa.create_item(kind, names("i", "i", "i")).await.unwrap();
    let item = qa.items(space).await.unwrap()[0].id;
    sqlx::query("CREATE TRIGGER question_fail_update BEFORE UPDATE ON Questions FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'test failure'").execute(db.pool()).await.unwrap();
    let gateway = Arc::new(common::FakeGateway::default());
    let service = QuestionService { questions: Arc::new(MySqlQuestionRepository::new(db.clone())), qa, gateway: gateway.clone() };
    let context = SpaceContext { user_id: user, space_id: space, space_key: "q-space".into(), space_name: "Q".into(), role: "member".into(), permissions: [KNOWLEDGE_WRITE].into() };
    let input = QuestionInput { qa_item_type_id: item, question: "q".into(), answer: "a".into(), status: None };
    assert!(service.create(&context, input).await.is_err());
    assert_eq!(gateway.deletes.lock().unwrap().as_slice(), ["vector-1"]);
    assert_eq!(count(&db, "Questions").await, 0);
}

#[tokio::test]
async fn chat_repository_isolates_spaces_and_removes_logs_transactionally() {
    use rag::db::chat::{ChatRepository, MySqlChatRepository};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "chat-user", "pass", None).await;
    let other = insert(&db, "chat-other", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('chat-space', 'chat', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo = MySqlChatRepository::new(db.clone());
    let id = repo.append(None, user, space, &"標".repeat(55), "問題", "答案").await.unwrap();
    assert_eq!(repo.get(id, user, space).await.unwrap().unwrap().name.chars().count(), 50);
    assert!(repo.get(id, other, space).await.unwrap().is_none());
    assert!(repo.append(Some(id), other, space, "x", "q", "a").await.is_err());
    repo.append(Some(id), user, space, "x", "追問", "回答").await.unwrap();
    assert_eq!(repo.logs(id, user, space).await.unwrap().len(), 2);
    assert!(repo.logs(id, other, space).await.unwrap().is_empty());
    assert!(!repo.delete(id, other, space).await.unwrap());
    assert!(repo.delete(id, user, space).await.unwrap());
    assert_eq!(count(&db, "ChatLog").await, 0);
    assert_eq!(count(&db, "ChatHeader").await, 0);
}

#[tokio::test]
async fn note_tables_enforce_unique_source_and_revision_keys() {
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "note-user", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('note-space', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let sql = "INSERT INTO WorkspaceNote (SpaceID, UserID, Title, Content, SourceKey, ContentHash, CreateAt, UpdateAt, Version, Revision) VALUES (?, ?, 'title', 'body', 'key', 'hash', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, 'v1', 1)";
    let id = sqlx::query(sql).bind(space).bind(user).execute(db.pool()).await.unwrap().last_insert_id() as i32;
    assert!(sqlx::query(sql).bind(space).bind(user).execute(db.pool()).await.is_err());
    let revision = "INSERT INTO WorkspaceNoteRevision (NoteID, SpaceID, Revision, Title, Content, Source, Kind, CreateAt) VALUES (?, ?, 1, 'title', 'body', 'web', 'create', CURRENT_TIMESTAMP)";
    sqlx::query(revision).bind(id).bind(space).execute(db.pool()).await.unwrap();
    assert!(sqlx::query(revision).bind(id).bind(space).execute(db.pool()).await.is_err());
    sqlx::query("DELETE FROM WorkspaceNote WHERE ID = ?").bind(id).execute(db.pool()).await.unwrap();
    assert_eq!(count(&db, "WorkspaceNoteRevision").await, 0);
}

#[tokio::test]
async fn note_repository_applies_versions_atomically_and_isolates_spaces() {
    use rag::{db::note::{Change, MySqlNoteRepository, NoteRepository}, notes::{Note, Revision, content_hash}};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "writer", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('note-space', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo = MySqlNoteRepository::new(db.clone());
    let time = "2026-01-01T10:00:00".to_string();
    let note = Note { id: 0, space_id: space, user_id: user, title: "標題".into(), content: "原文\r\n".into(), source_key: Some("key".into()), folder_id: None, content_hash: content_hash("標題", "原文\r\n"), create_at: time.clone(), update_at: time.clone(), version: "v1".into(), revision: 1, pending: None };
    let rev = Revision { revision: 1, title: note.title.clone(), content: note.content.clone(), source: "web".into(), kind: "create".into(), create_at: time.clone() };
    let note = repo.create(note, Some(rev)).await.unwrap().0;
    assert_eq!(repo.get(space, note.id).await.unwrap().unwrap().content, "原文\r\n");
    assert!(repo.get(space + 1, note.id).await.unwrap().is_none());
    assert_eq!(repo.by_source(space, "key").await.unwrap().unwrap().id, note.id);
    let changed = repo.change(space, note.id, Change::Stage { title: "新".into(), content: "暫存".into(), source: "hook".into(), base_revision: Some(1), now: time.clone() }).await.unwrap();
    assert_eq!(changed.note.pending.unwrap().sequence, 1);
    assert!(repo.change(space, note.id, Change::Apply { version: "old".into(), new_version: "v2".into(), now: time.clone() }).await.is_err());
    let applied = repo.change(space, note.id, Change::Apply { version: "v1".into(), new_version: "v2".into(), now: time.clone() }).await.unwrap();
    assert_eq!(applied.note.revision, 2);
    assert_eq!(repo.revisions(space, note.id).await.unwrap().iter().map(|r| r.revision).collect::<Vec<_>>(), [2, 1]);
    assert!(repo.change(space + 1, note.id, Change::Delete { version: None }).await.is_err());
    assert!(repo.change(space, note.id, Change::Delete { version: Some("v1".into()) }).await.is_err());
    assert!(repo.change(space, note.id, Change::Delete { version: Some("v2".into()) }).await.unwrap().removed);
    assert!(repo.get(space, note.id).await.unwrap().is_none());
}

#[tokio::test]
async fn concurrent_note_updates_do_not_overwrite_a_newer_version() {
    use rag::{db::note::{Change, MySqlNoteRepository, NoteRepository}, notes::{Note, Revision, content_hash}};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "writer", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('note-concurrent', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo = MySqlNoteRepository::new(db.clone());
    let now = "2026-01-01T10:00:00".to_string();
    let note = Note { id: 0, space_id: space, user_id: user, title: "t".into(), content: "original".into(), source_key: None, folder_id: None, content_hash: content_hash("t", "original"), create_at: now.clone(), update_at: now.clone(), version: "v1".into(), revision: 1, pending: None };
    let rev = Revision { revision: 1, title: "t".into(), content: "original".into(), source: "web".into(), kind: "create".into(), create_at: now.clone() };
    let id = repo.create(note, Some(rev)).await.unwrap().0.id;
    let change = |content: &str| Change::Update { title: "t".into(), content: content.into(), version: "v1".into(), new_version: content.into(), now: now.clone() };
    let (first, second) = tokio::join!(repo.change(space, id, change("one")), repo.change(space, id, change("two")));
    assert_ne!(first.is_ok(), second.is_ok());
    let stored = repo.get(space, id).await.unwrap().unwrap();
    assert!(stored.content == "one" || stored.content == "two");
    assert_eq!(stored.revision, 2);
    assert_eq!(repo.revisions(space, id).await.unwrap().len(), 2);
}

#[tokio::test]
async fn concurrent_note_creates_are_idempotent_with_and_without_source_key() {
    use rag::{db::note::{MySqlNoteRepository, NoteRepository}, notes::{Note, Revision, content_hash}};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "creator", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('note-create', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo = MySqlNoteRepository::new(db.clone());
    let now = "2026-01-01T10:00:00".to_string();
    for key in [Some("key".to_string()), None] {
        let title = if key.is_some() { "one" } else { "two" };
        let note = Note { id: 0, space_id: space, user_id: user, title: title.into(), content: "body".into(), source_key: key, folder_id: None, content_hash: content_hash(title, "body"), create_at: now.clone(), update_at: now.clone(), version: "v1".into(), revision: 1, pending: None };
        let revision = Revision { revision: 1, title: title.into(), content: "body".into(), source: "web".into(), kind: "create".into(), create_at: now.clone() };
        let (a, b) = tokio::join!(repo.create(note.clone(), Some(revision.clone())), repo.create(note.clone(), Some(revision.clone())));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!(a.0.id, b.0.id);
        assert_ne!(a.1, b.1);
        if note.source_key.is_some() {
            let mut different = note; different.content_hash = content_hash(title, "different"); different.content = "different".into();
            assert!(repo.create(different, Some(revision)).await.is_err());
        }
    }
    assert_eq!(count(&db, "WorkspaceNote").await, 2);
    assert_eq!(count(&db, "WorkspaceNoteRevision").await, 2);
}

#[tokio::test]
async fn note_api_round_trip_against_real_mariadb() {
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "note-api", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('note-api', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    sqlx::query("INSERT INTO AccountSpace (UserID, SpaceID, Role, IsActive, IsDefault) VALUES (?, ?, 'owner', 1, 1)").bind(user).bind(space).execute(db.pool()).await.unwrap();
    let app = app(&db, false);
    let (status, session) = app.post("/api/v1/Auth/Login", json!({"account":"note-api","password":"pass"})).await;
    assert_eq!(status, 200);
    let token = session["accessToken"].as_str().unwrap();
    let send = |method: &str, path: String, body: Value| {
        let router = app.router.clone(); let token = token.to_string(); let method = method.to_string();
        async move {
            let req = Request::builder().method(method.as_str()).uri(path).header("authorization", format!("Bearer {token}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
            let response = router.oneshot(req).await.unwrap(); let code = response.status().as_u16();
            let body = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
            (code, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
        }
    };
    let (status, note) = send("POST", "/api/v1/Note".into(), json!({"title":"筆記","content":"原文\r\n","sourceKey":"docs/a"})).await;
    assert_eq!(status, 201, "{note}"); let id = note["id"].as_i64().unwrap();
    let (status, stored) = send("GET", format!("/api/v1/Note/{id}"), Value::Null).await;
    assert_eq!(status, 200, "{stored}"); assert_eq!(stored["content"], "原文\r\n");
    let (status, changed) = send("PUT", format!("/api/v1/Note/{id}"), json!({"title":"筆記","content":"新文","version":note["version"]})).await;
    assert_eq!(status, 200, "{changed}"); assert_eq!(changed["revision"], 2);
    let (status, history) = send("GET", format!("/api/v1/Note/{id}/revisions"), Value::Null).await;
    assert_eq!(status, 200, "{history}"); assert_eq!(history.as_array().unwrap().len(), 2);
    let (status, draft) = send("POST", format!("/api/v1/Note/{id}/drafts"), json!({"question":"問題", "answer":"答案"})).await;
    assert_eq!(status, 200, "{draft}"); let draft_id = draft["id"].as_i64().unwrap();
    let (status, duplicate) = send("POST", format!("/api/v1/Note/{id}/drafts"), json!({"question":"問題", "answer":"答案"})).await;
    assert_eq!(status, 200, "{duplicate}"); assert_eq!(duplicate["id"], draft_id);
    let (status, drafts) = send("GET", format!("/api/v1/Note/{id}/drafts"), Value::Null).await;
    assert_eq!(status, 200, "{drafts}"); assert_eq!(drafts.as_array().unwrap().len(), 1);
    let (status, _) = send("DELETE", format!("/api/v1/Note/{id}"), Value::Null).await;
    assert_eq!(status, 204);
    let stored: Option<i32> = sqlx::query_scalar("SELECT NoteID FROM KnowledgeDraft WHERE ID = ?").bind(draft_id).fetch_one(db.pool()).await.unwrap();
    assert_eq!(stored, None);
}

#[tokio::test]
async fn note_metadata_and_folders_against_real_mariadb() {
    use rag::{db::note::{MySqlNoteRepository, NoteRepository}, notes::{Note, Revision, content_hash}};
    let Some((db, _gate)) = connect().await else { return };
    let user = insert(&db, "metadata", "pass", None).await;
    let space = sqlx::query("INSERT INTO Space (`Key`, Name, IsActive) VALUES ('metadata', 'note', 1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo = MySqlNoteRepository::new(db.clone()); let now = "2026-01-01T10:00:00".to_string();
    let parent = repo.create_folder(space, "A", None, &now).await.unwrap();
    let child = repo.create_folder(space, "B", Some(parent.id), &now).await.unwrap();
    assert!(repo.update_folder(space, parent.id, "A", Some(child.id)).await.is_err());
    let mut ids = Vec::new();
    for title in ["目標", "來源"] {
        let note = Note { id: 0, space_id: space, user_id: user, title: title.into(), content: "body".into(), source_key: None, folder_id: None, content_hash: content_hash(title, "body"), create_at: now.clone(), update_at: now.clone(), version: "v1".into(), revision: 1, pending: None };
        let revision = Revision { revision:1,title:title.into(),content:"body".into(),source:"web".into(),kind:"create".into(),create_at:now.clone() };
        ids.push(repo.create(note,Some(revision)).await.unwrap().0.id);
    }
    repo.set_folder(space, ids[0], Some(child.id)).await.unwrap();
    assert_eq!(repo.folder_counts(space).await.unwrap()[&child.id],1);
    repo.delete_folder(space, child.id).await.unwrap(); assert_eq!(repo.get(space,ids[0]).await.unwrap().unwrap().folder_id,Some(parent.id));
    repo.set_tags(space, ids[0], &["DB".into(),"db".into(),"重要".into()], &now).await.unwrap();
    assert_eq!(repo.note_tags(space,ids[0]).await.unwrap().len(),2);
    let (tag, created) = repo.create_tag(space,"db",None,&now).await.unwrap(); assert!(!created); assert_eq!(tag.note_count,1);
    assert_eq!(repo.update_tag(space,tag.id,"資料庫",Some("#12ab34")).await.unwrap().color.as_deref(),Some("#12AB34"));
    repo.set_related(space,ids[0],ids[1],true,&now).await.unwrap(); repo.set_related(space,ids[1],ids[0],true,&now).await.unwrap();
    assert_eq!(repo.related(space,ids[0]).await.unwrap()[0].id,ids[1]);
    // 引用只使用已保存的正式內容。
    let note = repo.get(space,ids[1]).await.unwrap().unwrap();
    repo.change(space,ids[1],rag::db::note::Change::Update { title:note.title, content:"[[目標]]".into(),version:note.version,new_version:"v2".into(),now:now.clone() }).await.unwrap();
    repo.sync_links(space,ids[1],"[[目標]]",&now).await.unwrap();
    assert_eq!(repo.links(space,ids[1]).await.unwrap().0[0].id,ids[0]);
    assert_eq!(repo.links(space,ids[0]).await.unwrap().1[0].id,ids[1]);
    repo.change(space,ids[0],rag::db::note::Change::Delete { version:None }).await.unwrap();
    assert!(repo.related(space,ids[1]).await.unwrap().is_empty()); assert!(repo.links(space,ids[1]).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn webhook_delivery_queue_and_secret_storage_against_real_mariadb() {
    use rag::webhook::{repository::{MySqlRepository,Repository},service::{Service,Sender},SecretProtector,SendResult};
    struct Fake;
    #[async_trait::async_trait]
    impl Sender for Fake {
        async fn send(&self,_:&str,_:&str,_:i32,_:&str,_:&str,_:i64)->SendResult { SendResult{status:Some(503),error:Some("failure".into()),permanent:false} }
    }
    let Some((db,_gate))=connect().await else{return};
    let user=insert(&db,"webhook","pass",None).await;
    let repo=Arc::new(MySqlRepository::new(db.clone()));
    let service=Service{repository:repo.clone(),sender:Arc::new(Fake),protector:SecretProtector::new(KEY.as_bytes()),clock:Arc::new(||1_700_000_000)};
    let (hook,secret)=service.create(user,"通知","https://example.com/hook",&["draft.created".into()]).await.unwrap();
    let stored=repo.get(user,hook.id).await.unwrap().unwrap();assert_ne!(stored.protected_secret,secret);assert_eq!(service.protector.unprotect(&stored.protected_secret).unwrap(),secret);
    service.publish(user,1,"draft.created",json!({"draftID":1})).await;
    assert_eq!(service.run_once().await.unwrap(),1);
    let rows=repo.deliveries(hook.id).await.unwrap();assert_eq!(rows.len(),1);assert_eq!(rows[0].status,"Pending");assert_eq!(rows[0].attempts,1);assert!(rows[0].next_attempt_at.is_some());
    let disabled=service.update(user,hook.id,"通知","https://example.com/hook",&["draft.created".into()],false).await.unwrap();assert!(!disabled.is_active);
    assert_eq!(repo.deliveries(hook.id).await.unwrap()[0].status,"Dead");
    service.delete(user,hook.id).await.unwrap();assert!(repo.deliveries(hook.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn api_token_hash_expiry_and_revocation_against_real_mariadb() {
    use rag::api_token::{Service,repository::{MySqlRepository,Repository}};
    let Some((db,_gate))=connect().await else{return};
    let user=insert(&db,"token-test","pass",None).await;
    let repo=Arc::new(MySqlRepository::new(db.clone()));
    let service=Service{repo:repo.clone(),users:Arc::new(MySqlUserRepository::new(db.clone())),spaces:Arc::new(MySqlSpaceRepository::new(db.clone())),clock:Arc::new(||1_700_000_000)};
    let (token,raw)=service.create(user,"app",&["note.read".into()],&[],Some(1)).await.unwrap();
    let stored=repo.list(user).await.unwrap();assert_eq!(stored.len(),1);assert_ne!(stored[0].token_hash,raw);
    assert_eq!(service.authenticate(&raw).await.unwrap().unwrap().user_id,user);
    assert!(repo.authenticate(&stored[0].token_hash,"2024-01-01T00:00:00","2023-12-31T23:50:00").await.unwrap().is_none());
    assert!(repo.revoke(user,token.id,"2023-11-14T22:15:00").await.unwrap());
    assert!(service.authenticate(&raw).await.unwrap().is_none());
}

#[tokio::test]
async fn inbox_drafts_use_version_guards_against_real_mariadb() {
    use rag::{db::note::{MySqlNoteRepository,NoteRepository},notes::draft::Draft};
    let Some((db,_gate))=connect().await else{return};let user=insert(&db,"draft-guard","pass",None).await;
    let space=sqlx::query("INSERT INTO Space (`Key`,Name,IsActive) VALUES ('draft-guard','draft',1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let repo=MySqlNoteRepository::new(db.clone());let draft=Draft{id:0,space_id:space,user_id:user,question:"q".into(),answer:"a".into(),qa_item_type_id:None,source:"hook".into(),source_ref:Some("x".into()),status:"Pending".into(),accepted_question_id:None,note_id:None,version:"v1".into(),create_at:"2026-01-01T00:00:00".into(),reviewed_at:None,content_hash:"hash".into()};
    let (created,is_new)=repo.create_draft(draft).await.unwrap();assert!(is_new);
    let mut claimed=created.clone();claimed.status="Accepting".into();claimed.version="v2".into();
    assert!(repo.save_draft(&claimed,"v1",false).await.unwrap());assert!(!repo.save_draft(&claimed,"v1",false).await.unwrap());
    let stored=repo.draft_by_source(space,user,"x").await.unwrap().unwrap();assert_eq!(stored.status,"Accepting");assert_eq!(stored.version,"v2");
    assert_eq!(repo.list_drafts(space,user,None,"Accepting").await.unwrap().len(),1);
}
#[tokio::test]
async fn deleting_user_removes_questions_and_chat_in_a_database_transaction() {
    use rag::db::user::UserRepository;
    let Some((db,_gate))=connect().await else{return};let user=insert(&db,"remove-user","pass",None).await;
    let space=sqlx::query("INSERT INTO Space (`Key`,Name,IsActive) VALUES ('remove-user','test',1)").execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let typ=sqlx::query("INSERT INTO `QaType` (`SpaceID`,`NameZh`,`NameEn`,`NameOther`,`IsActive`) VALUES (?,'t','t','t',1)").bind(space).execute(db.pool()).await.unwrap().last_insert_id() as i32;
    let item=sqlx::query("INSERT INTO `QaItemType` (`QaTypeID`,`NameZh`,`NameEn`,`NameOther`,`IsActive`) VALUES (?,'i','i','i',1)").bind(typ).execute(db.pool()).await.unwrap().last_insert_id() as i32;
    sqlx::query("INSERT INTO `Questions` (`UserID`,`SpaceID`,`QaItemTypeID`,`Question`,`Answer`,`Status`) VALUES (?,?,?,'q','a','Verified')").bind(user).bind(space).bind(item).execute(db.pool()).await.unwrap();
    let chat=sqlx::query("INSERT INTO `ChatHeader` (`UserID`,`SpaceID`,`Name`) VALUES (?,?,'chat')").bind(user).bind(space).execute(db.pool()).await.unwrap().last_insert_id() as i32;
    sqlx::query("INSERT INTO `ChatLog` (`ChatHeaderID`,`Questions`,`Answer`) VALUES (?,'q','a')").bind(chat).execute(db.pool()).await.unwrap();
    let repo=MySqlUserRepository::new(db.clone());repo.delete_user(user).await.unwrap();
    assert!(repo.get_by_id(user).await.unwrap().is_none());assert_eq!(count(&db,"Questions").await,0);assert_eq!(count(&db,"ChatHeader").await,0);assert_eq!(count(&db,"ChatLog").await,0);
}
