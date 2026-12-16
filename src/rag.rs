//! 向量服務的存取入口；每個操作都帶有經授權的空間範圍。

use async_trait::async_trait;
use lib_app::{lib_http::{HttpError, StatusCode}, lib_resilience::{CallInfo, Pipeline, ResilienceOptions, Verdict}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::Instrument;

/// span 名稱與屬性只放路徑，不放查詢字串（可能帶資料）。
fn path_of(url: &str) -> &str { let rest = url.split_once("://").map_or(url, |(_, r)| r); let path = rest.find('/').map_or("/", |i| &rest[i..]); path.split('?').next().unwrap_or("/") }

use crate::{RagOption, space::SpaceContext};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RagScope {
    space_id: i32,
    search_space_ids: Vec<i32>,
}

impl RagScope {
    pub(crate) fn verified_record(space_id:i32)->Option<Self>{ (space_id>0).then(||Self{space_id,search_space_ids:vec![space_id]}) }
    pub fn current(space: &SpaceContext) -> Self {
        Self { space_id: space.space_id, search_space_ids: vec![space.space_id] }
    }
    pub fn for_search(space: &SpaceContext, ids: &[i32]) -> Option<Self> {
        if space.space_id <= 0 || ids.iter().any(|id| *id <= 0) || !ids.contains(&space.space_id) { return None; }
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        Some(Self { space_id: space.space_id, search_space_ids: ids })
    }
    pub fn space_id(&self) -> i32 { self.space_id }
    pub fn search_space_ids(&self) -> &[i32] { &self.search_space_ids }
    fn search_spaces(&self) -> Option<&[i32]> {
        (self.search_space_ids.len() > 1).then_some(&self.search_space_ids)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorQuestion {
    pub id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_id: Option<String>,
    pub qa_type_id: i32,
    pub qa_item_type_id: i32,
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct ChatAnswer {
    pub answer: String,
    pub confidence: f64,
    pub related: Vec<String>,
    pub method: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct SearchHit {
    pub id: String,
    pub reference_id: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub question: String,
    pub answer: String,
    pub score: f64,
}

#[async_trait]
pub trait RagGateway: Send + Sync {
    async fn collections(&self) -> Result<Vec<String>, HttpError>;
    async fn upsert(&self, scope: &RagScope, question: VectorQuestion) -> Result<String, HttpError>;
    async fn delete(&self, scope: &RagScope, vector_id: &str) -> Result<(), HttpError>;
    async fn ask(&self, scope: &RagScope, question: &str, kind: Option<&str>) -> Result<ChatAnswer, HttpError>;
    async fn search(&self, scope: &RagScope, query: &str, limit: i32, kind: Option<&str>) -> Result<Vec<SearchHit>, HttpError>;
}

pub struct HttpRagGateway {
    client: reqwest::Client,
    options: RagOption,
    pipeline: Pipeline,
}

impl HttpRagGateway {
    pub fn new(options: RagOption) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self { client: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build()?, options, pipeline: Pipeline::new(ResilienceOptions::default())? })
    }

    async fn send(&self, method: reqwest::Method, url: String, body: Option<Value>, error: &'static str) -> Result<reqwest::Response, HttpError> {
        // 對 Python 的呼叫自成一個 client span；每次嘗試（含重試）都帶 W3C traceparent，Python 端的 span 接在這下面
        let span = tracing::info_span!("rag.http", otel.kind = "client", otel.name = %format!("{} {}", method, path_of(&url)), http.request.method = %method, url.path = %path_of(&url));
        self.pipeline.execute(CallInfo::for_method(method.as_str()), |_| {
            let mut request = self.client.request(method.clone(), &url).header("X-Internal-Api-Key", &self.options.internal_api_key);
            let mut trace = axum::http::HeaderMap::new();
            lib_app::lib_otel::inject_trace_context(&mut trace);
            request = request.headers(trace);
            if let Some(body) = &body { request = request.json(body); }
            async move { request.send().await }
        }, |result| match result {
            Ok(response) if response.status().is_success() => Verdict::Success,
            Ok(response) if response.status().is_server_error() || response.status().as_u16() == 429 || response.status().as_u16() == 408 => Verdict::Transient { retry_after: None },
            Ok(_) => Verdict::Permanent,
            Err(_) => Verdict::Transient { retry_after: None },
        }).instrument(span).await.map_err(|_| HttpError::new(StatusCode::INTERNAL_SERVER_ERROR, error))
    }
    fn url(&self, path: &str) -> String { format!("{}{}", self.options.base_url, path) }
}

fn failed(message: &'static str) -> HttpError { HttpError::new(StatusCode::INTERNAL_SERVER_ERROR, message) }

#[async_trait]
impl RagGateway for HttpRagGateway {
    async fn collections(&self) -> Result<Vec<String>, HttpError> {
        let response = self.send(reqwest::Method::GET, self.url(&self.options.collection_url), None, "Collection API Error").await?;
        if !response.status().is_success() { return Err(failed("Collection API Error")); }
        #[derive(Deserialize)] struct CollectionResponse { collections: Vec<String> }
        Ok(response.json::<CollectionResponse>().await.map_err(|_| failed("Collection API Error"))?.collections)
    }
    async fn upsert(&self, scope: &RagScope, question: VectorQuestion) -> Result<String, HttpError> {
        let response = self.send(reqwest::Method::POST, self.url(&self.options.to_vector_url), Some(json!({"space_id": scope.space_id, "questions": [question]})), "ToVector API Error").await?;
        if !response.status().is_success() { return Err(failed("ToVector API Error")); }
        let body: Value = response.json().await.map_err(|_| failed("ToVector API Error"))?;
        body.get("vectorIds").and_then(Value::as_array).and_then(|ids| ids.first()).and_then(Value::as_str).map(str::to_owned).ok_or_else(|| failed("ToVector API Error"))
    }
    async fn delete(&self, scope: &RagScope, vector_id: &str) -> Result<(), HttpError> {
        let encoded: String = vector_id.as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (*b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let url = format!("{}{}?space_id={}", self.url(&self.options.delete_url), encoded, scope.space_id);
        let response = self.send(reqwest::Method::DELETE, url, None, "DeleteVector API Error").await?;
        if response.status().is_success() || response.status().as_u16() == 404 { Ok(()) } else { Err(failed("DeleteVector API Error")) }
    }
    async fn ask(&self, scope: &RagScope, question: &str, kind: Option<&str>) -> Result<ChatAnswer, HttpError> {
        let shared = (self.options.public_space_id > 0 && self.options.public_space_id != scope.space_id).then_some(self.options.public_space_id);
        let mut body = json!({"space_id": scope.space_id, "question": question, "type": kind});
        if let Some(ids) = scope.search_spaces() { body["space_ids"] = json!(ids); }
        if let Some(id) = shared { body["shared_space_id"] = json!(id); }
        let response = self.send(reqwest::Method::POST, self.url(&self.options.ask_url), Some(body), "Ask API Error").await?;
        if response.status().as_u16() == 400 { return Err(HttpError::new(StatusCode::NOT_FOUND, "找不到足夠可靠的相關資料")); }
        if !response.status().is_success() { return Err(failed("Ask API Error")); }
        response.json().await.map_err(|_| failed("Ask API Error"))
    }
    async fn search(&self, scope: &RagScope, query: &str, limit: i32, kind: Option<&str>) -> Result<Vec<SearchHit>, HttpError> {
        let mut body = json!({"space_id": scope.space_id, "space_ids": scope.search_spaces(), "query": query, "limit": limit, "type": kind});
        if scope.search_spaces().is_none() { body["space_ids"] = Value::Null; }
        let response = self.send(reqwest::Method::POST, self.url(&self.options.search_url), Some(body), "Search API Error").await?;
        if !response.status().is_success() { return Err(failed("Search API Error")); }
        #[derive(Deserialize)] struct SearchResponse { #[serde(default)] hits: Vec<SearchHit> }
        Ok(response.json::<SearchResponse>().await.map_err(|_| failed("Search API Error"))?.hits)
    }
}
