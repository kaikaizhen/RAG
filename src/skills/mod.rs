//! 技能與工作流程的受控載入。
use std::{collections::{HashMap,HashSet},path::{Path,PathBuf}};
use serde::{Deserialize,Serialize};
use lib_app::lib_http::{ApiError,HttpError,StatusCode};
#[derive(Clone,Deserialize)]
#[serde(rename_all="camelCase")]
struct Manifest {schema_version:i32,id:String,version:String,#[serde(default)]name:String,entry:Option<String>,extends:Option<String>}
#[derive(Clone,Default,Deserialize)]
struct Selection {#[serde(default)]skills:Vec<String>,workflow:Option<String>}
#[derive(Default,Deserialize)]
#[serde(rename_all="camelCase")]
struct Configuration {schema_version:i32,#[serde(default)]default:Selection,#[serde(default)]spaces:HashMap<String,Selection>}
#[derive(Clone)]
struct Artifact {manifest:Manifest,base:PathBuf,relative:String,bytes:usize,max:usize}
#[derive(Default)]
pub struct Registry {configured:bool, config:Configuration, skills:HashMap<String,Artifact>,workflows:HashMap<String,Artifact>}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Metadata {id:String,version:String,name:String,source:String,token_estimate:usize}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Effective {space_key:String,skills:Vec<Metadata>,workflow:Option<Metadata>,token_estimate:usize}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Loaded {id:String,version:String,source:String,content:String,token_estimate:usize}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Bundle {space_key:String,skills:Vec<Loaded>,workflow:Option<Loaded>,omitted_skill_ids:Vec<String>,token_estimate:usize,token_budget:i32}
fn valid_id(s:&str)->bool{!s.is_empty()&&s.len()<=64&&s.bytes().next().is_some_and(|b|b.is_ascii_lowercase()||b.is_ascii_digit())&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-')}
fn failure(message:impl Into<String>)->String{format!("Invalid skill registry: {}",message.into())}
fn controlled(base:&Path,path:&str)->Result<PathBuf,String>{
    if path.is_empty()||path.contains(':')||path.starts_with('/')||path.starts_with('\\'){return Err(failure("entry must be a relative path"));}
    let mut candidate=base.to_path_buf();
    for segment in path.split(['/', '\\']) {if segment.is_empty()||segment=="."||segment==".."{return Err(failure("entry contains an invalid path segment"));}candidate.push(segment);let meta=std::fs::symlink_metadata(&candidate).map_err(|_|failure("entry does not exist"))?;if meta.file_type().is_symlink(){return Err(failure("entry passes through a symbolic link"));}}
    if !std::fs::metadata(&candidate).map_err(|_|failure("entry does not exist"))?.is_file(){return Err(failure("entry is not a file"));}Ok(candidate)
}
fn read_json<T:for<'a>Deserialize<'a>>(path:&Path)->Result<T,String>{
    let text=std::fs::read_to_string(path).map_err(|_|failure(format!("cannot read {}",path.display())))?;
    serde_json::from_str(&strip_json_extensions(&strip_json_extensions(&text))).map_err(|e|failure(format!("invalid JSON: {e}")))
}
fn strip_json_extensions(s:&str)->String{
    let bytes=s.as_bytes();let mut out=Vec::with_capacity(bytes.len());let(mut i,mut quoted,mut escape)=(0,false,false);
    while i<bytes.len(){let b=bytes[i];if quoted{out.push(b);if escape{escape=false}else if b==b'\\'{escape=true}else if b==b'"'{quoted=false};i+=1;continue;}if b==b'"'{quoted=true;out.push(b);i+=1;continue;}
        if b==b'/'&&i+1<bytes.len()&&bytes[i+1]==b'/'{i+=2;while i<bytes.len()&&bytes[i]!=b'\n'{i+=1;}continue;}
        if b==b'/'&&i+1<bytes.len()&&bytes[i+1]==b'*'{i+=2;while i+1<bytes.len()&&!(bytes[i]==b'*'&&bytes[i+1]==b'/'){i+=1;}i=(i+2).min(bytes.len());continue;}
        if b==b','{let mut j=i+1;while j<bytes.len()&&bytes[j].is_ascii_whitespace(){j+=1;}if j<bytes.len()&&(bytes[j]==b']'||bytes[j]==b'}'){i+=1;continue;}}
        out.push(b);i+=1;
    }String::from_utf8(out).unwrap_or_default()
}
fn load_artifacts(root:&Path,folder:&str,max:usize)->Result<HashMap<String,Artifact>,String>{
    let mut result=HashMap::new();let path=root.join(folder);if !path.exists(){return Ok(result);}
    for entry in std::fs::read_dir(&path).map_err(|e|failure(e.to_string()))?{
        let entry=entry.map_err(|e|failure(e.to_string()))?;let metadata=std::fs::symlink_metadata(entry.path()).map_err(|e|failure(e.to_string()))?;
        if metadata.file_type().is_symlink(){return Err(failure("artifact directory is a symbolic link"));}if !metadata.is_dir(){continue;}
        let dir=entry.path();let name=entry.file_name().to_string_lossy().to_string();let manifest:Manifest=read_json(&dir.join("manifest.json"))?;
        if manifest.schema_version!=1||!valid_id(&manifest.id)||manifest.id!=name||manifest.version.trim().is_empty(){return Err(failure(format!("invalid manifest {name}")));}
        let file=manifest.entry.as_deref().unwrap_or(if folder=="skills"{"SKILL.md"}else{"workflow.md"});let entry=controlled(&dir,file)?;
        let bytes=std::fs::metadata(&entry).map_err(|e|failure(e.to_string()))?.len() as usize;if bytes>max{return Err(failure(format!("{name}: entry exceeds {max} bytes")));}
        result.insert(name,Artifact{relative:file.to_owned(),manifest,base:dir,bytes,max});
    }Ok(result)
}
impl Registry {
    pub fn load(root:Option<&str>,base:&Path,max:usize)->Result<Self,String>{
        let Some(root)=root.map(str::trim).filter(|v|!v.is_empty())else{return Ok(Self::default())};
        let root=if Path::new(root).is_absolute(){PathBuf::from(root)}else{base.join(root)};
        if !root.is_dir(){return Err(failure("root does not exist"));}
        let skills=load_artifacts(&root,"skills",max)?;let workflows=load_artifacts(&root,"workflows",max)?;
        for (id,skill) in &skills {let mut seen=HashSet::new();seen.insert(id.as_str());let mut parent=skill.manifest.extends.as_deref();while let Some(p)=parent{let next=skills.get(p).ok_or_else(||failure(format!("{id}: unknown parent")))?;if !seen.insert(p){return Err(failure(format!("{id}: inheritance cycle")));}parent=next.manifest.extends.as_deref();}}
        let config:Configuration=read_json(&root.join("spaces.json"))?;if config.schema_version!=1{return Err(failure("unsupported spaces.json schemaVersion"));}
        for (key,selection) in config.spaces.iter().map(|(k,v)|(Some(k.as_str()),v)).chain(std::iter::once((None,&config.default))){
            if key.is_some_and(|k|!valid_id(k)){return Err(failure("invalid space key"));}
            for id in &selection.skills{if !valid_id(id)||!skills.contains_key(id){return Err(failure(format!("unknown skill '{id}'")));}}
            if let Some(id)=&selection.workflow{if !valid_id(id)||!workflows.contains_key(id){return Err(failure(format!("unknown workflow '{id}'")));}}
        }
        Ok(Self{configured:true,config,skills,workflows})
    }
    fn resolve(&self,key:&str)->Result<Effective,ApiError>{
        if !self.configured{return Err(HttpError::new(StatusCode::SERVICE_UNAVAILABLE,"Skill runtime is not configured").into());}
        let mut result=Vec::new();let mut seen=HashSet::new();
        for (ids,source) in [(self.config.default.skills.as_slice(),"default".to_string()),(self.config.spaces.get(key).map(|s|s.skills.as_slice()).unwrap_or(&[]),format!("space:{key}"))]{
            for id in ids {let mut chain=Vec::new();let mut current=Some(id.as_str());while let Some(id)=current{if chain.len()>=32{break;}let Some(a)=self.skills.get(id)else{break};chain.push(a);current=a.manifest.extends.as_deref();}while let Some(a)=chain.pop(){if seen.insert(a.manifest.id.clone()){result.push(metadata(a,&source));}}}
        }
        let selection=self.config.spaces.get(key).and_then(|s|s.workflow.as_ref()).map(|id|(id,format!("space:{key}"))).or_else(||self.config.default.workflow.as_ref().map(|id|(id,"default".into())));
        let workflow=selection.and_then(|(id,source)|self.workflows.get(id).map(|a|metadata(a,&source)));
        let token_estimate=result.iter().map(|a|a.token_estimate).sum::<usize>()+workflow.as_ref().map_or(0,|a|a.token_estimate);
        Ok(Effective{space_key:key.into(),skills:result,workflow,token_estimate})
    }
    pub fn effective(&self,key:&str)->Result<Effective,ApiError>{self.resolve(key)}
    pub fn bundle(&self,key:&str,budget:i32)->Result<Bundle,ApiError>{
        let effective=self.resolve(key)?;let mut remaining=budget as usize;let mut workflow=None;
        if let Some(w)=effective.workflow {if let Some(a)=self.workflows.get(&w.id){let loaded=load(a,&w.source)?;if loaded.token_estimate<=remaining{remaining-=loaded.token_estimate;workflow=Some(loaded);}}}
        let mut skills=Vec::new();let mut omitted=Vec::new();
        for m in effective.skills {if let Some(a)=self.skills.get(&m.id){let loaded=load(a,&m.source)?;if loaded.token_estimate<=remaining{remaining-=loaded.token_estimate;skills.push(loaded);}else{omitted.push(m.id);}}else{omitted.push(m.id);}}
        Ok(Bundle{space_key:key.into(),skills,workflow,omitted_skill_ids:omitted,token_estimate:budget as usize-remaining,token_budget:budget})
    }
}
fn metadata(a:&Artifact,source:&str)->Metadata{Metadata{id:a.manifest.id.clone(),version:a.manifest.version.clone(),name:a.manifest.name.clone(),source:source.into(),token_estimate:(a.bytes+2)/3}}
fn load(a:&Artifact,source:&str)->Result<Loaded,ApiError>{
    if std::fs::symlink_metadata(&a.base).map_err(|_|ApiError::Internal("技能路徑無效".into()))?.file_type().is_symlink(){return Err(ApiError::Internal("技能路徑無效".into()));}
    let safe=controlled(&a.base,&a.relative).map_err(ApiError::Internal)?;
    if std::fs::metadata(&safe).map_err(|_|ApiError::Internal("技能內容讀取失敗".into()))?.len()>a.max as u64{return Err(ApiError::Internal("技能內容超過大小上限".into()));}
    let content=std::fs::read_to_string(safe).map_err(|_|ApiError::Internal("技能內容讀取失敗".into()))?;
    let mut cjk=0;let mut other=0;for ch in content.encode_utf16(){if (0x2e80..=0x9fff).contains(&ch)||(0xf900..=0xfaff).contains(&ch)||(0xff00..=0xffef).contains(&ch){cjk+=1}else{other+=1}}
    Ok(Loaded{id:a.manifest.id.clone(),version:a.manifest.version.clone(),source:source.into(),content,token_estimate:cjk+(other+3)/4})
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64,Ordering};
    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self{static NEXT:AtomicU64=AtomicU64::new(0);loop{let p=std::env::temp_dir().join(format!("rag-skill-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));match std::fs::create_dir(&p){Ok(())=>return Self(p),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>panic!("{e}")}}}
        fn write(&self,p:&str,s:&str){let path=self.0.join(p);std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,s).unwrap();}
        fn skill(&self,id:&str,parent:Option<&str>,content:&str){self.write(&format!("skills/{id}/manifest.json"),&serde_json::json!({"schemaVersion":1,"id":id,"version":"1","name":id,"extends":parent}).to_string());self.write(&format!("skills/{id}/SKILL.md"),content);}
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    #[test]
    fn inheritance_order_space_overrides_and_workflow_budget(){
        let f=Fixture::new();f.skill("base",None,"abcd");f.skill("extra",Some("base"),"額外內容");
        f.write("workflows/flow/manifest.json",r#"{"schemaVersion":1,"id":"flow","version":"1","name":"flow"}"#);f.write("workflows/flow/workflow.md","12345678");
        f.write("spaces.json",r#"{"schemaVersion":1,"default":{"skills":["base"],"workflow":"flow"},"spaces":{"team":{"skills":["extra"]}}}"#);
        let r=Registry::load(Some(f.0.to_str().unwrap()),Path::new("."),1024).unwrap();let e=r.effective("team").unwrap();assert_eq!(e.skills.iter().map(|v|v.id.as_str()).collect::<Vec<_>>(),["base","extra"]);assert_eq!(e.skills[1].source,"space:team");
        let b=r.bundle("team",3).unwrap();assert!(b.workflow.is_some());assert_eq!(b.skills.len(),1);assert_eq!(b.omitted_skill_ids,["extra"]);assert_eq!(b.token_estimate,3);
    }
    #[test]
    fn configuration_accepts_comments_and_trailing_commas() {
        let f=Fixture::new();f.skill("a",None,"x");f.write("spaces.json", "{\"schemaVersion\":1,\"default\":{\"skills\":[\"a\", // comment\n],},}");
        assert!(Registry::load(Some(f.0.to_str().unwrap()),Path::new("."),100).is_ok());
    }
    #[test]
    fn invalid_paths_missing_parents_and_cycles_fail_closed(){
        let f=Fixture::new();f.skill("a",Some("b"),"x");f.write("spaces.json",r#"{"schemaVersion":1,"default":{"skills":["a"]}}"#);assert!(Registry::load(Some(f.0.to_str().unwrap()),Path::new("."),100).is_err());
        f.skill("b",Some("a"),"x");assert!(Registry::load(Some(f.0.to_str().unwrap()),Path::new("."),100).is_err());
        assert!(controlled(&f.0,"../outside").is_err());
        #[cfg(unix)] {std::os::unix::fs::symlink("/etc/passwd",f.0.join("link")).unwrap();assert!(controlled(&f.0,"link").is_err());}
    }
}
