//! 整理檢索用的種類編號。

use lib_app::lib_http::{HttpError, StatusCode};

pub const MAX_TYPES: usize = 50;

pub fn normalize(value: Option<&str>) -> Result<Option<String>, HttpError> {
    let Some(value) = value else { return Ok(None) };
    let mut ids = Vec::new();
    for part in value.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let id = if part.bytes().all(|c| c.is_ascii_digit()) { part.parse::<i32>().ok() } else { None };
        let Some(id) = id.filter(|id| *id > 0) else {
            return Err(HttpError::new(StatusCode::BAD_REQUEST, "種類必須是種類編號，多個以逗號分隔"));
        };
        if !ids.contains(&id) { ids.push(id); }
    }
    if ids.len() > MAX_TYPES {
        return Err(HttpError::new(StatusCode::BAD_REQUEST, "一次最多指定 50 個種類"));
    }
    Ok((!ids.is_empty()).then(|| ids.iter().map(i32::to_string).collect::<Vec<_>>().join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_deduplicates_type_ids() {
        assert_eq!(normalize(None).unwrap(), None);
        assert_eq!(normalize(Some(" , , ")).unwrap(), None);
        assert_eq!(normalize(Some(" 001, 2,1,, 02 ")).unwrap().as_deref(), Some("1,2"));
    }

    #[test]
    fn rejects_invalid_or_out_of_range_type_ids() {
        for input in ["0", "-1", "+1", "1 2", "１２", "2147483648", "1,no"] {
            let err = normalize(Some(input)).unwrap_err();
            assert_eq!(err.status, StatusCode::BAD_REQUEST, "{input}");
            assert_eq!(err.message, "種類必須是種類編號，多個以逗號分隔");
        }
    }

    #[test]
    fn limits_the_number_of_distinct_types() {
        let fifty = (1..=50).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        assert!(normalize(Some(&format!("{fifty},1"))).is_ok());
        let err = normalize(Some(&format!("{fifty},51"))).unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(err.message, "一次最多指定 50 個種類");
    }
}
