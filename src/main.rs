use std::sync::Arc;

use lib_app::{
    lib_config::{self, Configuration},
    lib_repo::{Db, DbOptions},
};
use rag::db::{qa::MySqlQaTypeRepository, space::MySqlSpaceRepository, user::MySqlUserRepository};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = |k: &str| std::env::var(k).ok();
    let environment = lib_config::environment_name(env);
    let config = Configuration::load(".", &environment, std::env::vars())?;

    let connection_string = config.connection_string("DefaultConnection").ok_or("未設定 ConnectionStrings:DefaultConnection")?;
    let db = Db::connect(&DbOptions::from_connection_string(connection_string)?).await?;

    let app = rag::build_app(&config, &environment, std::path::Path::new("."), Arc::new(MySqlUserRepository::new(db.clone())), Arc::new(MySqlSpaceRepository::new(db.clone())), Arc::new(MySqlQaTypeRepository::new(db.clone())), Arc::new(rag::db::question::MySqlQuestionRepository::new(db.clone())), Arc::new(rag::db::chat::MySqlChatRepository::new(db.clone())), Arc::new(rag::db::note::MySqlNoteRepository::new(db.clone())), Arc::new(rag::webhook::repository::MySqlRepository::new(db.clone())), Arc::new(rag::api_token::repository::MySqlRepository::new(db)))?;
    let bind = config.get("Urls").map(str::to_owned).or_else(|| env("BIND")).unwrap_or_else(|| "0.0.0.0:8006".into());
    app.serve(&bind).await?;
    Ok(())
}
