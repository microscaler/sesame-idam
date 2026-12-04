//! `POST /tenant/oauth/{provider}` (story 10.22, ADR-011): a tenant administrator sets the tenant's own Google or
//! Microsoft app. The secret is sealed under the tenant-credential KEK and never returned.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_common::audit::{AuditEventType, AuditLogEntry};
use sesame_idam_identity_login_service_gen::handlers::tenant_oauth_set::Request;

use crate::audit::EMITTER;
use crate::controllers::tenant_oauth_get::error;
use crate::services::oauth::config::SupportedProvider;
use crate::services::tenant_admin::tenant_admin_principal;
use crate::services::tenant_oauth_service::{TenantOAuthChange, TenantOAuthService};

#[handler(TenantOauthSetController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let admin = match tenant_admin_principal(&req.jwt_claims) {
        Ok(admin) => admin,
        Err(response) => return response,
    };
    let Some(provider) = SupportedProvider::parse(req.data.provider.trim()) else {
        return error(400, "unsupported_provider");
    };
    let change = TenantOAuthChange {
        client_id: req.data.client_id.clone(),
        client_secret: req.data.client_secret.clone(),
        redirect_uris: req.data.redirect_uris.clone(),
        enabled: req.data.enabled,
    };
    let secret_changed = change
        .client_secret
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    let actor = admin.user_id.to_string();
    match TenantOAuthService::tenant_upsert(
        &admin.tenant,
        provider.as_str(),
        &change,
        &actor,
        sesame_idam_database::db(),
    ) {
        Ok(view) => {
            audit(
                &admin.tenant,
                &actor,
                provider.as_str(),
                secret_changed,
                view.enabled,
            );
            serde_json::to_value(view).map_or_else(|_| error(500, "internal_error"), HttpJson::ok)
        }
        Err(lifeguard::LifeError::Other(code))
            if matches!(
                code.as_str(),
                "invalid_client_id"
                    | "invalid_client_secret"
                    | "client_secret_required"
                    | "invalid_redirect_uri"
            ) =>
        {
            error(400, &code)
        }
        Err(lifeguard::LifeError::Other(code)) if code == "custody_unavailable" => {
            tracing::error!("tenant_oauth_set: no tenant-credential KEK (SMS_CREDENTIAL_KEK); cannot seal the secret");
            error(503, "custody_unavailable")
        }
        Err(e) => {
            tracing::error!(error = %e, "tenant_oauth_set: write failed");
            error(500, "internal_error")
        }
    }
}

fn audit(tenant: &str, actor: &str, provider: &str, secret_changed: bool, enabled: bool) {
    let decision = format!(
        "tenant_oauth:{provider}:{}{}",
        if secret_changed {
            "secret_set"
        } else {
            "metadata"
        },
        if enabled { ":enabled" } else { ":disabled" }
    );
    match AuditLogEntry::new(
        AuditEventType::TenantConfigChanged,
        "identity-login-service",
    )
    .tenant_id(tenant.to_string())
    .user_id(actor.to_string())
    .decision_source(decision)
    .result("allowed")
    .build()
    {
        Ok(entry) => EMITTER.emit(entry),
        Err(e) => tracing::warn!(error = %e, "tenant_oauth_set: audit entry build failed"),
    }
}
