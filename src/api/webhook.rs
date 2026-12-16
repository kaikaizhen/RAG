//! Webhook 設定與送出紀錄。
use axum::{Router,Json,extract::{Path,State},routing::{get,post,put}};
use lib_app::lib_http::{ApiError,ApiJson,HttpError,StatusCode};
use serde::Deserialize;
use serde_json::{Value,json};
use crate::{auth::CurrentUser,state::AppState,webhook::repository::Hook};
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Save { name:String,url:String,events:Vec<String>,#[serde(default="yes")] is_active:bool }
fn yes()->bool{true}
fn view(h:&Hook)->Value {json!({"id":h.id,"name":h.name,"url":h.url,"events":h.events(),"isActive":h.is_active,"consecutiveFailures":h.consecutive_failures,"disabledReason":h.disabled_reason,"createAt":h.create_at})}
pub fn routes()->Router<AppState>{Router::new().route("/",get(list).post(create)).route("/{id}",put(update).delete(remove)).route("/{id}/test",post(test)).route("/{id}/deliveries",get(deliveries)).route("/{id}/deliveries/{delivery}/redeliver",post(redeliver))}
async fn list(CurrentUser(user):CurrentUser,State(s):State<AppState>)->Result<Json<Vec<Value>>,ApiError>{Ok(Json(s.webhooks.repository.list(user).await?.iter().map(view).collect()))}
async fn create(CurrentUser(user):CurrentUser,State(s):State<AppState>,ApiJson(p):ApiJson<Save>)->Result<Json<Value>,ApiError>{let(h,secret)=s.webhooks.create(user,&p.name,&p.url,&p.events).await?;let mut v=view(&h);v["secret"]=json!(secret);Ok(Json(v))}
async fn update(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>,ApiJson(p):ApiJson<Save>)->Result<Json<Value>,ApiError>{Ok(Json(view(&s.webhooks.update(user,id,&p.name,&p.url,&p.events,p.is_active).await?)))}
async fn remove(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<Value>,ApiError>{s.webhooks.delete(user,id).await?;Ok(Json(json!({"state":"Success","message":format!("Delete Webhook{id} Success")})))}
async fn test(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<crate::webhook::repository::Delivery>,ApiError>{let h=s.webhooks.get(user,id).await?;let d=s.webhooks.new_delivery(id,"ping",0,json!({"message":"這是一則測試事件"})).await?;Ok(Json(s.webhooks.attempt(h,d).await?))}
async fn deliveries(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<Vec<crate::webhook::repository::Delivery>>,ApiError>{s.webhooks.get(user,id).await?;Ok(Json(s.webhooks.repository.deliveries(id).await?))}
async fn redeliver(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path((id,delivery)):Path<(i32,i32)>)->Result<Json<crate::webhook::repository::Delivery>,ApiError>{let h=s.webhooks.get(user,id).await?;if !h.is_active{return Err(HttpError::new(StatusCode::CONFLICT,"這個 webhook 已停用，請先重新啟用").into());}let d=s.webhooks.repository.delivery(delivery).await?.filter(|d|d.webhook_id==id).ok_or_else(||HttpError::new(StatusCode::NOT_FOUND,"查無此通知"))?;s.webhooks.repository.reset(d.id,&crate::webhook::repository::format_time((s.webhooks.clock)())).await?;let mut d=d;d.status="Pending".into();d.attempts=0;Ok(Json(s.webhooks.attempt(h,d).await?))}
