//! `GET /auth/social/providers?client_id=` (story 17.19): the social providers the hosted sign-in page may offer for
//! a client's tenant: enabled, with a secret that can be read. Public, like the rest of the pre-authentication surface.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_idam_identity_login_service_gen::handlers::social_providers::Request;

use crate::controllers::tenant_oauth_get::error;
use crate::services::client_registry::{ClientRegistry, ClientRegistryError};
use crate::services::tenant_oauth_service::TenantOAuthService;
use crate::services::tenant_service::TenantService;

#[handler(SocialProvidersController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let exec = sesame_idam_database::db();
    let binding = match ClientRegistry::resolve_pre_auth(req.data.client_id.trim(), None, exec) {
        Ok(binding) => binding,
        Err(ClientRegistryError::Unknown | ClientRegistryError::NotActive) => {
            return error(401, "invalid_client")
        }
        Err(e) => {
            tracing::error!(error = ?e, "social_providers: client lookup failed");
            return error(500, "internal_error");
        }
    };
    if TenantService::require_active(&binding.tenant_id, exec).is_err() {
        return HttpJson::ok(serde_json::json!({ "providers": [] }));
    }
    match TenantOAuthService::offered_providers(&binding.tenant_id, exec) {
        Ok(providers) => HttpJson::ok(serde_json::json!({ "providers": providers })),
        Err(e) => {
            tracing::error!(error = %e, "social_providers: lookup failed");
            // a broken lookup offers nothing rather than failing the sign-in page
            HttpJson::ok(serde_json::json!({ "providers": [] }))
        }
    }
}
