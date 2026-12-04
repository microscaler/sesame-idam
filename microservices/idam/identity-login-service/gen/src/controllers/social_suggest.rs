// User-owned controller for handler 'social_suggest'.

use crate::handlers::social_suggest::{Request, Response};
use brrtrouter::typed::HttpJson;
use brrtrouter::typed::TypedHandlerRequest;
use brrtrouter_macros::handler;

#[handler(SocialSuggestController)]
pub fn handle(_req: TypedHandlerRequest<Request>) -> HttpJson<Response> {
    HttpJson::ok(Response {
        provider: Some("example".to_string()),
        reason: Some("example".to_string()),
    })
}
