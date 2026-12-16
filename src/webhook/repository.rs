//! Webhook 與通知佇列的資料存取。
use async_trait::async_trait;
use lib_app::lib_http::ApiError;
use serde::Serialize;
use crate::webhook::{DeliveryState, HookState, SendResult};

#[derive(Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all="camelCase")]
pub struct Hook {
    pub id: i32,
    #[serde(skip)] pub user_id: i32,
    pub name: String,
    pub url: String,
    #[serde(skip)] pub protected_secret: String,
    #[serde(skip)] pub events_csv: String,
    pub is_active: bool,
    pub consecutive_failures: i32,
    pub disabled_reason: Option<String>,
    pub create_at: String,
}
impl Hook {
    pub fn events(&self) -> Vec<&str> { self.events_csv.split(',').filter(|s| !s.is_empty()).collect() }
}
#[derive(Clone, sqlx::FromRow, Serialize)]
#[serde(rename_all="camelCase")]
pub struct Delivery {
    pub id: i32,
    #[serde(rename="webhookID")] pub webhook_id: i32,
    #[serde(rename="eventID")] pub event_id: String,
    pub event: String,
    #[serde(skip)] pub payload: String,
    pub status: String,
    pub attempts: i32,
    pub next_attempt_at: Option<String>,
    pub last_status_code: Option<i32>,
    pub last_error: Option<String>,
    pub create_at: String,
    pub delivered_at: Option<String>,
}
#[async_trait]
pub trait Repository: Send + Sync {
    async fn list(&self, user: i32) -> Result<Vec<Hook>, ApiError>;
    async fn get(&self, user: i32, id: i32) -> Result<Option<Hook>, ApiError>;
    async fn get_by_id(&self, id: i32) -> Result<Option<Hook>, ApiError>;
    async fn create(&self, hook: Hook) -> Result<Hook, ApiError>;
    async fn update(&self, hook: Hook) -> Result<Hook, ApiError>;
    async fn delete(&self, user: i32, id: i32) -> Result<bool, ApiError>;
    async fn deliveries(&self, hook: i32) -> Result<Vec<Delivery>, ApiError>;
    async fn add_delivery(&self, delivery: Delivery) -> Result<Delivery, ApiError>;
    async fn delivery(&self, id: i32) -> Result<Option<Delivery>, ApiError>;
    async fn reset(&self, id: i32, now: &str) -> Result<(), ApiError>;
    async fn claim_due(&self, now: &str, lease_until: &str) -> Result<Vec<Delivery>, ApiError>;
    async fn record(&self, delivery: Delivery, result: SendResult, now: i64) -> Result<Delivery, ApiError>;
    async fn prune(&self, cutoff: &str) -> Result<(), ApiError>;
}

