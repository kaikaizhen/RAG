//! 對真實 MariaDB 的整合測試。預設跳過；要執行請設定 `RAG_TEST_MYSQL`（用完即丟的測試資料庫，**不要指向正式資料庫**，
//! 測試會刪除並重建 `UserCache`）：
//!
//! ```sh
//! RAG_TEST_MYSQL='Server=127.0.0.1;Port=13306;Database=librs_test;User=root;Password=testpw;CharSet=utf8mb4;' cargo test --test mariadb
//! ```

mod common;

use std::sync::Arc;

use axum::{Router, body::Body, http::Request};
use lib_app::{
    lib_auth::SubjectTokens,
    lib_http::{self, ExceptionHandlingOptions},
    lib_password::PasswordHasher,
    lib_repo::{Db, DbOptions, RepoError},
};
use rag::{
    db::user::{MySqlUserRepository, UserRepository},
    state::AppState,
};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn connect() -> Option<Db> {
    let Ok(cs) = std::env::var("RAG_TEST_MYSQL") else {
        eprintln!("略過：未設定 RAG_TEST_MYSQL");
        return None;
    };
    let db = Db::connect(&DbOptions::from_connection_string(&cs).unwrap()).await.unwrap();
    for statement in include_str!("schema/user_cache.sql").split(';').map(str::trim).filter(|s| !s.is_empty()) {
        // 去掉整行註解再執行
        let sql: String = statement.lines().filter(|l| !l.trim_start().starts_with("--")).collect::<Vec<_>>().join("\n");
        if !sql.trim().is_empty() {
            sqlx::query(&sql).execute(db.pool()).await.unwrap();
        }
    }
    Some(db)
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn user_repository_and_the_login_flow_against_real_mariadb() {
    let Some(db) = connect().await else { return };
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
    // 帳號不可重複
    assert!(sqlx::query("INSERT INTO UserCache (Account, Password, IsActive, Manage) VALUES ('usera', 'x', 1, 'free')").execute(db.pool()).await.is_err());

    // ── 整個登入流程（真實資料庫 + 真實的 HTTP 路由）──
    let tokens: lib_app::lib_auth::SubjectState = Arc::new(SubjectTokens::new(common::options()).unwrap());
    let state = AppState { users: Arc::new(MySqlUserRepository::new(db.clone())), tokens, hasher: Arc::new(PasswordHasher::default()) };
    let app: Router = rag::routes(state)
        .layer(lib_http::catch_panic_layer())
        .layer(axum::middleware::from_fn_with_state(Arc::new(ExceptionHandlingOptions::default()), lib_http::exception_handling));
    let post = |path: &'static str, body: Value| {
        let app = app.clone();
        async move {
            let res = app.oneshot(Request::post(path).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()).await.unwrap();
            let status = res.status().as_u16();
            let json: Value = serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap_or(Value::Null);
            (status, json)
        }
    };

    let (status, session) = post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passA" })).await;
    assert_eq!((status, session["userID"].as_i64(), session["name"].as_str()), (200, Some(a as i64), Some("甲")), "{session}");
    let upgraded = stored_password(&db, a).await;
    assert!(upgraded.starts_with("pbkdf2-sha512$210000$"), "登入成功後資料庫裡的舊明文被升級: {upgraded}");
    assert_eq!(post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passA" })).await.0, 200, "升級後仍可登入");
    assert_eq!(stored_password(&db, a).await, upgraded, "不再重寫");
    assert_eq!(post("/api/v1/Auth/Login", json!({ "Account": "userA", "Password": "passB" })).await.0, 401);
    assert_eq!(post("/api/v1/Auth/Login", json!({ "Account": "nobody", "Password": "x" })).await.0, 401);
    let (status, again) = post("/api/v1/Auth/Refresh", json!({ "RefreshToken": session["refreshToken"] })).await;
    assert_eq!((status, again["userID"].as_i64()), (200, Some(a as i64)));
    sqlx::query("DELETE FROM UserCache WHERE ID = ?").bind(a).execute(db.pool()).await.unwrap();
    assert_eq!(post("/api/v1/Auth/Refresh", json!({ "RefreshToken": session["refreshToken"] })).await.0, 401, "帳號被刪除後換發失敗");

    // 非 ASCII 的中文名稱在 latin1 預設的資料表裡也能正確往返（NameZh 欄位是 utf8mb4）
    let c = insert(&db, "userC", "passC", Some("哈囉 🌏")).await;
    assert_eq!(repo.get_by_id(c).await.unwrap().unwrap().name_zh.as_deref(), Some("哈囉 🌏"));

    sqlx::query("DROP TABLE UserCache").execute(db.pool()).await.unwrap();
}
