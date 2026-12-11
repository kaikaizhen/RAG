//! 空間：列出、建立、重新命名、目前空間。

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    middleware,
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use lib_app::{
    lib_http::{ApiError, ApiJson, HttpError, StatusCode},
    lib_ratelimit::{Partition, RateLimitOptions, RateLimitPolicy, client_ip, rate_limit},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{CurrentUser, AuthRejection, parse_user_id},
    db::space::SpaceMembership,
    space::{SpaceExecution, roles::permissions_of},
    state::AppState,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveSpaceParam {
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpaceVm {
    #[serde(rename = "spaceID")]
    space_id: i32,
    key: String,
    name: String,
    role: String,
    is_default: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CurrentSpaceVm {
    #[serde(rename = "spaceID")]
    space_id: i32,
    key: String,
    name: String,
    role: String,
    permissions: Vec<&'static str>,
    #[serde(rename = "repositoryID")]
    repository_id: Option<String>,
    #[serde(rename = "projectID")]
    project_id: Option<String>,
}

fn vm(m: SpaceMembership) -> SpaceVm {
    SpaceVm { space_id: m.space_id, key: m.space_key, name: m.space_name, role: m.role, is_default: m.is_default }
}

/// 建立空間的流量上限：每個使用者每分鐘 `per_minute` 次（拿不到使用者就依用戶端 IP）。
pub fn create_limit(state: &AppState, per_minute: u32) -> Result<RateLimitPolicy, &'static str> {
    let tokens = state.tokens.clone();
    RateLimitPolicy::keyed(RateLimitOptions { permit_limit: per_minute, window: Duration::from_secs(60), partition: Partition::ClientIp }, move |req: &Request| {
        if let Some(identity) = req.extensions().get::<crate::api_token::Identity>() { return format!("user:{}", identity.user_id); }
        req.headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .and_then(|t| tokens.validate_access(t))
            .and_then(|s| parse_user_id(&s))
            .map_or_else(|| client_ip(req), |id| format!("user:{id}"))
    })
}

pub fn routes(limit: RateLimitPolicy) -> Router<AppState> {
    Router::new()
        .route("/", get(list))
        .route("/", post(create).route_layer(middleware::from_fn_with_state(limit, rate_limit)))
        .route("/{id}", put(rename))
        .route("/current", get(current))
}

async fn list(user: Result<CurrentUser, AuthRejection>, State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<SpaceVm>>, Response> {
    let raw = headers.get("authorization").and_then(|h|h.to_str().ok()).and_then(|h|h.strip_prefix("Bearer "));
    let token = if let Some(raw)=raw.filter(|v|v.starts_with("rag_pat_")) {
        let token=state.api_tokens.authenticate(raw).await.map_err(IntoResponse::into_response)?.ok_or_else(||AuthRejection.into_response())?;
        if !token.has("space.read") { return Err(ApiError::from(HttpError::new(StatusCode::FORBIDDEN,"Forbidden")).into_response()); } Some(token)
    } else { None };
    let user_id=if let Some(token)=&token {token.user_id} else {user.map_err(IntoResponse::into_response)?.0};
    let memberships=state.spaces.active_memberships(user_id).await.map_err(|e|ApiError::from(e).into_response())?;
    Ok(Json(memberships.into_iter().filter(|m|permissions_of(&m.role).is_some() && token.as_ref().is_none_or(|t|t.space_ids.is_empty()||t.space_ids.contains(&m.space_id))).map(vm).collect()))
}

async fn create(CurrentUser(user_id): CurrentUser, State(state): State<AppState>, ApiJson(req): ApiJson<SaveSpaceParam>) -> Result<Json<SpaceVm>, ApiError> {
    Ok(Json(vm(state.space_management.create(user_id, &req.name).await?)))
}

async fn rename(CurrentUser(user_id): CurrentUser, State(state): State<AppState>, Path(id): Path<String>, ApiJson(req): ApiJson<SaveSpaceParam>) -> Result<Json<SpaceVm>, ApiError> {
    let id: i32 = id.parse().map_err(|_| HttpError::new(StatusCode::BAD_REQUEST, "無效的空間編號"))?;
    Ok(Json(vm(state.space_management.rename(user_id, id, &req.name).await?)))
}

async fn current(ctx: SpaceExecution) -> Json<CurrentSpaceVm> {
    let SpaceExecution { space, resource, .. } = ctx;
    // `BTreeSet` 已依字串排序（逐位元組比較）
    Json(CurrentSpaceVm {
        space_id: space.space_id,
        key: space.space_key,
        name: space.space_name,
        role: space.role,
        permissions: space.permissions.into_iter().collect(),
        repository_id: resource.repository_id,
        project_id: resource.project_id,
    })
}
