//! 驗證：登入與換發權杖。

use axum::{Json, Router, extract::State, routing::post};
use lib_app::lib_http::{ApiError, ApiJson, HttpError, StatusCode};
use serde::{Deserialize, Serialize};

use crate::{auth::parse_user_id, db::user::UserCache, state::AppState};

pub fn routes() -> Router<AppState> {
    Router::new().route("/Login", post(login)).route("/Refresh", post(refresh))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginParam {
    account: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RefreshParam {
    refresh_token: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LoginVm {
    #[serde(rename = "userID")]
    pub user_id: i32,
    pub name: String,
    pub access_token: String,
    pub refresh_token: String,
    pub manage: String,
}

fn unauthorized(message: &str) -> ApiError {
    HttpError::new(StatusCode::UNAUTHORIZED, message).into()
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(e.to_string())
}

/// PBKDF2 要幾十毫秒的 CPU，放到專用的執行緒，不要卡住處理請求的執行緒。
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(internal)
}

fn issue_session(state: &AppState, user: &UserCache) -> Result<LoginVm, ApiError> {
    let (access_token, refresh_token) = state.tokens.issue(&user.id.to_string()).map_err(internal)?;
    Ok(LoginVm {
        user_id: user.id,
        // 回應的顯示名稱用中文名稱，沒有就是空字串
        name: user.name_zh.clone().unwrap_or_default(),
        access_token,
        refresh_token,
        manage: user.manage.clone(),
    })
}

async fn login(State(state): State<AppState>, ApiJson(req): ApiJson<LoginParam>) -> Result<Json<LoginVm>, ApiError> {
    let Some(user) = state.users.get_by_account(&req.account).await? else {
        // 帳號不存在也做等量運算，避免以回應時間探測帳號
        let (hasher, password) = (state.hasher.clone(), req.password);
        blocking(move || hasher.burn_verification(&password)).await?;
        return Err(unauthorized("登入失敗"));
    };
    let (hasher, password, stored) = (state.hasher.clone(), req.password.clone(), user.password.clone());
    let check = blocking(move || hasher.verify(&password, &stored)).await?;
    if !check.ok {
        return Err(unauthorized("登入失敗"));
    }
    if check.needs_upgrade {
        // 舊版明文密碼（或過時的雜湊參數）在登入成功時升級為目前的雜湊
        let (hasher, password) = (state.hasher.clone(), req.password);
        let upgraded = blocking(move || hasher.hash(&password)).await?;
        state.users.set_password(user.id, &upgraded).await?;
    }
    Ok(Json(issue_session(&state, &user)?))
}

async fn refresh(State(state): State<AppState>, ApiJson(req): ApiJson<RefreshParam>) -> Result<Json<LoginVm>, ApiError> {
    let user_id = state.tokens.validate_refresh(&req.refresh_token).and_then(|s| parse_user_id(&s)).ok_or_else(|| unauthorized("Unauthorized"))?;
    let user = state.users.get_by_id(user_id).await?.ok_or_else(|| unauthorized("Unauthorized"))?;
    Ok(Json(issue_session(&state, &user)?))
}
