//! 使用者（資料表 `UserCache`）。

use std::{collections::HashMap, sync::Mutex};

use async_trait::async_trait;
use lib_app::lib_repo::{Db, Entity, Filter, FromRow, Query, Repo, RepoError, Value};

use super::space::{AccountSpace, Space, roles, truncate_utf16};

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct UserCache {
    #[sqlx(rename = "ID")]
    pub id: i32,
    #[sqlx(rename = "Account")]
    pub account: String,
    /// PBKDF2 雜湊；尚未升級的舊帳號是明文，下次登入成功時自動升級。
    #[sqlx(rename = "Password")]
    pub password: String,
    #[sqlx(rename = "NameZh")]
    pub name_zh: Option<String>,
    #[sqlx(rename = "NameEn")]
    pub name_en: Option<String>,
    #[sqlx(rename = "NameOther")]
    pub name_other: Option<String>,
    #[sqlx(rename = "IsActive")]
    pub is_active: bool,
    #[sqlx(rename = "Manage")]
    pub manage: String,
}

impl Entity for UserCache {
    const TABLE: &'static str = "UserCache";
    const PRIMARY_KEY: &'static str = "ID";
    const COLUMNS: &'static [&'static str] = &["ID", "Account", "Password", "NameZh", "NameEn", "NameOther", "IsActive", "Manage"];
    const AUTO_INCREMENT: bool = true;

    fn values(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("ID", self.id.into()),
            ("Account", self.account.clone().into()),
            ("Password", self.password.clone().into()),
            ("NameZh", self.name_zh.clone().into()),
            ("NameEn", self.name_en.clone().into()),
            ("NameOther", self.name_other.clone().into()),
            ("IsActive", self.is_active.into()),
            ("Manage", self.manage.clone().into()),
        ]
    }
}

/// 要建立的使用者。新帳號一律是 `free`、啟用。
#[derive(Debug, Clone, PartialEq)]
pub struct NewUser {
    pub account: String,
    pub password_hash: String,
    pub name_zh: String,
    pub name_en: String,
    pub name_other: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateOutcome {
    Created(i32),
    /// 這個帳號已經存在（包含同時有另一個請求剛建好）。
    AlreadyExists,
}

const SPACE_NAME_MAX: usize = 100;

fn personal_space_name(name_zh: &str) -> String {
    truncate_utf16(&format!("{name_zh} 的空間"), SPACE_NAME_MAX)
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn account_exists(&self, account: &str) -> Result<bool, RepoError>;
    /// 在同一個交易裡建立使用者、他自己的空間（`u-<編號>`）與成員資格（owner、預設）。
    /// 帳號重複（不論是事先就有，或同時被另一個請求建走）回 `AlreadyExists`，不留下半套資料。
    async fn create_with_personal_space(&self, user: NewUser) -> Result<CreateOutcome, RepoError>;
    /// 帳號比對由資料庫的定序決定（`latin1_swedish_ci`，不分大小寫）。
    async fn get_by_account(&self, account: &str) -> Result<Option<UserCache>, RepoError>;
    async fn get_by_id(&self, id: i32) -> Result<Option<UserCache>, RepoError>;
    /// 只更新密碼欄位。
    async fn set_password(&self, id: i32, password: &str) -> Result<(), RepoError>;
}

pub struct MySqlUserRepository {
    db: Db,
}

impl MySqlUserRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl UserRepository for MySqlUserRepository {
    async fn account_exists(&self, account: &str) -> Result<bool, RepoError> {
        Ok(Repo::<UserCache>::count(self.db.pool(), &Filter::new().eq("Account", account)).await? > 0)
    }

    async fn create_with_personal_space(&self, user: NewUser) -> Result<CreateOutcome, RepoError> {
        let mut tx = self.db.begin().await?;
        let user_id = match Repo::<UserCache>::insert_fields(
            &mut *tx,
            vec![
                ("Account", user.account.into()),
                ("Password", user.password_hash.into()),
                ("NameZh", user.name_zh.clone().into()),
                ("NameEn", user.name_en.into()),
                ("NameOther", user.name_other.into()),
                ("Manage", "free".into()),
                ("IsActive", true.into()),
            ],
        )
        .await
        {
            Ok(id) => id as i32,
            // 沒 commit 就離開作用域會自動 rollback
            Err(e) if e.is_unique_violation() => return Ok(CreateOutcome::AlreadyExists),
            Err(e) => return Err(e),
        };
        // CreateAt 不列出，交給資料表的預設值
        let space_id = Repo::<Space>::insert_fields(
            &mut *tx,
            vec![("Key", format!("u-{user_id}").into()), ("Name", personal_space_name(&user.name_zh).into()), ("IsActive", true.into())],
        )
        .await? as i32;
        Repo::<AccountSpace>::insert_fields(
            &mut *tx,
            vec![("UserID", user_id.into()), ("SpaceID", space_id.into()), ("Role", roles::OWNER.into()), ("IsActive", true.into()), ("IsDefault", true.into())],
        )
        .await?;
        tx.commit().await?;
        Ok(CreateOutcome::Created(user_id))
    }

