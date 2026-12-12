//! 依已保存的 API 規格核對路由。
mod common;
use common::*;
use axum::{body::Body,http::Request};
#[tokio::test]
async fn every_documented_method_and_path_is_registered(){
    let h=harness();let spec:serde_json::Value=serde_json::from_str(include_str!("../docs/legacy-dotnet/openapi/rag-api.v1.json")).unwrap();
    let mut missing=Vec::new();
    for(path,methods)in spec["paths"].as_object().unwrap(){
        let mut route=String::new();let mut inside=false;
        for c in path.chars(){if c=='{'{inside=true;route.push('1');}else if c=='}'{inside=false;}else if !inside{route.push(c);}}
        for(method,_)in methods.as_object().unwrap(){if !["get","post","put","delete","patch"].contains(&method.as_str()){continue;}
            let request=Request::builder().method(method.to_ascii_uppercase().as_str()).uri(&route).header("content-type","application/json").body(Body::from("{}")).unwrap();
            let response=h.send(request).await;if matches!(response.status.as_u16(),404|405){missing.push(format!("{} {}: {}",method.to_uppercase(),path,response.status));}
        }
    }
    assert!(missing.is_empty(),"{}",missing.join("\n"));
}
fn assert_fields(spec:&serde_json::Value,name:&str,body:&serde_json::Value){
    let expected=spec["components"]["schemas"][name]["properties"].as_object().unwrap();let actual=body.as_object().unwrap_or_else(||panic!("{name}: {body}"));
    let missing:Vec<_>=expected.keys().filter(|key|!actual.contains_key(*key)).collect();let extra:Vec<_>=actual.keys().filter(|key|!expected.contains_key(*key)).collect();
    assert!(missing.is_empty()&&extra.is_empty(),"{name}: missing {missing:?}, extra {extra:?}");
}
#[tokio::test]
async fn principal_response_shapes_match_the_saved_contract(){
    use serde_json::{json,Value};
    let spec:Value=serde_json::from_str(include_str!("../docs/legacy-dotnet/openapi/rag-api.v1.json")).unwrap();let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);
    let request=|method:&str,path:&str,body:Option<Value>| {let method=method.to_string();let path=path.to_string();let token=token.clone();let h=&h;async move {h.call(&method,&path,Some(&token),&[("x-space-id",&spaces.default.to_string())],body).await}};
    let login=h.login("userA","passA").await;assert_eq!(login.status,200,"{}",login.body);assert_fields(&spec,"LoginVM",&login.json());
    let current=request("GET","/api/v1/Space/current",None).await;assert_eq!(current.status,200);assert_fields(&spec,"CurrentSpaceVM",&current.json());
    let list=request("GET","/api/v1/Space",None).await;assert_fields(&spec,"SpaceVM",&list.json()[0]);
    let user=request("GET","/api/v1/User/1",None).await;assert_eq!(user.status,200);assert_eq!(user.json()["id"],1);
    let folder=request("POST","/api/v1/NoteFolder",Some(json!({"name":"test"}))).await;assert_eq!(folder.status,200,"{}",folder.body);assert_fields(&spec,"NoteFolderVM",&folder.json());
    let tag=request("POST","/api/v1/NoteTag",Some(json!({"name":"tag"}))).await;assert_eq!(tag.status,201,"{}",tag.body);assert_fields(&spec,"NoteTagVM",&tag.json());
    let note=request("POST","/api/v1/Note",Some(json!({"title":"test","content":"text"}))).await;assert_eq!(note.status,201,"{}",note.body);assert_fields(&spec,"NoteVM",&note.json());let id=note.json()["id"].as_i64().unwrap();
    let notes=request("GET","/api/v1/Note",None).await;assert_fields(&spec,"NoteSummaryVM",&notes.json()[0]);
    let revisions=request("GET",&format!("/api/v1/Note/{id}/revisions"),None).await;assert_fields(&spec,"NoteRevisionVM",&revisions.json()[0]);
    let draft=request("POST","/api/v1/Inbox",Some(json!({"question":"q","answer":"a"}))).await;assert_eq!(draft.status,200,"{}",draft.body);assert_fields(&spec,"DraftVM",&draft.json());
    let webhook=request("POST","/api/v1/Webhook",Some(json!({"name":"hook","url":"https://example.com","events":["draft.created"]}))).await;assert_eq!(webhook.status,200,"{}",webhook.body);assert_fields(&spec,"CreateWebhookVM",&webhook.json());
    let pat=request("POST","/api/v1/ApiToken",Some(json!({"name":"reader","scopes":["note.read"]}))).await;assert_eq!(pat.status,200,"{}",pat.body);assert_fields(&spec,"CreateApiTokenVM",&pat.json());
    let knowledge=request("POST","/api/v1/Knowledge/search",Some(json!({"query":"q"}))).await;assert_eq!(knowledge.status,200,"{}",knowledge.body);assert_fields(&spec,"KnowledgeSearchVM",&knowledge.json());
    let chat=request("POST","/api/v1/Chat",Some(json!({"question":"q"}))).await;assert_eq!(chat.status,200,"{}",chat.body);assert_fields(&spec,"ChatVM",&chat.json());
    let chat_id=chat.json()["chatID"].as_str().unwrap().to_string();
    let history=request("GET","/api/v1/Chat",None).await;assert_fields(&spec,"GetChatHistoryVM",&history.json()[0]);
    let logs=request("GET",&format!("/api/v1/Chat/{chat_id}"),None).await;assert_fields(&spec,"GetChatLogHistoryVM",&logs.json()[0]);
    let typ=h.qa.add_type(spaces.default,"kind",true);let item=h.qa.add_item(typ,"item",true);let question=h.add_question(item,1,spaces.default);
    let readable=request("GET","/api/v1/QaType/readable",None).await;assert_fields(&spec,"GetReadableQaTypeVM",&readable.json()[0]);
    *h.gateway.hits.lock().unwrap()=vec![rag::rag::SearchHit{reference_id:Some(question.to_string()),score:0.9,..Default::default()}];
    let knowledge=request("POST","/api/v1/Knowledge/search",Some(json!({"query":"q"}))).await;assert_fields(&spec,"KnowledgeItemVM",&knowledge.json()["evidence"][0]);
    let staged=request("PUT","/api/v1/Note/by-source",Some(json!({"sourceKey":"audit","title":"draft","content":"pending"}))).await;assert_eq!(staged.status,201);assert_fields(&spec,"PendingNoteVM",&staged.json()["pending"]);
    let other=staged.json()["id"].as_i64().unwrap();let related=request("PUT",&format!("/api/v1/Note/{id}/related/{other}"),None).await;assert_fields(&spec,"RelatedNoteVM",&related.json()["related"][0]);
    let hooks=request("GET","/api/v1/Webhook",None).await;assert_fields(&spec,"WebhookVM",&hooks.json()[0]);
    let tokens=request("GET","/api/v1/ApiToken",None).await;assert_fields(&spec,"ApiTokenVM",&tokens.json()[0]);
    let delivery=rag::webhook::repository::Delivery{id:1,webhook_id:1,event_id:"id".into(),event:"ping".into(),payload:"{}".into(),status:"Pending".into(),attempts:0,next_attempt_at:None,last_status_code:None,last_error:None,create_at:"2026-01-01T00:00:00".into(),delivered_at:None};
    assert_fields(&spec,"WebhookDeliveryVM",&serde_json::to_value(delivery).unwrap());
}
#[tokio::test]
async fn documented_success_and_error_statuses_are_observable(){
    use serde_json::{Value,json};
    use axum::http::StatusCode;
    let h=harness();let spaces=h.seed_spaces();let token=h.token_for(1);
    let call=|method:&str,path:&str,body:Option<Value>|{let method=method.to_string();let path=path.to_string();let token=token.clone();let h=&h;async move{h.call(&method,&path,Some(&token),&[("x-space-id",&spaces.default.to_string())],body).await}};
    assert_eq!(h.get_with("/api/v1/Inbox",None).await.status,StatusCode::UNAUTHORIZED);
    assert_eq!(call("POST","/api/v1/Inbox",Some(json!({"question":"","answer":"a"}))).await.status,StatusCode::BAD_REQUEST);
    assert_eq!(call("GET","/api/v1/Note/999",None).await.status,StatusCode::NOT_FOUND);
    assert_eq!(call("GET","/api/v1/Skill/effective",None).await.status,StatusCode::SERVICE_UNAVAILABLE);
    let note=call("POST","/api/v1/Note",Some(json!({"title":"t","content":"c","sourceKey":"status"}))).await;assert_eq!(note.status,StatusCode::CREATED);let id=note.json()["id"].as_i64().unwrap();let version=note.json()["version"].clone();
    assert_eq!(call("POST","/api/v1/Note",Some(json!({"title":"t","content":"other","sourceKey":"status"}))).await.status,StatusCode::CONFLICT);
    assert_eq!(call("PUT",&format!("/api/v1/Note/{id}"),Some(json!({"title":"t","content":"changed","version":version}))).await.status,StatusCode::OK);
    assert_eq!(call("DELETE",&format!("/api/v1/Note/{id}"),None).await.status,StatusCode::NO_CONTENT);
    assert_eq!(h.call("GET","/api/v1/Note",Some(&token),&[("x-space-id",&spaces.not_member.to_string())],None).await.status,StatusCode::FORBIDDEN);
}
#[tokio::test]
async fn registration_and_skill_response_shapes_match_the_contract(){
    use serde_json::{json,Value};
    let spec:Value=serde_json::from_str(include_str!("../docs/legacy-dotnet/openapi/rag-api.v1.json")).unwrap();
    let h=registration_harness();let register=h.post("/api/v1/Auth/Register",json!({"account":"audit@example.com","password":"long-enough-password","nameZh":"名稱"})).await;assert_eq!(register.status,200,"{}",register.body);assert_fields(&spec,"RegistrationResultVM",&register.json());
    struct Temp(std::path::PathBuf);impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let temp=loop{let mut r=[0u8;8];getrandom::fill(&mut r).unwrap();let p=std::env::temp_dir().join(format!("rag-audit-{}-{}",std::process::id(),u64::from_ne_bytes(r)));match std::fs::create_dir(&p){Ok(())=>break Temp(p),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>panic!("{e}")}};
    let dir=temp.0.join("skills/base");std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("manifest.json"),r#"{"schemaVersion":1,"id":"base","version":"1","name":"Base"}"#).unwrap();std::fs::write(dir.join("SKILL.md"),"content").unwrap();
    std::fs::write(temp.0.join("spaces.json"),r#"{"schemaVersion":1,"default":{"skills":["base"]}}"#).unwrap();
    let registry=rag::skills::Registry::load(Some(temp.0.to_str().unwrap()),std::path::Path::new("."),1024).unwrap();
    let effective=serde_json::to_value(registry.effective("default").unwrap()).unwrap();assert_fields(&spec,"EffectiveSkillVM",&effective);assert_fields(&spec,"ArtifactVM",&effective["skills"][0]);
    let bundle=serde_json::to_value(registry.bundle("default",100).unwrap()).unwrap();assert_fields(&spec,"SkillBundleVM",&bundle);assert_fields(&spec,"LoadedArtifactVM",&bundle["skills"][0]);
}
