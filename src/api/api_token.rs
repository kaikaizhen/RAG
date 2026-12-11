//! 應用程式權杖管理。
use axum::{Router,Json,extract::{Path,State},routing::{get,delete}};
use lib_app::lib_http::{ApiError,ApiJson,HttpError,StatusCode};
use serde::Deserialize;
use serde_json::{Value,json};
use crate::{auth::CurrentUser,state::AppState,api_token::repository::Token,webhook::repository::format_time};
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Create {name:String,scopes:Vec<String>,#[serde(rename="spaceIDs")] space_ids:Option<Vec<i32>>,expires_in_days:Option<i32>}
fn view(t:&Token)->Value {json!({"id":t.id,"name":t.name,"tokenPrefix":t.token_prefix,"scopes":t.scopes(),"spaceIDs":t.spaces(),"createAt":t.create_at,"expiresAt":t.expires_at,"lastUsedAt":t.last_used_at})}
pub fn routes()->Router<AppState>{Router::new().route("/",get(list).post(create)).route("/{id}",delete(revoke))}
async fn list(CurrentUser(user):CurrentUser,State(s):State<AppState>)->Result<Json<Vec<Value>>,ApiError>{Ok(Json(s.api_tokens.repo.list(user).await?.iter().map(view).collect()))}
async fn create(CurrentUser(user):CurrentUser,State(s):State<AppState>,ApiJson(p):ApiJson<Create>)->Result<Json<Value>,ApiError>{let(t,raw)=s.api_tokens.create(user,&p.name,&p.scopes,p.space_ids.as_deref().unwrap_or_default(),p.expires_in_days).await?;let mut v=view(&t);v["token"]=json!(raw);Ok(Json(v))}
async fn revoke(CurrentUser(user):CurrentUser,State(s):State<AppState>,Path(id):Path<i32>)->Result<Json<Value>,ApiError>{if !s.api_tokens.repo.revoke(user,id,&format_time((s.api_tokens.clock)())).await?{return Err(HttpError::new(StatusCode::NOT_FOUND,"查無此權杖").into());}Ok(Json(json!({"state":"Success","message":format!("Revoke ApiToken{id} Success")})))}
