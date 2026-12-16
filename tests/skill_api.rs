//! 技能 API 預設狀態與授權。
mod common;
use common::*;
use axum::http::StatusCode;
#[tokio::test]
async fn disabled_skill_runtime_returns_503_and_requires_authorization(){
    let h=harness();let spaces=h.seed_spaces();
    let response=h.call("GET","/api/v1/Skill/effective",Some(&h.token_for(1)),&[("x-space-id",&spaces.default.to_string())],None).await;
    assert_eq!(response.status,StatusCode::SERVICE_UNAVAILABLE,"{}",response.body);
    assert_eq!(h.call("GET","/api/v1/Skill/bundle?tokenBudget=0",Some(&h.token_for(1)),&[("x-space-id",&spaces.default.to_string())],None).await.status,StatusCode::BAD_REQUEST);
    assert_eq!(h.call("GET","/api/v1/Skill/effective",None,&[],None).await.status,StatusCode::UNAUTHORIZED);
}
#[tokio::test]
async fn configured_skills_return_metadata_and_budgeted_content(){
    use std::sync::Arc;
    use tower::ServiceExt;
    use axum::{body::Body,http::Request};
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }
    let h=harness();let spaces=h.seed_spaces();let dir=loop { let mut random=[0u8;8];getrandom::fill(&mut random).unwrap();let path=std::env::temp_dir().join(format!("rag-skill-api-{}-{}",std::process::id(),u64::from_ne_bytes(random)));match std::fs::create_dir(&path){Ok(())=>break TempDir(path),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>panic!("{e}")} };let dir=&dir.0;
    let path=dir.join("skills/base");std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("manifest.json"),r#"{"schemaVersion":1,"id":"base","version":"1","name":"Base"}"#).unwrap();std::fs::write(path.join("SKILL.md"),"my skill content").unwrap();
    std::fs::write(dir.join("spaces.json"),r#"{"schemaVersion":1,"default":{"skills":["base"]}}"#).unwrap();
    let mut state=h.state.clone();state.skills=Arc::new(rag::skills::Registry::load(Some(dir.to_str().unwrap()),std::path::Path::new("."),1024).unwrap());let router=rag::routes(state);
    for (path,content) in [("/api/v1/Skill/effective",false),("/api/v1/Skill/bundle",true)] {
        let request=Request::builder().uri(path).header("authorization",format!("Bearer {}",h.token_for(1))).header("x-space-id",spaces.default.to_string()).body(Body::empty()).unwrap();
        let response=router.clone().oneshot(request).await.unwrap();assert_eq!(response.status(),StatusCode::OK);let body=axum::body::to_bytes(response.into_body(),65536).await.unwrap();let text=String::from_utf8(body.to_vec()).unwrap();assert_eq!(text.contains("my skill content"),content);
    }

}
