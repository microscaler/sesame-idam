//! `POST /auth/password/remove` (`social_link.rs`): an account with a connected provider stops using a password. Needs a
//! recent sign-in. The password hash is replaced by one of a random secret nobody holds, so the password stops working;
//! "Forgot your password?" still sets a new one. The account holder is emailed.

use base64::Engine;
use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use rand::Rng;
use sesame_common::authn::Authn;
use sesame_idam_identity_login_service_gen::handlers::password_remove::Request;

use crate::auth_context::authenticated_principal;
use crate::controllers::mfa_manage::FRESH_SECS;
use crate::controllers::social_link::label;
use crate::controllers::tenant_oauth_get::error;
use crate::services::mfa::notify::{announce, Event};
use crate::services::password;
use crate::services::social_credential_service::SocialCredentialService;
use crate::services::user_service::UserService;

#[handler(PasswordRemoveController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let _ = &req.data;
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
    let mut secret = [0u8; 32];
    rand::rng().fill_bytes(&mut secret);
    let unusable =
        match password::hash_password(&base64::engine::general_purpose::STANDARD.encode(secret)) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!(error = %e, "password_remove: hash failed");
                return error(500, "internal_error");
            }
        };
    let result = sesame_idam_database::with_pre_auth_tenant(&tenant_id, |exec| {
        let linked = SocialCredentialService::linked_providers(user_id, exec)?;
        let Some(provider) = linked.first().cloned() else {
            return Ok(Err("no_linked_provider"));
        };
        let user = UserService::find_by_tenant_and_id(&tenant_id, user_id, exec)?;
        UserService::update_password_hash(user_id, &unusable, exec)?;
        Ok(Ok((provider, user.map(|u| u.email).unwrap_or_default())))
    });
    match result {
        Ok(Ok((provider, email))) => {
            announce(
                &tenant_id,
                &user_id,
                &email,
                Event::PasswordRemoved,
                &label(&provider),
            );
            HttpJson::ok(serde_json::json!({ "removed": true }))
        }
        Ok(Err(code)) => error(400, code),
        Err(e) => {
            tracing::error!(error = %e, "password_remove: failed");
            error(500, "internal_error")
        }
    }
}
