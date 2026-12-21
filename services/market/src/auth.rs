use axum::http::header::AUTHORIZATION;
use axum::http::HeaderMap;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{error::ApiError, model::Publisher, store::Market};

pub fn token_hash(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex::encode(digest)
}

/// 生成发布者令牌。128 + 128 位随机数，带可识别前缀；只在创建发布者时
/// 返回一次，服务端只保存哈希。
pub fn generate_publisher_token() -> String {
    format!(
        "gm_pub_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    )
}

pub fn token_prefix(token: &str) -> String {
    token.chars().take(12).collect()
}

/// 比较两个 SHA-256 哈希，避免按字节短路比较。这里比较的是哈希而不是令牌
/// 明文，长度固定的比较本身不泄露有用信息，但仍然按恒定时间写。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in a.iter().zip(b.iter()) {
        diff |= left ^ right;
    }
    diff == 0
}

pub fn bearer_token(headers: &HeaderMap) -> Result<String, ApiError> {
    let raw = headers
        .get(AUTHORIZATION)
        .ok_or_else(ApiError::unauthorized)?
        .to_str()
        .map_err(|_| ApiError::unauthorized())?
        .trim();
    let (scheme, token) = raw.split_once(' ').ok_or_else(ApiError::unauthorized)?;
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() || token.len() > 512 {
        return Err(ApiError::unauthorized());
    }
    Ok(token.trim().to_string())
}

/// 已通过认证的调用者。管理员令牌可以访问所有管理接口；发布者只能看到
/// 自己的投稿。
pub enum Caller {
    Admin,
    Publisher(Publisher),
}

pub fn authenticate(
    market: &Market,
    admin_token_hash: &str,
    headers: &HeaderMap,
) -> Result<Caller, ApiError> {
    let token = bearer_token(headers)?;
    let hash = token_hash(&token);
    if constant_time_eq(&hash, admin_token_hash) {
        return Ok(Caller::Admin);
    }
    let publisher = market
        .snapshot()
        .publisher_by_token_hash(&hash)
        .cloned()
        .ok_or_else(ApiError::unauthorized)?;
    if publisher.disabled {
        return Err(ApiError::forbidden("该发布者已停用"));
    }
    Ok(Caller::Publisher(publisher))
}

pub fn require_admin(
    admin_token_hash: &str,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let token = bearer_token(headers)?;
    let hash = token_hash(&token);
    if constant_time_eq(&hash, admin_token_hash) {
        Ok(())
    } else {
        Err(ApiError::unauthorized())
    }
}
