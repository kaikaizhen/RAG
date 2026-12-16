//! 應用程式權杖的驗證與範圍。
pub mod repository;
use std::collections::HashSet;
use sha2::{Digest,Sha256};
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Identity { pub token_id:i32,pub user_id:i32,pub name:String,pub scopes:HashSet<String>,pub space_ids:HashSet<i32> }
impl Identity { pub fn has(&self,scope:&str)->bool { self.scopes.contains(scope) || (scope == "inbox.read" && self.scopes.contains("inbox.write")) } }
pub const SCOPES:&[&str]=&["knowledge.search","question.read","inbox.read","inbox.write","space.read","note.read","note.draft.read","note.write"];
pub fn hash(value:&str)->String {Sha256::digest(value.as_bytes()).iter().map(|b|format!("{b:02x}")).collect()}
use std::sync::Arc;
use base64::Engine;
use lib_app::lib_http::{ApiError,HttpError,StatusCode};
use crate::{db::{space::SpaceRepository,user::UserRepository},webhook::repository::format_time};
use repository::{Repository,Token};
pub struct Service {pub repo:Arc<dyn Repository>,pub users:Arc<dyn UserRepository>,pub spaces:Arc<dyn SpaceRepository>,pub clock:Arc<dyn Fn()->i64+Send+Sync>}
impl Service {
    pub async fn authenticate(&self,raw:&str)->Result<Option<Identity>,ApiError>{
        if !raw.starts_with("rag_pat_")||raw.len()>100{return Ok(None);}
        let now=(self.clock)();let Some(token)=self.repo.authenticate(&hash(raw),&format_time(now),&format_time(now-600)).await? else{return Ok(None)};
        if !self.users.get_by_id(token.user_id).await?.is_some_and(|u|u.is_active){return Ok(None);}
        if token.spaces_csv.as_deref().is_some_and(|s| s.split(',').filter(|v|!v.is_empty()).any(|v|v.parse::<i32>().ok().is_none_or(|id|id<=0))) { return Ok(None); }
        Ok(Some(Identity{token_id:token.id,user_id:token.user_id,name:token.name.clone(),scopes:token.scopes().into_iter().map(str::to_owned).collect(),space_ids:token.spaces().into_iter().collect()}))
    }
    pub async fn create(&self,user:i32,name:&str,scopes:&[String],spaces:&[i32],days:Option<i32>)->Result<(Token,String),ApiError>{
        if name.trim().is_empty()||name.encode_utf16().count()>50{return Err(HttpError::new(StatusCode::BAD_REQUEST,"權杖名稱必填，且不能超過 50 個字元").into());}
        if scopes.is_empty(){return Err(HttpError::new(StatusCode::BAD_REQUEST,"請至少選擇一個權限範圍").into());}
        let invalid:Vec<_>=scopes.iter().filter(|s|!SCOPES.contains(&s.as_str())).cloned().collect();if !invalid.is_empty(){return Err(HttpError::new(StatusCode::BAD_REQUEST,format!("不支援的權限範圍：{}",invalid.join(", "))).into());}
        if days.is_some_and(|v|!(1..=365).contains(&v)){return Err(HttpError::new(StatusCode::BAD_REQUEST,"有效天數必須介於 1 至 365").into());}
        let memberships=self.spaces.active_memberships(user).await?;if spaces.iter().any(|id|!memberships.iter().any(|m|m.space_id==*id)){return Err(HttpError::new(StatusCode::BAD_REQUEST,"只能選擇你有加入的 Space").into());}
        let mut random=[0;32];getrandom::fill(&mut random).map_err(|_|ApiError::Internal("無法產生權杖".into()))?;let raw=format!("rag_pat_{}",base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random));
        let mut unique=Vec::new();for s in scopes{if !unique.contains(s){unique.push(s.clone());}}let mut ids=spaces.to_vec();ids.sort();ids.dedup();
        let now=(self.clock)();let now_text=format_time(now);let token=Token{id:0,user_id:user,name:name.trim().into(),token_prefix:raw[..12].into(),token_hash:hash(&raw),scopes_csv:unique.join(","),spaces_csv:(!ids.is_empty()).then(||ids.iter().map(i32::to_string).collect::<Vec<_>>().join(",")),create_at:now_text.clone(),expires_at:days.map(|d|format_time(now+i64::from(d)*86400)),last_used_at:None,revoked_at:None};
        Ok((self.repo.create(token,&now_text).await?,raw))
    }
}

