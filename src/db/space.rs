//! 空間（資料表 `Space`）與成員資格（`AccountSpace`）。

use async_trait::async_trait;
use lib_app::lib_repo::{Db, Entity, FromRow, Repo, RepoError, Value};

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

/// 使用者在某個空間的有效成員資格（成員資格與空間都是啟用的）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceMembership {
    pub space_id: i32,
    pub space_key: String,
    pub space_name: String,
    pub role: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateSpaceOutcome {
    Created(SpaceMembership),
    /// 已經擁有太多空間。
    LimitReached,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameOutcome {
    Renamed(SpaceMembership),
    /// 沒有這個空間，或不是它的有效成員（對外看起來一樣，不洩漏別人的空間是否存在）。
    NotFound,
    NotOwner,
}

#[async_trait]
pub trait SpaceRepository: Send + Sync {
    /// 依空間編號排序。
    async fn active_memberships(&self, user_id: i32) -> Result<Vec<SpaceMembership>, RepoError>;
    /// 建立一個新空間，建立者是 owner，但不改變他的預設空間。擁有（owner、啟用）的空間已達 `max_owned` 時不建立。
    async fn create_owned_space(&self, user_id: i32, name: &str, max_owned: usize) -> Result<CreateSpaceOutcome, RepoError>;
    async fn rename_space(&self, user_id: i32, space_id: i32, name: &str) -> Result<RenameOutcome, RepoError>;
}

/// `t-` 加 12 個隨機十六進位字元；個人空間是 `u-<使用者編號>`，兩者不會撞。唯一索引保證不重複。
pub fn random_space_key() -> String {
    let mut b = [0u8; 6];
    getrandom::fill(&mut b).expect("無法取得 OS 亂數");
    format!("t-{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

type MembershipRow = (i32, String, String, String, bool);

fn membership(r: MembershipRow) -> SpaceMembership {
    SpaceMembership { space_id: r.0, space_key: r.1, space_name: r.2, role: r.3, is_default: r.4 }
}

const MEMBERSHIP_SELECT: &str = "SELECT a.SpaceID, s.`Key`, s.Name, a.Role, a.IsDefault FROM AccountSpace a JOIN Space s ON s.ID = a.SpaceID";

pub struct MySqlSpaceRepository {
    db: Db,
}

impl MySqlSpaceRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl SpaceRepository for MySqlSpaceRepository {
    async fn active_memberships(&self, user_id: i32) -> Result<Vec<SpaceMembership>, RepoError> {
        let rows: Vec<MembershipRow> =
            sqlx::query_as(&format!("{MEMBERSHIP_SELECT} WHERE a.UserID = ? AND a.IsActive = 1 AND s.IsActive = 1 ORDER BY a.SpaceID")).bind(user_id).fetch_all(self.db.pool()).await?;
        Ok(rows.into_iter().map(membership).collect())
    }

    async fn create_owned_space(&self, user_id: i32, name: &str, max_owned: usize) -> Result<CreateSpaceOutcome, RepoError> {
        let mut tx = self.db.begin().await?;
        // 鎖住這位使用者的資料列：同一個人同時建立多個空間會排隊，上限才不會被並行請求繞過
        sqlx::query("SELECT ID FROM UserCache WHERE ID = ? FOR UPDATE").bind(user_id).fetch_optional(&mut *tx).await?;
        let owned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM AccountSpace a JOIN Space s ON s.ID = a.SpaceID WHERE a.UserID = ? AND a.Role = ? AND a.IsActive = 1 AND s.IsActive = 1")
            .bind(user_id)
            .bind(roles::OWNER)
            .fetch_one(&mut *tx)
            .await?;
        if owned >= max_owned as i64 {
            return Ok(CreateSpaceOutcome::LimitReached);
        }
        // 隨機識別字幾乎不可能重複，真的撞到唯一索引就換一個重試
        let mut attempts = 0;
        let (space_id, key) = loop {
            let key = random_space_key();
            match Repo::<Space>::insert_fields(&mut *tx, vec![("Key", key.clone().into()), ("Name", name.into()), ("IsActive", true.into())]).await {
                Ok(id) => break (id as i32, key),
                Err(e) if e.is_unique_violation() && attempts < 5 => attempts += 1,
                Err(e) => return Err(e),
            }
        };
        Repo::<AccountSpace>::insert_fields(
            &mut *tx,
            vec![("UserID", user_id.into()), ("SpaceID", space_id.into()), ("Role", roles::OWNER.into()), ("IsActive", true.into()), ("IsDefault", false.into())],
        )
        .await?;
        tx.commit().await?;
        Ok(CreateSpaceOutcome::Created(SpaceMembership { space_id, space_key: key, space_name: name.to_owned(), role: roles::OWNER.into(), is_default: false }))
    }

    async fn rename_space(&self, user_id: i32, space_id: i32, name: &str) -> Result<RenameOutcome, RepoError> {
        let row: Option<MembershipRow> =
            sqlx::query_as(&format!("{MEMBERSHIP_SELECT} WHERE a.UserID = ? AND a.SpaceID = ? AND a.IsActive = 1 AND s.IsActive = 1")).bind(user_id).bind(space_id).fetch_optional(self.db.pool()).await?;
        let Some(row) = row else { return Ok(RenameOutcome::NotFound) };
        let mut m = membership(row);
        if m.role != roles::OWNER {
            return Ok(RenameOutcome::NotOwner);
        }
        Repo::<Space>::update_fields(self.db.pool(), space_id, vec![("Name", name.into())]).await?;
        m.space_name = name.to_owned();
        Ok(RenameOutcome::Renamed(m))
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
