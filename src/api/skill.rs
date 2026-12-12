//! 技能內容與設定端點。
use std::collections::HashMap;
use axum::{Router,Json,extract::{Query,State},routing::get};
use lib_app::lib_http::{ApiError,HttpError,StatusCode};
use crate::{skills::{Effective,Bundle},space::SpaceExecution,state::AppState};
pub fn routes()->Router<AppState>{Router::new().route("/effective",get(effective)).route("/bundle",get(bundle))}
async fn effective(State(s):State<AppState>,c:SpaceExecution)->Result<Json<Effective>,ApiError>{Ok(Json(s.skills.effective(&c.space.space_key)?))}
async fn bundle(State(s):State<AppState>,c:SpaceExecution,Query(query):Query<HashMap<String,String>>)->Result<Json<Bundle>,ApiError>{
    let budget=query.iter().find(|(k,_)|k.eq_ignore_ascii_case("tokenBudget")).map(|(_,v)|v.parse::<i32>()).transpose().map_err(|_|HttpError::new(StatusCode::BAD_REQUEST,"tokenBudget 格式錯誤"))?.unwrap_or(s.skill_default_budget);
    if budget<=0||budget>s.skill_max_budget{return Err(HttpError::new(StatusCode::BAD_REQUEST,format!("tokenBudget must be 1-{}",s.skill_max_budget)).into());}Ok(Json(s.skills.bundle(&c.space.space_key,budget)?))
}
