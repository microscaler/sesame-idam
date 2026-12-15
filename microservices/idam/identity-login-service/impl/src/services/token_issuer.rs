//! Access + refresh token issuance for login/register.
//!
//! Signs real Ed25519 (`EdDSA`, `typ=at+jwt`) access tokens with the shared
//! signing key (`SESAME_JWT_SIGNING_KEY_PKCS8_B64` / `SESAME_JWT_SIGNING_KID`
//! — the same key whose public half identity-session-service publishes in
//! JWKS), and seeds the refresh-token state in Redis so the session service's
//! `/auth/refresh` rotation can operate on tokens issued here.

use std::sync::LazyLock;

use sesame_common::authn::Authn;
use sesame_common::jwt::{AccessClaimsBuilder, Ed25519Signer, SesameAuthzClaimsBuilder};
use uuid::Uuid;

use crate::jwt::ttl::TtlConfig;
use crate::models::refresh_token::{RefreshToken, REFRESH_TOKEN_TTL};

/// Process-wide signer: the shared keyset, else the key pair from env; an ephemeral key only in development.
pub static SIGNER: LazyLock<Ed25519Signer> = LazyLock::new(|| {
    Ed25519Signer::from_configured()
        .expect("Failed to initialize JWT signer — invalid signing key material")
});

/// Issuer URL placed in the `iss` claim. Must be in the consumers'
/// allowed-issuer list (`JWT_ALLOWED_ISSUERS` / defaults) or tokens are
/// rejected everywhere.
fn issuer() -> String {
    sesame_common::deployment::issuer()
}

/// Audiences minted into issued tokens (Gate A6); shared with refresh, see
/// [`sesame_common::deployment::issue_audiences`].
fn issue_audiences() -> Vec<String> {
    sesame_common::deployment::issue_audiences()
}

/// Tokens issued for a successful login/register.
pub struct IssuedTokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Access token TTL in seconds.
    pub expires_in: i64,
    /// Refresh token TTL in seconds.
    pub refresh_expires_in: i64,
    /// Session id embedded in the claims.
    pub session_id: String,
    /// Token version (`ver` claim).
    pub token_version: u64,
    pub scope: String,
}

/// Errors from token issuance.
#[derive(Debug, thiserror::Error)]
pub enum IssueError {
    #[error("claims construction failed: {0}")]
    Claims(String),
    #[error("signing failed: {0}")]
    Signing(String),
}

/// Issue an access + refresh token pair for a user.
///
/// - `ver` comes from the Redis version store when available, else 1.
/// - The refresh token is a signed JWT carrying `jti`/`sid`/`family_id`; its session is stored under
///   `rfam:{family_id}` in Redis (`sesame_common::refresh_session`).
///
/// # Errors
///
/// Returns [`IssueError`] if claims fail validation or signing fails.
/// Redis unavailability degrades gracefully (logged): the access token is
/// still issued, but `/auth/refresh` will reject the refresh token until
/// Redis is back.
#[allow(clippy::too_many_arguments)]
#[microscaler_timing::timed(component = "sesame.tokens", op = "issue")]
pub fn issue_tokens(
    user_id: &str,
    tenant_id: &str,
    portal: &str,
    roles: Vec<String>,
    permissions: Vec<String>,
    role_for_ttl: &str,
    org_id: Option<&str>,
    authn: Option<&Authn>,
) -> Result<IssuedTokens, IssueError> {
    issue_tokens_for_client(
        user_id,
        tenant_id,
        portal,
        portal,
        roles,
        permissions,
        role_for_ttl,
        org_id,
        "openid profile email",
        authn,
    )
}

