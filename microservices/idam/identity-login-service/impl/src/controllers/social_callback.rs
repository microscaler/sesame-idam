// BRRTRouter: user-owned

//! `POST /auth/social/{provider}/callback` — exchange OAuth code and issue Sesame tokens.

use base64::Engine;
use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use rand::Rng;
use sesame_idam_identity_login_service_gen::handlers::social_callback::{Request, Response};

use crate::audit::EMITTER;
use crate::models::user::UserModel;
use crate::services::oauth::{consume_oauth_state, exchange_code, SupportedProvider};
use crate::services::password;
use crate::services::social_credential_service::SocialCredentialService;
use crate::services::tenant_gate::tenant_http_error;
use crate::services::tenant_oauth_service::TenantOAuthService;
use crate::services::tenant_service::TenantService;
use crate::services::token_issuer;
use crate::services::user_service::{UserService, STATUS_ACTIVE};
use sesame_common::audit::{AuditEventType, AuditLogEntry};

const DEFAULT_PORTAL: &str = "frontend";

#[handler(SocialCallbackController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let tenant_hint = req.data.x_tenant_id.as_deref().unwrap_or("").trim();
    let provider_name = req.data.provider.trim();
    let code = req.data.code.trim();
    let state = req.data.state.trim();

    let Some(provider) = SupportedProvider::parse(provider_name) else {
        return oauth_error(400, "unsupported_provider");
    };

    let stored = match consume_oauth_state(state) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "social_callback: invalid state");
            return oauth_error(400, "invalid_state");
        }
    };

    // Tenant is bound by OAuth state from social_login start. Optional legacy
    // X-Tenant-ID must match when present (public edges may strip it).
    if !tenant_hint.is_empty() && tenant_hint != stored.tenant_id {
        return oauth_error(400, "tenant_state_mismatch");
    }
    let tenant_id = stored.tenant_id.as_str();
    if stored.provider != provider.as_str() {
        return oauth_error(400, "provider_state_mismatch");
    }

    let redirect_uri = req
        .data
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(stored.redirect_uri.as_str());

    if redirect_uri != stored.redirect_uri {
        return oauth_error(400, "redirect_uri_mismatch");
    }

    let exec = sesame_idam_database::db();
    if let Err(e) = TenantService::require_active(tenant_id, exec) {
        return tenant_http_error(&e);
    }

    let resolved = match TenantOAuthService::resolve(tenant_id, provider.as_str(), exec) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "social_callback: oauth resolve failed");
            return oauth_error(500, "internal_error");
        }
    };

    let Some(resolved) = resolved else {
        return oauth_error(503, "oauth_not_configured");
    };

    if !resolved.redirect_uri_allowed(redirect_uri) {
        return oauth_error(400, "redirect_uri_not_allowed");
    }

    let creds = resolved.credentials();

    let profile = match exchange_code(provider, &creds, code, redirect_uri) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = %e, provider = provider.as_str(), "social_callback: code exchange failed");
            return oauth_error(400, "provider_exchange_failed");
        }
    };

    if !profile.email_verified {
        return oauth_error(400, "email_not_verified");
    }

    let provider_user_id = profile.provider_user_id.clone();
    let profile_email = profile.email.clone();
    let provider_str = provider.as_str().to_string();

    // social_link.rs: a signed-in account started this round trip to connect the provider to itself.
    let user = if let Some(link_user_id) = stored.link_user_id {
        match sesame_idam_database::with_pre_auth_tenant(tenant_id, |exec| {
            connect_to_account(
                exec,
                tenant_id,
                link_user_id,
                &provider_str,
                &provider_user_id,
                &profile_email,
            )
        }) {
            Ok(Ok(user)) => {
                crate::services::mfa::notify::announce(
                    tenant_id,
                    &user.id,
                    &user.email,
                    crate::services::mfa::notify::Event::SocialConnected,
                    &crate::controllers::social_link::label(&provider_str),
                );
                user
            }
            Ok(Err(code)) => return oauth_error(409, code),
            Err(e) => {
                tracing::error!(error = %e, "social_callback: connect failed");
                return oauth_error(500, "internal_error");
            }
        }
    } else {
        match sesame_idam_database::with_pre_auth_tenant(tenant_id, |exec| {
            resolve_oauth_user(
                exec,
                tenant_id,
                &provider_str,
                &provider_user_id,
                &profile_email,
            )
        }) {
            Ok(Ok(user)) => user,
            // The address belongs to an existing account: hand the browser a ticket that account can redeem once it
            // has signed in another way (POST /auth/social/link), instead of a dead end.
            Ok(Err("account_exists_link_required")) => {
                return link_required(tenant_id, &provider_str, &provider_user_id, &profile_email);
            }
            Ok(Err(code)) => return oauth_error(oauth_user_error_status(code), code),
            Err(e) => {
                tracing::error!(error = %e, "social_callback: user resolution failed");
                return oauth_error(500, "internal_error");
            }
        }
    };

    if user.status != STATUS_ACTIVE {
        return oauth_error(403, "account_not_active");
    }

    let user_id_str = user.id.to_string();

    // The MFA gate (ADR-008): a social sign-in is a first factor like any other. An account with a second factor (or
    // whose organisation requires one) gets 202 and the next step instead of tokens.
    let ceremony = {
        use crate::services::mfa;
        let (held, required) = match mfa::load_state(tenant_id, user.id) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(error = %e, "social_callback: factor lookup failed");
                return oauth_error(500, "internal_error");
            }
        };
        let now = chrono::Utc::now().timestamp();
        match mfa::decide(
            &[sesame_common::authn::Method::Federated],
            now,
            held,
            required,
        ) {
            mfa::Next::Issue(ceremony) => ceremony,
            _ => {
                return mfa::after_first_factor(
                    &mfa::Subject {
                        tenant_id: tenant_id.to_string(),
                        user_id: user.id,
                        email: user.email.clone(),
                        portal: DEFAULT_PORTAL.to_string(),
                        organization_id: None,
                    },
                    sesame_common::authn::Method::Federated,
                );
            }
        }
    };
    let authz = crate::services::authz_client::fetch_effective_authz(
        &user_id_str,
        tenant_id,
        DEFAULT_PORTAL,
    )
    .unwrap_or_else(|_| crate::services::authz_client::EffectiveAuthz {
        roles: vec![],
        permissions: vec![],
    });

    let tokens = match token_issuer::issue_tokens(
        &user_id_str,
        tenant_id,
        DEFAULT_PORTAL,
        authz.roles,
        authz.permissions,
        "customer",
        None,
        Some(&ceremony),
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "social_callback: token issuance failed");
            return oauth_error(500, "internal_error");
        }
    };

    emit_social_login_audit(
        tenant_id,
        Some(user_id_str.as_str()),
        provider.as_str(),
        true,
    );

    let body = Response {
        access_token: tokens.access_token,
        token_type: "Bearer".to_string(),
        expires_in: i32::try_from(tokens.expires_in).unwrap_or(300),
        refresh_token: tokens.refresh_token,
        user_id: user_id_str,
        social_provider: provider.as_str().to_string(),
        social_provider_user_id: Some(profile.provider_user_id),
    };

    match serde_json::to_value(&body) {
        Ok(json) => HttpJson::ok(json),
        Err(e) => {
            tracing::error!(error = %e, "social_callback: response serialization failed");
            oauth_error(500, "internal_error")
        }
    }
}

