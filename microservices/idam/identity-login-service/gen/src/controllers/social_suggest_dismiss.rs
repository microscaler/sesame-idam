// User-owned controller for handler 'social_suggest_dismiss'.

use crate::handlers::social_suggest_dismiss::{Request, Response};
use brrtrouter::typed::HttpJson;
use brrtrouter::typed::TypedHandlerRequest;
use brrtrouter_macros::handler;

#[handler(SocialSuggestDismissController)]
pub fn handle(_req: TypedHandlerRequest<Request>) -> HttpJson<Response> {
    HttpJson::ok(Response {
        dismissed: Some(true),
    })
}
