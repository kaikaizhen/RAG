//! 使用者（資料表 `UserCache`）。

use std::{collections::HashMap, sync::Mutex};

use async_trait::async_trait;
use lib_app::lib_repo::{Db, Entity, Filter, FromRow, Query, Repo, RepoError, Value};

use super::space::{AccountSpace, CreateSpaceOutcome, RenameOutcome, Space, SpaceMembership, SpaceRepository, random_space_key, roles, truncate_utf16};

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
    async fn update_profile(&self, id:i32, password:&str, zh:Option<&str>, en:Option<&str>, other:Option<&str>) -> Result<(),RepoError>;
    async fn create_user(&self, account:&str, password:&str, zh:Option<&str>, en:Option<&str>, other:Option<&str>) -> Result<CreateOutcome,RepoError>;
    async fn delete_user(&self,id:i32)->Result<(),RepoError>;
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
    async fn update_profile(&self,id:i32,password:&str,zh:Option<&str>,en:Option<&str>,other:Option<&str>)->Result<(),RepoError>{
        sqlx::query("UPDATE `UserCache` SET `Password`=?,`NameZh`=?,`NameEn`=?,`NameOther`=? WHERE `ID`=?").bind(password).bind(zh).bind(en).bind(other).bind(id).execute(self.db.pool()).await?;Ok(())
    }
    async fn create_user(&self,account:&str,password:&str,zh:Option<&str>,en:Option<&str>,other:Option<&str>)->Result<CreateOutcome,RepoError>{
        match sqlx::query("INSERT INTO `UserCache` (`Account`,`Password`,`NameZh`,`NameEn`,`NameOther`,`IsActive`,`Manage`) VALUES (?,?,?,?,?,1,'free')").bind(account).bind(password).bind(zh).bind(en).bind(other).execute(self.db.pool()).await {Ok(r)=>Ok(CreateOutcome::Created(r.last_insert_id() as i32)),Err(e) if e.as_database_error().is_some_and(|e|e.is_unique_violation())=>Ok(CreateOutcome::AlreadyExists),Err(e)=>Err(e.into())}
    }
    async fn delete_user(&self,id:i32)->Result<(),RepoError>{
        let mut tx=self.db.pool().begin().await?;
        sqlx::query("DELETE l FROM `ChatLog` l JOIN `ChatHeader` h ON h.`ID`=l.`ChatHeaderID` WHERE h.`UserID`=?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM `ChatHeader` WHERE `UserID`=?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM `Questions` WHERE `UserID`=?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM `UserCache` WHERE `ID`=?").bind(id).execute(&mut *tx).await?;tx.commit().await?;Ok(())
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

    /// 測試用：直接新增空間，回傳編號。
    pub fn add_space(&self, key: &str, name: &str, is_active: bool) -> i32 {
        let mut spaces = self.spaces.lock().unwrap();
        let id = spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        spaces.push(Space { id, key: key.into(), name: name.into(), is_active });
        id
    }

    /// 測試用：直接新增成員資格。
    pub fn add_membership(&self, user_id: i32, space_id: i32, role: &str, is_active: bool, is_default: bool) {
        let mut m = self.memberships.lock().unwrap();
        let id = m.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        m.push(AccountSpace { id, user_id, space_id, role: role.into(), is_active, is_default });
    }

    pub fn space(&self, id: i32) -> Option<Space> {
        self.spaces.lock().unwrap().iter().find(|s| s.id == id).cloned()
    }

    fn view(&self, user_id: i32, only_space: Option<i32>) -> Vec<SpaceMembership> {
        let spaces = self.spaces.lock().unwrap();
        let mut out: Vec<SpaceMembership> = self
            .memberships
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.user_id == user_id && m.is_active && only_space.is_none_or(|id| id == m.space_id))
            .filter_map(|m| spaces.iter().find(|s| s.id == m.space_id && s.is_active).map(|s| SpaceMembership { space_id: s.id, space_key: s.key.clone(), space_name: s.name.clone(), role: m.role.clone(), is_default: m.is_default }))
            .collect();
        out.sort_by_key(|m| m.space_id);
        out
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
    async fn update_profile(&self,id:i32,password:&str,zh:Option<&str>,en:Option<&str>,other:Option<&str>)->Result<(),RepoError>{let mut users=self.users.lock().unwrap();let u=users.get_mut(&id).ok_or(RepoError::NotFound)?;u.password=password.into();u.name_zh=zh.map(str::to_owned);u.name_en=en.map(str::to_owned);u.name_other=other.map(str::to_owned);Ok(())}
    async fn create_user(&self,account:&str,password:&str,zh:Option<&str>,en:Option<&str>,other:Option<&str>)->Result<CreateOutcome,RepoError>{let mut users=self.users.lock().unwrap();if users.values().any(|u|u.account.eq_ignore_ascii_case(account)){return Ok(CreateOutcome::AlreadyExists)}let id=users.keys().max().copied().unwrap_or(0)+1;users.insert(id,UserCache{id,account:account.into(),password:password.into(),name_zh:zh.map(str::to_owned),name_en:en.map(str::to_owned),name_other:other.map(str::to_owned),is_active:true,manage:"free".into()});Ok(CreateOutcome::Created(id))}
    async fn delete_user(&self,id:i32)->Result<(),RepoError>{self.users.lock().unwrap().remove(&id);self.memberships.lock().unwrap().retain(|m|m.user_id!=id);Ok(())}

}

#[async_trait]
impl SpaceRepository for InMemoryUserRepository {
    async fn active_memberships(&self, user_id: i32) -> Result<Vec<SpaceMembership>, RepoError> {
        Ok(self.view(user_id, None))
    }

    async fn create_owned_space(&self, user_id: i32, name: &str, max_owned: usize) -> Result<CreateSpaceOutcome, RepoError> {
        // 與資料庫版本一樣：檢查上限與建立在同一個臨界區內，並行請求繞不過上限
        let mut spaces = self.spaces.lock().unwrap();
        let mut memberships = self.memberships.lock().unwrap();
        let owned = memberships.iter().filter(|m| m.user_id == user_id && m.role == roles::OWNER && m.is_active && spaces.iter().any(|s| s.id == m.space_id && s.is_active)).count();
        if owned >= max_owned {
            return Ok(CreateSpaceOutcome::LimitReached);
        }
        let space_id = spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let key = random_space_key();
        spaces.push(Space { id: space_id, key: key.clone(), name: name.into(), is_active: true });
        let mid = memberships.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        memberships.push(AccountSpace { id: mid, user_id, space_id, role: roles::OWNER.into(), is_active: true, is_default: false });
        Ok(CreateSpaceOutcome::Created(SpaceMembership { space_id, space_key: key, space_name: name.into(), role: roles::OWNER.into(), is_default: false }))
    }

    async fn rename_space(&self, user_id: i32, space_id: i32, name: &str) -> Result<RenameOutcome, RepoError> {
        let Some(m) = self.view(user_id, Some(space_id)).into_iter().next() else { return Ok(RenameOutcome::NotFound) };
        if m.role != roles::OWNER {
            return Ok(RenameOutcome::NotOwner);
        }
        if let Some(s) = self.spaces.lock().unwrap().iter_mut().find(|s| s.id == space_id) {
            s.name = name.into();
        }
        Ok(RenameOutcome::Renamed(SpaceMembership { space_name: name.into(), ..m }))
    }
}
