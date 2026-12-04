//! `GET /auth/social/suggest` (social_link.rs): offer "Use Google next time" to a Gmail or Google Workspace account
//! that has not connected Google, in a tenant that offers it, unless dismissed in the last 30 days.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_idam_identity_login_service_gen::handlers::social_suggest::Request;

use crate::auth_context::authenticated_principal;
use crate::services::social_credential_service::SocialCredentialService;
use crate::services::social_link::{dismissed, google_mail};
use crate::services::tenant_oauth_service::TenantOAuthService;
use crate::services::user_service::UserService;

#[handler(SocialSuggestController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let none = || HttpJson::ok(serde_json::json!({ "provider": null, "reason": null }));
    let (user_id, tenant_id) = match authenticated_principal(&req.jwt_claims, None) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let exec = sesame_idam_database::db();
    let offers_google = TenantOAuthService::offered_providers(&tenant_id, exec)
        .map(|p| p.iter().any(|x| x == "google"))
        .unwrap_or(false);
    if !offers_google || dismissed(&tenant_id, &user_id) {
        return none();
    }
    let looked_up = sesame_idam_database::with_pre_auth_tenant(&tenant_id, |exec| {
        let user = UserService::find_by_tenant_and_id(&tenant_id, user_id, exec)?;
        let linked = SocialCredentialService::linked_providers(user_id, exec)?;
        Ok((user, linked))
    });
    let Ok((Some(user), linked)) = looked_up else {
        return none();
    };
    if linked.iter().any(|p| p == "google") {
        return none();
    }
    match google_mail(&user.email) {
        Some(reason) => HttpJson::ok(serde_json::json!({ "provider": "google", "reason": reason })),
        None => none(),
    }
}
