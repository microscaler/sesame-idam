//! Every `error` code a social sign-in or tenant OAuth handler answers must be in the spec's `ErrorResponse.error` enum.
//! The router validates responses: a code outside the enum turns a deliberate 400/404/409 into a 500 (4 Dec 2026: the
//! portal's Sign-in providers page saw "Sesame answered 500" for a provider that was simply not configured yet, and the
//! hosted page would have lost "an account with this email already exists").

use std::collections::BTreeSet;

const SPEC: &str = include_str!("../../../../../openapi/idam/identity-login-service/openapi.yaml");

const SOURCES: &[(&str, &str)] = &[
    (
        "social_login.rs",
        include_str!("../src/controllers/social_login.rs"),
    ),
    (
        "social_callback.rs",
        include_str!("../src/controllers/social_callback.rs"),
    ),
    (
        "social_providers.rs",
        include_str!("../src/controllers/social_providers.rs"),
    ),
    (
        "tenant_oauth_get.rs",
        include_str!("../src/controllers/tenant_oauth_get.rs"),
    ),
    (
        "tenant_oauth_set.rs",
        include_str!("../src/controllers/tenant_oauth_set.rs"),
    ),
    (
        "social_connect.rs",
        include_str!("../src/controllers/social_connect.rs"),
    ),
    (
        "social_link.rs",
        include_str!("../src/controllers/social_link.rs"),
    ),
    (
        "password_remove.rs",
        include_str!("../src/controllers/password_remove.rs"),
    ),
];

fn enum_codes() -> BTreeSet<String> {
    let doc: serde_yaml::Value = serde_yaml::from_str(SPEC).expect("spec");
    doc["components"]["schemas"]["ErrorResponse"]["properties"]["error"]["enum"]
        .as_sequence()
        .expect("ErrorResponse.error enum")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// String literals that are error codes: `snake_case` words passed as the code of an error response.
fn codes_in(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for marker in ["error(", "oauth_error(", "oauth_json_error("] {
        for chunk in src.split(marker).skip(1) {
            let head: String = chunk.chars().take(120).collect();
            if let Some(start) = head.find('"') {
                let rest = &head[start + 1..];
                if let Some(end) = rest.find('"') {
                    let code = &rest[..end];
                    if !code.is_empty() && code.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                    {
                        out.insert(code.to_string());
                    }
                }
            }
        }
    }
    // codes chosen elsewhere and passed through (`error(400, &code)`, resolve_oauth_user)
    for code in [
        "account_exists_link_required",
        "invalid_client_id",
        "invalid_client_secret",
        "client_secret_required",
        "invalid_redirect_uri",
        "link_email_mismatch",
        "provider_account_in_use",
        "no_linked_provider",
        "account_not_active",
    ] {
        if src.contains(&format!("\"{code}\"")) {
            out.insert(code.to_string());
        }
    }
    out
}

#[test]
fn every_error_code_is_in_the_spec_enum() {
    let allowed = enum_codes();
    let mut missing = Vec::new();
    for (file, src) in SOURCES {
        for code in codes_in(src) {
            if !allowed.contains(&code) {
                missing.push(format!("{file}: {code}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "error codes not in ErrorResponse.error (they become 500s): {missing:?}"
    );
}
