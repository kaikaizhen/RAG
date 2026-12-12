//! 固定能力註冊、授權與工具呼叫。
use std::{collections::{HashMap,HashSet},path::Path,sync::Arc,time::{Duration,Instant}};
use async_trait::async_trait;
use serde::{Deserialize,Serialize};
use serde_json::Value;
use crate::{knowledge::search::KnowledgeSearch,space::{SpaceContext,roles::permissions::KNOWLEDGE_READ}};
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Capability {pub id:String,pub description:String,pub kind:String,#[serde(skip)]pub permission:String,#[serde(skip)]pub timeout:Duration,#[serde(skip)]pub arguments:Vec<Argument>}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Argument {pub name:String,pub kind:ArgumentType,pub required:bool,pub max_length:usize}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum ArgumentType {String,Integer,Boolean}
#[derive(Default,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct Config {schema_version:i32,#[serde(default)]spaces:HashMap<String,Vec<String>>}
fn valid_space(s:&str)->bool{!s.is_empty()&&s.len()<=64&&s.bytes().next().is_some_and(|c|c.is_ascii_lowercase()||c.is_ascii_digit())&&s.bytes().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||c==b'-')}
pub fn valid_id(s:&str)->bool{let parts:Vec<_>=s.split('.').collect();(2..=4).contains(&parts.len())&&parts.iter().all(|p|!p.is_empty()&&p.len()<=32&&p.as_bytes()[0].is_ascii_lowercase()&&p.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'))}
impl Config {
    pub fn load(path:&Path,known:&HashSet<String>)->Result<Self,String>{let data=std::fs::read_to_string(path).map_err(|_|format!("Capability config not found: {}",path.display()))?;let config:Self=serde_json::from_str(&data).map_err(|_|format!("Capability config is invalid JSON: {}",path.display()))?;
        if config.schema_version!=1{return Err("Invalid capability config: unsupported schemaVersion".into());}for(key,ids)in &config.spaces{if !valid_space(key){return Err("Invalid capability config: invalid space key".into());}for id in ids{if !valid_id(id)||!known.contains(id){return Err(format!("Invalid capability config: unknown capability '{id}'"));}}}Ok(config)}
    pub fn from_json(json:&str,known:&HashSet<String>)->Result<Self,String>{let c:Self=serde_json::from_str(json).map_err(|e|e.to_string())?;if c.schema_version!=1||c.spaces.iter().any(|(k,v)|!valid_space(k)||v.iter().any(|id|!valid_id(id)||!known.contains(id))){return Err("Invalid capability config".into());}Ok(c)}
}
#[async_trait]
pub trait Adapter:Send+Sync {fn definition(&self)->Capability;async fn invoke(&self,space:&SpaceContext,args:&HashMap<String,Value>)->Result<Value,()>;}
pub struct Registry{adapters:HashMap<String,Arc<dyn Adapter>>,config:Config}
#[derive(Debug,PartialEq,Eq)]
pub enum InvocationStatus{Succeeded,Forbidden,InvalidArguments,TimedOut,Cancelled,Failed}
pub struct InvocationResult{pub status:InvocationStatus,pub output:Option<Value>,pub error:Option<String>}
impl Registry {
    pub fn new(adapters:Vec<Arc<dyn Adapter>>,config:Config)->Result<Self,String>{let mut map=HashMap::new();for adapter in adapters{let id=adapter.definition().id;if !valid_id(&id)||map.insert(id.clone(),adapter).is_some(){return Err(format!("Invalid or duplicate capability '{id}'"));}}Ok(Self{adapters:map,config})}
    fn allowed(&self,space:&SpaceContext,id:&str)->Option<&Arc<dyn Adapter>>{if !valid_id(id)||!self.config.spaces.get(&space.space_key).is_some_and(|v|v.iter().any(|s|s==id)){return None;}let adapter=self.adapters.get(id)?;space.has_permission(&adapter.definition().permission).then_some(adapter)}
    pub fn resolve(&self,space:&SpaceContext)->Vec<Capability>{let mut seen=HashSet::new();self.config.spaces.get(&space.space_key).into_iter().flatten().filter(|id|seen.insert((*id).clone())).filter_map(|id|self.allowed(space,id).map(|a|a.definition())).collect()}
    pub async fn invoke(&self,space:&SpaceContext,id:&str,args:&HashMap<String,Value>,correlation:&str)->InvocationResult{
        self.invoke_cancellable(space,id,args,correlation,&tokio_util::sync::CancellationToken::new()).await
    }
    pub async fn invoke_cancellable(&self,space:&SpaceContext,id:&str,args:&HashMap<String,Value>,correlation:&str,cancel:&tokio_util::sync::CancellationToken)->InvocationResult{
        let start=Instant::now();let names:Vec<_>=args.keys().filter(|n|!n.is_empty()&&n.len()<=64&&n.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')).cloned().collect();
        let result=match self.allowed(space,id){None=>InvocationResult{status:InvocationStatus::Forbidden,output:None,error:Some("Forbidden".into())},Some(adapter)=>{
            let definition=adapter.definition();if let Err(error)=validate_args(&definition.arguments,args){InvocationResult{status:InvocationStatus::InvalidArguments,output:None,error:Some(error)}}else{tokio::select! { biased;
                _ = cancel.cancelled() => InvocationResult{status:InvocationStatus::Cancelled,output:None,error:Some("Cancelled".into())},
                r = tokio::time::timeout(definition.timeout,adapter.invoke(space,args)) => match r { Ok(Ok(value))=>InvocationResult{status:InvocationStatus::Succeeded,output:Some(value),error:None},Ok(Err(()))=>InvocationResult{status:InvocationStatus::Failed,output:None,error:Some("Tool execution failed".into())},Err(_)=>InvocationResult{status:InvocationStatus::TimedOut,output:None,error:Some("Timed out".into())} }
            }}
        }};
        tracing::info!(correlation_id=correlation,user_id=space.user_id,space_id=space.space_id,capability=if valid_id(id){id}else{"<invalid>"},status=?result.status,duration_ms=start.elapsed().as_millis(),arguments=?names,"工具呼叫");result
    }
}
fn validate_args(spec:&[Argument],args:&HashMap<String,Value>)->Result<(),String>{if args.keys().any(|key|!spec.iter().any(|a|a.name==*key)){return Err("Unknown argument".into());}for a in spec{let Some(v)=args.get(&a.name).filter(|v|!v.is_null())else{if a.required{return Err(format!("Argument '{}' is required",a.name));}continue};let valid=match a.kind{ArgumentType::String=>v.as_str().is_some_and(|s|!s.is_empty()&&s.encode_utf16().count()<=a.max_length),ArgumentType::Integer=>v.as_i64().is_some(),ArgumentType::Boolean=>v.as_bool().is_some()};if !valid{return Err(format!("Argument '{}' is invalid",a.name));}}Ok(())}
pub struct SearchAdapter(pub Arc<KnowledgeSearch>);
#[async_trait]
impl Adapter for SearchAdapter{
    fn definition(&self)->Capability{Capability{id:"knowledge.search".into(),description:"在目前 Space 的知識庫中檢索證據（只檢索、不生成答案）".into(),kind:"read".into(),permission:KNOWLEDGE_READ.into(),timeout:Duration::from_secs(30),arguments:vec![Argument{name:"query".into(),kind:ArgumentType::String,required:true,max_length:500},Argument{name:"type".into(),kind:ArgumentType::String,required:false,max_length:20}]}}
    async fn invoke(&self,space:&SpaceContext,args:&HashMap<String,Value>)->Result<Value,()>{let query=args.get("query").and_then(Value::as_str).ok_or(())?;let kind=args.get("type").and_then(Value::as_str);let result=self.0.search(space,query,kind,None,&HashSet::new()).await.map_err(|_|())?;serde_json::to_value(result).map_err(|_|())}
}