pub struct MySqlRepository { db: lib_app::lib_repo::Db }
impl MySqlRepository { pub fn new(db: lib_app::lib_repo::Db) -> Self { Self { db } } }
fn error(e: sqlx::Error) -> ApiError { lib_app::lib_repo::RepoError::from(e).into() }
fn missing() -> ApiError { lib_app::lib_http::HttpError::new(lib_app::lib_http::StatusCode::NOT_FOUND,"查無此 webhook").into() }
const HOOK: &str = "SELECT `ID` id,`UserID` user_id,`Name` name,`Url` url,`SecretProtected` protected_secret,`Events` events_csv,`IsActive` is_active,`ConsecutiveFailures` consecutive_failures,`DisabledReason` disabled_reason,DATE_FORMAT(`CreateAt`,'%Y-%m-%dT%H:%i:%s') create_at FROM `Webhook`";
const DELIVERY: &str = "SELECT `ID` id,`WebhookID` webhook_id,`EventID` event_id,`Event` event,`Payload` payload,`Status` status,`Attempts` attempts,DATE_FORMAT(`NextAttemptAt`,'%Y-%m-%dT%H:%i:%s') next_attempt_at,`LastStatusCode` last_status_code,`LastError` last_error,DATE_FORMAT(`CreateAt`,'%Y-%m-%dT%H:%i:%s') create_at,DATE_FORMAT(`DeliveredAt`,'%Y-%m-%dT%H:%i:%s') delivered_at FROM `WebhookDelivery`";
#[async_trait]
impl Repository for MySqlRepository {
    async fn list(&self, user: i32) -> Result<Vec<Hook>, ApiError> {
        sqlx::query_as(&format!("{HOOK} WHERE `UserID`=? ORDER BY `ID`" )).bind(user).fetch_all(self.db.pool()).await.map_err(error)
    }
    async fn get(&self, user: i32, id: i32) -> Result<Option<Hook>, ApiError> {
        sqlx::query_as(&format!("{HOOK} WHERE `UserID`=? AND `ID`=?" )).bind(user).bind(id).fetch_optional(self.db.pool()).await.map_err(error)
    }
    async fn get_by_id(&self,id:i32)->Result<Option<Hook>,ApiError> { sqlx::query_as(&format!("{HOOK} WHERE `ID`=?")).bind(id).fetch_optional(self.db.pool()).await.map_err(error) }
    async fn create(&self, mut hook: Hook) -> Result<Hook, ApiError> {
        let mut tx=self.db.pool().begin().await.map_err(error)?;
        sqlx::query("SELECT `ID` FROM `UserCache` WHERE `ID`=? FOR UPDATE").bind(hook.user_id).fetch_optional(&mut *tx).await.map_err(error)?;
        let count: i64=sqlx::query_scalar("SELECT COUNT(*) FROM `Webhook` WHERE `UserID`=?").bind(hook.user_id).fetch_one(&mut *tx).await.map_err(error)?;
        if count>=20 { return Err(lib_app::lib_http::HttpError::new(lib_app::lib_http::StatusCode::BAD_REQUEST,"最多只能設定 20 個 webhook").into()); }
        hook.id=sqlx::query("INSERT INTO `Webhook` (`UserID`,`Name`,`Url`,`SecretProtected`,`Events`,`IsActive`,`ConsecutiveFailures`,`CreateAt`) VALUES (?,?,?,?,?,1,0,?)").bind(hook.user_id).bind(&hook.name).bind(&hook.url).bind(&hook.protected_secret).bind(&hook.events_csv).bind(hook.create_at.replace('T'," ")).execute(&mut *tx).await.map_err(error)?.last_insert_id() as i32;
        tx.commit().await.map_err(error)?; Ok(hook)
    }
    async fn update(&self, hook: Hook) -> Result<Hook, ApiError> {
        let mut tx=self.db.pool().begin().await.map_err(error)?;
        let found: Option<i32>=sqlx::query_scalar("SELECT `ID` FROM `Webhook` WHERE `ID`=? AND `UserID`=? FOR UPDATE").bind(hook.id).bind(hook.user_id).fetch_optional(&mut *tx).await.map_err(error)?;
        if found.is_none() { return Err(missing()); }
        sqlx::query("UPDATE `Webhook` SET `Name`=?,`Url`=?,`Events`=?,`IsActive`=?,`ConsecutiveFailures`=?,`DisabledReason`=? WHERE `ID`=?").bind(&hook.name).bind(&hook.url).bind(&hook.events_csv).bind(hook.is_active).bind(hook.consecutive_failures).bind(&hook.disabled_reason).bind(hook.id).execute(&mut *tx).await.map_err(error)?;
        if !hook.is_active { sqlx::query("UPDATE `WebhookDelivery` SET `Status`='Dead',`NextAttemptAt`=NULL,`LastError`=COALESCE(`LastError`,'Webhook 已停用') WHERE `WebhookID`=? AND `Status`='Pending'").bind(hook.id).execute(&mut *tx).await.map_err(error)?; }
        tx.commit().await.map_err(error)?; Ok(hook)
    }
    async fn delete(&self, user: i32,id: i32) -> Result<bool, ApiError> {
        Ok(sqlx::query("DELETE FROM `Webhook` WHERE `UserID`=? AND `ID`=?").bind(user).bind(id).execute(self.db.pool()).await.map_err(error)?.rows_affected()>0)
    }
    async fn deliveries(&self, hook: i32) -> Result<Vec<Delivery>, ApiError> {
        sqlx::query_as(&format!("{DELIVERY} WHERE `WebhookID`=? ORDER BY `CreateAt` DESC,`ID` DESC LIMIT 50")).bind(hook).fetch_all(self.db.pool()).await.map_err(error)
    }
    async fn add_delivery(&self, mut d: Delivery) -> Result<Delivery, ApiError> {
        d.id=sqlx::query("INSERT INTO `WebhookDelivery` (`WebhookID`,`EventID`,`Event`,`Payload`,`Status`,`Attempts`,`NextAttemptAt`,`CreateAt`) VALUES (?,?,?,?,?,?,?,?)").bind(d.webhook_id).bind(&d.event_id).bind(&d.event).bind(&d.payload).bind(&d.status).bind(d.attempts).bind(d.next_attempt_at.as_ref().map(|s|s.replace('T'," "))).bind(d.create_at.replace('T'," ")).execute(self.db.pool()).await.map_err(error)?.last_insert_id() as i32; Ok(d)
    }
    async fn delivery(&self,id: i32) -> Result<Option<Delivery>, ApiError> { sqlx::query_as(&format!("{DELIVERY} WHERE `ID`=?")).bind(id).fetch_optional(self.db.pool()).await.map_err(error) }
    async fn reset(&self,id:i32,now:&str) -> Result<(), ApiError> { sqlx::query("UPDATE `WebhookDelivery` SET `Status`='Pending',`Attempts`=0,`NextAttemptAt`=? WHERE `ID`=?").bind(now.replace('T'," ")).bind(id).execute(self.db.pool()).await.map_err(error)?; Ok(()) }
    async fn claim_due(&self,now:&str,lease_until:&str) -> Result<Vec<Delivery>, ApiError> {
        let mut tx=self.db.pool().begin().await.map_err(error)?;
        let rows: Vec<Delivery>=sqlx::query_as(&format!("{DELIVERY} WHERE `Status`='Pending' AND `NextAttemptAt`<=? AND `WebhookID` IN (SELECT `ID` FROM `Webhook` WHERE `IsActive`=1) ORDER BY `NextAttemptAt`,`ID` LIMIT 20 FOR UPDATE SKIP LOCKED")).bind(now.replace('T'," ")).fetch_all(&mut *tx).await.map_err(error)?;
        for row in &rows { sqlx::query("UPDATE `WebhookDelivery` SET `NextAttemptAt`=? WHERE `ID`=?").bind(lease_until.replace('T'," ")).bind(row.id).execute(&mut *tx).await.map_err(error)?; }
        tx.commit().await.map_err(error)?; Ok(rows)
    }
    async fn record(&self,mut d:Delivery,result:SendResult,now:i64) -> Result<Delivery,ApiError> {
        let mut tx=self.db.pool().begin().await.map_err(error)?;
        let current: Option<Hook>=sqlx::query_as(&format!("{HOOK} WHERE `ID`=? FOR UPDATE")).bind(d.webhook_id).fetch_optional(&mut *tx).await.map_err(error)?;
        let current=current.ok_or_else(missing)?;
        let row: Option<Delivery>=sqlx::query_as(&format!("{DELIVERY} WHERE `ID`=? FOR UPDATE")).bind(d.id).fetch_optional(&mut *tx).await.map_err(error)?;
        let Some(row)=row else { return Err(missing()); };
        if row.status != "Pending" { tx.commit().await.map_err(error)?; return Ok(row); }
        let mut state=DeliveryState{status:"Pending",attempts:row.attempts as u32,next_attempt_at:None,last_status_code:None,last_error:None,delivered_at:None};
        let mut hook=HookState{is_active:current.is_active,consecutive_failures:current.consecutive_failures as u32,disabled_reason:current.disabled_reason};state.record(&mut hook,result,now);
        sqlx::query("UPDATE `WebhookDelivery` SET `Status`=?,`Attempts`=?,`NextAttemptAt`=FROM_UNIXTIME(?),`LastStatusCode`=?,`LastError`=?,`DeliveredAt`=FROM_UNIXTIME(?) WHERE `ID`=?").bind(state.status).bind(state.attempts).bind(state.next_attempt_at).bind(state.last_status_code).bind(&state.last_error).bind(state.delivered_at).bind(d.id).execute(&mut *tx).await.map_err(error)?;
        sqlx::query("UPDATE `Webhook` SET `IsActive`=?,`ConsecutiveFailures`=?,`DisabledReason`=? WHERE `ID`=?").bind(hook.is_active).bind(hook.consecutive_failures).bind(&hook.disabled_reason).bind(d.webhook_id).execute(&mut *tx).await.map_err(error)?;
        if !hook.is_active { sqlx::query("UPDATE `WebhookDelivery` SET `Status`='Dead',`NextAttemptAt`=NULL,`LastError`=COALESCE(`LastError`,'Webhook 已停用') WHERE `WebhookID`=? AND `Status`='Pending'").bind(d.webhook_id).execute(&mut *tx).await.map_err(error)?; }
        tx.commit().await.map_err(error)?;
        d.status=state.status.into(); d.attempts=state.attempts as i32; d.last_status_code=state.last_status_code.map(i32::from); d.last_error=state.last_error;
        d.next_attempt_at=state.next_attempt_at.map(format_time); d.delivered_at=state.delivered_at.map(format_time); Ok(d)
    }
    async fn prune(&self,cutoff:&str)->Result<(),ApiError> { sqlx::query("DELETE FROM `WebhookDelivery` WHERE `Status`<>'Pending' AND `CreateAt`<?").bind(cutoff.replace('T'," ")).execute(self.db.pool()).await.map_err(error)?; Ok(()) }
}
pub fn format_time(timestamp:i64)->String { chrono::DateTime::from_timestamp(timestamp,0).unwrap_or_default().format("%Y-%m-%dT%H:%M:%S").to_string() }

