// User-owned controller for handler 'social_connect'.

use crate::handlers::social_connect::{Request, Response};
use brrtrouter::typed::HttpJson;
use brrtrouter::typed::TypedHandlerRequest;
use brrtrouter_macros::handler;

#[handler(SocialConnectController)]
pub fn handle(_req: TypedHandlerRequest<Request>) -> HttpJson<Response> {
    HttpJson::ok(Response {
        authorize_url: "example".to_string(),
        state: "example".to_string(),
    })
}
