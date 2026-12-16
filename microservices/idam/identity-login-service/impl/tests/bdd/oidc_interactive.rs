//! Interactive OIDC Authorization Code + PKCE round-trip (in-process).
//!
//! authorize → password login → authorize/complete → token → userinfo
//! Uses `fixture-public-client` (Epic 14 seed) so token exchange needs no secret.

use std::net::TcpStream;
use std::sync::Once;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use brrtrouter::typed::TypedHandlerRequest;
use http::Method;
use sha2::{Digest, Sha256};

use sesame_idam_identity_login_service::controllers::oauth_authorize::{
    self, OauthAuthorizeOutcome,
};
use sesame_idam_identity_login_service::controllers::oauth_authorize_complete::{
    self, OauthAuthorizeCompleteOutcome,
};
use sesame_idam_identity_login_service::controllers::oauth_authorize_status;
use sesame_idam_identity_login_service::controllers::oauth_token;
use sesame_idam_identity_login_service::controllers::oauth_userinfo;
use sesame_idam_identity_login_service::controllers::{auth_login, auth_register};
use sesame_idam_identity_login_service_gen::handlers::auth_login::Request as LoginRequest;
use sesame_idam_identity_login_service_gen::handlers::auth_register::Request as RegisterRequest;
use sesame_idam_identity_login_service_gen::handlers::oauth_authorize::Request as AuthorizeRequest;
use sesame_idam_identity_login_service_gen::handlers::oauth_authorize_complete::Request as CompleteRequest;
use sesame_idam_identity_login_service_gen::handlers::oauth_authorize_status::Request as StatusRequest;
use sesame_idam_identity_login_service_gen::handlers::oauth_token::Request as TokenRequest;
use sesame_idam_identity_login_service_gen::handlers::oauth_userinfo::Request as UserinfoRequest;

use crate::common::{ensure_active_tenant, FIXTURE_TENANT, FIXTURE_WEB_CLIENT};

static INIT: Once = Once::new();

const FIXTURE_CLIENT: &str = "fixture-public-client";
const FIXTURE_REDIRECT: &str = "https://client.example/callback";
const DEMO_EMAIL: &str = "owner@acme.example";
const DEMO_PASSWORD: &str = "SecureP@ss123!";

fn infra_available() -> bool {
    let host = std::env::var("TEST_DB_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("TEST_DB_PORT").unwrap_or_else(|_| "5432".to_string());
    let pg = format!("{host}:{port}")
        .parse()
        .ok()
        .and_then(|sa| TcpStream::connect_timeout(&sa, Duration::from_millis(500)).ok())
        .is_some();
    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into());
    let redis_ok = redis::Client::open(redis_url.as_str())
        .ok()
        .and_then(|c| c.get_connection().ok())
        .is_some();
    if !pg || !redis_ok {
        return false;
    }
    INIT.call_once(|| {
        std::env::set_var("DB_POOL_MAX", "2");
        std::env::set_var("DB_HOST", &host);
        std::env::set_var("DB_PORT", &port);
        std::env::set_var(
            "DB_USER",
            std::env::var("TEST_DB_USER").unwrap_or_else(|_| "sesame_idam".to_string()),
        );
        std::env::set_var(
            "DB_PASS",
            std::env::var("TEST_DB_PASS")
                .unwrap_or_else(|_| "dev_password_change_in_prod".to_string()),
        );
        std::env::set_var(
            "DB_NAME",
            std::env::var("TEST_DB_NAME").unwrap_or_else(|_| "sesame_idam".to_string()),
        );
        std::env::set_var("REDIS_URL", &redis_url);
    });
    true
}

fn fixture_client_ready() -> bool {
    let exec = sesame_idam_database::db();
    sesame_idam_identity_login_service::services::client_registry::ClientRegistry::resolve_active(
        FIXTURE_CLIENT,
        exec,
    )
    .is_ok()
}

fn pkce_pair() -> (String, String) {
    let verifier = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~";
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier.to_string(), challenge)
}

fn decode_jwt_payload(token: &str) -> serde_json::Value {
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3, "compact JWT");
    let bytes = URL_SAFE_NO_PAD.decode(parts[1]).expect("payload b64");
    serde_json::from_slice(&bytes).expect("payload json")
}

fn query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(v.to_string());
        }
    }
    None
}

