//! 筆記與版本端點。
use std::collections::HashMap;
use axum::{Json, Router, extract::{Path, Query, RawQuery, State}, http::StatusCode, routing::{delete, get, post, put}};
use lib_app::lib_http::{ApiError, ApiJson, HttpError};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::{db::note::Change, notes::{Note, Revision, folders, service::{validate_content, require}}, space::{SpaceExecution, roles::permissions::KNOWLEDGE_WRITE}, state::AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create { title: String, content: String, source_key: Option<String>, #[serde(rename = "folderID")] folder_id: Option<i32>, folder_path: Option<String>, tags: Option<Vec<String>> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stage { source_key: String, title: String, content: String, base_revision: Option<i32>, folder_path: Option<String>, tags: Option<Vec<String>> }
#[derive(Deserialize)]
struct Update { title: String, content: String, version: String }
#[derive(Deserialize)]
struct EditPending { title: String, content: String, sequence: i32 }
#[derive(Deserialize)]
struct Version { version: String }
#[derive(Deserialize)]
struct FolderInput { #[serde(rename = "folderID")] folder_id: Option<i32> }
#[derive(Deserialize)]
struct TagsInput { tags: Vec<String> }
#[derive(Deserialize)]
struct DraftInput { question: String, answer: String, #[serde(rename = "qaItemTypeID")] qa_item_type_id: Option<i32> }
fn summary(n: &Note, paths: &HashMap<i32, String>) -> Value {
    json!({"id":n.id,"spaceID":n.space_id,"title":n.title,"sourceKey":n.source_key,"revision":n.revision,"version":n.version,
        "hasPending":n.pending.is_some(),"isNew":n.revision == 0,"pendingUpdateAt":n.pending.as_ref().map(|p| &p.update_at),
        "tags":[],"folderID":n.folder_id,"folderPath":n.folder_id.and_then(|id| paths.get(&id)).cloned().unwrap_or_default(),"contentLength":n.content.encode_utf16().count(),"createAt":n.create_at,"updateAt":n.update_at})
}
async fn full(s: &AppState, n: &Note) -> Result<Value, ApiError> {
    let paths = folders::paths(&s.notes.notes.folders(n.space_id).await?);
    let mut value = summary(n, &paths);
    value["content"] = json!(n.content);
    value["pending"] = n.pending.as_ref().map(|p| json!({"title":p.title,"content":p.content,"source":p.source,"baseRevision":p.base_revision,"stale":p.base_revision < n.revision,"sequence":p.sequence,"updateAt":p.update_at})).unwrap_or(Value::Null);
    value["tags"] = json!(s.notes.notes.note_tags(n.space_id, n.id).await?);
    value["related"] = json!(s.notes.notes.related(n.space_id, n.id).await?);
    let (references, backlinks) = s.notes.notes.links(n.space_id, n.id).await?;
    value["references"] = json!(references); value["backlinks"] = json!(backlinks); Ok(value)
}
fn can_see_pending(c: &SpaceExecution) -> bool { c.token.as_ref().is_none_or(|t| t.has("note.draft.read") || t.has("note.write")) }
fn visible(c: &SpaceExecution, n: Note) -> Result<Note, ApiError> { if !can_see_pending(c) && n.revision == 0 { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此筆記").into()); } Ok(n) }
fn hide_pending(c: &SpaceExecution, mut value: Value) -> Value { if !can_see_pending(c) { value["hasPending"] = json!(false); value["pendingUpdateAt"] = Value::Null; if value.get("pending").is_some() {value["pending"] = Value::Null;} } value }
fn revision(n: &Note, r: &Revision, include_content: bool) -> Value {
    json!({"revision":r.revision,"title":r.title,"source":r.source,"kind":r.kind,"createAt":r.create_at,"contentLength":r.content.encode_utf16().count(),"isCurrent":r.revision == n.revision,"content":if include_content { Some(&r.content) } else { None }})
}
fn no_revision() -> ApiError { HttpError::new(StatusCode::NOT_FOUND, "查無這個版本（可能超過保留數量而被清掉）").into() }
fn param(query: &HashMap<String, String>, key: &str) -> Option<String> { query.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone()) }
fn version_valid(v: &str) -> Result<(), ApiError> {
    if v.is_empty() || v.encode_utf16().count() > 32 { return Err(HttpError::new(StatusCode::BAD_REQUEST, "版本格式錯誤").into()); } Ok(())
}
pub fn routes(limit: lib_app::lib_ratelimit::RateLimitPolicy) -> Router<AppState> {
    use axum::middleware;
    use lib_app::lib_ratelimit::rate_limit;
    Router::new().route("/", get(list).merge(post(create).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/by-source", get(by_source).merge(put(stage).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/by-source/pending", delete(discard_source).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit)))
        .route("/{id}", get(get_one).merge(put(update).delete(remove).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/{id}/pending", put(edit_pending).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit)).delete(discard))
        .route("/{id}/folder", put(set_folder).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit)))
        .route("/{id}/drafts", get(list_drafts).merge(post(create_draft).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit))))
        .route("/{id}/tags", put(set_tags).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit)))
        .route("/{id}/related/{other}", put(add_related).delete(remove_related).route_layer(middleware::from_fn_with_state(limit.clone(), rate_limit)))
        .route("/{id}/pending/apply", post(apply).route_layer(middleware::from_fn_with_state(limit, rate_limit)))
        .route("/{id}/revisions", get(revisions)).route("/{id}/revisions/{rev}", get(get_revision))
        .route("/{id}/revisions/{rev}/restore", post(restore))
}
async fn list(State(s): State<AppState>, c: SpaceExecution, RawQuery(query): RawQuery) -> Result<Json<Vec<Value>>, ApiError> {
    let pairs: Vec<(String,String)> = url::form_urlencoded::parse(query.as_deref().unwrap_or_default().as_bytes()).map(|(k,v)| (k.into_owned(),v.into_owned())).collect();
    let find = |key: &str| pairs.iter().find(|(k,_)| k.eq_ignore_ascii_case(key)).map(|(_,v)| v.as_str());
    let wanted: Vec<_> = pairs.iter().filter(|(k,v)| k.eq_ignore_ascii_case("tag") && !v.trim().is_empty()).map(|(_,v)| v.trim().to_lowercase()).collect();
    let folders = s.notes.notes.folders(c.space.space_id).await?; let paths = folders::paths(&folders);
    let unfiled = find("unfiled").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let parent = find("folderId").map(|v| v.parse::<i32>().map_err(|_| HttpError::new(StatusCode::BAD_REQUEST, "資料夾編號格式錯誤"))).transpose()?;
    let recursive = !find("subfolders").is_some_and(|v| v.eq_ignore_ascii_case("false"));
    let selected = if let Some(id) = parent.filter(|_| !unfiled && recursive) {
        if !folders.iter().any(|f| f.id == id) { return Err(HttpError::new(StatusCode::NOT_FOUND, "查無此資料夾").into()); }
        Some(folders::subtree(&folders, id))
    } else { parent.map(|id| std::collections::HashSet::from([id])) };
    let mut result = Vec::new();
    for n in s.notes.list(&c.space).await? {
        if !can_see_pending(&c) && n.revision == 0 { continue; }
        if if unfiled { n.folder_id.is_some() } else { selected.as_ref().is_some_and(|set| !n.folder_id.is_some_and(|id| set.contains(&id))) } { continue; }
        let tags = s.notes.notes.note_tags(n.space_id, n.id).await?;
        if !wanted.iter().all(|w| tags.iter().any(|t| t.to_lowercase() == *w)) { continue; }
        let mut item = summary(&n, &paths); item["tags"] = json!(tags); result.push(hide_pending(&c, item));
    }
    Ok(Json(result))
}
async fn get_one(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>) -> Result<Json<Value>, ApiError> { Ok(Json(hide_pending(&c, full(&s, &visible(&c, s.notes.get(&c.space, id).await?)?).await?))) }
async fn by_source(State(s): State<AppState>, c: SpaceExecution, Query(q): Query<HashMap<String,String>>) -> Result<Json<Value>, ApiError> { Ok(Json(hide_pending(&c, full(&s, &visible(&c, s.notes.by_source(&c.space, &param(&q, "key").unwrap_or_default()).await?)?).await?))) }
async fn create(State(s): State<AppState>, c: SpaceExecution, ApiJson(p): ApiJson<Create>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (mut n, created) = s.notes.create(&c.space, &p.title, &p.content, p.source_key.as_deref()).await?;
    if created { if let Some(tags) = &p.tags { s.notes.notes.set_tags(c.space.space_id, n.id, tags, &s.notes.timestamp()).await?; } let folder = if p.folder_id.is_some() { p.folder_id } else { s.notes.ensure_path(&c.space, p.folder_path.as_deref()).await? }; if folder.is_some() { s.notes.notes.set_folder(c.space.space_id, n.id, folder).await?; n.folder_id = folder; } }
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK }, Json(full(&s, &n).await?)))
}
async fn stage(State(s): State<AppState>, c: SpaceExecution, ApiJson(p): ApiJson<Stage>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (mut n, created, _) = s.notes.stage(&c.space, &p.source_key, &p.title, &p.content, c.token.as_ref().map_or("web", |t|t.name.as_str()), p.base_revision).await?;
    if created { if let Some(tags) = &p.tags { s.notes.notes.set_tags(c.space.space_id, n.id, tags, &s.notes.timestamp()).await?; } let folder = s.notes.ensure_path(&c.space, p.folder_path.as_deref()).await?; if folder.is_some() { s.notes.notes.set_folder(c.space.space_id, n.id, folder).await?; n.folder_id = folder; } }
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK }, Json(full(&s, &n).await?)))
}
async fn update(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<Update>) -> Result<Json<Value>, ApiError> {
    validate_content(&p.title, &p.content)?; version_valid(&p.version)?;
    let change = Change::Update { title:p.title, content:p.content, version:p.version, new_version:s.notes.version()?, now:s.notes.timestamp() };
    Ok(Json(full(&s, &s.notes.change(&c.space, id, change).await?).await?))
}
async fn edit_pending(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<EditPending>) -> Result<Json<Value>, ApiError> {
    validate_content(&p.title, &p.content)?;
    let change = Change::EditPending { title:p.title, content:p.content, sequence:p.sequence, now:s.notes.timestamp() };
    Ok(Json(full(&s, &s.notes.change(&c.space, id, change).await?).await?))
}
async fn apply(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<Version>) -> Result<Json<Value>, ApiError> {
    version_valid(&p.version)?;
    let change = Change::Apply { version:p.version, new_version:s.notes.version()?, now:s.notes.timestamp() };
    Ok(Json(full(&s, &s.notes.change(&c.space, id, change).await?).await?))
}
async fn discard_view(s: &AppState, note: &Note) -> Result<Value, ApiError> {
    if note.revision == 0 && note.pending.is_none() {
        let mut value = summary(note, &HashMap::new()); value["content"] = json!(note.content); value["pending"] = Value::Null;
        value["related"] = json!([]); value["references"] = json!([]); value["backlinks"] = json!([]); return Ok(value);
    }
    full(s, note).await
}
async fn discard(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>) -> Result<Json<Value>, ApiError> {
    let note = s.notes.change(&c.space, id, Change::Discard { automatic:false }).await?; Ok(Json(discard_view(&s, &note).await?))
}
async fn discard_source(State(s): State<AppState>, c: SpaceExecution, Query(q): Query<HashMap<String,String>>) -> Result<Json<Value>, ApiError> {
    let note = s.notes.by_source(&c.space, &param(&q, "key").unwrap_or_default()).await?;
    let note = s.notes.change(&c.space, note.id, Change::Discard { automatic:true }).await?; Ok(Json(discard_view(&s, &note).await?))
}
async fn create_draft(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<DraftInput>) -> Result<Json<crate::notes::draft::Draft>, ApiError> {
    let (draft, created) = s.notes.create_draft(&c.space, id, &p.question, &p.answer, p.qa_item_type_id, c.token.as_ref().map_or("web", |t|t.name.as_str())).await?;
    if created { s.webhooks.publish(c.space.user_id, c.space.space_id, "draft.created", json!({"draftID":draft.id,"status":draft.status,"source":draft.source,"sourceRef":draft.source_ref,"questionID":draft.accepted_question_id})).await; }
    Ok(Json(draft))
}
async fn list_drafts(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, Query(q): Query<HashMap<String,String>>) -> Result<Json<Vec<crate::notes::draft::Draft>>, ApiError> {
    Ok(Json(s.notes.list_drafts(&c.space, id, &param(&q, "status").unwrap_or_else(|| "Pending".into())).await?))
}
async fn set_tags(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<TagsInput>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.set_tags(c.space.space_id, id, &p.tags, &s.notes.timestamp()).await?;
    Ok(Json(full(&s, &s.notes.get(&c.space, id).await?).await?))
}
async fn add_related(State(s): State<AppState>, c: SpaceExecution, Path((id, other)): Path<(i32,i32)>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.set_related(c.space.space_id, id, other, true, &s.notes.timestamp()).await?;
    Ok(Json(full(&s, &s.notes.get(&c.space, id).await?).await?))
}
async fn remove_related(State(s): State<AppState>, c: SpaceExecution, Path((id, other)): Path<(i32,i32)>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.set_related(c.space.space_id, id, other, false, &s.notes.timestamp()).await?;
    Ok(Json(full(&s, &s.notes.get(&c.space, id).await?).await?))
}
async fn set_folder(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, ApiJson(p): ApiJson<FolderInput>) -> Result<Json<Value>, ApiError> {
    require(&c.space, KNOWLEDGE_WRITE)?; s.notes.notes.set_folder(c.space.space_id, id, p.folder_id).await?;
    Ok(Json(full(&s, &s.notes.get(&c.space, id).await?).await?))
}
async fn remove(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>, Query(q): Query<HashMap<String,String>>) -> Result<StatusCode, ApiError> {
    s.notes.change(&c.space, id, Change::Delete { version:param(&q, "version") }).await?; Ok(StatusCode::NO_CONTENT)
}
async fn revisions(State(s): State<AppState>, c: SpaceExecution, Path(id): Path<i32>) -> Result<Json<Vec<Value>>, ApiError> {
    let n = visible(&c, s.notes.get(&c.space, id).await?)?;
    Ok(Json(s.notes.revisions(&c.space, id).await?.iter().map(|r| revision(&n, r, false)).collect()))
}
async fn get_revision(State(s): State<AppState>, c: SpaceExecution, Path((id, rev)): Path<(i32,i32)>) -> Result<Json<Value>, ApiError> {
    let n = visible(&c, s.notes.get(&c.space, id).await?)?;
    let rows = s.notes.revisions(&c.space, id).await?;
    Ok(Json(revision(&n, rows.iter().find(|r| r.revision == rev).ok_or_else(no_revision)?, true)))
}
async fn restore(State(s): State<AppState>, c: SpaceExecution, Path((id, rev)): Path<(i32,i32)>, ApiJson(p): ApiJson<Version>) -> Result<Json<Value>, ApiError> {
    version_valid(&p.version)?;
    let change = Change::Restore { revision:rev, version:p.version, new_version:s.notes.version()?, now:s.notes.timestamp() };
    Ok(Json(full(&s, &s.notes.change(&c.space, id, change).await?).await?))
}
