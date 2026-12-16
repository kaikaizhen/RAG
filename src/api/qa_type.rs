//! 問題種類（`/api/v1/QaType`）與細項（`/api/v1/QaTypeItem`）。

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get},
};
use lib_app::lib_http::{ApiError, ApiJson, HttpError, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{db::qa::{QaItemType, QaType}, knowledge::qa_type::{NameInput, ReadableQaType}, space::SpaceExecution, state::AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTypeParam {
    name_zh: Option<String>,
    name_en: Option<String>,
    name_other: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTypeParam {
    id: i32,
    name_zh: Option<String>,
    name_en: Option<String>,
    name_other: Option<String>,
    is_active: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateItemParam {
    #[serde(rename = "qaTypeID")]
    qa_type_id: i32,
    name_zh: Option<String>,
    name_en: Option<String>,
    name_other: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateItemParam {
    id: i32,
    #[serde(rename = "qaTypeID")]
    qa_type_id: i32,
    name_zh: Option<String>,
    name_en: Option<String>,
    name_other: Option<String>,
    #[serde(default)]
    is_active: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TypeVm {
    id: i32,
    name_zh: String,
    name_en: String,
    name_other: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadableTypeVm {
    id: i32,
    name_zh: String,
    name_en: String,
    name_other: String,
    #[serde(rename = "spaceID")]
    space_id: i32,
    space_name: String,
    is_current_space: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemVm {
    id: i32,
    #[serde(rename = "qaTypeID")]
    qa_type_id: i32,
    name_zh: String,
    name_en: String,
    name_other: String,
    is_active: bool,
}

fn type_vm(t: QaType) -> TypeVm {
    TypeVm { id: t.id, name_zh: t.name_zh.unwrap_or_default(), name_en: t.name_en.unwrap_or_default(), name_other: t.name_other.unwrap_or_default() }
}

fn readable_vm(t: ReadableQaType) -> ReadableTypeVm {
    ReadableTypeVm { id: t.id, name_zh: t.name_zh, name_en: t.name_en, name_other: t.name_other, space_id: t.space_id, space_name: t.space_name, is_current_space: t.is_current_space }
}

fn item_vm(i: QaItemType) -> ItemVm {
    ItemVm { id: i.id, qa_type_id: i.qa_type_id, name_zh: i.name_zh.unwrap_or_default(), name_en: i.name_en.unwrap_or_default(), name_other: i.name_other.unwrap_or_default(), is_active: i.is_active }
}

fn names(zh: Option<String>, en: Option<String>, other: Option<String>) -> NameInput {
    NameInput { zh, en, other }
}

fn success(message: String) -> Json<Value> {
    Json(json!({ "state": "Success", "message": message }))
}

fn id_of(raw: &str) -> Result<i32, ApiError> {
    raw.parse().map_err(|_| HttpError::new(StatusCode::BAD_REQUEST, "編號格式錯誤").into())
}

pub fn type_routes() -> Router<AppState> {
    Router::new().route("/", get(list_types).post(add_type).put(update_type)).route("/readable", get(readable_types)).route("/{id}", delete(delete_type))
}

pub fn item_routes() -> Router<AppState> {
    Router::new().route("/", get(list_items).post(add_item).put(update_item)).route("/{id}", delete(delete_item))
}

async fn list_types(State(s): State<AppState>, ctx: SpaceExecution) -> Result<Json<Vec<TypeVm>>, ApiError> {
    Ok(Json(s.qa_types.types(&ctx.space).await?.into_iter().map(type_vm).collect()))
}

async fn readable_types(State(s): State<AppState>, ctx: SpaceExecution) -> Result<Json<Vec<ReadableTypeVm>>, ApiError> {
    Ok(Json(s.qa_types.readable_types(&ctx.space, &ctx.token.as_ref().map(|t|t.space_ids.clone()).unwrap_or_else(HashSet::new)).await?.into_iter().map(readable_vm).collect()))
}

async fn add_type(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<CreateTypeParam>) -> Result<Json<Value>, ApiError> {
    s.qa_types.create_type(&ctx.space, &names(p.name_zh, p.name_en, p.name_other)).await?;
    Ok(success("Ceate QaType Success".into()))
}

async fn update_type(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<UpdateTypeParam>) -> Result<Json<Value>, ApiError> {
    s.qa_types.update_type(&ctx.space, p.id, &names(p.name_zh, p.name_en, p.name_other), p.is_active).await?;
    Ok(success(format!("Update QaType{} Success", p.id)))
}

async fn delete_type(State(s): State<AppState>, ctx: SpaceExecution, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = id_of(&id)?;
    s.qa_types.delete_type(&ctx.space, id).await?;
    Ok(success(format!("Delete QaType{id} Success")))
}

async fn list_items(State(s): State<AppState>, ctx: SpaceExecution) -> Result<Json<Vec<ItemVm>>, ApiError> {
    Ok(Json(s.qa_types.items(&ctx.space).await?.into_iter().map(item_vm).collect()))
}

async fn add_item(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<CreateItemParam>) -> Result<Json<Value>, ApiError> {
    s.qa_types.create_item(&ctx.space, p.qa_type_id, &names(p.name_zh, p.name_en, p.name_other)).await?;
    Ok(success("Ceate QaTypeItem Success".into()))
}

async fn update_item(State(s): State<AppState>, ctx: SpaceExecution, ApiJson(p): ApiJson<UpdateItemParam>) -> Result<Json<Value>, ApiError> {
    s.qa_types.update_item(&ctx.space, p.id, p.qa_type_id, &names(p.name_zh, p.name_en, p.name_other), p.is_active).await?;
    Ok(success(format!("Update QaTypeItem{} Success", p.id)))
}

async fn delete_item(State(s): State<AppState>, ctx: SpaceExecution, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = id_of(&id)?;
    s.qa_types.delete_item(&ctx.space, id).await?;
    Ok(success(format!("Delete QaTypeItem{id} Success")))
}