#[test]
fn interactive_pkce_authorize_login_complete_token_userinfo() {
    if !infra_available() {
        eprintln!("SKIP interactive_pkce: Postgres/Redis unavailable");
        return;
    }
    if !fixture_client_ready() {
        eprintln!(
            "SKIP interactive_pkce: seed fixture-public-client \
             (20260802220000_oidc_fixture_public_clients.sql)"
        );
        return;
    }
    ensure_active_tenant(FIXTURE_TENANT);

    let (verifier, challenge) = pkce_pair();
    let state = "state-0123456789abcdef";
    let nonce = "nonce-0123456789abcdef";

    // 1) Authorize → hosted auth request_id
    let authorize = oauth_authorize::handle(TypedHandlerRequest {
        method: Method::GET,
        path: "/oauth/authorize".into(),
        handler_name: "oauth_authorize".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: AuthorizeRequest {
            client_id: FIXTURE_CLIENT.to_string(),
            response_type: "code".to_string(),
            redirect_uri: FIXTURE_REDIRECT.to_string(),
            state: state.to_string(),
            scope: "openid profile email".to_string(),
            nonce: nonce.to_string(),
            code_challenge: challenge,
            code_challenge_method: "S256".to_string(),
        },
        jwt_claims: None,
    });
    let OauthAuthorizeOutcome::Redirect(hosted) = authorize else {
        panic!("authorize should redirect to hosted auth");
    };
    assert!(hosted.location.contains("request_id="));
    assert!(hosted.location.contains("tenant=acme"));
    assert!(hosted
        .location
        .contains(&format!("client_id={FIXTURE_CLIENT}")));
    let request_id = query_param(&hosted.location, "request_id").expect("request_id");

    // 2) Password login (demo user or freshly registered)
    let mut login = auth_login::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/auth/login".into(),
        handler_name: "auth_login".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: LoginRequest {
            client_id: FIXTURE_WEB_CLIENT.to_string(),
            email: DEMO_EMAIL.to_string(),
            organization_id: None,
            password: DEMO_PASSWORD.to_string(),
            x_tenant_id: Some(FIXTURE_TENANT.to_string()),
        },
        jwt_claims: None,
    });
    if login.status != 200 {
        let email = format!("oidc_{}@example.com", uuid::Uuid::new_v4().simple());
        let reg = auth_register::handle(TypedHandlerRequest {
            method: Method::POST,
            path: "/auth/register".into(),
            handler_name: "auth_register".into(),
            path_params: brrtrouter::typed::Params::default(),
            query_params: brrtrouter::typed::Params::default(),
            data: RegisterRequest {
                client_id: FIXTURE_WEB_CLIENT.to_string(),
                email: email.clone(),
                first_name: None,
                last_name: None,
                password: DEMO_PASSWORD.to_string(),
                phone: None,
                username: None,
                x_tenant_id: Some(FIXTURE_TENANT.to_string()),
            },
            jwt_claims: None,
        });
        assert_eq!(reg.status, 201, "register fallback: {:?}", reg.body);
        login = auth_login::handle(TypedHandlerRequest {
            method: Method::POST,
            path: "/auth/login".into(),
            handler_name: "auth_login".into(),
            path_params: brrtrouter::typed::Params::default(),
            query_params: brrtrouter::typed::Params::default(),
            data: LoginRequest {
                client_id: FIXTURE_WEB_CLIENT.to_string(),
                email,
                organization_id: None,
                password: DEMO_PASSWORD.to_string(),
                x_tenant_id: Some(FIXTURE_TENANT.to_string()),
            },
            jwt_claims: None,
        });
    }
    assert_eq!(login.status, 200, "login: {:?}", login.body);
    let access = login.body["access_token"].as_str().unwrap().to_string();
    let user_id = login.body["user_id"].as_str().unwrap().to_string();
    let claims = decode_jwt_payload(&access);

    // 3) Complete → RP redirect with code
    let complete = oauth_authorize_complete::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/oauth/authorize/complete".into(),
        handler_name: "oauth_authorize_complete".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: CompleteRequest {
            request_id: request_id.clone(),
        },
        jwt_claims: Some(claims),
    });
    let OauthAuthorizeCompleteOutcome::Complete { redirect: rp } = complete else {
        panic!("authorize/complete should answer the RP redirect with code");
    };
    assert!(rp.starts_with(FIXTURE_REDIRECT));
    let code = query_param(&rp, "code").expect("code");
    assert_eq!(query_param(&rp, "state").as_deref(), Some(state));

    // 4) Token exchange (public client + PKCE)
    let token = oauth_token::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/oauth/token".into(),
        handler_name: "oauth_token".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: TokenRequest {
            client_id: Some(FIXTURE_CLIENT.to_string()),
            client_secret: None,
            code: Some(code.clone()),
            code_verifier: Some(verifier.clone()),
            grant_type: "authorization_code".to_string(),
            redirect_uri: Some(FIXTURE_REDIRECT.to_string()),
            refresh_token: None,
            scope: None,
            authorization: None,
        },
        jwt_claims: None,
    });
    assert_eq!(token.status, 200, "token: {:?}", token.body);
    assert_ne!(token.body["access_token"].as_str().unwrap_or("").len(), 0);
    assert_ne!(token.body["id_token"].as_str().unwrap_or("").len(), 0);
    assert_eq!(token.body["token_type"], "Bearer");
    let oidc_access = token.body["access_token"].as_str().unwrap().to_string();
    let oidc_claims = decode_jwt_payload(&oidc_access);
    assert_eq!(oidc_claims["sub"], user_id);

    // Replay must fail closed
    let replay = oauth_token::handle(TypedHandlerRequest {
        method: Method::POST,
        path: "/oauth/token".into(),
        handler_name: "oauth_token".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: TokenRequest {
            client_id: Some(FIXTURE_CLIENT.to_string()),
            client_secret: None,
            code: Some(code),
            code_verifier: Some(verifier),
            grant_type: "authorization_code".to_string(),
            redirect_uri: Some(FIXTURE_REDIRECT.to_string()),
            refresh_token: None,
            scope: None,
            authorization: None,
        },
        jwt_claims: None,
    });
    assert_eq!(replay.status, 400, "replay: {:?}", replay.body);
    assert_eq!(replay.body["error"], "invalid_grant");

    // 5) UserInfo
    let mut userinfo_claims = oidc_claims.clone();
    if userinfo_claims.get("scope").is_none() {
        userinfo_claims["scope"] = serde_json::json!("openid profile email");
    }
    let userinfo = oauth_userinfo::handle(TypedHandlerRequest {
        method: Method::GET,
        path: "/oauth/userinfo".into(),
        handler_name: "oauth_userinfo".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: UserinfoRequest {},
        jwt_claims: Some(userinfo_claims),
    });
    assert_eq!(userinfo.status, 200, "userinfo: {:?}", userinfo.body);
    assert_eq!(userinfo.body["sub"], user_id);
}

