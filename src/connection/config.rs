use crate::error::Error;
use crate::helpers::get_or_create_config_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MySqlServer {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub database: Option<String>,
    pub description: Option<String>,
    pub use_ssl: Option<bool>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl MySqlServer {
    pub fn connection_string(&self) -> String {
        let user = self.username.as_deref().unwrap_or("root");
        let password = self.password.as_deref().unwrap_or("");
        let database = self.database.as_deref().unwrap_or("");

        if password.is_empty() {
            format!("mysql://{}@{}:{}/{}", user, self.host, self.port, database)
        } else {
            format!(
                "mysql://{}:{}@{}:{}/{}",
                user, password, self.host, self.port, database
            )
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ServersConfig {
    servers: Vec<MySqlServer>,
}

fn get_servers_config_path() -> Result<PathBuf> {
    let config_dir = get_or_create_config_dir()?;
    Ok(config_dir.join("servers.toml"))
}

pub fn get_servers() -> Result<Vec<MySqlServer>> {
    let path = get_servers_config_path()?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let content = std::fs::read_to_string(&path)?;
    let config: ServersConfig = toml::from_str(&content)?;
    Ok(config.servers)
}

pub fn save_servers(servers: &[MySqlServer]) -> Result<()> {
    let path = get_servers_config_path()?;
    let config = ServersConfig {
        servers: servers.to_vec(),
    };
    let content = toml::to_string_pretty(&config)?;
    std::fs::write(path, content)?;
    Ok(())
}
