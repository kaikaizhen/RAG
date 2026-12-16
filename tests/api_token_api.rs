//! 應用程式權杖與空間授權。
mod common;
use common::*;
use serde_json::{Value,json};
use axum::http::StatusCode;
async fn call(h:&Harness,token:&str,method:&str,path:&str,space:Option<i32>,body:Option<Value>)->Response{
    let space=space.map(|v|v.to_string());let headers=space.as_ref().map(|s|vec![("x-space-id",s.as_str())]).unwrap_or_default();h.call(method,path,Some(token),&headers,body).await
}
#[tokio::test]
async fn token_scopes_space_limits_and_revocation_are_enforced() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let response=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"reader","scopes":["note.read","space.read"],"spaceIDs":[spaces.default]}))).await;
    assert_eq!(response.status,StatusCode::OK,"{}",response.body);let body=response.json();let token=body["token"].as_str().unwrap().to_owned();let id=body["id"].as_i64().unwrap();assert!(token.starts_with("rag_pat_"));
    let list=call(&h,&login,"GET","/api/v1/ApiToken",None,None).await;assert!(!list.body.contains(&token));
    let spaces_list=call(&h,&token,"GET","/api/v1/Space",None,None).await;assert_eq!(spaces_list.status,StatusCode::OK,"{}",spaces_list.body);assert_eq!(spaces_list.json().as_array().unwrap().len(),1);
    assert_eq!(call(&h,&token,"GET","/api/v1/Note",Some(spaces.default),None).await.status,StatusCode::OK);
    assert_eq!(call(&h,&token,"GET","/api/v1/Note",Some(spaces.second),None).await.status,StatusCode::FORBIDDEN);
    assert_eq!(call(&h,&token,"POST","/api/v1/Note",Some(spaces.default),Some(json!({"title":"x","content":"x"}))).await.status,StatusCode::FORBIDDEN);
    assert_eq!(call(&h,&token,"GET","/api/v1/Webhook",None,None).await.status,StatusCode::UNAUTHORIZED);
    assert_eq!(call(&h,&login,"DELETE",&format!("/api/v1/ApiToken/{id}"),None,None).await.status,StatusCode::OK);
    assert_eq!(call(&h,&token,"GET","/api/v1/Note",Some(spaces.default),None).await.status,StatusCode::UNAUTHORIZED);
}
#[tokio::test]
async fn note_read_scope_hides_pending_content_and_new_pending_notes() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let create=call(&h,&login,"POST","/api/v1/Note",Some(spaces.default),Some(json!({"title":"t","content":"public","sourceKey":"existing"}))).await.json();let id=create["id"].as_i64().unwrap();
    let staged=call(&h,&login,"PUT","/api/v1/Note/by-source",Some(spaces.default),Some(json!({"sourceKey":"existing","title":"t","content":"secret draft","baseRevision":1}))).await;assert_eq!(staged.status,StatusCode::OK);
    let new=call(&h,&login,"PUT","/api/v1/Note/by-source",Some(spaces.default),Some(json!({"sourceKey":"new","title":"new","content":"secret new"}))).await.json();let new_id=new["id"].as_i64().unwrap();
    let token=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"read","scopes":["note.read"]}))).await.json()["token"].as_str().unwrap().to_owned();
    let got=call(&h,&token,"GET",&format!("/api/v1/Note/{id}"),Some(spaces.default),None).await;assert_eq!(got.status,StatusCode::OK,"{}",got.body);assert!(got.json()["pending"].is_null());assert_eq!(got.json()["hasPending"],false);
    assert_eq!(call(&h,&token,"GET",&format!("/api/v1/Note/{new_id}"),Some(spaces.default),None).await.status,StatusCode::NOT_FOUND);
    assert_eq!(call(&h,&token,"GET","/api/v1/Note",Some(spaces.default),None).await.json().as_array().unwrap().len(),1);
}
#[tokio::test]
async fn restricted_search_and_readable_types_only_include_allowed_spaces() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    h.qa.add_type(spaces.default,"first",true);h.qa.add_type(spaces.second,"second",true);
    let response=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"search","scopes":["knowledge.search"],"spaceIDs":[spaces.default]}))).await;
    let token=response.json()["token"].as_str().unwrap().to_owned();
    let response=call(&h,&token,"POST","/api/v1/Knowledge/search",Some(spaces.default),Some(json!({"query":"x","scope":"all"}))).await;
    assert_eq!(response.status,StatusCode::OK,"{}",response.body);assert_eq!(response.json()["searchedSpaceIDs"],json!([spaces.default]));
    assert_eq!(h.gateway.searches.lock().unwrap()[0].1,vec![spaces.default]);
    let response=call(&h,&token,"GET","/api/v1/QaType/readable",Some(spaces.default),None).await;
    assert_eq!(response.status,StatusCode::OK,"{}",response.body);assert_eq!(response.json().as_array().unwrap().len(),1);
}
#[tokio::test]
async fn note_writes_and_login_share_the_same_user_limit() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let token=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"writer","scopes":["note.write"]}))).await.json()["token"].as_str().unwrap().to_owned();
    for _ in 0..30 {let r=call(&h,&login,"POST","/api/v1/Note",Some(spaces.default),Some(json!({"title":"t","content":"c","sourceKey":"limit"}))).await;assert!(r.status.is_success(),"{}",r.body);}
    for _ in 0..30 {let r=call(&h,&token,"POST","/api/v1/Note",Some(spaces.default),Some(json!({"title":"t","content":"c","sourceKey":"limit"}))).await;assert!(r.status.is_success(),"{}",r.body);}
    assert_eq!(call(&h,&token,"POST","/api/v1/Note",Some(spaces.default),Some(json!({"title":"t","content":"c"}))).await.status,StatusCode::TOO_MANY_REQUESTS);
}
#[tokio::test]
async fn application_token_creates_note_draft_and_webhook_event_without_management_access() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let hook=call(&h,&login,"POST","/api/v1/Webhook",None,Some(json!({"name":"hook","url":"https://example.com","events":["draft.created"]}))).await.json();let hook_id=hook["id"].as_i64().unwrap() as i32;
    let token=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"automation","scopes":["note.read","note.write","inbox.write"]}))).await.json()["token"].as_str().unwrap().to_owned();
    let note=call(&h,&token,"PUT","/api/v1/Note/by-source",Some(spaces.default),Some(json!({"sourceKey":"auto","title":"t","content":"pending"}))).await;
    assert_eq!(note.status,StatusCode::CREATED,"{}",note.body);assert_eq!(note.json()["pending"]["source"],"automation");let note_id=note.json()["id"].as_i64().unwrap();
    let draft=call(&h,&token,"POST",&format!("/api/v1/Note/{note_id}/drafts"),Some(spaces.default),Some(json!({"question":"q","answer":"private"}))).await;
    assert_eq!(draft.status,StatusCode::OK,"{}",draft.body);assert_eq!(draft.json()["source"],"automation");
    let deliveries=h.webhooks.repository.deliveries(hook_id).await.unwrap();assert_eq!(deliveries.len(),1);assert!(!deliveries[0].payload.contains("private"));assert!(deliveries[0].payload.contains("automation"));
    assert_eq!(call(&h,&token,"PUT",&format!("/api/v1/Note/{note_id}"),Some(spaces.default),Some(json!({"title":"t","content":"x","version":note.json()["version"]}))).await.status,StatusCode::UNAUTHORIZED);
    assert_eq!(call(&h,&token,"GET","/api/v1/ApiToken",None,None).await.status,StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn restricted_token_without_space_header_uses_its_own_space() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let r=call(&h,&login,"POST","/api/v1/ApiToken",None,Some(json!({"name":"r","scopes":["space.read"],"spaceIDs":[spaces.second]}))).await;
    let token=r.json()["token"].as_str().unwrap().to_owned();
    let cur=call(&h,&token,"GET","/api/v1/Space/current",None,None).await;
    assert_eq!(cur.status,StatusCode::OK,"{}",cur.body);assert_eq!(cur.json()["spaceID"].as_i64().unwrap(),i64::from(spaces.second));
}
