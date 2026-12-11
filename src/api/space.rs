//! 空間：列出、建立、重新命名、目前空間。

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    middleware,
    routing::{get, post, put},
};
use lib_app::{
    lib_http::{ApiError, ApiJson, HttpError, StatusCode},
    lib_ratelimit::{Partition, RateLimitOptions, RateLimitPolicy, client_ip, rate_limit},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{CurrentUser, parse_user_id},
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

async fn list(CurrentUser(user_id): CurrentUser, State(state): State<AppState>) -> Result<Json<Vec<SpaceVm>>, ApiError> {
    let memberships = state.spaces.active_memberships(user_id).await?;
    // 角色不認得的成員資格不列出
    Ok(Json(memberships.into_iter().filter(|m| permissions_of(&m.role).is_some()).map(vm).collect()))
}

async fn create(CurrentUser(user_id): CurrentUser, State(state): State<AppState>, ApiJson(req): ApiJson<SaveSpaceParam>) -> Result<Json<SpaceVm>, ApiError> {
    Ok(Json(vm(state.space_management.create(user_id, &req.name).await?)))
}

async fn rename(CurrentUser(user_id): CurrentUser, State(state): State<AppState>, Path(id): Path<String>, ApiJson(req): ApiJson<SaveSpaceParam>) -> Result<Json<SpaceVm>, ApiError> {
    let id: i32 = id.parse().map_err(|_| HttpError::new(StatusCode::BAD_REQUEST, "無效的空間編號"))?;
    Ok(Json(vm(state.space_management.rename(user_id, id, &req.name).await?)))
}

async fn current(ctx: SpaceExecution) -> Json<CurrentSpaceVm> {
    let SpaceExecution { space, resource } = ctx;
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
