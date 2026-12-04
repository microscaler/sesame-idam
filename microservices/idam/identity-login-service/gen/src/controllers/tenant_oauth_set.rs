// User-owned controller for handler 'tenant_oauth_set'.

use crate::handlers::tenant_oauth_set::{Request, Response};
use brrtrouter::typed::HttpJson;
use brrtrouter::typed::TypedHandlerRequest;
use brrtrouter_macros::handler;

#[handler(TenantOauthSetController)]
pub fn handle(_req: TypedHandlerRequest<Request>) -> HttpJson<Response> {
    HttpJson::ok(Response {
        client_id: "example".to_string(),
        config_version: 42,
        enabled: true,
        last_rotated_at: Some("example".to_string()),
        last_rotated_by: Some("example".to_string()),
        provider: "example".to_string(),
        redirect_uris: vec![],
        secret_available: true,
        secret_source: "example".to_string(),
        updated_at: "example".to_string(),
    })
}
