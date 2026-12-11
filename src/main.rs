use lib_app::lib_config::{self, Configuration};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = |k: &str| std::env::var(k).ok();
    let environment = lib_config::environment_name(env);
    let config = Configuration::load(".", &environment, std::env::vars())?;
    let app = rag::build_app(&config, &environment)?;
    let bind = config.get("Urls").map(str::to_owned).or_else(|| env("BIND")).unwrap_or_else(|| "0.0.0.0:8006".into());
    app.serve(&bind).await?;
    Ok(())
}
