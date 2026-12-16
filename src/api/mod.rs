//! HTTP 端點。路徑為 `/api/v1/<Controller>/<Action>`。

pub mod auth;
pub mod api_token;
pub mod chat;
pub mod capability;
pub mod auth_registration;
pub mod qa_type;
pub mod knowledge;
pub mod inbox;
pub mod note;
pub mod note_folder;
pub mod note_tag;
pub mod question;
pub mod space;
pub mod skill;
pub mod webhook;
pub mod user;

use axum::Router;

use crate::state::AppState;

pub fn routes(space_create_limit: lib_app::lib_ratelimit::RateLimitPolicy, note_write_limit: lib_app::lib_ratelimit::RateLimitPolicy) -> Router<AppState> {
    Router::new().nest("/api/v1/Auth", auth::routes().merge(auth_registration::routes())).nest("/api/v1/Space", space::routes(space_create_limit))
        .nest("/api/v1/Skill", skill::routes())
        .nest("/api/v1/Capability", capability::routes())
        .nest("/api/v1/QaType", qa_type::type_routes())
        .nest("/api/v1/QaTypeItem", qa_type::item_routes())
        .nest("/api/v1/Question", question::routes())
        .nest("/api/v1/Knowledge", knowledge::routes())
        .nest("/api/v1/Chat", chat::routes())
        .nest("/api/v1/ApiToken", api_token::routes())
        .nest("/api/v1/Webhook", webhook::routes())
        .nest("/api/v1/User", user::routes())
        .nest("/api/v1/Inbox", inbox::routes(note_write_limit.clone()))
        .nest("/api/v1/Note", note::routes(note_write_limit.clone()))
        .nest("/api/v1/NoteFolder", note_folder::routes(note_write_limit.clone()))
        .nest("/api/v1/NoteTag", note_tag::routes(note_write_limit))
}
