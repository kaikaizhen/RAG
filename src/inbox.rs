//! 草稿建立、版本一致性與審查。
use lib_app::lib_http::{ApiError,HttpError,StatusCode};
use serde_json::json;
use crate::{db::note::NoteRepository, knowledge::question::QuestionInput, notes::{content_hash,draft::Draft,service::require}, space::{SpaceContext,roles::permissions::{KNOWLEDGE_READ,KNOWLEDGE_WRITE}}, state::AppState};
fn err(code:StatusCode,message:&str)->ApiError{HttpError::new(code,message).into()}
fn missing()->ApiError{err(StatusCode::NOT_FOUND,"查無此草稿")}
fn changed()->ApiError{err(StatusCode::CONFLICT,"這筆草稿剛被另一個請求處理了，請重新整理")}
fn reference(value:&str)->Result<&str,ApiError>{let v=value.trim();if v.is_empty()||v.encode_utf16().count()>500{return Err(err(StatusCode::BAD_REQUEST,"sourceRef 必須是 1~500 字"));}Ok(v)}
fn pending(d:&Draft)->Result<(),ApiError>{if d.status=="Accepting"{return Err(err(StatusCode::CONFLICT,"這筆草稿正在處理中，請稍後"));}if d.status!="Pending"{return Err(err(StatusCode::CONFLICT,"這筆草稿已經審查過了"));}Ok(())}
fn version(d:&Draft,expected:Option<&str>)->Result<(),ApiError>{if expected.is_some_and(|v|v!=d.version){return Err(err(StatusCode::CONFLICT,"這筆草稿已被修改過，請重新整理後再改"));}Ok(())}
async fn validate(s:&AppState,space:&SpaceContext,q:&str,a:&str,item:Option<i32>)->Result<(String,String),ApiError>{
    let q=q.trim();let a=a.trim();if q.is_empty()||a.is_empty(){return Err(err(StatusCode::BAD_REQUEST,"問題與答案都必填"));}
    if q.encode_utf16().count()>500||a.encode_utf16().count()>20_000{return Err(err(StatusCode::BAD_REQUEST,"問題或答案過長"));}
    if let Some(item)=item {if !s.notes.qa.item_in_space(space.space_id,item).await? {return Err(err(StatusCode::BAD_REQUEST,"查無此問題種類細項"));}}
    Ok((q.into(),a.into()))
}
async fn save(repo:&dyn NoteRepository,d:&mut Draft,delete:bool,new_version:String)->Result<(),ApiError>{let old=d.version.clone();d.version=new_version;if !repo.save_draft(d,&old,delete).await?{return Err(changed());}Ok(())}
async fn publish(s:&AppState,d:&Draft,event:&str){s.webhooks.publish(d.user_id,d.space_id,event,json!({"draftID":d.id,"status":d.status,"source":d.source,"sourceRef":d.source_ref,"questionID":d.accepted_question_id})).await;}
pub async fn create(s:&AppState,space:&SpaceContext,source:&str,q:&str,a:&str,item:Option<i32>,source_ref:Option<&str>,note:Option<i32>)->Result<(Draft,bool),ApiError>{
    require(space,KNOWLEDGE_WRITE)?;let(q,a)=validate(s,space,q,a,item).await?;
    let source_ref=source_ref.map(str::trim).filter(|v|!v.is_empty()).map(str::to_owned);
    if source_ref.as_ref().is_some_and(|v|v.encode_utf16().count()>500){return Err(err(StatusCode::BAD_REQUEST,"sourceRef 必須是 1~500 字"));}
    let d=Draft{id:0,space_id:space.space_id,user_id:space.user_id,content_hash:content_hash(&q,&a),question:q,answer:a,qa_item_type_id:item,source:source.into(),source_ref,status:"Pending".into(),accepted_question_id:None,note_id:note,version:s.notes.version()?,create_at:s.notes.timestamp(),reviewed_at:None};
    let (d,created)=s.notes.notes.create_draft(d).await?;if created{publish(s,&d,"draft.created").await;}Ok((d,created))
}
pub async fn list(s:&AppState,space:&SpaceContext,status:&str)->Result<Vec<Draft>,ApiError>{require(space,KNOWLEDGE_READ)?;if !matches!(status,"Pending"|"Accepting"|"Accepted"|"Rejected"){return Err(err(StatusCode::BAD_REQUEST,"不支援的草稿狀態"));}s.notes.notes.list_drafts(space.space_id,space.user_id,None,status).await}
pub async fn get(s:&AppState,space:&SpaceContext,id:i32)->Result<Draft,ApiError>{s.notes.notes.get_draft(space.space_id,space.user_id,id).await?.ok_or_else(missing)}
pub async fn by_source(s:&AppState,space:&SpaceContext,r:&str)->Result<Option<Draft>,ApiError>{require(space,KNOWLEDGE_READ)?;s.notes.notes.draft_by_source(space.space_id,space.user_id,reference(r)?).await}
pub async fn update(s:&AppState,space:&SpaceContext,id:i32,q:&str,a:&str,item:Option<i32>,expected:Option<&str>)->Result<Draft,ApiError>{
    require(space,KNOWLEDGE_WRITE)?;let mut d=get(s,space,id).await?;pending(&d)?;version(&d,expected)?;let(q,a)=validate(s,space,q,a,item).await?;d.content_hash=content_hash(&q,&a);d.question=q;d.answer=a;d.qa_item_type_id=item;save(&*s.notes.notes,&mut d,false,s.notes.version()?).await?;Ok(d)
}
pub async fn delete(s:&AppState,space:&SpaceContext,id:i32,expected:Option<&str>)->Result<(),ApiError>{require(space,KNOWLEDGE_WRITE)?;let mut d=get(s,space,id).await?;if d.status=="Accepting"{return Err(err(StatusCode::CONFLICT,"這筆草稿正在處理中，請稍後"));}version(&d,expected)?;save(&*s.notes.notes,&mut d,true,s.notes.version()?).await}
pub async fn reject(s:&AppState,space:&SpaceContext,id:i32)->Result<Draft,ApiError>{require(space,KNOWLEDGE_READ)?;let mut d=get(s,space,id).await?;pending(&d)?;d.status="Rejected".into();d.reviewed_at=Some(s.notes.timestamp());save(&*s.notes.notes,&mut d,false,s.notes.version()?).await?;publish(s,&d,"draft.rejected").await;Ok(d)}
pub async fn upsert(s:&AppState,space:&SpaceContext,source:&str,r:&str,q:&str,a:&str,item:Option<i32>,note:Option<i32>,base:Option<&str>)->Result<(Draft,bool),ApiError>{
    require(space,KNOWLEDGE_WRITE)?;let r=reference(r)?;let(q,a)=validate(s,space,q,a,item).await?;
    let Some(mut d)=s.notes.notes.draft_by_source(space.space_id,space.user_id,r).await? else {
        if base.is_some(){return Err(err(StatusCode::CONFLICT,"這題已在網站上被刪除或處理掉，不會重新建立；請重新讀取後再決定"));}
        return create(s,space,source,&q,&a,item,Some(r),note).await.map(|(d,_)|(d,true));
    };
    if d.status=="Accepting"{return Err(err(StatusCode::CONFLICT,"這題正在處理中，請稍後"));}
    if d.status!="Pending"{return Err(err(StatusCode::CONFLICT,"這題已經被審查過了，不再更新"));}
    let hash=content_hash(&q,&a);if d.content_hash==hash&&item.is_none_or(|v|Some(v)==d.qa_item_type_id)&&note.is_none_or(|v|Some(v)==d.note_id){return Ok((d,false));}
    let base=base.ok_or_else(||err(StatusCode::BAD_REQUEST,"更新既有的暫存問題必須帶 baseVersion（先讀取最新的 version）"))?;
    if base!=d.version{return Err(err(StatusCode::CONFLICT,"這題在網站上已被修改過，不覆蓋；請重新讀取最新內容，合併後再送"));}
    d.question=q;d.answer=a;d.content_hash=hash;if item.is_some(){d.qa_item_type_id=item;}if note.is_some(){d.note_id=note;}save(&*s.notes.notes,&mut d,false,s.notes.version()?).await?;Ok((d,false))
}
pub async fn delete_source(s:&AppState,space:&SpaceContext,r:&str,expected:Option<&str>)->Result<(),ApiError>{
    require(space,KNOWLEDGE_WRITE)?;let Some(mut d)=s.notes.notes.draft_by_source(space.space_id,space.user_id,reference(r)?).await? else{return Ok(())};
    if d.status=="Accepting"{return Err(err(StatusCode::CONFLICT,"這題正在處理中，請稍後"));}if d.status!="Pending"{return Err(err(StatusCode::CONFLICT,"這題已經被審查過了，不能撤回"));}
    if expected.is_some_and(|v|v!=d.version){return Err(err(StatusCode::CONFLICT,"這題在網站上已被修改過，不撤回；請重新讀取後再決定"));}save(&*s.notes.notes,&mut d,true,s.notes.version()?).await
}
pub async fn accept(s:&AppState,space:&SpaceContext,id:i32,item:Option<i32>,status:Option<String>)->Result<Draft,ApiError>{
    require(space,KNOWLEDGE_WRITE)?;let mut d=get(s,space,id).await?;
    if d.status=="Accepting" {
        let now=chrono::NaiveDateTime::parse_from_str(&s.notes.timestamp(),"%Y-%m-%dT%H:%M:%S").unwrap_or_default();
        let stale=d.reviewed_at.as_deref().and_then(|v|chrono::NaiveDateTime::parse_from_str(v,"%Y-%m-%dT%H:%M:%S").ok()).is_some_and(|t|(now-t).num_seconds()>120);
        if !stale{return Err(err(StatusCode::CONFLICT,"這筆草稿正在處理中，請稍後"));}
    } else {pending(&d)?;}
    let item=item.or(d.qa_item_type_id).ok_or_else(||err(StatusCode::BAD_REQUEST,"請選擇要寫入的問題種類細項"))?;
    d.status="Accepting".into();d.reviewed_at=Some(s.notes.timestamp());save(&*s.notes.notes,&mut d,false,s.notes.version()?).await?;
    let input=QuestionInput{qa_item_type_id:item,question:d.question.clone(),answer:d.answer.clone(),status:Some(status.unwrap_or_else(||"Inferred".into()))};
    let id=match s.questions.create_id(space,input).await{Ok(id)=>id,Err(e)=>{d.status="Pending".into();d.reviewed_at=None;if let Ok(v)=s.notes.version(){let _=save(&*s.notes.notes,&mut d,false,v).await;}return Err(e)}};
    d.status="Accepted".into();d.qa_item_type_id=Some(item);d.accepted_question_id=Some(id);d.reviewed_at=Some(s.notes.timestamp());save(&*s.notes.notes,&mut d,false,s.notes.version()?).await?;publish(s,&d,"draft.accepted").await;Ok(d)
}
