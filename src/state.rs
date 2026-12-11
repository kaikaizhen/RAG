use std::sync::Arc;

use axum::extract::FromRef;
use lib_app::{lib_auth::SubjectState, lib_password::PasswordHasher};

use crate::{db::user::UserRepository, registration::RegistrationService};

/// 各個端點共用的服務。
#[derive(Clone)]
pub struct AppState {
    pub users: Arc<dyn UserRepository>,
    pub tokens: SubjectState,
    pub hasher: Arc<PasswordHasher>,
    pub registration: Arc<RegistrationService>,
}

impl FromRef<AppState> for SubjectState {
    fn from_ref(s: &AppState) -> Self {
        s.tokens.clone()
    }
}
