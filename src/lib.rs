//! RAG 後端：載入設定、組裝共用函式庫、掛上路由。

pub mod api;
pub mod api_token;
pub mod auth;
pub mod db;
pub mod chat;
pub mod knowledge;
pub mod inbox;
pub mod notes;
pub mod webhook;
pub mod registration;
pub mod skills;
pub mod rag;
pub mod space;
pub mod state;
pub mod streaming;
pub mod tools;

use std::{path::Path, sync::Arc};

use axum::{Json, Router, routing::get};
use lib_app::{
    App,
    lib_auth::SubjectTokens,
    lib_config::{self, Configuration},
    lib_cors::CorsPolicyOptions,
    lib_http::{ExceptionHandlingOptions, client_ip::ClientIpOptions},
    lib_logging::LoggingOptions,
    lib_mail::{MailOptions, MailService},
    lib_openapi::{self, SwaggerOptions, VersionedDocument},
    lib_password::PasswordHasher,
    lib_versioning::ApiVersion,
};
use serde_json::json;

use crate::{
    db::{note::NoteRepository, chat::ChatRepository, qa::QaTypeRepository, question::QuestionRepository, space::SpaceRepository, user::UserRepository},
    knowledge::{qa_type::QaTypeService, question::QuestionService, search::{KnowledgeSearch, SearchOptions}},
    rag::{RagGateway, HttpRagGateway},
    registration::{RegistrationOptions, RegistrationService, mailer::{Mailer, RegistrationMailer}, token::RegistrationTokens},
    space::SpaceManagement,
    state::AppState,
};

/// RAG_Server（Python 向量服務）的位址設定，設定檔區段 `RagOption`。
#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct RagOption {
    pub base_url: String,
    pub to_vector_url: String,
    pub ask_url: String,
    pub search_url: String,
    pub delete_url: String,
    pub collection_url: String,
    pub internal_api_key: String,
    pub public_space_id: i32,
}

impl Default for RagOption {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:8007".into(),
            to_vector_url: "/questionsToVector".into(),
            ask_url: "/ask".into(),
            search_url: "/search".into(),
            delete_url: "/questions/".into(),
            collection_url: "/collections".into(),
            internal_api_key: String::new(),
            public_space_id: 0,
        }
    }
}

pub fn routes(state: AppState) -> Router {
    let space_create_limit = state.space_create_limit.clone();
    let note_write_limit = state.note_write_limit.clone();
    let api_tokens = state.api_tokens.clone();
    let document: serde_json::Value = serde_json::from_str(include_str!("../docs/legacy-dotnet/openapi/rag-api.v1.json"))
        .expect("內建 API 規格必須是有效 JSON");
    let mut patterns: Vec<String> = document["paths"].as_object().expect("內建 API 規格必須有路由").keys().cloned().collect();
    patterns.extend(patterns.clone().into_iter().map(|path| format!("{path}/")));
    patterns.push("/health".into());
    let options = SwaggerOptions { title: "RAG 應用平台".into(), description: "RAG 應用平台 API 規格參考".into(), ..Default::default() };
    let docs = lib_openapi::router(&options, vec![VersionedDocument { version: ApiVersion::new(1, 0), deprecated: false, document }])
        .expect("內建 API 文件設定必須有效");
    let router = Router::new().route("/health", get(|| async { Json(json!({ "status": "ok" })) })).merge(api::routes(space_create_limit, note_write_limit).with_state(state)).layer(axum::middleware::from_fn_with_state(api_tokens, api_token::identify)).merge(docs);
    let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
    lib_app::lib_http::case_insensitive_routes::wrap(router, &patterns).expect("API 路由樣板必須有效")
}

