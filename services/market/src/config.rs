use std::net::SocketAddr;
use std::path::PathBuf;

use crate::auth::token_hash;

#[derive(Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    /// 管理员令牌的 SHA-256，启动后明文不留在进程里。
    pub admin_token_hash: String,
}

impl Config {
    pub fn new(
        bind: SocketAddr,
        data_dir: PathBuf,
        admin_token: &str,
    ) -> Result<Self, String> {
        if admin_token.chars().count() < 16 {
            return Err("GM_MARKET_ADMIN_TOKEN 至少需要 16 个字符".to_string());
        }
        Ok(Self {
            bind,
            data_dir,
            admin_token_hash: token_hash(admin_token),
        })
    }

    pub fn from_env() -> Result<Self, String> {
        let bind = std::env::var("GM_MARKET_BIND")
            .unwrap_or_else(|_| "127.0.0.1:18092".to_string())
            .parse::<SocketAddr>()
            .map_err(|error| format!("GM_MARKET_BIND 无效: {error}"))?;
        let data_dir = std::env::var("GM_MARKET_DATA_DIR")
            .unwrap_or_else(|_| "/var/lib/gm-market".to_string())
            .into();
        let admin_token = std::env::var("GM_MARKET_ADMIN_TOKEN")
            .map_err(|_| "缺少 GM_MARKET_ADMIN_TOKEN".to_string())?;
        Self::new(bind, data_dir, admin_token.trim())
    }
}
