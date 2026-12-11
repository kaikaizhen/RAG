//! 使用者（資料表 `UserCache`）。

use std::{collections::HashMap, sync::Mutex};

use async_trait::async_trait;
use lib_app::lib_repo::{Db, Entity, Filter, FromRow, Query, Repo, RepoError, Value};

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

#[async_trait]
pub trait UserRepository: Send + Sync {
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
}

impl InMemoryUserRepository {
    pub fn with(users: impl IntoIterator<Item = UserCache>) -> Self {
        Self { users: Mutex::new(users.into_iter().map(|u| (u.id, u)).collect()) }
    }

    pub fn get(&self, id: i32) -> Option<UserCache> {
        self.users.lock().unwrap().get(&id).cloned()
    }
}

#[async_trait]
impl UserRepository for InMemoryUserRepository {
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
