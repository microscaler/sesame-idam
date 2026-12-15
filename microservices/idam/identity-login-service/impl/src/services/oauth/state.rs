//! CSRF `state` storage for OAuth login initiation.

use anyhow::{Context, Result};
use redis::Commands;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const STATE_KEY_PREFIX: &str = "oauth_state:";
const STATE_TTL_SECS: u64 = 600;

/// Payload bound to a single OAuth `state` parameter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OAuthState {
    pub tenant_id: String,
    /// Registered public client that started the flow (Series A north–south).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    pub provider: String,
    pub redirect_uri: String,
    /// Set when a signed-in account started the round trip to connect this provider to itself (`social_link.rs`): the
    /// callback links the provider account to this user, and only when the provider's address is theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_user_id: Option<uuid::Uuid>,
}

/// A Redis connection from the process-wide pool (`sesame_common::redis_pool`): reused, not opened per call.
fn redis_conn() -> Result<sesame_common::redis_pool::PooledConnection<'static>> {
    Ok(sesame_common::redis_pool::pooled_connection()?)
}

/// Persist OAuth state and return the opaque `state` token for the authorize URL.
///
/// # Errors
///
/// Returns an error when Redis is unavailable.
pub fn store_oauth_state(payload: &OAuthState) -> Result<String> {
    let state = Uuid::new_v4().to_string();
    let key = format!("{STATE_KEY_PREFIX}{state}");
    let json = serde_json::to_string(payload).context("serialize oauth state")?;
    let mut conn = redis_conn()?;
    let _: () = conn
        .set_ex(&key, json, STATE_TTL_SECS)
        .context("redis set_ex oauth state")?;
    Ok(state)
}

/// Load and delete OAuth state (single use).
///
/// # Errors
///
/// Returns an error when Redis is unavailable or the state is missing/expired.
pub fn consume_oauth_state(state: &str) -> Result<OAuthState> {
    if state.trim().is_empty() {
        anyhow::bail!("missing state");
    }
    let key = format!("{STATE_KEY_PREFIX}{state}");
    let mut conn = redis_conn()?;
    let json: Option<String> = conn.get(&key).context("redis get oauth state")?;
    let Some(json) = json else {
        anyhow::bail!("invalid or expired state");
    };
    let _: () = conn.del(&key).context("redis del oauth state")?;
    let payload: OAuthState = serde_json::from_str(&json).context("deserialize oauth state")?;
    Ok(payload)
}