    async fn get_by_account(&self, account: &str) -> Result<Option<UserCache>, RepoError> {
        let q = Query::new(Filter::new().eq("Account", account)).limit(1);
        Ok(Repo::<UserCache>::list(self.db.pool(), &q).await?.into_iter().next())
    }

    async fn get_by_id(&self, id: i32) -> Result<Option<UserCache>, RepoError> {
        Repo::<UserCache>::find_by_id(self.db.pool(), id).await
    }

    async fn set_password(&self, id: i32, password: &str) -> Result<(), RepoError> {
        match Repo::<UserCache>::update_fields(self.db.pool(), id, vec![("Password", password.into())]).await? {
            true => Ok(()),
            false => Err(RepoError::NotFound),
        }
    }
}

/// 記憶體版，給單元測試與沒有資料庫的情境使用。帳號比對不分大小寫，與資料庫的定序一致。
#[derive(Default)]
pub struct InMemoryUserRepository {
    users: Mutex<HashMap<i32, UserCache>>,
    spaces: Mutex<Vec<Space>>,
    memberships: Mutex<Vec<AccountSpace>>,
}

impl InMemoryUserRepository {
    pub fn with(users: impl IntoIterator<Item = UserCache>) -> Self {
        Self { users: Mutex::new(users.into_iter().map(|u| (u.id, u)).collect()), ..Default::default() }
    }

    pub fn count_by_account(&self, account: &str) -> usize {
        self.users.lock().unwrap().values().filter(|u| u.account.eq_ignore_ascii_case(account)).count()
    }

    /// 某個使用者所屬的空間：(空間, 成員資格)。
    pub fn spaces_of(&self, user_id: i32) -> Vec<(Space, AccountSpace)> {
        let spaces = self.spaces.lock().unwrap();
        self.memberships.lock().unwrap().iter().filter(|m| m.user_id == user_id).filter_map(|m| spaces.iter().find(|s| s.id == m.space_id).map(|s| (s.clone(), m.clone()))).collect()
    }

    pub fn get(&self, id: i32) -> Option<UserCache> {
        self.users.lock().unwrap().get(&id).cloned()
    }
}

#[async_trait]
impl UserRepository for InMemoryUserRepository {
    async fn account_exists(&self, account: &str) -> Result<bool, RepoError> {
        Ok(self.count_by_account(account) > 0)
    }

    async fn create_with_personal_space(&self, user: NewUser) -> Result<CreateOutcome, RepoError> {
        // 三張表的寫入放在同一把鎖內：與資料庫版本一樣，要嘛全部成功要嘛什麼都不留
        let mut users = self.users.lock().unwrap();
        if users.values().any(|u| u.account.eq_ignore_ascii_case(&user.account)) {
            return Ok(CreateOutcome::AlreadyExists);
        }
        let id = users.keys().max().copied().unwrap_or(0) + 1;
        let name_zh = user.name_zh.clone();
        users.insert(
            id,
            UserCache {
                id,
                account: user.account,
                password: user.password_hash,
                name_zh: Some(user.name_zh),
                name_en: Some(user.name_en),
                name_other: Some(user.name_other),
                is_active: true,
                manage: "free".into(),
            },
        );
        let mut spaces = self.spaces.lock().unwrap();
        let space_id = spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        spaces.push(Space { id: space_id, key: format!("u-{id}"), name: personal_space_name(&name_zh), is_active: true });
        let mut memberships = self.memberships.lock().unwrap();
        let mid = memberships.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        memberships.push(AccountSpace { id: mid, user_id: id, space_id, role: roles::OWNER.into(), is_active: true, is_default: true });
        Ok(CreateOutcome::Created(id))
    }

    async fn get_by_account(&self, account: &str) -> Result<Option<UserCache>, RepoError> {
        Ok(self.users.lock().unwrap().values().find(|u| u.account.eq_ignore_ascii_case(account)).cloned())
    }

    async fn get_by_id(&self, id: i32) -> Result<Option<UserCache>, RepoError> {
        Ok(self.get(id))
    }

    async fn set_password(&self, id: i32, password: &str) -> Result<(), RepoError> {
        match self.users.lock().unwrap().get_mut(&id) {
            Some(u) => {
                u.password = password.to_owned();
                Ok(())
            }
            None => Err(RepoError::NotFound),
        }
    }
}