/// 組出服務所需的外部相依（資料存取、寄信、時鐘）。正式環境由 [`build_app`] 依設定建立；測試可以換成假的。
pub struct Dependencies {
    pub users: Arc<dyn UserRepository>,
    pub spaces: Arc<dyn SpaceRepository>,
    pub qa: Arc<dyn QaTypeRepository>,
    pub questions: Arc<dyn QuestionRepository>,
    pub chats: Arc<dyn ChatRepository>,
    pub notes: Arc<dyn NoteRepository>,
    pub webhooks: Arc<dyn webhook::repository::Repository>,
    pub api_tokens: Arc<dyn api_token::repository::Repository>,
    pub webhook_sender: Arc<dyn webhook::service::Sender>,
    pub gateway: Arc<dyn RagGateway>,
    /// 沒有就是沒設定寄信，不開放註冊。
    pub mailer: Option<Arc<dyn Mailer>>,
    /// 以秒為單位的 Unix 時間（權杖與冷卻期共用）。
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

pub fn system_clock() -> Arc<dyn Fn() -> i64 + Send + Sync> {
    Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_default())
}

/// 讀設定、驗證，組出各端點共用的服務。設定有誤會回傳錯誤。
pub fn build_state(config: &Configuration, base_dir: &Path, deps: Dependencies) -> Result<AppState, Box<dyn std::error::Error>> {
    let jwt = auth::load_subject_options(config, base_dir)?;
    let registration_options: RegistrationOptions = config.bind("Registration")?;
    registration_options.validate(deps.mailer.is_some())?;
    let search_options: SearchOptions = config.bind("ContextRuntime")?;
    search_options.validate()?;
    let hasher = Arc::new(PasswordHasher::default());
    let registration = RegistrationService::new(
        deps.users.clone(),
        registration_options.clone(),
        hasher.clone(),
        RegistrationTokens::new(jwt.signing_key.as_bytes(), deps.clock.clone()),
        RegistrationMailer::new(deps.mailer, registration_options),
        {
            let clock = deps.clock.clone();
            Arc::new(move || (clock() * 1000) as u64)
        },
    );
    let max_file_bytes: usize = config.get("SkillRuntime:MaxFileBytes").map_or(Ok(256 * 1024), |v| v.trim().parse())?;
    let skills = skills::Registry::load(config.get("SkillRuntime:Root"), base_dir, max_file_bytes)?;
    let search = Arc::new(KnowledgeSearch { questions: deps.questions.clone(), spaces: deps.spaces.clone(), gateway: deps.gateway.clone(), options: search_options.clone() });
    let cap_path = config.get("ToolRuntime:CapabilitiesFile").filter(|v|!v.is_empty()).unwrap_or("Configuration/capabilities.json");
    let config_path = if Path::new(cap_path).is_absolute() { std::path::PathBuf::from(cap_path) } else { base_dir.join(cap_path) };
    let known = std::collections::HashSet::from(["knowledge.search".to_string()]);
    let capabilities = tools::Config::load(&config_path, &known)?;
    let tools = tools::Registry::new(vec![Arc::new(tools::SearchAdapter(search.clone()))], capabilities)?;
    let mut state = AppState {
        skills: Arc::new(skills),
        tools: Arc::new(tools),
        skill_default_budget: search_options.default_token_budget,
        skill_max_budget: search_options.max_token_budget,
        users: deps.users.clone(),
        space_management: Arc::new(SpaceManagement::new(deps.spaces.clone())),
        qa_types: Arc::new(QaTypeService::new(deps.qa.clone(), deps.spaces.clone())),
        questions: Arc::new(QuestionService { questions: deps.questions.clone(), qa: deps.qa.clone(), gateway: deps.gateway.clone() }),
        knowledge_search: search,
        chat: Arc::new(chat::ChatService { chats: deps.chats, spaces: deps.spaces.clone(), gateway: deps.gateway }),
        api_tokens: Arc::new(api_token::Service { repo: deps.api_tokens, users: deps.users.clone(), spaces: deps.spaces.clone(), clock: deps.clock.clone() }),
        webhooks: Arc::new(webhook::service::Service { repository: deps.webhooks, sender: deps.webhook_sender, protector: webhook::SecretProtector::new(jwt.signing_key.as_bytes()), clock: deps.clock.clone() }),
        notes: Arc::new(notes::service::NoteService { notes: deps.notes, qa: deps.qa, clock: deps.clock.clone() }),
        spaces: deps.spaces,
        tokens: Arc::new(SubjectTokens::with_clock(jwt, deps.clock)?),
        hasher,
        registration: Arc::new(registration),
        space_create_limit: lib_app::lib_ratelimit::RateLimitPolicy::new(Default::default())?,
        note_write_limit: lib_app::lib_ratelimit::RateLimitPolicy::new(Default::default())?,
    };
    let per_minute: u32 = config.get("SpaceManagement:CreatePerMinute").map_or(Ok(5), |v| v.trim().parse())?;
    state.space_create_limit = api::space::create_limit(&state, per_minute)?;
    let per_minute: u32 = config.get("Inbox:WritePerMinute").map_or(Ok(60), |v| v.trim().parse())?;
    state.note_write_limit = api::space::create_limit(&state, per_minute)?;
    Ok(state)
}