fn oauth_error(status: u16, error: &str) -> HttpJson<serde_json::Value> {
    HttpJson::new(
        status,
        serde_json::json!({
            "error": error,
            "error_description": error,
        }),
    )
}

fn oauth_user_error_status(code: &str) -> u16 {
    match code {
        "account_exists_link_required" => 409,
        _ => 500,
    }
}

fn resolve_oauth_user<E: lifeguard::LifeExecutor>(
    exec: &E,
    tenant_id: &str,
    provider: &str,
    provider_user_id: &str,
    profile_email: &str,
) -> Result<Result<UserModel, &'static str>, lifeguard::LifeError> {
    if let Some(user) =
        SocialCredentialService::find_user_by_provider(tenant_id, provider, provider_user_id, exec)?
    {
        return Ok(Ok(user));
    }

    if UserService::find_by_tenant_and_email(tenant_id, profile_email, exec)?.is_some() {
        return Ok(Err("account_exists_link_required"));
    }

    let mut random_secret = [0u8; 32];
    rand::rng().fill_bytes(&mut random_secret);
    let secret = base64::engine::general_purpose::STANDARD.encode(random_secret);
    let placeholder_password =
        password::hash_password(&secret).map_err(lifeguard::LifeError::Other)?;

    let user_id =
        match UserService::create_oauth_user(tenant_id, profile_email, &placeholder_password, exec)
        {
            Ok(id) => id,
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("unique") || msg.contains("duplicate") {
                    return Ok(Err("account_exists_link_required"));
                }
                return Err(e);
            }
        };

    SocialCredentialService::link_provider(user_id, provider, provider_user_id, exec)?;

    match UserService::find_by_tenant_and_email(tenant_id, profile_email, exec)? {
        Some(user) => Ok(Ok(user)),
        None => Ok(Err("internal_error")),
    }
}

