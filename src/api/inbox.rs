//! 草稿暫存與審查端點。
use std::collections::HashMap;
use axum::{Json,Router,extract::{Path,Query,State},routing::{get,post,put},middleware};
use lib_app::{lib_http::{ApiError,ApiJson,HttpError,StatusCode},lib_ratelimit::{RateLimitPolicy,rate_limit}};
use serde::Deserialize;
use crate::{inbox,notes::draft::Draft,space::SpaceExecution,state::AppState};
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Input {question:String,answer:String,#[serde(rename="qaItemTypeID")] qa_item_type_id:Option<i32>,source_ref:Option<String>}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Upsert {question:String,answer:String,#[serde(rename="qaItemTypeID")] qa_item_type_id:Option<i32>,source_ref:String,note_source_key:Option<String>,base_version:Option<String>}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Update {question:String,answer:String,#[serde(rename="qaItemTypeID")] qa_item_type_id:Option<i32>,version:Option<String>}
#[derive(Deserialize)]
struct Accept {#[serde(rename="qaItemTypeID")] qa_item_type_id:Option<i32>,status:Option<String>}
fn param(q:&HashMap<String,String>,key:&str)->Option<String>{q.iter().find(|(k,_)|k.eq_ignore_ascii_case(key)).map(|(_,v)|v.clone())}
fn source(c:&SpaceExecution)->&str{c.token.as_ref().map_or("web",|t|t.name.as_str())}
pub fn routes(limit:RateLimitPolicy)->Router<AppState>{Router::new()
    .route("/",get(list).merge(post(create).route_layer(middleware::from_fn_with_state(limit.clone(),rate_limit))))
    .route("/mine",get(mine)).route("/by-source",get(by_source).merge(put(upsert).delete(delete_source).route_layer(middleware::from_fn_with_state(limit,rate_limit))))
    .route("/{id}",put(update).delete(remove)).route("/{id}/accept",post(accept)).route("/{id}/reject",post(reject))}
async fn create(State(s):State<AppState>,c:SpaceExecution,ApiJson(p):ApiJson<Input>)->Result<Json<Draft>,ApiError>{Ok(Json(inbox::create(&s,&c.space,source(&c),&p.question,&p.answer,p.qa_item_type_id,p.source_ref.as_deref(),None).await?.0))}
async fn list(State(s):State<AppState>,c:SpaceExecution,Query(q):Query<HashMap<String,String>>)->Result<Json<Vec<Draft>>,ApiError>{Ok(Json(inbox::list(&s,&c.space,&param(&q,"status").unwrap_or_else(||"Pending".into())).await?))}
async fn mine(State(s):State<AppState>,c:SpaceExecution)->Result<Json<Vec<Draft>>,ApiError>{Ok(Json(inbox::list(&s,&c.space,"Pending").await?.into_iter().filter(|d|d.source!="web"&&d.source_ref.is_some()).collect()))}
async fn by_source(State(s):State<AppState>,c:SpaceExecution,Query(q):Query<HashMap<String,String>>)->Result<Json<Draft>,ApiError>{Ok(Json(inbox::by_source(&s,&c.space,&param(&q,"ref").unwrap_or_default()).await?.ok_or_else(||HttpError::new(StatusCode::NOT_FOUND,"查無此草稿"))?))}
async fn upsert(State(s):State<AppState>,c:SpaceExecution,ApiJson(p):ApiJson<Upsert>)->Result<(StatusCode,Json<Draft>),ApiError>{let note=if let Some(key)=p.note_source_key.as_deref().filter(|v|!v.trim().is_empty()){Some(s.notes.by_source(&c.space,key).await?.id)}else{None};let(d,created)=inbox::upsert(&s,&c.space,source(&c),&p.source_ref,&p.question,&p.answer,p.qa_item_type_id,note,p.base_version.as_deref()).await?;Ok((if created{StatusCode::CREATED}else{StatusCode::OK},Json(d)))}
async fn delete_source(State(s):State<AppState>,c:SpaceExecution,Query(q):Query<HashMap<String,String>>)->Result<StatusCode,ApiError>{inbox::delete_source(&s,&c.space,&param(&q,"ref").unwrap_or_default(),param(&q,"version").as_deref()).await?;Ok(StatusCode::NO_CONTENT)}
async fn update(State(s):State<AppState>,c:SpaceExecution,Path(id):Path<i32>,ApiJson(p):ApiJson<Update>)->Result<Json<Draft>,ApiError>{Ok(Json(inbox::update(&s,&c.space,id,&p.question,&p.answer,p.qa_item_type_id,p.version.as_deref()).await?))}
async fn remove(State(s):State<AppState>,c:SpaceExecution,Path(id):Path<i32>,Query(q):Query<HashMap<String,String>>)->Result<StatusCode,ApiError>{inbox::delete(&s,&c.space,id,param(&q,"version").as_deref()).await?;Ok(StatusCode::NO_CONTENT)}
async fn accept(State(s):State<AppState>,c:SpaceExecution,Path(id):Path<i32>,ApiJson(p):ApiJson<Accept>)->Result<Json<Draft>,ApiError>{Ok(Json(inbox::accept(&s,&c.space,id,p.qa_item_type_id,p.status).await?))}
async fn reject(State(s):State<AppState>,c:SpaceExecution,Path(id):Path<i32>)->Result<Json<Draft>,ApiError>{Ok(Json(inbox::reject(&s,&c.space,id).await?))}
