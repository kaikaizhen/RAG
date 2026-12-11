//! 目前登入的使用者：從 `Authorization: Bearer <access token>` 取得使用者 id。

use axum::{
    Json,
    extract::{FromRef, FromRequestParts},
    http::{HeaderValue, header::WWW_AUTHENTICATE, request::Parts},
    response::{IntoResponse, Response},
};
use lib_app::{
    lib_auth::{Subject, SubjectState},
    lib_http::StatusCode,
};
use serde_json::json;

/// 使用者 id 必須是純數字（不接受正負號、空白）且大於 0；其他一律視為無效。
pub fn parse_user_id(subject: &str) -> Option<i32> {
    if subject.is_empty() || !subject.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    subject.parse::<i32>().ok().filter(|id| *id > 0)
}

/// 需要登入的端點沒帶有效的存取權杖時的回應：`401`，內容 `{"error":"Unauthorized"}`，並附 `WWW-Authenticate: Bearer`。
#[derive(Debug, Clone, Copy)]
pub struct AuthRejection;

impl IntoResponse for AuthRejection {
    fn into_response(self) -> Response {
        let mut res = (StatusCode::UNAUTHORIZED, Json(json!({ "error": "Unauthorized" }))).into_response();
        res.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        res
    }
}

/// 通過驗證的使用者 id。缺少、無效、過期、不是存取權杖、使用者 id 不是正整數，一律 401。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentUser(pub i32);

impl<St> FromRequestParts<St> for CurrentUser
where
    St: Send + Sync,
    SubjectState: FromRef<St>,
{
    type Rejection = AuthRejection;

    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Self::Rejection> {
        let Subject(subject) = Subject::from_request_parts(parts, state).await.map_err(|_| AuthRejection)?;
        parse_user_id(&subject).map(CurrentUser).ok_or(AuthRejection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_positive_plain_integers_are_valid_user_ids() {
        assert_eq!(parse_user_id("1"), Some(1));
        assert_eq!(parse_user_id("42"), Some(42));
        assert_eq!(parse_user_id("2147483647"), Some(i32::MAX));
        for bad in ["", "0", "-1", "+1", " 1", "1 ", "abc", "1.5", "2147483648", "٣", "１"] {
            assert_eq!(parse_user_id(bad), None, "{bad:?}");
        }
    }
}