/// 組裝整個應用程式。設定有誤（金鑰、CORS、註冊…）會回傳錯誤：啟動就失敗，而不是帶病運行。
/// `base_dir` 是預設密鑰檔 `encryption_config.json` 所在的目錄。
pub fn build_app(config: &Configuration, environment: &str, base_dir: &Path, users: Arc<dyn UserRepository>, spaces: Arc<dyn SpaceRepository>, qa: Arc<dyn QaTypeRepository>, questions: Arc<dyn QuestionRepository>, chats: Arc<dyn ChatRepository>, notes: Arc<dyn NoteRepository>, webhooks: Arc<dyn webhook::repository::Repository>, api_tokens: Arc<dyn api_token::repository::Repository>) -> Result<App, Box<dyn std::error::Error>> {
    let logging: LoggingOptions = config.bind("Library:Logging")?;
    // 放在反向代理 / CDN 後面時，日誌與流量上限看到的用戶端 IP 依這個設定決定
    let client_ip: ClientIpOptions = config.bind("Library:ClientIp")?;
    // trace / metric 匯出（Library:Observability）；沒設 OtlpEndpoint 時只產生 trace id 給日誌用，不匯出
    let observability: lib_app::lib_observability::ObservabilityOptions = config.bind("Library:Observability")?;
    let cors: CorsPolicyOptions = config.bind("Library:Cors")?;
    let exceptions: ExceptionHandlingOptions = config.bind("Library:ExceptionHandling")?;
    // 有設定 `Library:Mail:Host` 才建立寄信服務（建立時會驗證必填欄位）
    let mail: MailOptions = config.bind("Library:Mail")?;
    let mailer: Option<Arc<dyn Mailer>> = if mail.host.trim().is_empty() { None } else { Some(Arc::new(MailService::new(mail)?)) };
    let gateway = Arc::new(HttpRagGateway::new(config.bind("RagOption")?)?);
    let state = build_state(config, base_dir, Dependencies { users, spaces, qa, questions, chats, notes, webhooks, api_tokens, webhook_sender: Arc::new(webhook::service::HttpSender), gateway, mailer, clock: system_clock() })?;
    let dispatcher_enabled = config.get("Webhooks:DispatcherEnabled").map_or(true, |v| !v.eq_ignore_ascii_case("false"));
    if dispatcher_enabled {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let webhooks = state.webhooks.clone();
            runtime.spawn(async move {
                let mut timer = tokio::time::interval(std::time::Duration::from_secs(5));
                let mut last_prune = 0;
                loop {
                    timer.tick().await;
                    if webhooks.run_once().await.is_err() { tracing::warn!("Webhook 通知處理失敗"); }
                    let now = (webhooks.clock)();
                    if now - last_prune >= 3600 {
                        if webhooks.repository.prune(&webhook::repository::format_time(now - 14 * 86400)).await.is_err() { tracing::warn!("Webhook 紀錄清理失敗"); }
                        last_prune = now;
                    }
                }
            });
        }
    }
    Ok(App::builder()
        .development(lib_config::is_development(environment))
        .logging_with(logging)
        .client_ip(client_ip)
        .observability(observability, lib_app::lib_otel::ServiceDefaults { service_name: "rag-api".into(), environment: environment.to_owned() })
        .exception_handling(exceptions)
        .cors(cors)
        .try_build(routes(state))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::user::InMemoryUserRepository;

    const KEY: &str = "0123456789abcdef0123456789abcdef-test-key";

    fn config(json: &str) -> Configuration {
        let mut c = Configuration::new();
        c.set("Jwt:SigningKey", KEY);
        c.add_json_str(json).unwrap();
        c
    }

    fn build(json: &str) -> Result<App, Box<dyn std::error::Error>> {
        {
            let repo = Arc::new(InMemoryUserRepository::default());
            build_app(&config(json), "Production", Path::new("."), repo.clone(), repo, Arc::new(crate::db::qa::InMemoryQaTypeRepository::default()), Arc::new(crate::db::question::InMemoryQuestionRepository::default()), Arc::new(crate::db::chat::InMemoryChatRepository::default()), Arc::new(crate::db::note::InMemoryNoteRepository::default()), Arc::new(crate::webhook::repository::MemoryRepository::default()), Arc::new(crate::api_token::repository::MemoryRepository::default()))
        }
    }

    #[test]
    fn the_shipped_appsettings_json_is_valid_and_builds_the_app() {
        let c = {
            let mut c = Configuration::new();
            c.set("Jwt:SigningKey", KEY);
            c.add_json_str(include_str!("../appsettings.json")).unwrap();
            c
        };
        {
            let repo = Arc::new(InMemoryUserRepository::default());
            assert!(build_app(&c, "Production", Path::new("."), repo.clone(), repo, Arc::new(crate::db::qa::InMemoryQaTypeRepository::default()), Arc::new(crate::db::question::InMemoryQuestionRepository::default()), Arc::new(crate::db::chat::InMemoryChatRepository::default()), Arc::new(crate::db::note::InMemoryNoteRepository::default()), Arc::new(crate::webhook::repository::MemoryRepository::default()), Arc::new(crate::api_token::repository::MemoryRepository::default())).is_ok());
        }
        let rag: RagOption = c.bind("RagOption").unwrap();
        assert_eq!((rag.base_url.as_str(), rag.ask_url.as_str()), ("http://localhost:8007", "/ask"));
    }

    #[test]
    fn the_smtp_mail_service_is_built_from_configuration_when_a_host_is_set() {
        let mail = r#""Library":{"Mail":{"Host":"smtp.example.com","Account":"bot@example.com","Password":"secret"}}"#;
        assert!(build(&format!(r#"{{{mail},"Registration":{{"Enabled":true,"VerifyUrlBase":"https://web.test/verify"}}}}"#)).is_ok());
        // 沒有寄信設定就不能開放註冊
        let e = build(r#"{"Registration":{"Enabled":true,"VerifyUrlBase":"https://web.test/verify"}}"#).err().unwrap().to_string();
        assert!(e.contains("寄信"), "{e}");
        // 寄信設定不完整（缺密碼）：在啟動時就失敗
        let e = build(r#"{"Library":{"Mail":{"Host":"smtp.example.com","Account":"bot@example.com"}}}"#).err().unwrap().to_string();
        assert!(e.contains("Password"), "{e}");
        // 沒有 Host 就當作沒設定寄信，不會因為其他欄位而失敗
        assert!(build(r#"{"Library":{"Mail":{"Account":"x"}}}"#).is_ok());
    }

    #[test]
    fn the_client_ip_settings_are_accepted_and_invalid_ones_fail_at_startup() {
        assert!(build(r#"{"Library":{"ClientIp":{"TrustedProxies":["192.0.2.0/24"],"Header":"X-Real-IP"}}}"#).is_ok());
        assert!(build(r#"{"Library":{"ClientIp":{"TrustedProxies":["192.0.2.0/24"]}}}"#).is_ok(), "標頭預設 X-Forwarded-For");
        let e = build(r#"{"Library":{"ClientIp":{"Header":"X-Real-IP"}}}"#).err().unwrap().to_string();
        assert!(e.contains("TrustedProxies"), "只設標頭沒有受信任的代理：{e}");
        let e = build(r#"{"Library":{"ClientIp":{"TrustedProxies":["not-a-range"]}}}"#).err().unwrap().to_string();
        assert!(e.contains("TrustedProxies"), "{e}");
    }

    /// 在反向代理後面，流量上限（依用戶端 IP）要看真正的用戶端，而不是代理：同一個用戶端用完額度，另一個不受影響。
    #[tokio::test]
    async fn the_per_client_rate_limit_sees_the_real_client_behind_a_trusted_proxy() {
        use axum::{body::Body, extract::ConnectInfo, http::Request};
        use tower::ServiceExt;
        let app = build(r#"{"Library":{"ClientIp":{"TrustedProxies":["192.0.2.0/24"]}}}"#).unwrap().router();
        let call = |client: &str| {
            let mut req = Request::post("/api/v1/Auth/VerifyEmail").header("content-type", "application/json").header("x-forwarded-for", format!("203.0.113.66, {client}")).body(Body::from(r#"{"token":"x"}"#)).unwrap();
            req.extensions_mut().insert(ConnectInfo(std::net::SocketAddr::new("192.0.2.3".parse().unwrap(), 5555)));
            req
        };
        for i in 0..60 {
            assert_ne!(app.clone().oneshot(call("198.51.100.1")).await.unwrap().status(), 429, "第 {i} 次還在額度內");
        }
        assert_eq!(app.clone().oneshot(call("198.51.100.1")).await.unwrap().status(), 429, "用完每分鐘 60 次");
        assert_ne!(app.clone().oneshot(call("198.51.100.2")).await.unwrap().status(), 429, "另一個用戶端不共用代理的額度");
    }

    #[test]
    fn invalid_configuration_fails_at_startup() {
        // 憑證 + 任意來源（沒列來源）是 CORS 規範禁止的組合
        assert!(build(r#"{"Library":{"Cors":{"AllowCredentials":true}}}"#).is_err());
        assert!(build(r#"{"Library":{"Logging":{"ConsoleFormat":"Yaml"}}}"#).is_err(), "無效的列舉值");
        assert!(build(r#"{"Registration":{"TokenLifetimeHours":"abc"}}"#).is_err());
        // 沒有簽章金鑰
        let mut c = Configuration::new();
        c.add_json_str("{}").unwrap();
        let repo = Arc::new(InMemoryUserRepository::default());
        assert!(build_app(&c, "Production", Path::new("/nonexistent"), repo.clone(), repo, Arc::new(crate::db::qa::InMemoryQaTypeRepository::default()), Arc::new(crate::db::question::InMemoryQuestionRepository::default()), Arc::new(crate::db::chat::InMemoryChatRepository::default()), Arc::new(crate::db::note::InMemoryNoteRepository::default()), Arc::new(crate::webhook::repository::MemoryRepository::default()), Arc::new(crate::api_token::repository::MemoryRepository::default())).is_err());
    }

    #[test]
    fn rag_option_has_the_documented_defaults() {
        let d = RagOption::default();
        assert_eq!((d.to_vector_url.as_str(), d.search_url.as_str(), d.delete_url.as_str(), d.collection_url.as_str()), ("/questionsToVector", "/search", "/questions/", "/collections"));
    }
}
