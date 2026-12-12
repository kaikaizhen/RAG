use std::sync::Arc;

use axum::extract::FromRef;
use lib_app::{lib_auth::SubjectState, lib_password::PasswordHasher};

use crate::{
    db::{space::SpaceRepository, user::UserRepository},
    knowledge::{qa_type::QaTypeService, question::QuestionService, search::KnowledgeSearch},
    registration::RegistrationService,
    space::SpaceManagement,
};

/// 各個端點共用的服務。
#[derive(Clone)]
pub struct AppState {
    pub users: Arc<dyn UserRepository>,
    pub skills: Arc<crate::skills::Registry>,
    pub tools: Arc<crate::tools::Registry>,
    pub skill_default_budget: i32,
    pub skill_max_budget: i32,
    pub spaces: Arc<dyn SpaceRepository>,
    pub space_management: Arc<SpaceManagement>,
    pub qa_types: Arc<QaTypeService>,
    pub questions: Arc<QuestionService>,
    pub knowledge_search: Arc<KnowledgeSearch>,
    pub chat: Arc<crate::chat::ChatService>,
    pub notes: Arc<crate::notes::service::NoteService>,
    pub webhooks: Arc<crate::webhook::service::Service>,
    pub api_tokens: Arc<crate::api_token::Service>,
    /// 建立空間的流量上限（每人每分鐘 `SpaceManagement:CreatePerMinute` 次，預設 5）。
    pub space_create_limit: lib_app::lib_ratelimit::RateLimitPolicy,
    pub note_write_limit: lib_app::lib_ratelimit::RateLimitPolicy,
    pub tokens: SubjectState,
    pub hasher: Arc<PasswordHasher>,
    pub registration: Arc<RegistrationService>,
}

impl FromRef<AppState> for SubjectState {
    fn from_ref(s: &AppState) -> Self {
        s.tokens.clone()
    }
}
