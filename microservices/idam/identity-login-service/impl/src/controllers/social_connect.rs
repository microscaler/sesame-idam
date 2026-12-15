//! `POST /auth/social/{provider}/connect` (`social_link.rs`): a recently signed-in account starts the provider round
//! trip to connect that provider to itself. The account rides in the OAuth state; the callback links only when the
//! provider's verified address is the account's.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_common::authn::Authn;
use sesame_idam_identity_login_service_gen::handlers::social_connect::Request;

use crate::auth_context::authenticated_principal;
use crate::controllers::mfa_manage::FRESH_SECS;
use crate::controllers::tenant_oauth_get::error;
use crate::services::client_registry::ClientRegistry;
use crate::services::oauth::{
    build_authorize_url, store_oauth_state, OAuthState, SupportedProvider,
};
use crate::services::tenant_oauth_service::TenantOAuthService;

#[handler(SocialConnectController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let (user_id, tenant_id) = match authenticated_principal(&req.jwt_claims, None) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let claims = req.jwt_claims.clone().unwrap_or_default();
    let fresh = Authn::from_claims(&claims)
        .is_some_and(|a| chrono::Utc::now().timestamp() - a.auth_time <= FRESH_SECS);
    if !fresh {
        return error(401, "login_required");
    }
    let Some(provider) = SupportedProvider::parse(req.data.provider.trim()) else {
        return error(400, "unsupported_provider");
    };
    let exec = sesame_idam_database::db();
    match ClientRegistry::resolve_pre_auth(req.data.client_id.trim(), None, exec) {
        Ok(binding) if binding.tenant_id == tenant_id => {}
        _ => return error(401, "invalid_client"),
    }
    let resolved = match TenantOAuthService::resolve(&tenant_id, provider.as_str(), exec) {
        Ok(Some(r)) => r,
        Ok(None) => return error(503, "oauth_not_configured"),
        Err(e) => {
            tracing::error!(error = %e, "social_connect: oauth resolve failed");
            return error(503, "oauth_not_configured");
        }
    };
    let redirect_uri = req.data.redirect_uri.trim();
    if !resolved.redirect_uri_allowed(redirect_uri) {
        return error(400, "redirect_uri_not_allowed");
    }
    let state = match store_oauth_state(&OAuthState {
        tenant_id: tenant_id.clone(),
        client_id: Some(req.data.client_id.trim().to_string()),
        provider: provider.as_str().to_string(),
        redirect_uri: redirect_uri.to_string(),
        link_user_id: Some(user_id),
    }) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, "social_connect: state store failed");
            return error(503, "oauth_state_unavailable");
        }
    };
    let authorize_url = build_authorize_url(
        provider,
        &resolved.credentials(),
        redirect_uri,
        &state,
        None,
    );
    HttpJson::ok(serde_json::json!({ "authorize_url": authorize_url, "state": state }))
}
