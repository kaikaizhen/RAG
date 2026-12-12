//! 自行註冊的端點。這兩個端點是匿名的，各自有流量上限。

use axum::{Json, Router, extract::State, middleware, routing::post};
use lib_app::{
    lib_http::{ApiError, ApiJson},
    lib_ratelimit::{Partition, RateLimitOptions, RateLimitPolicy, rate_limit},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterParam {
    account: String,
    password: String,
    name_zh: Option<String>,
    name_en: Option<String>,
    name_other: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifyEmailParam {
    token: String,
}

#[derive(Serialize)]
struct RegistrationResultVm {
    status: &'static str,
    message: &'static str,
}

/// 流量上限。寄信的 `Register` 以全域為單位限制總量（每分鐘 30 次），同一信箱另有冷卻時間；
/// `VerifyEmail` 依用戶端 IP（每分鐘 60 次）；放在反向代理後面時，依 `Library:ClientIp` 設定取得真正的用戶端。
pub fn routes() -> Router<AppState> {
    let limit = |permit_limit, partition| RateLimitPolicy::new(RateLimitOptions { permit_limit, window: Duration::from_secs(60), partition }).expect("固定的流量上限設定合法");
    Router::new()
        .route("/Register", post(register).route_layer(middleware::from_fn_with_state(limit(30, Partition::Global), rate_limit)))
        .route("/VerifyEmail", post(verify_email).route_layer(middleware::from_fn_with_state(limit(60, Partition::ClientIp), rate_limit)))
}

async fn register(State(state): State<AppState>, ApiJson(req): ApiJson<RegisterParam>) -> Result<Json<RegistrationResultVm>, ApiError> {
    state.registration.register(&req.account, &req.password, req.name_zh.as_deref(), req.name_en.as_deref(), req.name_other.as_deref()).await?;
    Ok(Json(RegistrationResultVm { status: "pending", message: "若此信箱可以註冊，驗證信已寄出，請到信箱點擊連結完成註冊" }))
}

async fn verify_email(State(state): State<AppState>, ApiJson(req): ApiJson<VerifyEmailParam>) -> Result<Json<RegistrationResultVm>, ApiError> {
    state.registration.verify_email(&req.token).await?;
    Ok(Json(RegistrationResultVm { status: "verified", message: "信箱已驗證，帳號已啟用，請登入" }))
}
