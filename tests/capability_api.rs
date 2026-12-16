//! 能力清單與受控呼叫。
mod common;
use common::*;
use axum::http::StatusCode;
use rag::{db::space::SpaceRepository,space::resolver::resolve,tools::InvocationStatus};
use serde_json::json;
#[tokio::test]
async fn capabilities_follow_space_allow_list_and_no_http_invocation_exists(){
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);
    let first=h.call("GET","/api/v1/Capability",Some(&token),&[("x-space-id",&spaces.default.to_string())],None).await;assert_eq!(first.status,StatusCode::OK,"{}",first.body);assert_eq!(first.json()[0]["id"],"knowledge.search");assert_eq!(first.json()[0]["kind"],"read");
    assert_eq!(h.call("GET","/api/v1/Capability",Some(&token),&[("x-space-id",&spaces.second.to_string())],None).await.json().as_array().unwrap().len(),0);
    assert_eq!(h.call("POST","/api/v1/Capability/knowledge.search/invoke",Some(&token),&[],Some(json!({"query":"x"}))).await.status,StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn tool_invocation_checks_space_permissions_and_arguments_before_search(){
    let h=harness();let spaces=h.seed_spaces();let memberships=h.users.active_memberships(1).await.unwrap();
    let a=resolve(1,Some(spaces.default),&memberships).unwrap();let b=resolve(1,Some(spaces.second),&memberships).unwrap();
    let args=std::collections::HashMap::from([("query".into(),json!("hello"))]);
    assert_eq!(h.state.tools.invoke(&b,"knowledge.search",&args,"test").await.status,InvocationStatus::Forbidden);
    let invalid=std::collections::HashMap::from([("query".into(),json!("hello")),("unexpected".into(),json!("x"))]);
    assert_eq!(h.state.tools.invoke(&a,"knowledge.search",&invalid,"test").await.status,InvocationStatus::InvalidArguments);
    assert!(h.gateway.searches.lock().unwrap().is_empty());
    assert_eq!(h.state.tools.invoke(&a,"knowledge.search",&args,"test").await.status,InvocationStatus::Succeeded);
    assert_eq!(h.gateway.searches.lock().unwrap()[0].1,vec![spaces.default]);
}
#[tokio::test]
async fn invocation_timeout_cancellation_and_registration_are_guarded(){
    use rag::{space::SpaceContext,tools::{Adapter,Argument,ArgumentType,Capability,Config,Registry}};
    use std::{collections::{HashMap,HashSet},sync::Arc,time::Duration};
    struct Slow;
    #[async_trait::async_trait]
    impl Adapter for Slow{
        fn definition(&self)->Capability{Capability{id:"demo.read".into(),description:"demo".into(),kind:"read".into(),permission:"knowledge.read".into(),timeout:Duration::from_millis(20),arguments:vec![Argument{name:"query".into(),kind:ArgumentType::String,required:true,max_length:5}]}}
        async fn invoke(&self,_:&SpaceContext,_:&HashMap<String,serde_json::Value>)->Result<serde_json::Value,()>{tokio::time::sleep(Duration::from_secs(1)).await;Ok(json!("late"))}
    }
    let known=HashSet::from(["demo.read".to_string()]);let config=Config::from_json(r#"{"schemaVersion":1,"spaces":{"default":["demo.read"]}}"#,&known).unwrap();let registry=Registry::new(vec![Arc::new(Slow)],config).unwrap();
    let h=harness();let spaces=h.seed_spaces();let context=resolve(1,Some(spaces.default),&h.users.active_memberships(1).await.unwrap()).unwrap();let args=HashMap::from([("query".into(),json!("value"))]);
    assert_eq!(registry.invoke(&context,"demo.read",&args,"test").await.status,InvocationStatus::TimedOut);
    let cancelled=tokio_util::sync::CancellationToken::new();cancelled.cancel();assert_eq!(registry.invoke_cancellable(&context,"demo.read",&args,"test",&cancelled).await.status,InvocationStatus::Cancelled);
    assert!(Config::from_json(r#"{"schemaVersion":1,"spaces":{"default":["other.read"]}}"#,&known).is_err());
    let config=Config::from_json(r#"{"schemaVersion":1,"spaces":{}}"#,&known).unwrap();assert!(Registry::new(vec![Arc::new(Slow),Arc::new(Slow)],config).is_err());
}