/// 僅明確允許的路由接受應用程式權杖。
pub fn required_scope(method:&str,path:&str)->Option<&'static str>{
    let path=path.trim_end_matches('/');let parts:Vec<_>=path.split('/').filter(|s|!s.is_empty()).collect();
    match parts.as_slice(){
        ["api","v1","Inbox"] if method=="POST"=>Some("inbox.write"),
        ["api","v1","Inbox","by-source"] if method=="GET"=>Some("inbox.read"),
        ["api","v1","Inbox","mine"] if method=="GET"=>Some("inbox.read"),
        ["api","v1","Inbox","by-source"] if method=="PUT"||method=="DELETE"=>Some("inbox.write"),
        ["api","v1","Question"] if method=="GET"=>Some("question.read"),
        ["api","v1","Knowledge","search"] if method=="POST"=>Some("knowledge.search"),
        ["api","v1","QaType","readable"] if method=="GET"=>Some("knowledge.search"),
        ["api","v1","Space","current"] if method=="GET"=>Some("space.read"),
        ["api","v1","NoteFolder"]|["api","v1","NoteTag"] if method=="GET"=>Some("note.read"),
        ["api","v1","NoteFolder"]|["api","v1","NoteTag"] if method=="POST"=>Some("note.write"),
        ["api","v1","Note"] if method=="GET"=>Some("note.read"),
        ["api","v1","Note"] if method=="POST"=>Some("note.write"),
        ["api","v1","Note","by-source"] if method=="GET"=>Some("note.read"),
        ["api","v1","Note","by-source"] if method=="PUT"=>Some("note.write"),
        ["api","v1","Note","by-source","pending"] if method=="DELETE"=>Some("note.write"),
        ["api","v1","Note",id] if method=="GET"&&id.parse::<i32>().is_ok()=>Some("note.read"),
        ["api","v1","Note",id,"revisions"] if method=="GET"&&id.parse::<i32>().is_ok()=>Some("note.read"),
        ["api","v1","Note",id,"revisions",rev] if method=="GET"&&id.parse::<i32>().is_ok()&&rev.parse::<i32>().is_ok()=>Some("note.read"),
        ["api","v1","Note",id,"drafts"] if method=="POST"&&id.parse::<i32>().is_ok()=>Some("inbox.write"),
        ["api","v1","Note",id,"tags"|"folder"] if method=="PUT"&&id.parse::<i32>().is_ok()=>Some("note.write"),
        ["api","v1","Note",id,"related",other] if (method=="PUT"||method=="DELETE")&&id.parse::<i32>().is_ok()&&other.parse::<i32>().is_ok()=>Some("note.write"),
        _=>None,
    }
}

/// 將已驗證的身分提供給流量限制與空間解析共用。
pub async fn identify(axum::extract::State(service):axum::extract::State<Arc<Service>>,mut request:axum::extract::Request,next:axum::middleware::Next)->axum::response::Response {
    let raw=request.headers().get("authorization").and_then(|h|h.to_str().ok()).and_then(|h|h.strip_prefix("Bearer ")).filter(|v|v.starts_with("rag_pat_")).map(str::to_owned);
    if let Some(raw)=raw { if let Ok(Some(identity))=service.authenticate(&raw).await {request.extensions_mut().insert(identity);} }
    next.run(request).await
}
