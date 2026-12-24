//! 使用者本人資料與帳號管理。
use axum::{Router,Json,extract::{Path,State},routing::{get,post}};
use lib_app::lib_http::{ApiError,ApiJson,HttpError,StatusCode};
use serde::Deserialize;
use serde_json::{Value,json};
use crate::{auth::CurrentUser,db::user::{CreateOutcome,UserCache},rag::RagScope,registration::service::MAX_PASSWORD_LENGTH,state::AppState};
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Update { id:i32,account:String,#[serde(default)]current_password:Option<String>,password:String,name_zh:Option<String>,name_en:Option<String>,name_other:Option<String>,manage:String,#[serde(default)]is_active:Option<bool> }
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Create {account:String,password:String,name_zh:Option<String>,name_en:Option<String>,name_other:Option<String>}
fn view(u:&UserCache)->Value{json!({"id":u.id,"account":u.account,"nameZh":u.name_zh,"nameEn":u.name_en,"nameOther":u.name_other,"manage":u.manage,"isActive":u.is_active})}
fn missing()->ApiError{HttpError::new(StatusCode::NOT_FOUND,"查無使用者").into()}
async fn self_user(s:&AppState,user:i32,id:i32)->Result<UserCache,ApiError>{if user!=id{return Err(missing());}s.users.get_by_id(id).await?.ok_or_else(missing)}
async fn hash(s:&AppState,password:String)->Result<String,ApiError>{let hasher=s.hasher.clone();tokio::task::spawn_blocking(move||hasher.hash(&password)).await.map_err(|_|ApiError::Internal("密碼處理失敗".into()))}
pub fn routes()->Router<AppState>{Router::new().route("/",post(create).put(update)).route("/{id}",get(get_user).delete(remove))}
async fn get_user(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<Value>,ApiError>{Ok(Json(view(&self_user(&s,user,id).await?)))}
async fn create(CurrentUser(_):CurrentUser,State(s):State<AppState>,ApiJson(p):ApiJson<Create>)->Result<Json<Value>,ApiError>{
    if s.users.account_exists(&p.account).await?{return Err(HttpError::new(StatusCode::BAD_REQUEST,"使用者帳號已經存在，請使用其他帳號註冊").into());}
    let hashed=hash(&s,p.password).await?;
    match s.users.create_user(&p.account,&hashed,p.name_zh.as_deref(),p.name_en.as_deref(),p.name_other.as_deref()).await?{CreateOutcome::AlreadyExists=>Err(HttpError::new(StatusCode::BAD_REQUEST,"使用者帳號已經存在，請使用其他帳號註冊").into()),CreateOutcome::Created(_)=>Ok(Json(json!({"state":"Success","message":"Ceate User Success"})))}
}
async fn update(CurrentUser(user):CurrentUser,State(s):State<AppState>,ApiJson(p):ApiJson<Update>)->Result<Json<Value>,ApiError>{
    let current=self_user(&s,user,p.id).await?;let _=(&p.account,&p.manage,p.is_active);
    // 先確認當前密碼，不對就什麼都不改。用 400 而不是 401，前端才不會當成登入過期而登出
    let current_password=p.current_password.filter(|c|!c.is_empty()).unwrap_or_else(||p.password.clone());
    let (hasher,candidate,stored)=(s.hasher.clone(),current_password.clone(),current.password.clone());
    let check=tokio::task::spawn_blocking(move||hasher.verify(&candidate,&stored)).await.map_err(|_|ApiError::Internal("密碼處理失敗".into()))?;
    if !check.ok{return Err(HttpError::new(StatusCode::BAD_REQUEST,"當前密碼不正確").into());}
    // 超過上限的密碼存得進去，但登入時一律驗證失敗，等於把自己鎖在外面
    if p.password.encode_utf16().count()>MAX_PASSWORD_LENGTH{return Err(HttpError::new(StatusCode::BAD_REQUEST,format!("密碼長度不可超過 {MAX_PASSWORD_LENGTH} 個字元")).into());}
    // 沒有換密碼就沿用原本的雜湊；舊版明文或過時的雜湊則趁這次重算
    let hashed=if p.password==current_password&&!check.needs_upgrade{current.password.clone()}else{hash(&s,p.password).await?};
    s.users.update_profile(p.id,&hashed,p.name_zh.as_deref(),p.name_en.as_deref(),p.name_other.as_deref()).await?;
    Ok(Json(json!({"state":"Success","message":format!("Upate User{} Success",p.id)})))
}
async fn remove(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<Value>,ApiError>{
    self_user(&s,user,id).await?;let questions=s.questions.questions.for_user(id).await?;
    for question in &questions {if let Some(vector)=question.vector_id.as_deref().filter(|v|!v.is_empty()) {let scope=RagScope::verified_record(question.space_id).ok_or_else(||ApiError::Internal("問題空間無效".into()))?;s.questions.gateway.delete(&scope,vector).await?;}}
    s.users.delete_user(id).await?;
    for question in questions {s.questions.questions.delete(question.id,id,question.space_id).await?;}
    Ok(Json(json!({"state":"Success","message":format!("Delete User{id} Success")})))
}
