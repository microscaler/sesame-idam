//! `POST /auth/social/link` (`social_link.rs`): the existing account, signed in another way, redeems the ticket a social
//! callback issued when it met that account's address, and the provider account is connected to it.

use brrtrouter::typed::{HttpJson, TypedHandlerRequest};
use brrtrouter_macros::handler;
use sesame_idam_identity_login_service_gen::handlers::social_link::Request;

use crate::auth_context::authenticated_principal;
use crate::controllers::tenant_oauth_get::error;
use crate::services::mfa::notify::{announce, Event};
use crate::services::social_credential_service::SocialCredentialService;
use crate::services::social_link::take_ticket;
use crate::services::user_service::UserService;

#[handler(SocialLinkController)]
pub fn handle(req: TypedHandlerRequest<Request>) -> HttpJson<serde_json::Value> {
    let (user_id, tenant_id) = match authenticated_principal(&req.jwt_claims, None) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Ok(ticket) = take_ticket(req.data.link_token.trim()) else {
        return error(400, "invalid_link_token");
    };
    // a ticket only works for the account whose address the provider proved
    if ticket.user_id != user_id || ticket.tenant_id != tenant_id {
        return error(400, "invalid_link_token");
    }
    let result = sesame_idam_database::with_pre_auth_tenant(&tenant_id, |exec| {
        if let Some(other) = SocialCredentialService::find_user_by_provider(
            &tenant_id,
            &ticket.provider,
            &ticket.provider_user_id,
            exec,
        )? {
            if other.id != user_id {
                return Ok(Err("provider_account_in_use"));
            }
        }
        SocialCredentialService::link_provider(
            user_id,
            &ticket.provider,
            &ticket.provider_user_id,
            exec,
        )?;
        Ok(Ok(UserService::find_by_tenant_and_id(
            &tenant_id, user_id, exec,
        )?))
    });
    match result {
        Ok(Ok(user)) => {
            let email = user.map(|u| u.email).unwrap_or_default();
            announce(
                &tenant_id,
                &user_id,
                &email,
                Event::SocialConnected,
                &label(&ticket.provider),
            );
            HttpJson::ok(serde_json::json!({ "provider": ticket.provider }))
        }
        Ok(Err(code)) => error(409, code),
        Err(e) => {
            tracing::error!(error = %e, "social_link: link failed");
            error(500, "internal_error")
        }
    }
}

pub(crate) fn label(provider: &str) -> String {
    match provider {
        "google" => "Google".to_string(),
        "microsoft" => "Microsoft".to_string(),
        other => other.to_string(),
    }
}
