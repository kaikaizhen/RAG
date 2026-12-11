//! Webhook 設定與通知投遞。
use std::sync::Arc;
use async_trait::async_trait;
use base64::Engine;
use lib_app::lib_http::{ApiError,HttpError,StatusCode};
use serde_json::{Value,json};
use super::{SecretProtector,SendResult,validate_url,repository::{Repository,Hook,Delivery,format_time}};

#[async_trait]
pub trait Sender: Send + Sync { async fn send(&self,url:&str,event:&str,id:i32,body:&str,secret:&str,now:i64)->SendResult; }
pub struct HttpSender;
#[async_trait]
impl Sender for HttpSender { async fn send(&self,url:&str,event:&str,id:i32,body:&str,secret:&str,now:i64)->SendResult { super::send(url,event,id,body,secret,now).await } }
pub struct Service { pub repository:Arc<dyn Repository>, pub sender:Arc<dyn Sender>, pub protector:SecretProtector, pub clock:Arc<dyn Fn()->i64+Send+Sync> }
fn missing()->ApiError { HttpError::new(StatusCode::NOT_FOUND,"查無此 webhook").into() }
fn invalid(message:impl Into<String>)->ApiError { HttpError::new(StatusCode::BAD_REQUEST,message.into()).into() }
fn random(n:usize)->Result<Vec<u8>,ApiError> { let mut bytes=vec![0;n];getrandom::fill(&mut bytes).map_err(|_|ApiError::Internal("無法產生隨機數".into()))?;Ok(bytes) }
fn event_id()->Result<String,ApiError> { let mut b=random(16)?;b[6]=(b[6]&15)|0x40;b[8]=(b[8]&63)|0x80;let s=b.iter().map(|b|format!("{b:02x}")).collect::<String>();Ok(format!("{}-{}-{}-{}-{}",&s[..8],&s[8..12],&s[12..16],&s[16..20],&s[20..])) }
fn validate(name:&str,url:&str,events:&[String])->Result<(String,String,String),ApiError> {
    if name.trim().is_empty() || name.encode_utf16().count()>50 { return Err(invalid("名稱必填，且不能超過 50 個字元")); }
    let url=validate_url(url).map_err(invalid)?.to_string();
    let mut unique=Vec::new();for event in events { if !unique.contains(event) {unique.push(event.clone());} }
    if unique.is_empty(){return Err(invalid("請至少訂閱一個事件"));}
    let invalids:Vec<_>=unique.iter().filter(|e|!matches!(e.as_str(),"draft.created"|"draft.accepted"|"draft.rejected")).cloned().collect();
    if !invalids.is_empty(){return Err(invalid(format!("不支援的事件：{}",invalids.join(", "))));}
    Ok((name.trim().into(),url,unique.join(",")))
}
impl Service {
    pub async fn get(&self,user:i32,id:i32)->Result<Hook,ApiError>{ self.repository.get(user,id).await?.ok_or_else(missing) }
    pub async fn create(&self,user:i32,name:&str,url:&str,events:&[String])->Result<(Hook,String),ApiError>{
        let (name,url,events_csv)=validate(name,url,events)?;
        let secret=format!("whsec_{}",base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random(32)?));
        let protected_secret=self.protector.protect(&secret).map_err(|e|ApiError::Internal(e.into()))?;
        let hook=Hook{id:0,user_id:user,name,url,protected_secret,events_csv,is_active:true,consecutive_failures:0,disabled_reason:None,create_at:format_time((self.clock)())};
        Ok((self.repository.create(hook).await?,secret))
    }
    pub async fn update(&self,user:i32,id:i32,name:&str,url:&str,events:&[String],active:bool)->Result<Hook,ApiError>{
        let mut hook=self.get(user,id).await?;let (name,url,events)=validate(name,url,events)?;hook.name=name;hook.url=url;hook.events_csv=events;
        if active&&!hook.is_active {hook.is_active=true;hook.consecutive_failures=0;hook.disabled_reason=None;}
        else if !active&&hook.is_active {hook.is_active=false;hook.disabled_reason=Some("已由你停用".into());}
        self.repository.update(hook).await
    }
    pub async fn delete(&self,user:i32,id:i32)->Result<(),ApiError>{if !self.repository.delete(user,id).await?{return Err(missing());}Ok(())}
    pub async fn new_delivery(&self,hook:i32,event:&str,space:i32,data:Value)->Result<Delivery,ApiError>{
        let now=(self.clock)();let event_id=event_id()?;let time=format_time(now);
        let payload=json!({"id":event_id,"event":event,"createdAt":format!("{time}Z"),"spaceID":space,"data":data}).to_string();
        self.repository.add_delivery(Delivery{id:0,webhook_id:hook,event_id,event:event.into(),payload,status:"Pending".into(),attempts:0,next_attempt_at:Some(time.clone()),last_status_code:None,last_error:None,create_at:time,delivered_at:None}).await
    }
    pub async fn publish(&self,user:i32,space:i32,event:&str,data:Value) {
        let result=async {for hook in self.repository.list(user).await? {if hook.is_active&&hook.events().contains(&event){self.new_delivery(hook.id,event,space,data.clone()).await?;}}Ok::<_,ApiError>(())}.await;
        if result.is_err(){tracing::warn!(event=event,"Webhook 事件寫入失敗");}
    }
    pub async fn attempt(&self,hook:Hook,d:Delivery)->Result<Delivery,ApiError>{
        let now=(self.clock)();
        let result=match self.protector.unprotect(&hook.protected_secret) { Ok(secret)=>self.sender.send(&hook.url,&d.event,d.id,&d.payload,&secret,now).await,Err(_)=>SendResult{status:None,error:Some("送出時發生未預期的錯誤".into()),permanent:false} };
        self.repository.record(d,result,now).await
    }
    pub async fn run_once(&self)->Result<usize,ApiError>{
        let now=(self.clock)();let due=self.repository.claim_due(&format_time(now),&format_time(now+120)).await?;let count=due.len();
        for delivery in due {if let Some(hook)=self.repository.get_by_id(delivery.webhook_id).await? {self.attempt(hook,delivery).await?;}}
        Ok(count)
    }
}
