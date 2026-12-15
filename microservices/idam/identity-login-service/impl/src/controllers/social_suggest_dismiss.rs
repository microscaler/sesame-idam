//! `POST /auth/social/suggest/dismiss` (`social_link.rs`): "Not now" holds the offer back for 30 days.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_idam_identity_login_service_gen::handlers::social_suggest_dismiss::Request;

use crate::auth_context::authenticated_principal;
use crate::services::social_link::dismiss;

#[handler(SocialSuggestDismissController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let _ = &req.data;
    let (user_id, tenant_id) = match authenticated_principal(&req.jwt_claims, None) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = dismiss(&tenant_id, &user_id) {
        tracing::warn!(error = %e, "social_suggest_dismiss: not stored");
    }
    HttpJson::ok(serde_json::json!({ "dismissed": true }))
}
