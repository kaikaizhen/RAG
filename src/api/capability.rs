//! 目前空間可使用的能力。
use axum::{Router,Json,extract::State,routing::get};
use crate::{space::SpaceExecution,state::AppState,tools::Capability};
pub fn routes()->Router<AppState>{Router::new().route("/",get(list))}
async fn list(State(s):State<AppState>,c:SpaceExecution)->Json<Vec<Capability>>{Json(s.tools.resolve(&c.space))}