/// Issue an access and refresh pair bound to a registered OIDC client.
#[allow(clippy::too_many_arguments)]
#[microscaler_timing::timed(component = "sesame.tokens", op = "issue_for_client")]
pub fn issue_tokens_for_client(
    user_id: &str,
    tenant_id: &str,
    portal: &str,
    client_id: &str,
    roles: Vec<String>,
    permissions: Vec<String>,
    role_for_ttl: &str,
    org_id: Option<&str>,
    granted_scope: &str,
    authn: Option<&Authn>,
) -> Result<IssuedTokens, IssueError> {
    let ttl_config = TtlConfig::from_env();
    let now = chrono::Utc::now().timestamp();
    let access_ttl = i64::try_from(ttl_config.ttl_for_role(role_for_ttl).as_secs()).unwrap_or(300);
    let scope = granted_scope.to_string();

    let session_id = Uuid::new_v4().to_string();
    let access_jti = Uuid::new_v4().to_string();

    // Refresh session and token version (Story 5), stored together below; the version falls back to 1.
    let refresh_jti = Uuid::new_v4().to_string();
    // The session may live up to the role's refresh lifetime (`JWT_REFRESH_TTL_DAYS`, `JWT_ADMIN_REFRESH_TTL_DAYS`) and
    // ends sooner when it is not refreshed within the idle window; the token's own exp is the idle window.
    let policy = sesame_common::refresh_session::Policy::from_env();
    let absolute_expiry = now
        + i64::try_from(ttl_config.refresh_ttl_for_role(role_for_ttl).as_secs())
            .unwrap_or(i64::from(REFRESH_TOKEN_TTL));
    let refresh_exp = policy.token_exp(now, absolute_expiry);
    // Family id = session id: all rotations of this session share a family.
    let family_id = session_id.clone();

    let metadata = RefreshToken {
        jti: refresh_jti.clone(),
        sub: user_id.to_string(),
        sid: session_id.clone(),
        family_id: family_id.clone(),
        iat: now,
        exp: refresh_exp,
        client_id: client_id.to_string(),
        tenant_id: tenant_id.to_string(),
        scopes: scope.clone(),
    };
    // One Redis round trip before anything is signed: the refresh session and the subject's token version (initialised
    // and kept for the access token's lifetime; `ver` below). It used to be a new connection plus SET NX, GET and
    // EXPIRE, then the session on a pooled connection. Should signing fail after this, the stored session belongs to a
    // token that was never issued and simply expires.
    let token_version = match crate::redis::store_refresh_token(
        &metadata,
        org_id.unwrap_or(""),
        absolute_expiry,
    ) {
        Ok(version) => version,
        Err(e) => {
            tracing::warn!(
                error = %e,
                "failed to store refresh session / token version in Redis — ver=1, /auth/refresh will reject the refresh token"
            );
            match e.downcast_ref::<redis::RedisError>() {
                Some(re) => {
                    sesame_common::redis_pool::log_failure("issue_tokens: refresh session", re);
                }
                None => eprintln!("[redis] issue_tokens: refresh session: {e}"),
            }
            1
        }
    };
    // The roles held in the token's organisation (`org_roles`, never in the tenant-wide `roles`). Callers resolve the
    // organisation from an active membership; a membership that cannot be confirmed here leaves the roles out.
    let org_roles = org_id
        .and_then(|org| {
            sesame_idam_database::active_org_roles_str(
                sesame_idam_database::db(),
                user_id,
                org,
                tenant_id,
            )
        })
        .unwrap_or_default();
    let sx = SesameAuthzClaimsBuilder::new()
        .tenant(tenant_id)
        .portal(portal)
        .roles(roles)
        .org_roles(org_roles)
        .permissions(permissions)
        .build()
        .map_err(|e| IssueError::Claims(e.to_string()))?;

    let claims = AccessClaimsBuilder::new()
        .iss(issuer())
        .sub(user_id)
        .aud(issue_audiences())
        .client_id(client_id)
        .scope(scope.clone())
        .exp(now + access_ttl)
        .nbf(now)
        .iat(now)
        .jti(access_jti)
        .ver(token_version)
        .sid(session_id.clone())
        .tenant_id(tenant_id)
        .user_id(user_id)
        .user_type("customer")
        .org_id_opt(org_id.map(str::to_string))
        .sx(sx)
        .authn(authn.cloned())
        .build()
        .map_err(|e| IssueError::Claims(e.to_string()))?;

    let access_token = SIGNER
        .sign_access_claims(&claims)
        .map_err(|e| IssueError::Signing(e.to_string()))?;

    // ── Refresh token ────────────────────────────────────────────────────
    let mut refresh_payload = serde_json::json!({
        "jti": refresh_jti,
        "sub": user_id,
        "sid": session_id,
        "family_id": family_id,
        "iat": now,
        "exp": refresh_exp,
        "typ": "refresh",
    });
    // Every rotation copies these into its successor (identity-session-service token_issuer), so a refreshed access
    // token reports the original ceremony and its auth_time (ADR-008 §3).
    if let Some(authn) = authn {
        authn.write_into(&mut refresh_payload);
    }
    let refresh_token = SIGNER
        .sign_payload(&refresh_payload.to_string())
        .map_err(|e| IssueError::Signing(e.to_string()))?;

    Ok(IssuedTokens {
        access_token,
        refresh_token,
        expires_in: access_ttl,
        refresh_expires_in: refresh_exp - now,
        session_id,
        token_version,
        scope,
    })
}

/// Issue an `OpenID` Connect ID token for an authorization-code login: RS256 with the deployment's ID-token key
/// (ADR-015; Cloud KMS HSM in deployments), or `EdDSA` with the access-token signer when no ID-token key is
/// configured (development).
#[microscaler_timing::timed(component = "sesame.tokens", op = "issue_id_token")]
pub fn issue_id_token(
    user_id: &str,
    client_id: &str,
    nonce: &str,
    auth_time: i64,
    authn: Option<&Authn>,
) -> Result<String, IssueError> {
    let now = chrono::Utc::now().timestamp();
    let ttl = i64::try_from(TtlConfig::from_env().normal_secs).unwrap_or(300);
    let mut payload = serde_json::json!({
        "iss": issuer(),
        "sub": user_id,
        "aud": client_id,
        "azp": client_id,
        "exp": now + ttl,
        "iat": now,
        "auth_time": auth_time,
        "nonce": nonce,
    });
    // OIDC Core §2: amr and acr describe the authentication auth_time refers to.
    if let Some(authn) = authn {
        authn.write_into(&mut payload);
    }
    match sesame_common::jwt::ID_TOKEN_KEYS
        .get()
        .map_err(|error| IssueError::Signing(error.to_string()))?
    {
        Some(keys) => keys
            .sign_jwt(&payload)
            .map_err(|error| IssueError::Signing(error.to_string())),
        None => SIGNER
            .sign_payload(&payload.to_string())
            .map_err(|error| IssueError::Signing(error.to_string())),
    }
}
