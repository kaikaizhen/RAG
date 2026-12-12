//! 使用者本人資料與刪除。
mod common;
use common::*;
use axum::http::StatusCode;
use serde_json::{json,Value};
async fn call(h:&Harness,user:i32,method:&str,path:&str,body:Option<Value>)->Response{h.call(method,path,Some(&h.token_for(user)),&[],body).await}
#[tokio::test]
async fn profile_is_private_and_update_preserves_account_and_privileges(){
    let h=harness();let own=call(&h,1,"GET","/api/v1/User/1",None).await;assert_eq!(own.status,StatusCode::OK);assert_eq!(own.json()["account"],"userA");
    assert_eq!(call(&h,1,"GET","/api/v1/User/2",None).await.status,StatusCode::NOT_FOUND);
    let result=call(&h,1,"PUT","/api/v1/User",Some(json!({"id":1,"account":"other","password":"new password","nameZh":"新名字","nameEn":"English","nameOther":"Other","manage":"admin","isActive":false}))).await;
    assert_eq!(result.status,StatusCode::OK,"{}",result.body);let user=h.users.get(1).unwrap();assert_eq!(user.account,"userA");assert_eq!(user.manage,"free");assert!(user.is_active);assert_eq!(user.name_zh.as_deref(),Some("新名字"));assert_ne!(user.password,"new password");
    let login=h.post("/api/v1/Auth/Login",json!({"account":"userA","password":"new password"})).await;assert_eq!(login.status,StatusCode::OK,"{}",login.body);
}
#[tokio::test]
async fn deleting_user_removes_only_their_vectors_in_each_recorded_space(){
    use rag::db::question::QuestionRepository;
    let h=harness();let spaces=h.seed_spaces();let t=h.qa.add_type(spaces.default,"t",true);let item=h.qa.add_item(t,"i",true);
    h.add_question(item,1,spaces.default);h.add_question(item,1,spaces.second);let other=h.add_question(item,2,spaces.default);
    assert_eq!(call(&h,1,"DELETE","/api/v1/User/2",None).await.status,StatusCode::NOT_FOUND);
    let deleted=call(&h,1,"DELETE","/api/v1/User/1",None).await;assert_eq!(deleted.status,StatusCode::OK,"{}",deleted.body);
    assert_eq!(*h.gateway.delete_scopes.lock().unwrap(),vec![spaces.default,spaces.second]);assert!(h.users.get(1).is_none());assert!(h.questions.get(other,2,spaces.default).await.unwrap().is_some());assert!(h.questions.for_user(1).await.unwrap().is_empty());
}
#[tokio::test]
async fn a_failed_vector_deletion_keeps_the_account_and_questions(){
    use rag::db::question::QuestionRepository;
    use std::sync::atomic::Ordering;
    let h=harness();let spaces=h.seed_spaces();let t=h.qa.add_type(spaces.default,"t",true);let item=h.qa.add_item(t,"i",true);let id=h.add_question(item,1,spaces.default);h.gateway.fail_delete.store(true,Ordering::SeqCst);
    assert!(!call(&h,1,"DELETE","/api/v1/User/1",None).await.status.is_success());assert!(h.users.get(1).is_some());assert!(h.questions.get(id,1,spaces.default).await.unwrap().is_some());
}
