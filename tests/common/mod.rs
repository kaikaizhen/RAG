#![allow(dead_code)]
//! 測試共用：用記憶體版的使用者資料與固定金鑰組出整個路由。

use std::{
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use lib_app::{
    lib_auth::{SubjectState, SubjectTokenOptions},
    lib_http::{self, ExceptionHandlingOptions},
    lib_mail::{MailError, MailRequest},
};
use rag::{
    auth::CurrentUser,
    db::user::{InMemoryUserRepository, UserCache},
    registration::mailer::Mailer,
};
use serde_json::{Value, json};
use tower::ServiceExt;

/// 既有系統（RAG 的舊版後端）用來簽發 token 的金鑰、簽發者與受眾。
pub const KEY: &str = "0123456789abcdef0123456789abcdef-oracle-key";

pub fn options() -> SubjectTokenOptions {
    SubjectTokenOptions {
        issuer: "Kaikai".into(),
        audience: "Audience".into(),
        signing_key: KEY.into(),
        access_token_lifetime: Duration::from_secs(3 * 3600),
        refresh_token_lifetime: Duration::from_secs(30 * 86_400),
        ..Default::default()
    }
}

pub fn user(id: i32, account: &str, password: &str, name_zh: Option<&str>, manage: &str) -> UserCache {
    UserCache {
        id,
        account: account.into(),
        password: password.into(),
        name_zh: name_zh.map(Into::into),
        name_en: Some("English".into()),
        name_other: None,
        is_active: true,
        manage: manage.into(),
    }
}

pub fn seed() -> Vec<UserCache> {
    vec![user(1, "userA", "passA", Some("甲"), "free"), user(2, "userB", "passB", Some("乙"), "admin")]
}

/// 假的寄信：記下寄出的信，可以切換成失敗。
#[derive(Default)]
pub struct FakeMailer {
    pub sent: std::sync::Mutex<Vec<MailRequest>>,
    pub fail: std::sync::atomic::AtomicBool,
}

#[async_trait::async_trait]
impl Mailer for FakeMailer {
    async fn send(&self, request: MailRequest) -> Result<(), MailError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(MailError::Delivery);
        }
        self.sent.lock().unwrap().push(request);
        Ok(())
    }
}

impl FakeMailer {
    pub fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    pub fn last(&self) -> MailRequest {
        self.sent.lock().unwrap().last().cloned().expect("沒有寄出任何信")
    }
    /// 從最後一封信取出驗證連結裡的 token。
    pub fn last_token(&self) -> String {
        let body = self.last().body;
        let start = body.find("token=").expect("信裡沒有驗證連結") + "token=".len();
        body[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '%' | '.')).collect()
    }
}

pub struct Harness {
    pub app: Router,
    pub users: Arc<InMemoryUserRepository>,
    pub tokens: SubjectState,
    pub clock: Arc<AtomicI64>,
    pub mail: Arc<FakeMailer>,
}

/// `registration` 是 `Registration` 區段的 JSON；沒給就是預設（關閉）。`with_mailer` 為 false 代表沒有設定寄信。
pub fn harness_full(now: i64, users: Vec<UserCache>, registration: Option<Value>, with_mailer: bool) -> Harness {
    let clock = Arc::new(AtomicI64::new(now));
    let c = clock.clone();
    let repo = Arc::new(InMemoryUserRepository::with(users));
    let mail = Arc::new(FakeMailer::default());
    let mut config = lib_app::lib_config::Configuration::new();
    config.set("Jwt:SigningKey", KEY);
    if let Some(r) = registration {
        config.add_json_str(&json!({ "Registration": r }).to_string()).unwrap();
    }
    let state = rag::build_state(
        &config,
        std::path::Path::new("."),
        rag::Dependencies { users: repo.clone(), mailer: with_mailer.then(|| mail.clone() as Arc<dyn Mailer>), clock: Arc::new(move || c.load(Ordering::SeqCst)) },
    )
    .unwrap();
    let tokens = state.tokens.clone();
    // 受保護端點的代表：任何 `CurrentUser` 檢查都一樣，所以用一個最小的路由測試
    let protected = Router::new().route("/api/v1/Test/Me", get(|CurrentUser(id): CurrentUser| async move { id.to_string() })).with_state(state.clone());
    let app = rag::routes(state)
        .merge(protected)
        .layer(lib_http::catch_panic_layer())
        .layer(axum::middleware::from_fn_with_state(Arc::new(ExceptionHandlingOptions::default()), lib_http::exception_handling));
    Harness { app, users: repo, tokens, clock, mail }
}

pub fn harness_at(now: i64, users: Vec<UserCache>) -> Harness {
    harness_full(now, users, None, false)
}

/// 啟用自行註冊（驗證頁在 https://web.test/verify-email），並接上假的寄信。
pub fn registration_harness() -> Harness {
    harness_full(now_secs(), seed(), Some(json!({ "Enabled": true, "VerifyUrlBase": "https://web.test/verify-email", "ResendCooldownSeconds": 60 })), true)
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

pub fn harness() -> Harness {
    harness_at(now_secs(), seed())
}

pub struct Response {
    pub status: StatusCode,
    pub content_type: Option<String>,
    pub body: String,
}

impl Response {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("不是 JSON: {}", self.body))
    }
}

impl Harness {
    /// 這個測試環境的「現在」（固定的假時鐘），造 token 時一律用它，避免和真實時間之間的競態。
    pub fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    pub async fn send(&self, req: Request<Body>) -> Response {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let content_type = res.headers().get("content-type").map(|v| v.to_str().unwrap().to_owned());
        let body = String::from_utf8(axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
        Response { status, content_type, body }
    }

    pub async fn post(&self, path: &str, body: Value) -> Response {
        self.send(Request::post(path).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()).await
    }

    pub async fn login(&self, account: &str, password: &str) -> Response {
        self.post("/api/v1/Auth/Login", json!({ "Account": account, "Password": password })).await
    }

    pub async fn refresh(&self, token: &str) -> Response {
        self.post("/api/v1/Auth/Refresh", json!({ "RefreshToken": token })).await
    }

    pub async fn get_with(&self, path: &str, token: Option<&str>) -> Response {
        let mut r = Request::get(path);
        if let Some(t) = token {
            r = r.header("authorization", format!("Bearer {t}"));
        }
        self.send(r.body(Body::empty()).unwrap()).await
    }

    pub async fn me(&self, token: Option<&str>) -> Response {
        self.get_with("/api/v1/Test/Me", token).await
    }
}

/// 用任意 claim 與金鑰簽一個 HS256 token，造出各種偽造情況。
pub fn forge(claims: Value, key: &str) -> String {
    jsonwebtoken::encode(&jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256), &claims, &jsonwebtoken::EncodingKey::from_secret(key.as_bytes())).unwrap()
}

pub const SUBJECT_CLAIM: &str = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier";

pub fn claims(subject: Option<&str>, token_use: Option<&str>, now: i64, nbf: i64, exp: i64) -> Value {
    let mut c = json!({ "jti": "x", "nbf": nbf, "exp": exp, "iss": "Kaikai", "aud": "Audience" });
    let _ = now;
    if let Some(s) = subject {
        c[SUBJECT_CLAIM] = s.into();
    }
    if let Some(t) = token_use {
        c["token_use"] = t.into();
    }
    c
}
