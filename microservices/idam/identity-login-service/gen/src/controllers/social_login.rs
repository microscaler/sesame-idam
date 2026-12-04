// User-owned controller for handler 'social_login'.

use crate::handlers::social_login::{Request, Response};
use brrtrouter::typed::HttpJson;
use brrtrouter::typed::TypedHandlerRequest;
use brrtrouter_macros::handler;

#[handler(SocialLoginController)]
pub fn handle(_req: TypedHandlerRequest<Request>) -> HttpJson<Response> {
    HttpJson::ok(Response {
        authorize_url: "example".to_string(),
        state: "example".to_string(),
    })
}