#[derive(Default)]
pub struct MemoryRepository { rows: std::sync::Mutex<MemoryRows> }
#[derive(Default)]
struct MemoryRows { hooks: Vec<Hook>, deliveries: Vec<Delivery>, next_hook: i32, next_delivery: i32 }
#[async_trait]
impl Repository for MemoryRepository {
    async fn list(&self,user:i32)->Result<Vec<Hook>,ApiError> { Ok(self.rows.lock().unwrap().hooks.iter().filter(|h|h.user_id==user).cloned().collect()) }
    async fn get(&self,user:i32,id:i32)->Result<Option<Hook>,ApiError> { Ok(self.rows.lock().unwrap().hooks.iter().find(|h|h.user_id==user&&h.id==id).cloned()) }
    async fn get_by_id(&self,id:i32)->Result<Option<Hook>,ApiError> { Ok(self.rows.lock().unwrap().hooks.iter().find(|h|h.id==id).cloned()) }
    async fn create(&self,mut h:Hook)->Result<Hook,ApiError> {
        let mut r=self.rows.lock().unwrap();
        if r.hooks.iter().filter(|x|x.user_id==h.user_id).count()>=20 { return Err(lib_app::lib_http::HttpError::new(lib_app::lib_http::StatusCode::BAD_REQUEST,"最多只能設定 20 個 webhook").into()); }
        r.next_hook+=1;h.id=r.next_hook;r.hooks.push(h.clone());Ok(h)
    }
    async fn update(&self,h:Hook)->Result<Hook,ApiError> {
        let mut r=self.rows.lock().unwrap();let row=r.hooks.iter_mut().find(|v|v.id==h.id&&v.user_id==h.user_id).ok_or_else(missing)?;*row=h.clone();
        if !h.is_active { for d in r.deliveries.iter_mut().filter(|d|d.webhook_id==h.id&&d.status=="Pending") { d.status="Dead".into();d.next_attempt_at=None;if d.last_error.is_none(){d.last_error=Some("Webhook 已停用".into());} } } Ok(h)
    }
    async fn delete(&self,user:i32,id:i32)->Result<bool,ApiError> { let mut r=self.rows.lock().unwrap();let before=r.hooks.len();r.hooks.retain(|h|h.id!=id||h.user_id!=user);let found=before!=r.hooks.len();if found{r.deliveries.retain(|d|d.webhook_id!=id);}Ok(found) }
    async fn deliveries(&self,hook:i32)->Result<Vec<Delivery>,ApiError> { Ok(self.rows.lock().unwrap().deliveries.iter().rev().filter(|d|d.webhook_id==hook).take(50).cloned().collect()) }
    async fn add_delivery(&self,mut d:Delivery)->Result<Delivery,ApiError> { let mut r=self.rows.lock().unwrap();r.next_delivery+=1;d.id=r.next_delivery;r.deliveries.push(d.clone());Ok(d) }
    async fn delivery(&self,id:i32)->Result<Option<Delivery>,ApiError> { Ok(self.rows.lock().unwrap().deliveries.iter().find(|d|d.id==id).cloned()) }
    async fn reset(&self,id:i32,now:&str)->Result<(),ApiError> { if let Some(d)=self.rows.lock().unwrap().deliveries.iter_mut().find(|d|d.id==id){d.status="Pending".into();d.attempts=0;d.next_attempt_at=Some(now.into());}Ok(()) }
    async fn claim_due(&self,now:&str,lease:&str)->Result<Vec<Delivery>,ApiError> {
        let mut r=self.rows.lock().unwrap();let active:std::collections::HashSet<_>=r.hooks.iter().filter(|h|h.is_active).map(|h|h.id).collect();
        let mut due:Vec<_>=r.deliveries.iter().filter(|d|d.status=="Pending"&&d.next_attempt_at.as_deref().is_some_and(|t|t<=now)&&active.contains(&d.webhook_id)).cloned().collect();
        due.sort_by(|a,b|a.next_attempt_at.cmp(&b.next_attempt_at).then(a.id.cmp(&b.id)));due.truncate(20);
        for d in &due { if let Some(row)=r.deliveries.iter_mut().find(|row|row.id==d.id){row.next_attempt_at=Some(lease.into());} } Ok(due)
    }
    async fn record(&self,mut d:Delivery,result:SendResult,now:i64)->Result<Delivery,ApiError> {
        let mut r=self.rows.lock().unwrap();
        let current=r.hooks.iter().find(|h|h.id==d.webhook_id).cloned().ok_or_else(missing)?;
        let row=r.deliveries.iter().find(|v|v.id==d.id).cloned().ok_or_else(missing)?;
        if row.status!="Pending" { return Ok(row); }
        let mut state=DeliveryState{status:"Pending",attempts:row.attempts as u32,next_attempt_at:None,last_status_code:None,last_error:None,delivered_at:None};
        let mut hook=HookState{is_active:current.is_active,consecutive_failures:current.consecutive_failures as u32,disabled_reason:current.disabled_reason};state.record(&mut hook,result,now);
        d.status=state.status.into();d.attempts=state.attempts as i32;d.last_status_code=state.last_status_code.map(i32::from);d.last_error=state.last_error;d.next_attempt_at=state.next_attempt_at.map(format_time);d.delivered_at=state.delivered_at.map(format_time);
        if let Some(row)=r.deliveries.iter_mut().find(|row|row.id==d.id){*row=d.clone();}
        if let Some(row)=r.hooks.iter_mut().find(|row|row.id==d.webhook_id){row.is_active=hook.is_active;row.consecutive_failures=hook.consecutive_failures as i32;row.disabled_reason=hook.disabled_reason;}
        if !hook.is_active { for row in r.deliveries.iter_mut().filter(|row|row.webhook_id==d.webhook_id&&row.status=="Pending"){row.status="Dead".into();row.next_attempt_at=None;if row.last_error.is_none(){row.last_error=Some("Webhook 已停用".into());}} } Ok(d)
    }
    async fn prune(&self,cutoff:&str)->Result<(),ApiError> { self.rows.lock().unwrap().deliveries.retain(|d|d.status=="Pending"||d.create_at.as_str()>=cutoff);Ok(()) }
}
