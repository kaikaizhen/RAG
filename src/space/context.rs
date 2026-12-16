//! 需要「空間內容」的端點用的 extractor：登入 → 讀 `X-Space-Id` → 依成員資格決定空間 → 檢查資源範圍。
//!
//! 空間**只能**由這個標頭選擇：查詢字串或請求內容裡的空間編號不影響結果，也就不能用來越權。
//! 錯誤回應都是 `{"error": "<訊息>"}`：401 未登入、400 標頭格式不對、403 不能用這個空間或資源範圍。

use axum::{
    Json,
    extract::FromRequestParts,
    http::{HeaderMap, StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::resolver::{SpaceContext, SpaceResolutionFailure, resolve};
use crate::{
    auth::{AuthRejection, CurrentUser},
    state::AppState,
};

pub const SPACE_ID_HEADER: &str = "x-space-id";
pub const REPOSITORY_ID_HEADER: &str = "x-repository-id";
pub const PROJECT_ID_HEADER: &str = "x-project-id";

#[derive(Debug)]
pub enum SpaceRejection {
    Unauthorized,
    Failed(StatusCode, &'static str),
}

impl IntoResponse for SpaceRejection {
    fn into_response(self) -> Response {
        match self {
            SpaceRejection::Unauthorized => AuthRejection.into_response(),
            SpaceRejection::Failed(status, message) => (status, Json(json!({ "error": message }))).into_response(),
        }
    }
}

impl From<AuthRejection> for SpaceRejection {
    fn from(_: AuthRejection) -> Self {
        SpaceRejection::Unauthorized
    }
}

/// 資源範圍（儲存庫、專案）。目前沒有任何可以授權它們的來源，所以只允許「沒有指定」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceScope {
    pub repository_id: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceExecution {
    pub space: SpaceContext,
    pub resource: ResourceScope,
    pub token: Option<crate::api_token::Identity>,
}

/// 沒有標頭 → `None`；恰好一個、純數字（不接受正負號與空白）、大於 0 → `Some`；其他（多個、空字串、非數字）→ 錯誤。
pub fn parse_space_hint(headers: &HeaderMap) -> Result<Option<i32>, ()> {
    let mut values = headers.get_all(SPACE_ID_HEADER).iter();
    let Some(first) = values.next() else { return Ok(None) };
    if values.next().is_some() {
        return Err(());
    }
    let text = first.to_str().map_err(|_| ())?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    text.parse::<i32>().ok().filter(|id| *id > 0).map(Some).ok_or(())
}

/// 空字串視為沒指定；多個值視為「有指定」（交給後面拒絕）。
fn hint(headers: &HeaderMap, name: &str) -> Option<String> {
    let joined = headers.get_all(name).iter().map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).collect::<Vec<_>>().join(",");
    (!joined.is_empty()).then_some(joined)
}

impl FromRequestParts<AppState> for SpaceExecution {
    type Rejection = SpaceRejection;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let raw = parts.headers.get("authorization").and_then(|h|h.to_str().ok()).and_then(|h|h.strip_prefix("Bearer "));
        let token = if let Some(raw)=raw.filter(|v|v.starts_with("rag_pat_")) {
            let path=parts.extensions.get::<axum::extract::OriginalUri>().map(|u|u.0.path()).unwrap_or(parts.uri.path());
            let required=crate::api_token::required_scope(parts.method.as_str(),path).ok_or(SpaceRejection::Unauthorized)?;
            let token=if let Some(identity)=parts.extensions.get::<crate::api_token::Identity>() {identity.clone()} else { state.api_tokens.authenticate(raw).await.map_err(|_|SpaceRejection::Failed(StatusCode::INTERNAL_SERVER_ERROR,"Internal Server Error"))?.ok_or(SpaceRejection::Unauthorized)? };
            if !token.has(required) { return Err(SpaceRejection::Failed(StatusCode::FORBIDDEN,"Forbidden")); }
            Some(token)
        } else { None };
        let user_id = if let Some(token)=&token {token.user_id} else {CurrentUser::from_request_parts(parts,state).await?.0};
        let space_hint = parse_space_hint(&parts.headers).map_err(|()| SpaceRejection::Failed(StatusCode::BAD_REQUEST, "Invalid space selection"))?;
        let memberships = state.spaces.active_memberships(user_id).await.map_err(|e| {
            tracing::error!(error = %e, "讀取成員資格失敗");
            SpaceRejection::Failed(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error")
        })?;
        // 權杖限定了 Space 時，只在這些 Space 裡挑：沒帶 X-Space-Id 也不會落到範圍外的預設空間。
        let memberships: Vec<_> = match token.as_ref().filter(|t| !t.space_ids.is_empty()) {
            Some(t) => memberships.into_iter().filter(|m| t.space_ids.contains(&m.space_id)).collect(),
            None => memberships,
        };
        let space = resolve(user_id, space_hint, &memberships).map_err(|f| match f {
            SpaceResolutionFailure::SelectionRequired => SpaceRejection::Failed(StatusCode::FORBIDDEN, "Space selection required"),
            _ => SpaceRejection::Failed(StatusCode::FORBIDDEN, "Forbidden space"),
        })?;
        if token.as_ref().is_some_and(|t|!t.space_ids.is_empty()&&!t.space_ids.contains(&space.space_id)) { return Err(SpaceRejection::Failed(StatusCode::FORBIDDEN,"Forbidden space")); }
        if hint(&parts.headers, REPOSITORY_ID_HEADER).is_some() || hint(&parts.headers, PROJECT_ID_HEADER).is_some() {
            return Err(SpaceRejection::Failed(StatusCode::FORBIDDEN, "Forbidden resource scope"));
        }
        Ok(SpaceExecution { space, resource: ResourceScope::default(), token })
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append(SPACE_ID_HEADER, HeaderValue::from_bytes(v.as_bytes()).unwrap());
        }
        h
    }

    #[test]
    fn the_space_hint_is_a_single_positive_plain_integer() {
        assert_eq!(parse_space_hint(&headers(&[])), Ok(None));
        assert_eq!(parse_space_hint(&headers(&["7"])), Ok(Some(7)));
        assert_eq!(parse_space_hint(&headers(&["2147483647"])), Ok(Some(i32::MAX)));
        for bad in ["abc", "0", "-1", "+1", " 100", "100 ", "", "1.5", "2147483648", "１"] {
            assert_eq!(parse_space_hint(&headers(&[bad])), Err(()), "{bad:?}");
        }
        assert_eq!(parse_space_hint(&headers(&["1", "1"])), Err(()), "同一個值出現兩次也不行");
        assert_eq!(parse_space_hint(&headers(&["1", "2"])), Err(()));
    }

    #[test]
    fn the_header_name_is_case_insensitive() {
        let mut h = HeaderMap::new();
        h.insert(axum::http::HeaderName::from_static("x-space-id"), HeaderValue::from_static("5"));
        assert_eq!(parse_space_hint(&h), Ok(Some(5)));
    }

    #[test]
    fn resource_hints_are_empty_when_blank_and_present_otherwise() {
        let mut h = HeaderMap::new();
        assert_eq!(hint(&h, REPOSITORY_ID_HEADER), None);
        h.insert(REPOSITORY_ID_HEADER, HeaderValue::from_static(""));
        assert_eq!(hint(&h, REPOSITORY_ID_HEADER), None, "空字串視為沒指定");
        h.insert(REPOSITORY_ID_HEADER, HeaderValue::from_static("r1"));
        assert_eq!(hint(&h, REPOSITORY_ID_HEADER).as_deref(), Some("r1"));
        h.append(PROJECT_ID_HEADER, HeaderValue::from_static("a"));
        h.append(PROJECT_ID_HEADER, HeaderValue::from_static("b"));
        assert_eq!(hint(&h, PROJECT_ID_HEADER).as_deref(), Some("a,b"));
    }
}
