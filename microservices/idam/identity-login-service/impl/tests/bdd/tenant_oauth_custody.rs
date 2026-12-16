//! Tenant self-service social sign-in apps (story 10.22, ADR-011, ADR-009 envelope custody).
//!
//! 1. A tenant administrator sets the tenant's Google app with its own token; the tenant is the token's.
//! 2. The secret is write-only: no response carries it, and the row holds only sealed material.
//! 3. A change without a secret keeps the stored one; a new secret bumps the version.
//! 4. The sealed secret resolves for the sign-in, and the provider is offered only while its secret can be read.
//! 5. Someone who is not a tenant administrator is refused.

use std::collections::HashMap;

use brrtrouter::typed::TypedHandlerRequest;
use http::Method;

use sesame_idam_identity_login_service::controllers::{
    platform_tenant_create, tenant_oauth_get, tenant_oauth_set,
};
use sesame_idam_identity_login_service::services::envelope;
use sesame_idam_identity_login_service::services::tenant_oauth_service::TenantOAuthService;
use sesame_idam_identity_login_service_gen::handlers::platform_tenant_create::Request as CreateRequest;
use sesame_idam_identity_login_service_gen::handlers::tenant_oauth_get::Request as GetRequest;
use sesame_idam_identity_login_service_gen::handlers::tenant_oauth_set::Request as PutRequest;

use super::platform_tenant_admin::db_available;

const SECRET: &str = "GOCSPX-super-secret-do-not-leak";
const CALLBACK: &str = "https://sesame-idam.example.test/social/callback";

/// The KEK is process-global.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn mint_tenant(slug: &str) {
    let res = platform_tenant_create::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/platform/tenants".into(),
        handler_name: "platform_tenant_create".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: CreateRequest {
            slug: slug.to_string(),
            display_name: "OAuth custody BDD".to_string(),
            activate: Some(true),
            provisioning_mode: None,
        },
        jwt_claims: None,
    });
    assert_eq!(res.status, 201, "tenant mint failed: {:?}", res.body);
}

fn claims(tenant: &str, roles: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "sub": "11111111-1111-4111-8111-111111111111",
        "tenant_id": tenant,
        "roles": roles,
    })
}

fn put(
    tenant: &str,
    roles: &[&str],
    secret: Option<&str>,
    enabled: bool,
) -> (u16, serde_json::Value) {
    let res = tenant_oauth_set::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/tenant/oauth/google".into(),
        handler_name: "tenant_oauth_set".into(),
        path_params: HashMap::from([("provider".to_string(), "google".to_string())]).into(),
        query_params: brrtrouter::typed::Params::default(),
        data: PutRequest {
            provider: "google".to_string(),
            client_id: "123-abc.apps.googleusercontent.com".to_string(),
            client_secret: secret.map(ToString::to_string),
            redirect_uris: vec![CALLBACK.to_string()],
            enabled,
        },
        jwt_claims: Some(claims(tenant, roles)),
    });
    (res.status, res.body)
}

fn get(tenant: &str) -> (u16, serde_json::Value) {
    let res = tenant_oauth_get::handle(TypedHandlerRequest {
        method: Method::GET,
        path: "/tenant/oauth/google".into(),
        handler_name: "tenant_oauth_get".into(),
        path_params: HashMap::from([("provider".to_string(), "google".to_string())]).into(),
        query_params: brrtrouter::typed::Params::default(),
        data: GetRequest {
            provider: "google".to_string(),
        },
        jwt_claims: Some(claims(tenant, &["owner"])),
    });
    (res.status, res.body)
}

#[test]
fn a_tenant_administrator_sets_its_google_app_and_the_secret_never_comes_back() {
    if !db_available() {
        println!("SKIP: Postgres not available");
        return;
    }
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::env::set_var("SMS_CREDENTIAL_KEK", envelope::generate_kek().unwrap());
    let slug = format!("oauth-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    mint_tenant(&slug);
    let exec = sesame_idam_database::db();

    // not configured yet, and a first configuration needs a secret
    assert_eq!(get(&slug).0, 404);
    let (status, body) = put(&slug, &["owner"], None, true);
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"], "client_secret_required");

    // a member who is not an administrator is refused
    assert_eq!(put(&slug, &["member"], Some(SECRET), true).0, 403);

    let (status, body) = put(&slug, &["owner"], Some(SECRET), true);
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["secret_source"], "sealed");
    assert_eq!(body["secret_available"], true);
    assert_eq!(body["config_version"], 1);
    assert!(
        !body.to_string().contains(SECRET),
        "the secret came back: {body}"
    );
    assert!(!get(&slug).1.to_string().contains(SECRET));

    // the sign-in resolves the sealed secret, and the page offers Google
    let resolved = TenantOAuthService::resolve(&slug, "google", exec)
        .unwrap()
        .expect("resolved");
    assert_eq!(resolved.client_secret, SECRET);
    assert!(resolved.redirect_uri_allowed(CALLBACK));
    assert_eq!(
        TenantOAuthService::offered_providers(&slug, exec).unwrap(),
        vec!["google".to_string()]
    );

    // a change without a secret keeps it (same version); a new secret bumps the version
    let (_, body) = put(&slug, &["owner"], None, true);
    assert_eq!(body["config_version"], 1);
    assert_eq!(
        TenantOAuthService::resolve(&slug, "google", exec)
            .unwrap()
            .unwrap()
            .client_secret,
        SECRET
    );
    let (_, body) = put(&slug, &["owner"], Some("GOCSPX-rotated"), true);
    assert_eq!(body["config_version"], 2);
    assert_eq!(
        TenantOAuthService::resolve(&slug, "google", exec)
            .unwrap()
            .unwrap()
            .client_secret,
        "GOCSPX-rotated"
    );

    // disabled: not offered, not resolved
    let (_, body) = put(&slug, &["owner"], None, false);
    assert_eq!(body["enabled"], false);
    assert_eq!(
        TenantOAuthService::offered_providers(&slug, exec).unwrap(),
        [] as [std::string::String; 0]
    );
    assert!(TenantOAuthService::resolve(&slug, "google", exec)
        .unwrap()
        .is_none());

    // another KEK cannot open it: the provider is not offered rather than failing at the callback
    put(&slug, &["owner"], None, true);
    std::env::set_var("SMS_CREDENTIAL_KEK", envelope::generate_kek().unwrap());
    assert_eq!(
        TenantOAuthService::offered_providers(&slug, exec).unwrap(),
        [] as [std::string::String; 0]
    );
    assert_eq!(get(&slug).1["secret_available"], false);
}