fn emit_social_login_audit(tenant_id: &str, user_id: Option<&str>, provider: &str, success: bool) {
    if tenant_id.is_empty() {
        return;
    }
    let result = if success { "allowed" } else { "denied" };
    match AuditLogEntry::new(AuditEventType::JwtIssued, "identity-login-service")
        .tenant_id(tenant_id.to_string())
        .user_id(user_id.unwrap_or("").to_string())
        .decision_source("social_oauth")
        .result(result)
        .build()
    {
        Ok(entry) => EMITTER.emit(entry),
        Err(e) => tracing::warn!(error = %e, provider, "social_callback: audit entry build failed"),
    }
}

/// Connect the provider account to the signed-in account that started the round trip: only when the provider's
/// verified address is the account's, and the provider account is not connected to someone else.
fn connect_to_account<E: lifeguard::LifeExecutor>(
    exec: &E,
    tenant_id: &str,
    user_id: uuid::Uuid,
    provider: &str,
    provider_user_id: &str,
    profile_email: &str,
) -> Result<Result<UserModel, &'static str>, lifeguard::LifeError> {
    let Some(user) = UserService::find_by_tenant_and_id(tenant_id, user_id, exec)? else {
        return Ok(Err("account_not_active"));
    };
    if !user.email.trim().eq_ignore_ascii_case(profile_email.trim()) {
        return Ok(Err("link_email_mismatch"));
    }
    if let Some(other) =
        SocialCredentialService::find_user_by_provider(tenant_id, provider, provider_user_id, exec)?
    {
        if other.id != user.id {
            return Ok(Err("provider_account_in_use"));
        }
    }
    SocialCredentialService::link_provider(user.id, provider, provider_user_id, exec)?;
    Ok(Ok(user))
}

/// 409 with a single-use ticket for the existing account with this address (`social_link.rs`).
fn link_required(
    tenant_id: &str,
    provider: &str,
    provider_user_id: &str,
    email: &str,
) -> HttpJson<serde_json::Value> {
    let existing = sesame_idam_database::with_pre_auth_tenant(tenant_id, |exec| {
        UserService::find_by_tenant_and_email(tenant_id, email, exec)
    });
    let ticket = match existing {
        Ok(Some(user)) => {
            crate::services::social_link::create_ticket(&crate::services::social_link::LinkTicket {
                tenant_id: tenant_id.to_string(),
                user_id: user.id,
                provider: provider.to_string(),
                provider_user_id: provider_user_id.to_string(),
            })
            .ok()
        }
        _ => None,
    };
    let mut body = serde_json::json!({
        "error": "account_exists_link_required",
        "error_description": "An account with this email already exists",
    });
    if let Some(t) = ticket {
        body["link_token"] = serde_json::Value::String(t);
    }
    HttpJson::new(409, body)
}
