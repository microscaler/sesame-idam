//! `GET /tenant/oauth/{provider}` (story 10.22): the tenant's own sign-in app for a social provider, never the secret.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_idam_identity_login_service_gen::handlers::tenant_oauth_get::Request;

use crate::services::oauth::config::SupportedProvider;
use crate::services::tenant_admin::tenant_admin_principal;
use crate::services::tenant_oauth_service::TenantOAuthService;

#[handler(TenantOauthGetController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let admin = match tenant_admin_principal(&req.jwt_claims) {
        Ok(admin) => admin,
        Err(response) => return response,
    };
    let Some(provider) = SupportedProvider::parse(req.data.provider.trim()) else {
        return error(400, "unsupported_provider");
    };
    match TenantOAuthService::tenant_view(
        &admin.tenant,
        provider.as_str(),
        sesame_idam_database::db(),
    ) {
        Ok(Some(view)) => {
            serde_json::to_value(view).map_or_else(|_| error(500, "internal_error"), HttpJson::ok)
        }
        Ok(None) => error(404, "oauth_config_not_found"),
        Err(e) => {
            tracing::error!(error = %e, "tenant_oauth_get: lookup failed");
            error(500, "internal_error")
        }
    }
}

pub(crate) fn error(status: u16, code: &str) -> HttpJson<serde_json::Value> {
    HttpJson::new(
        status,
        serde_json::json!({ "error": code, "error_description": code }),
    )
}