fn authorize_status(request_id: &str, client_id: &str) -> serde_json::Value {
    let status = oauth_authorize_status::handle(TypedHandlerRequest {
        method: Method::GET,
        path: "/oauth/authorize/status".into(),
        handler_name: "oauth_authorize_status".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: StatusRequest {
            request_id: request_id.to_string(),
            client_id: client_id.to_string(),
        },
        jwt_claims: None,
    });
    assert_eq!(status.status, 200, "status: {:?}", status.body);
    status.body
}

/// The hosted page's status check: read-only (asking twice leaves the request usable), 30 minutes of life, inactive
/// once used, and it names only the client's registered `initiate_login_uri`.
#[test]
fn authorize_status_is_read_only_and_names_the_registered_restart() {
    use sesame_idam_identity_login_service::services::client_registry::ClientRegistry;
    use sesame_idam_identity_login_service::services::oidc_authorization::take_authorization_session;

    if !infra_available() {
        eprintln!("SKIP authorize_status: Postgres/Redis unavailable");
        return;
    }
    if !fixture_client_ready() {
        eprintln!("SKIP authorize_status: seed fixture-public-client");
        return;
    }
    ensure_active_tenant(FIXTURE_TENANT);
    let registered = ClientRegistry::resolve_active(FIXTURE_CLIENT, sesame_idam_database::db())
        .expect("fixture client")
        .initiate_login_uri;

    let (_verifier, challenge) = pkce_pair();
    let authorize = oauth_authorize::handle(TypedHandlerRequest {
        method: Method::GET,
        path: "/oauth/authorize".into(),
        handler_name: "oauth_authorize".into(),
        path_params: brrtrouter::typed::Params::default(),
        query_params: brrtrouter::typed::Params::default(),
        data: AuthorizeRequest {
            client_id: FIXTURE_CLIENT.to_string(),
            response_type: "code".to_string(),
            redirect_uri: FIXTURE_REDIRECT.to_string(),
            state: "state-0123456789abcdef".to_string(),
            scope: "openid".to_string(),
            nonce: "nonce-0123456789abcdef".to_string(),
            code_challenge: challenge,
            code_challenge_method: "S256".to_string(),
        },
        jwt_claims: None,
    });
    let OauthAuthorizeOutcome::Redirect(hosted) = authorize else {
        panic!("authorize should redirect to hosted auth");
    };
    let request_id = query_param(&hosted.location, "request_id").expect("request_id");

    let first = authorize_status(&request_id, FIXTURE_CLIENT);
    assert_eq!(first["active"], true);
    let left = first["expires_in"].as_u64().expect("expires_in");
    assert!(
        (1700..=1800).contains(&left),
        "a fresh request lives 30 minutes, got {left}"
    );
    assert_eq!(first["initiate_login_uri"].as_str(), registered.as_deref());

    // Asking does not use the request up.
    assert_eq!(
        authorize_status(&request_id, FIXTURE_CLIENT)["active"],
        true
    );
    take_authorization_session(&request_id).expect("still usable after status checks");

    // Used (or expired): inactive, and still single-use.
    let used = authorize_status(&request_id, FIXTURE_CLIENT);
    assert_eq!(used["active"], false);
    assert_eq!(used["expires_in"], 0);
    assert_eq!(used["initiate_login_uri"].as_str(), registered.as_deref());
    assert!(take_authorization_session(&request_id).is_err());

    // An unknown client gets no restart target, whatever the page's URL says.
    let unknown = authorize_status(&request_id, "no-such-client");
    assert!(unknown["initiate_login_uri"].is_null());
}
