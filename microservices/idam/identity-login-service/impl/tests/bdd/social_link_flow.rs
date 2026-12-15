//! Moving a password account onto Google (`social_link.rs`).
//!
//! 1. A ticket a Google sign-in left for an existing account is redeemed only by that account, once.
//! 2. "Stop using a password" needs a recent sign-in and a connected provider; afterwards the old password fails.

use brrtrouter::typed::TypedHandlerRequest;
use http::Method;

use sesame_idam_identity_login_service::controllers::{
    password_remove, platform_tenant_create, social_link,
};
use sesame_idam_identity_login_service::services::password;
use sesame_idam_identity_login_service::services::social_credential_service::SocialCredentialService;
use sesame_idam_identity_login_service::services::social_link::{create_ticket, LinkTicket};
use sesame_idam_identity_login_service::services::user_service::UserService;
use sesame_idam_identity_login_service_gen::handlers::password_remove::Request as RemoveRequest;
use sesame_idam_identity_login_service_gen::handlers::platform_tenant_create::Request as CreateRequest;
use sesame_idam_identity_login_service_gen::handlers::social_link::Request as LinkRequest;

use super::platform_tenant_admin::db_available;

const PASSWORD: &str = "Correct-Horse-9-Battery";

fn redis_available() -> bool {
    sesame_common::redis_pool::pooled_connection().is_ok()
}

fn mint_tenant(slug: &str) {
    let res = platform_tenant_create::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/platform/tenants".into(),
        handler_name: "platform_tenant_create".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: CreateRequest {
            slug: slug.to_string(),
            display_name: "Social link BDD".to_string(),
            activate: Some(true),
            provisioning_mode: None,
        },
        jwt_claims: None,
    });
    assert_eq!(res.status, 201, "tenant mint failed: {:?}", res.body);
}

fn claims(tenant: &str, user: uuid::Uuid, auth_age_secs: i64) -> serde_json::Value {
    serde_json::json!({
        "sub": user.to_string(),
        "tenant_id": tenant,
        "amr": ["pwd"],
        "acr": "urn:sesame:acr:aal1",
        "auth_time": chrono::Utc::now().timestamp() - auth_age_secs,
    })
}

fn link(tenant: &str, user: uuid::Uuid, token: &str) -> (u16, serde_json::Value) {
    let res = social_link::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/auth/social/link".into(),
        handler_name: "social_link".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: LinkRequest {
            link_token: token.to_string(),
        },
        jwt_claims: Some(claims(tenant, user, 0)),
    });
    (res.status, res.body)
}

fn remove(tenant: &str, user: uuid::Uuid, auth_age_secs: i64) -> (u16, serde_json::Value) {
    let res = password_remove::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/auth/password/remove".into(),
        handler_name: "password_remove".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: RemoveRequest {},
        jwt_claims: Some(claims(tenant, user, auth_age_secs)),
    });
    (res.status, res.body)
}

#[test]
fn a_password_account_connects_google_and_stops_using_its_password() {
    if !db_available() || !redis_available() {
        println!("SKIP: Postgres or Redis not available");
        return;
    }
    let slug = format!("link-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    mint_tenant(&slug);
    let email = format!("ann.{}@gmail.com", uuid::Uuid::new_v4().simple());
    let hash = password::hash_password(PASSWORD).unwrap();
    let (ann, bob) = sesame_idam_database::with_pre_auth_tenant(&slug, |exec| {
        let ann = UserService::create_user(&slug, &email, &hash, None, exec)?;
        let bob = UserService::create_user(
            &slug,
            &format!("bob.{}@example.com", uuid::Uuid::new_v4().simple()),
            &hash,
            None,
            exec,
        )?;
        Ok((ann, bob))
    })
    .unwrap();

    // with no connected provider there is nothing to sign in with
    let (status, body) = remove(&slug, ann, 0);
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"], "no_linked_provider");

    let ticket = LinkTicket {
        tenant_id: slug.clone(),
        user_id: ann,
        provider: "google".to_string(),
        provider_user_id: format!("g-{}", uuid::Uuid::new_v4().simple()),
    };
    // another account cannot redeem it (and the ticket is spent)
    let token = create_ticket(&ticket).unwrap();
    assert_eq!(link(&slug, bob, &token).0, 400);
    assert_eq!(link(&slug, ann, &token).0, 400, "a ticket is single use");

    let token = create_ticket(&ticket).unwrap();
    let (status, body) = link(&slug, ann, &token);
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"], "google");
    let linked = sesame_idam_database::with_pre_auth_tenant(&slug, |exec| {
        SocialCredentialService::linked_providers(ann, exec)
    })
    .unwrap();
    assert_eq!(linked, vec!["google".to_string()]);

    // an old sign-in cannot drop the password; a recent one can, and the old password stops working
    assert_eq!(remove(&slug, ann, 3600).0, 401);
    let (status, body) = remove(&slug, ann, 0);
    assert_eq!(status, 200, "{body}");
    let user = sesame_idam_database::with_pre_auth_tenant(&slug, |exec| {
        UserService::find_by_tenant_and_id(&slug, ann, exec)
    })
    .unwrap()
    .unwrap();
    assert!(!password::verify_password(PASSWORD, &user.password_hash));
}
