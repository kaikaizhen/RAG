//! 應用程式權杖資料存取。
use async_trait::async_trait;
use lib_app::lib_http::ApiError;
use serde::Serialize;
#[derive(Clone,sqlx::FromRow,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Token {
    pub id:i32,
    #[serde(skip)] pub user_id:i32,
    pub name:String,
    pub token_prefix:String,
    #[serde(skip)] pub token_hash:String,
    #[serde(skip)] pub scopes_csv:String,
    #[serde(skip)] pub spaces_csv:Option<String>,
    pub create_at:String,
    pub expires_at:Option<String>,
    pub last_used_at:Option<String>,
    #[serde(skip)] pub revoked_at:Option<String>,
}
impl Token {
    pub fn scopes(&self)->Vec<&str>{self.scopes_csv.split(',').filter(|s|crate::api_token::SCOPES.contains(s)).collect()}
    pub fn spaces(&self)->Vec<i32>{self.spaces_csv.as_deref().unwrap_or("").split(',').filter_map(|v|v.parse().ok()).collect()}
}
#[async_trait]
pub trait Repository:Send+Sync {
    async fn list(&self,user:i32)->Result<Vec<Token>,ApiError>;
    async fn create(&self,token:Token,now:&str)->Result<Token,ApiError>;
    async fn revoke(&self,user:i32,id:i32,now:&str)->Result<bool,ApiError>;
    async fn authenticate(&self,hash:&str,now:&str,used_before:&str)->Result<Option<Token>,ApiError>;
}
fn err(e:sqlx::Error)->ApiError{lib_app::lib_repo::RepoError::from(e).into()}
const SELECT:&str="SELECT `ID` id,`UserID` user_id,`Name` name,`TokenPrefix` token_prefix,`TokenHash` token_hash,`Scopes` scopes_csv,`SpaceIDs` spaces_csv,DATE_FORMAT(`CreateAt`,'%Y-%m-%dT%H:%i:%s') create_at,DATE_FORMAT(`ExpiresAt`,'%Y-%m-%dT%H:%i:%s') expires_at,DATE_FORMAT(`LastUsedAt`,'%Y-%m-%dT%H:%i:%s') last_used_at,DATE_FORMAT(`RevokedAt`,'%Y-%m-%dT%H:%i:%s') revoked_at FROM `ApiToken`";
pub struct MySqlRepository {db:lib_app::lib_repo::Db}
impl MySqlRepository {pub fn new(db:lib_app::lib_repo::Db)->Self{Self{db}}}
#[async_trait]
impl Repository for MySqlRepository {
    async fn list(&self,user:i32)->Result<Vec<Token>,ApiError>{sqlx::query_as(&format!("{SELECT} WHERE `UserID`=? AND `RevokedAt` IS NULL ORDER BY `CreateAt` DESC,`ID` DESC")).bind(user).fetch_all(self.db.pool()).await.map_err(err)}
    async fn create(&self,mut t:Token,now:&str)->Result<Token,ApiError>{
        let mut tx=self.db.pool().begin().await.map_err(err)?;
        sqlx::query("SELECT `ID` FROM `UserCache` WHERE `ID`=? FOR UPDATE").bind(t.user_id).fetch_optional(&mut *tx).await.map_err(err)?;
        let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM `ApiToken` WHERE `UserID`=? AND `RevokedAt` IS NULL AND (`ExpiresAt` IS NULL OR `ExpiresAt`>?)").bind(t.user_id).bind(now.replace('T'," ")).fetch_one(&mut *tx).await.map_err(err)?;
        if count>=20{return Err(lib_app::lib_http::HttpError::new(lib_app::lib_http::StatusCode::BAD_REQUEST,"最多只能同時有 20 把有效的權杖，請先撤銷不用的").into());}
        t.id=sqlx::query("INSERT INTO `ApiToken` (`UserID`,`Name`,`TokenPrefix`,`TokenHash`,`Scopes`,`SpaceIDs`,`CreateAt`,`ExpiresAt`) VALUES (?,?,?,?,?,?,?,?)").bind(t.user_id).bind(&t.name).bind(&t.token_prefix).bind(&t.token_hash).bind(&t.scopes_csv).bind(&t.spaces_csv).bind(t.create_at.replace('T'," ")).bind(t.expires_at.as_ref().map(|s|s.replace('T'," "))).execute(&mut *tx).await.map_err(err)?.last_insert_id() as i32;tx.commit().await.map_err(err)?;Ok(t)
    }
    async fn revoke(&self,user:i32,id:i32,now:&str)->Result<bool,ApiError>{let row:Option<i32>=sqlx::query_scalar("SELECT `ID` FROM `ApiToken` WHERE `UserID`=? AND `ID`=?").bind(user).bind(id).fetch_optional(self.db.pool()).await.map_err(err)?;if row.is_none(){return Ok(false);}sqlx::query("UPDATE `ApiToken` SET `RevokedAt`=COALESCE(`RevokedAt`,?) WHERE `UserID`=? AND `ID`=?").bind(now.replace('T'," ")).bind(user).bind(id).execute(self.db.pool()).await.map_err(err)?;Ok(true)}
    async fn authenticate(&self,hash:&str,now:&str,used_before:&str)->Result<Option<Token>,ApiError>{
        let t:Option<Token>=sqlx::query_as(&format!("{SELECT} WHERE `TokenHash`=? AND `RevokedAt` IS NULL AND (`ExpiresAt` IS NULL OR `ExpiresAt`>?) AND EXISTS (SELECT 1 FROM `UserCache` WHERE `UserCache`.`ID`=`ApiToken`.`UserID` AND `IsActive`=1)")).bind(hash).bind(now.replace('T'," ")).fetch_optional(self.db.pool()).await.map_err(err)?;
        if let Some(ref t)=t { sqlx::query("UPDATE `ApiToken` SET `LastUsedAt`=? WHERE `ID`=? AND (`LastUsedAt` IS NULL OR `LastUsedAt`<?)").bind(now.replace('T'," ")).bind(t.id).bind(used_before.replace('T'," ")).execute(self.db.pool()).await.map_err(err)?; } Ok(t)
    }
}
#[derive(Default)]
pub struct MemoryRepository { rows:std::sync::Mutex<Vec<Token>>, next:std::sync::atomic::AtomicI32 }
#[async_trait]
impl Repository for MemoryRepository {
    async fn list(&self,user:i32)->Result<Vec<Token>,ApiError>{Ok(self.rows.lock().unwrap().iter().rev().filter(|t|t.user_id==user&&t.revoked_at.is_none()).cloned().collect())}
    async fn create(&self,mut t:Token,now:&str)->Result<Token,ApiError>{let mut rows=self.rows.lock().unwrap();if rows.iter().filter(|v|v.user_id==t.user_id&&v.revoked_at.is_none()&&v.expires_at.as_deref().is_none_or(|e|e>now)).count()>=20{return Err(lib_app::lib_http::HttpError::new(lib_app::lib_http::StatusCode::BAD_REQUEST,"最多只能同時有 20 把有效的權杖，請先撤銷不用的").into());}t.id=self.next.fetch_add(1,std::sync::atomic::Ordering::SeqCst)+1;rows.push(t.clone());Ok(t)}
    async fn revoke(&self,user:i32,id:i32,now:&str)->Result<bool,ApiError>{let mut rows=self.rows.lock().unwrap();if let Some(t)=rows.iter_mut().find(|t|t.user_id==user&&t.id==id){if t.revoked_at.is_none(){t.revoked_at=Some(now.into());}Ok(true)}else{Ok(false)}}
    async fn authenticate(&self,hash:&str,now:&str,before:&str)->Result<Option<Token>,ApiError>{let mut rows=self.rows.lock().unwrap();let Some(t)=rows.iter_mut().find(|t|t.token_hash==hash&&t.revoked_at.is_none()&&t.expires_at.as_deref().is_none_or(|e|e>now)) else{return Ok(None)};if t.last_used_at.as_deref().is_none_or(|v|v<before){t.last_used_at=Some(now.into());}Ok(Some(t.clone()))}
}
