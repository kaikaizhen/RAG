//! Webhook 使用者設定與筆記事件。
mod common;
use common::*;
use serde_json::{Value,json};
use axum::http::StatusCode;
async fn call(h:&Harness,user:i32,method:&str,path:&str,body:Option<Value>)->Response {
    h.call(method,path,Some(&h.token_for(user)),&[],body).await
}
#[tokio::test]
async fn settings_are_private_secrets_are_only_returned_once_and_unsafe_urls_are_rejected() {
    let h=harness();
    let bad=call(&h,1,"POST","/api/v1/Webhook",Some(json!({"name":"x","url":"https://127.0.0.1/","events":["draft.created"]}))).await;
    assert_eq!(bad.status,StatusCode::BAD_REQUEST);
    let create=call(&h,1,"POST","/api/v1/Webhook",Some(json!({"name":"x","url":"https://example.com/hook","events":["draft.created"]}))).await;
    assert_eq!(create.status,StatusCode::OK,"{}",create.body);let body=create.json();let id=body["id"].as_i64().unwrap();assert!(body["secret"].as_str().unwrap().starts_with("whsec_"));
    let stored=h.webhooks.repository.get(1,id as i32).await.unwrap().unwrap();assert_ne!(stored.protected_secret,body["secret"].as_str().unwrap());
    let listed=call(&h,1,"GET","/api/v1/Webhook",None).await;assert!(!listed.body.contains("secret"));
    assert_eq!(call(&h,2,"DELETE",&format!("/api/v1/Webhook/{id}"),None).await.status,StatusCode::NOT_FOUND);
    assert_eq!(call(&h,1,"DELETE",&format!("/api/v1/Webhook/{id}"),None).await.status,StatusCode::OK);
}
#[tokio::test]
async fn note_draft_publishes_only_once_and_does_not_include_answers() {
    let h=harness();let s=h.seed_spaces();
    let hook=call(&h,1,"POST","/api/v1/Webhook",Some(json!({"name":"x","url":"https://example.com/hook","events":["draft.created"]}))).await.json();let hook=hook["id"].as_i64().unwrap() as i32;
    let note=h.call("POST","/api/v1/Note",Some(&h.token_for(1)),&[("x-space-id",&s.default.to_string())],Some(json!({"title":"t","content":"c"}))).await.json();let id=note["id"].as_i64().unwrap();
    for attempt in 0..2 {let r=h.call("POST",&format!("/api/v1/Note/{id}/drafts"),Some(&h.token_for(1)),&[("x-space-id",&s.default.to_string())],Some(json!({"question":"private question","answer":"private answer"}))).await;assert_eq!(r.status,StatusCode::OK,"{}",r.body);assert_eq!(h.webhooks.repository.deliveries(hook).await.unwrap().len(), 1, "attempt {attempt}");}
    let deliveries=h.webhooks.repository.deliveries(hook).await.unwrap();assert_eq!(deliveries.len(),1);assert!(!deliveries[0].payload.contains("private answer"));assert!(!deliveries[0].payload.contains("private question"));
}
#[tokio::test]
async fn retries_and_reactivation_preserve_delivery_history() {
    use rag::webhook::{repository::{MemoryRepository,Repository},service::{Service,Sender},SecretProtector,SendResult};
    use std::sync::{Arc,atomic::{AtomicI64,Ordering}};
    struct Blocked;
    #[async_trait::async_trait]
    impl Sender for Blocked { async fn send(&self,_:&str,_:&str,_:i32,_:&str,_:&str,_:i64)->SendResult { SendResult{status:None,error:Some("blocked".into()),permanent:true} } }
    let time=Arc::new(AtomicI64::new(1_700_000_000));let c=time.clone();let repo=Arc::new(MemoryRepository::default());
    let svc=Service{repository:repo.clone(),sender:Arc::new(Blocked),protector:SecretProtector::new(b"key"),clock:Arc::new(move||c.load(Ordering::SeqCst))};
    let (hook,_)=svc.create(1,"test","https://example.com",&["draft.created".into()]).await.unwrap();
    for _ in 0..5 { svc.publish(1,2,"draft.created",json!({"id":1})).await;assert_eq!(svc.run_once().await.unwrap(),1); }
    let current=repo.get(1,hook.id).await.unwrap().unwrap();assert!(!current.is_active);assert_eq!(current.consecutive_failures,5);
    let rows=repo.deliveries(hook.id).await.unwrap();assert_eq!(rows.len(),5);assert!(rows.iter().all(|d|d.status=="Dead"&&d.attempts==1));
    let enabled=svc.update(1,hook.id,"test","https://example.com",&["draft.created".into()],true).await.unwrap();assert!(enabled.is_active);assert_eq!(enabled.consecutive_failures,0);
    assert_eq!(svc.run_once().await.unwrap(),0);
}
