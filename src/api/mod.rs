//! HTTP 端點。路徑為 `/api/v1/<Controller>/<Action>`。

pub mod auth;
pub mod auth_registration;

use axum::Router;

use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().nest("/api/v1/Auth", auth::routes().merge(auth_registration::routes()))
}
