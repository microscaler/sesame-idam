// The `#[handler]` macro requires `handle(req: TypedHandlerRequest<Request>)`
// by value — suppress clippy::needless_pass_by_value for all controllers.
#![allow(clippy::needless_pass_by_value)]
//! Controller handlers for Authentication.
//!
//! Only implemented controllers are declared here and registered in main.rs
//! via the Register & Overwrite pattern (ADR 0001 in acme): gen stubs are
//! registered first, then these implementations overwrite their routes.
//!
//! The remaining controller files in this directory (OTP, magic link, social
//! OAuth, token exchange, ...) are earlier drafts that predate the current
//! gen types — they are re-enabled here one at a time as they are implemented
//! against the real persistence layer.

pub mod auth_forgot_password;
pub mod auth_login;
pub mod auth_logout;
pub mod auth_register;
pub mod auth_reset_password;
pub mod auth_session_code;
pub mod auth_token;
pub mod login_email_otp;
pub mod login_phone_otp;
pub mod magic_link_send;
pub mod magic_link_verify;
pub mod mfa_factor_remove;
pub mod mfa_factor_rename;
pub mod mfa_factors_list;
pub mod mfa_manage;
pub mod mfa_recovery_codes;
pub mod mfa_totp_confirm;
pub mod mfa_totp_enroll;
pub mod mfa_verify;
pub mod oauth_authorize;
pub mod oauth_authorize_complete;
pub mod oauth_authorize_status;
pub mod oauth_token;
pub mod oauth_userinfo;
pub mod oidc_client_http;
pub mod passkey_challenge;
pub mod passkey_register;
pub mod passkey_register_options;
pub mod passkey_verify;
pub mod password_remove;
pub mod platform_tenant_create;
pub mod platform_tenant_get;
pub mod platform_tenant_oauth_rotate;
pub mod platform_tenant_oauth_upsert;
pub mod platform_tenant_oidc_client_create;
pub mod platform_tenant_oidc_client_list;
pub mod platform_tenant_oidc_client_update;
pub mod platform_tenant_sms_get;
pub mod platform_tenant_sms_revoke;
pub mod platform_tenant_sms_upsert;
pub mod platform_tenant_status_patch;
pub mod set_active_organization;
pub mod signup_validate;
pub mod sms_magic_link_send;
pub mod social_callback;
pub mod social_connect;
pub mod social_link;
pub mod social_login;
pub mod social_providers;
pub mod social_suggest;
pub mod social_suggest_dismiss;
pub mod tenant_oauth_get;
pub mod tenant_oauth_set;
pub mod tenant_oidc_client_create;
pub mod tenant_oidc_client_delete;
pub mod tenant_oidc_client_get;
pub mod tenant_oidc_client_list;
pub mod tenant_oidc_client_secret_revoke;
pub mod tenant_oidc_client_secret_rotate;
pub mod tenant_oidc_client_update;
pub mod tenant_sms_get;
pub mod tenant_sms_revoke;
pub mod tenant_sms_upsert;
pub mod verify_email_otp;
pub mod verify_phone_otp;
