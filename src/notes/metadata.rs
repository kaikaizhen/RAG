//! 筆記標籤與關聯的資料結構及驗證。
use lib_app::lib_http::{HttpError, StatusCode};
use serde::Serialize;
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag { pub id: i32, pub name: String, pub color: Option<String>, pub note_count: i64 }
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Related { pub id: i32, pub title: String, pub revision: i32 }
pub fn tag_name(value: &str) -> Result<Option<String>, HttpError> {
    let name = value.trim().strip_prefix('#').unwrap_or(value.trim()).trim();
    if name.is_empty() { return Ok(None); }
    if name.encode_utf16().count() > 50 || name.contains(',') || name.chars().any(char::is_control) { return Err(HttpError::new(StatusCode::BAD_REQUEST, "標籤最長 50 字，且不可含逗號或控制字元")); }
    Ok(Some(name.into()))
}
pub fn tag_color(value: Option<&str>) -> Result<Option<String>, HttpError> {
    let Some(color) = value.map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    if ["gray", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"].contains(&color) { return Ok(Some(color.into())); }
    if color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()) { return Ok(Some(color.to_ascii_uppercase())); }
    Err(HttpError::new(StatusCode::BAD_REQUEST, "不支援的顏色：請用 #RRGGBB，或 gray, red, orange, yellow, green, teal, blue, purple, pink"))
}
pub fn normalize_tags(names: &[String]) -> Result<Vec<String>, HttpError> {
    let mut out: Vec<String> = Vec::new();
    for raw in names { if let Some(name) = tag_name(raw)? { if !out.iter().any(|n| n.to_lowercase() == name.to_lowercase()) { out.push(name); } } }
    if out.len() > 20 { return Err(HttpError::new(StatusCode::BAD_REQUEST, "一篇筆記最多 20 個標籤")); }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_and_colors_are_normalized_and_validated() {
        assert_eq!(normalize_tags(&[" #DB ".into(), "db".into(), "後端".into()]).unwrap(), ["DB", "後端"]);
        assert!(tag_name("a,b").is_err()); assert_eq!(tag_color(Some("#12ab34")).unwrap().as_deref(), Some("#12AB34"));
        assert!(tag_color(Some("neon")).is_err()); assert_eq!(tag_color(Some(" ")).unwrap(), None);
    }
}
