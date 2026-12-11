//! 空間（資料表 `Space`）與成員資格（`AccountSpace`）。

use lib_app::lib_repo::{Entity, FromRow, Value};

/// 帳號在空間裡的角色。
pub mod roles {
    pub const OWNER: &str = "owner";
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct Space {
    #[sqlx(rename = "ID")]
    pub id: i32,
    /// 唯一。自行註冊帳號的個人空間是 `u-<使用者編號>`。
    #[sqlx(rename = "Key")]
    pub key: String,
    #[sqlx(rename = "Name")]
    pub name: String,
    #[sqlx(rename = "IsActive")]
    pub is_active: bool,
}

impl Entity for Space {
    const TABLE: &'static str = "Space";
    const PRIMARY_KEY: &'static str = "ID";
    const COLUMNS: &'static [&'static str] = &["ID", "Key", "Name", "IsActive", "CreateAt"];
    const AUTO_INCREMENT: bool = true;

    fn values(&self) -> Vec<(&'static str, Value)> {
        vec![("ID", self.id.into()), ("Key", self.key.clone().into()), ("Name", self.name.clone().into()), ("IsActive", self.is_active.into())]
    }
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct AccountSpace {
    #[sqlx(rename = "ID")]
    pub id: i32,
    #[sqlx(rename = "UserID")]
    pub user_id: i32,
    #[sqlx(rename = "SpaceID")]
    pub space_id: i32,
    #[sqlx(rename = "Role")]
    pub role: String,
    #[sqlx(rename = "IsActive")]
    pub is_active: bool,
    #[sqlx(rename = "IsDefault")]
    pub is_default: bool,
}

impl Entity for AccountSpace {
    const TABLE: &'static str = "AccountSpace";
    const PRIMARY_KEY: &'static str = "ID";
    const COLUMNS: &'static [&'static str] = &["ID", "UserID", "SpaceID", "Role", "IsActive", "IsDefault", "CreateAt"];
    const AUTO_INCREMENT: bool = true;

    fn values(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("ID", self.id.into()),
            ("UserID", self.user_id.into()),
            ("SpaceID", self.space_id.into()),
            ("Role", self.role.clone().into()),
            ("IsActive", self.is_active.into()),
            ("IsDefault", self.is_default.into()),
        ]
    }
}

/// 截斷到最多 `max` 個 UTF-16 code unit（資料表欄位長度的算法），不會把一個字元切成兩半。
pub fn truncate_utf16(value: &str, max: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in value.chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_counts_utf16_units_and_never_splits_a_character() {
        assert_eq!(truncate_utf16("abc", 5), "abc");
        assert_eq!(truncate_utf16("abcdef", 3), "abc");
        assert_eq!(truncate_utf16("哈囉世界", 2), "哈囉");
        assert_eq!(truncate_utf16("a😀b", 2), "a", "😀 佔 2 個單位，放不下就整個不要");
        assert_eq!(truncate_utf16("a😀b", 3), "a😀");
        assert_eq!(truncate_utf16("", 3), "");
    }
}
