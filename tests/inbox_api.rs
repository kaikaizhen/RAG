//! 暫存問答、審查與授權。
mod common;
use common::*;
use serde_json::{json,Value};
use axum::http::StatusCode;
async fn call(h:&Harness,token:&str,method:&str,path:&str,space:i32,body:Option<Value>)->Response{h.call(method,path,Some(token),&[("x-space-id",&space.to_string())],body).await}
#[tokio::test]
async fn creation_is_idempotent_private_and_does_not_index() {
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);
    let body=json!({"question":"問題","answer":"答案","sourceRef":"r"});
    let a=call(&h,&token,"POST","/api/v1/Inbox",spaces.default,Some(body.clone())).await;assert_eq!(a.status,StatusCode::OK,"{}",a.body);
    let b=call(&h,&token,"POST","/api/v1/Inbox",spaces.default,Some(body)).await;assert_eq!(a.json()["id"],b.json()["id"]);
    assert!(h.gateway.upserts.lock().unwrap().is_empty());
    assert_eq!(call(&h,&h.token_for(2),"GET","/api/v1/Inbox",spaces.default,None).await.json().as_array().unwrap().len(),0);
    assert_eq!(call(&h,&token,"GET","/api/v1/Inbox",spaces.second,None).await.json().as_array().unwrap().len(),0);
}
#[tokio::test]
async fn accepting_a_draft_creates_a_single_question_and_emits_an_event() {
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);let typ=h.qa.add_type(spaces.default,"t",true);let item=h.qa.add_item(typ,"i",true);
    let hook=h.call("POST","/api/v1/Webhook",Some(&token),&[],Some(json!({"name":"h","url":"https://example.com","events":["draft.accepted"]}))).await.json()["id"].as_i64().unwrap() as i32;
    let draft=call(&h,&token,"POST","/api/v1/Inbox",spaces.default,Some(json!({"question":"q","answer":"private","qaItemTypeID":item}))).await.json();let id=draft["id"].as_i64().unwrap();
    let path=format!("/api/v1/Inbox/{id}/accept");let (a,b)=tokio::join!(call(&h,&token,"POST",&path,spaces.default,Some(json!({}))),call(&h,&token,"POST",&path,spaces.default,Some(json!({}))));
    assert_eq!([a.status,b.status].iter().filter(|s|**s==StatusCode::OK).count(),1,"{} {}",a.body,b.body);
    assert_eq!(h.gateway.upserts.lock().unwrap().len(),1);let body=if a.status==StatusCode::OK{a.json()}else{b.json()};assert_eq!(body["status"],"Accepted");assert!(body["acceptedQuestionID"].as_i64().unwrap()>0);
    let deliveries=h.webhooks.repository.deliveries(hook).await.unwrap();assert_eq!(deliveries.len(),1);assert!(!deliveries[0].payload.contains("private"));
}
#[tokio::test]
async fn failed_vector_creation_returns_the_draft_to_pending() {
    use std::sync::atomic::Ordering;
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);let typ=h.qa.add_type(spaces.default,"t",true);let item=h.qa.add_item(typ,"i",true);
    let draft=call(&h,&token,"POST","/api/v1/Inbox",spaces.default,Some(json!({"question":"q","answer":"a","qaItemTypeID":item}))).await.json();let id=draft["id"].as_i64().unwrap();h.gateway.fail_upsert.store(true,Ordering::SeqCst);
    assert!(!call(&h,&token,"POST",&format!("/api/v1/Inbox/{id}/accept"),spaces.default,Some(json!({}))).await.status.is_success());
    assert_eq!(call(&h,&token,"GET","/api/v1/Inbox",spaces.default,None).await.json()[0]["status"],"Pending");
}
#[tokio::test]
async fn token_can_update_by_source_but_cannot_review() {
    let h=harness();let spaces=h.seed_spaces();let login=h.token_for(1);
    let token=h.call("POST","/api/v1/ApiToken",Some(&login),&[],Some(json!({"name":"hook","scopes":["inbox.write"]}))).await.json()["token"].as_str().unwrap().to_string();
    let first=call(&h,&token,"PUT","/api/v1/Inbox/by-source",spaces.default,Some(json!({"sourceRef":"ref","question":"q","answer":"a"}))).await;assert_eq!(first.status,StatusCode::CREATED,"{}",first.body);let draft=first.json();let id=draft["id"].as_i64().unwrap();
    assert_eq!(call(&h,&token,"GET","/api/v1/Inbox/mine",spaces.default,None).await.status,StatusCode::OK);
    assert_eq!(call(&h,&token,"PUT","/api/v1/Inbox/by-source",spaces.default,Some(json!({"sourceRef":"ref","question":"q2","answer":"a"}))).await.status,StatusCode::BAD_REQUEST);
    let updated=call(&h,&token,"PUT","/api/v1/Inbox/by-source",spaces.default,Some(json!({"sourceRef":"ref","question":"q2","answer":"a","baseVersion":draft["version"]}))).await;assert_eq!(updated.status,StatusCode::OK,"{}",updated.body);
    assert_eq!(call(&h,&token,"POST",&format!("/api/v1/Inbox/{id}/reject"),spaces.default,None).await.status,StatusCode::UNAUTHORIZED);
    assert_eq!(call(&h,&login,"POST",&format!("/api/v1/Inbox/{id}/reject"),spaces.default,None).await.status,StatusCode::OK);
    assert_eq!(call(&h,&token,"DELETE","/api/v1/Inbox/by-source?ref=ref",spaces.default,None).await.status,StatusCode::CONFLICT);
}
#[tokio::test]
async fn stale_draft_versions_are_rejected_before_overwriting_changes() {
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);
    let draft=call(&h,&token,"POST","/api/v1/Inbox",spaces.default,Some(json!({"question":"q","answer":"a"}))).await.json();let id=draft["id"].as_i64().unwrap();let path=format!("/api/v1/Inbox/{id}");
    let first=call(&h,&token,"PUT",&path,spaces.default,Some(json!({"question":"new","answer":"a","version":draft["version"]}))).await;assert_eq!(first.status,StatusCode::OK);
    let stale=call(&h,&token,"PUT",&path,spaces.default,Some(json!({"question":"old","answer":"a","version":draft["version"]}))).await;assert_eq!(stale.status,StatusCode::CONFLICT);
    assert_eq!(call(&h,&token,"GET","/api/v1/Inbox",spaces.default,None).await.json()[0]["question"],"new");
}
