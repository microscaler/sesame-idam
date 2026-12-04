// Implementation crate main entry point
// This file is generated as a starting point.
// You can modify this file freely - it will NOT be auto-regenerated.

// All application modules live in the lib crate (see lib.rs) so BDD tests
// and the migrator can reuse them.
use sesame_idam_identity_login_service::{controllers, jwt, security, services};

use brrtrouter::dispatcher::Dispatcher;
use brrtrouter::typed::spawn_typed_with_stack_size_and_name;

use security::init_security;
use sesame_common::config::load_config;

use brrtrouter::middleware::MetricsMiddleware;

use brrtrouter::router::Router;

use brrtrouter::runtime_config::RuntimeConfig;

use brrtrouter::server::AppService;

use brrtrouter::server::HttpServer;
use clap::Parser;
use std::io;
use std::path::PathBuf;

// Use jemalloc as the global allocator for better memory performance.
// This is gated behind the "jemalloc" feature (enabled by default).
// Disable this feature if brrtrouter is providing jemalloc via its own "jemalloc" feature,
// or if you want to use the system allocator: `cargo build --no-default-features`
#[cfg(feature = "jemalloc")]
use tikv_jemallocator::Jemalloc;

#[cfg(feature = "jemalloc")]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

// Application config structs are in config.rs

#[derive(Parser)]
struct Args {
    #[arg(short, long, default_value = "./doc/openapi.yaml")]
    spec: PathBuf,
    #[arg(long)]
    static_dir: Option<PathBuf>,
    #[arg(long, default_value = "./doc")]
    doc_dir: PathBuf,
    #[arg(long, default_value = "./config/config.yaml")]
    config: PathBuf,
}

#[allow(clippy::too_many_lines)]
fn main() -> io::Result<()> {
    // Initialize structured logging
    if let Err(e) =
        brrtrouter::otel::init_logging_with_config(&brrtrouter::otel::LogConfig::from_env())
    {
        eprintln!("[logging][error] failed to init tracing subscriber: {e}");
    }

    let args = Args::parse();
    // Deployment settings (issuer, public URLs, signing keys) or no start; SESAME_DEV_MODE=1 in development.
    sesame_common::deployment::require_or_exit(
        "identity-login-service",
        sesame_common::deployment::Requirements::ISSUER,
    );
    // Configure coroutine stack size
    let config = RuntimeConfig::from_env();
    may::config().set_stack_size(config.stack_size);
    may::config().set_workers(config.may_workers);

    // Load OpenAPI spec
    let spec_path = if args.spec.is_relative() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base.join(args.spec)
    } else {
        args.spec.clone()
    };

    let spec_str = spec_path.to_str().unwrap_or_else(|| {
        eprintln!("[startup][error] OpenAPI spec path contains invalid UTF-8");
        std::process::exit(1);
    });
    let (routes, schemes, _): (_, _, _) = brrtrouter::spec::load_spec_full(spec_str)
        .unwrap_or_else(|e| {
            eprintln!("[startup][error] failed to load OpenAPI spec: {e}");
            std::process::exit(1);
        });

    let router_arc =
        std::sync::Arc::new(arc_swap::ArcSwap::from_pointee(Router::new(routes.clone())));
    {
        let r = router_arc.load();
        r.dump_routes();
    }

    // Create dispatcher and middleware
    let mut dispatcher = Dispatcher::new();
    let metrics = std::sync::Arc::new(MetricsMiddleware::new());
    dispatcher.add_middleware(metrics.clone());

    // Create memory tracking middleware
    let memory = std::sync::Arc::new(brrtrouter::middleware::MemoryMiddleware::new());
    brrtrouter::middleware::memory::start_memory_monitor(memory.clone());

    // Register & Overwrite pattern (BRRTRouter ADR 0001): register all gen
    // 501 handlers first, then overwrite implemented routes with impl controllers.
    unsafe {
        // Base layer: every operation answers 501 until an impl controller replaces it (never gen example data).
        sesame_common::not_implemented::register_not_implemented(&mut dispatcher, &routes)?;
        for route in &routes {
            match route.handler_name.as_ref() {
                "auth_login" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_login::AuthLoginController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "auth_register" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_register::AuthRegisterController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "auth_token" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_token::AuthTokenController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "oauth_authorize" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::oauth_authorize::OauthAuthorizeController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "oauth_authorize_complete" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::oauth_authorize_complete::OauthAuthorizeCompleteController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "oauth_authorize_status" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::oauth_authorize_status::OauthAuthorizeStatusController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "oauth_token" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::oauth_token::OauthTokenController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "oauth_userinfo" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::oauth_userinfo::OauthUserinfoController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "auth_logout" => {
                    let tx = brrtrouter::dispatcher::spawn_untyped_with_stack_size_and_name(
                        controllers::auth_logout::handle_http,
                        16384,
                        Some(route.handler_name.as_ref()),
                    )
                    .unwrap_or_else(|error| panic!("failed to spawn auth_logout handler: {error}"));
                    dispatcher.add_route(route.clone(), tx);
                }
                // OTP / magic-link SEND paths: abuse-guarded (Gate A3) with
                // generic responses; provider dispatch lands behind them.
                "login_email_otp" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::login_email_otp::LoginEmailOtpController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "login_phone_otp" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::login_phone_otp::LoginPhoneOtpController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "magic_link_send" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::magic_link_send::MagicLinkSendController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "sms_magic_link_send" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::sms_magic_link_send::SmsMagicLinkSendController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // Cross-origin session handoff (ADR-010): the hosted auth
                // surface mints a one-time code here; the tenant app redeems
                // it at /auth/token with grant_type=authorization_code.
                "auth_session_code" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_session_code::AuthSessionCodeController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // Password reset: request a link, then consume it.
                "auth_forgot_password" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_forgot_password::AuthForgotPasswordController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "auth_reset_password" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::auth_reset_password::AuthResetPasswordController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // Email-factor VERIFY paths (token issuance on success).
                "verify_email_otp" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::verify_email_otp::VerifyEmailOtpController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "magic_link_verify" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::magic_link_verify::MagicLinkVerifyController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "verify_phone_otp" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::verify_phone_otp::VerifyPhoneOtpController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_verify" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_verify::MfaVerifyController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "passkey_challenge" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::passkey_challenge::PasskeyChallengeController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "passkey_verify" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::passkey_verify::PasskeyVerifyController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_manage" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_manage::MfaManageController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_factors_list" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_factors_list::MfaFactorsListController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_factor_remove" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_factor_remove::MfaFactorRemoveController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_factor_rename" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_factor_rename::MfaFactorRenameController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_recovery_codes" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_recovery_codes::MfaRecoveryCodesController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_totp_enroll" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_totp_enroll::MfaTotpEnrollController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "mfa_totp_confirm" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::mfa_totp_confirm::MfaTotpConfirmController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "passkey_register_options" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::passkey_register_options::PasskeyRegisterOptionsController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // ADR-008 second factors and passkeys (services/mfa).
                "passkey_register" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::passkey_register::PasskeyRegisterController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "set_active_organization" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::set_active_organization::SetActiveOrganizationController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "signup_validate" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::signup_validate::SignupValidateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_login" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_login::SocialLoginController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_callback" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_callback::SocialCallbackController,
                        32768,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_create" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_create::PlatformTenantCreateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_oidc_client_list" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_oidc_client_list::PlatformTenantOidcClientListController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_oidc_client_create" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_oidc_client_create::PlatformTenantOidcClientCreateController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_oidc_client_update" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_oidc_client_update::PlatformTenantOidcClientUpdateController,
                        20480,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_get" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_get::PlatformTenantGetController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_status_patch" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_status_patch::PlatformTenantStatusPatchController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_oauth_upsert" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_oauth_upsert::PlatformTenantOauthUpsertController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_oauth_rotate" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_oauth_rotate::PlatformTenantOauthRotateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                // Tenant self-service SMS sender (ADR-011): the tenant comes from the bearer token.
                "tenant_sms_get" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_sms_get::TenantSmsGetController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_sms_upsert" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_sms_upsert::TenantSmsUpsertController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_sms_revoke" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_sms_revoke::TenantSmsRevokeController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_sms_get" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_sms_get::PlatformTenantSmsGetController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_sms_upsert" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_sms_upsert::PlatformTenantSmsUpsertController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "platform_tenant_sms_revoke" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::platform_tenant_sms_revoke::PlatformTenantSmsRevokeController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_list" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_list::TenantOidcClientListController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_create" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_create::TenantOidcClientCreateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_providers" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_providers::SocialProvidersController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oauth_get" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oauth_get::TenantOauthGetController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oauth_set" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oauth_set::TenantOauthSetController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "password_remove" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::password_remove::PasswordRemoveController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_connect" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_connect::SocialConnectController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_link" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_link::SocialLinkController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_suggest" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_suggest::SocialSuggestController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "social_suggest_dismiss" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::social_suggest_dismiss::SocialSuggestDismissController,
                        65536,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_get" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_get::TenantOidcClientGetController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_update" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_update::TenantOidcClientUpdateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_delete" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_delete::TenantOidcClientDeleteController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_secret_rotate" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_secret_rotate::TenantOidcClientSecretRotateController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                "tenant_oidc_client_secret_revoke" => {
                    let tx = spawn_typed_with_stack_size_and_name(
                        controllers::tenant_oidc_client_secret_revoke::TenantOidcClientSecretRevokeController,
                        16384,
                        Some(route.handler_name.as_ref()),
                    );
                    dispatcher.add_route(route.clone(), tx);
                }
                _ => {} // everything else answers 501
            }
        }
    }

    // Load application config before the dispatcher freezes — CORS
    // middleware must be added pre-wrap.
    let app_config = load_config(&args.config).map_err(|e| {
        eprintln!("[config][error] {e}");
        io::Error::other(e)
    })?;

    // Gate A5: CORS enforcement from config (cors.origins) with the
    // per-environment CORS_ALLOWED_ORIGINS override. The impl binaries
    // previously installed NO CORS middleware at all.
    if let Some(cors) = sesame_common::cors::build_cors_middleware(&app_config, &routes, &metrics) {
        dispatcher.add_middleware(cors);
    }

    let dispatcher = std::sync::Arc::new(arc_swap::ArcSwap::from_pointee(dispatcher));
    let mut service = AppService::new(
        router_arc,
        dispatcher,
        schemes,
        spec_path.clone(),
        args.static_dir.clone(),
        Some(args.doc_dir.clone()),
    );
    service.set_metrics_middleware(metrics);
    service.set_memory_middleware(memory);

    // Initialize security providers from config
    if let Err(e) = init_security(&mut service, &app_config) {
        eprintln!("[auth][error] {e}");
        return Err(io::Error::other(e));
    }

    // Validate JWT TTL configuration at startup (HACK-301: prevent zero-TTL DoS).
    // Load from env vars (with defaults); config.yaml values are optional.
    let jwt_access = app_config
        .jwt
        .as_ref()
        .and_then(|j| j.access_token.as_ref());
    let ttl_config = jwt::ttl::TtlConfig::from_env_and_config(
        jwt_access.and_then(|a| a.normal_ttl_secs),
        jwt_access.and_then(|a| a.elevated_ttl_secs),
        jwt_access.and_then(|a| a.admin_ttl_secs),
        jwt_access.and_then(|a| a.platform_ttl_secs),
        jwt_access.and_then(|a| a.refresh_ttl_days),
    );
    println!(
        "[jwt] TTL config loaded: normal={}s elevated={}s admin={}s platform={}s refresh={}d",
        ttl_config.normal_secs,
        ttl_config.elevated_secs,
        ttl_config.admin_secs,
        ttl_config.platform_secs,
        ttl_config.refresh_days
    );
    jwt::ttl::validate_minimum_ttl(&ttl_config);
    jwt::ttl::validate_refresh_exceeds_access(&ttl_config);

    // Concatenate Lifeguard's prometheus text (DB metrics, pool stats) into
    // BRRTRouter's scrape response so a single /metrics endpoint covers both
    // the HTTP layer and the Postgres layer.
    service.set_extra_prometheus(Some(std::sync::Arc::new(|| {
        format!(
            "{}\n{}",
            lifeguard::metrics::prometheus_scrape_text(),
            sesame_common::observability::prometheus_scrape_text()
        )
    })));

    // Warm Lifeguard on the main OS thread before may-scheduled HTTP handlers:
    // lazy pool init inside a may coroutine can deadlock the runtime
    // (WorkerPool::new + may_postgres::connect on a may worker).
    let _ = sesame_idam_database::db();

    // Initialize the JWT signer eagerly so a malformed signing key fails at
    // startup rather than on the first login.
    let _ = &*services::token_issuer::SIGNER;
    // ADR-015: a malformed ID-token key configuration fails here; KMS keys are fetched now and retried on use.
    if let Err(error) = sesame_common::jwt::ID_TOKEN_KEYS.get() {
        tracing::warn!(%error, "ID token keys not loaded at start-up; will retry on first use");
    }

    // Port selection: PORT env var (K8s) > default 8080
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(8080);
    let addr = if std::env::var("BRRTR_LOCAL").is_ok() {
        format!("127.0.0.1:{port}")
    } else {
        format!("0.0.0.0:{port}")
    };
    println!("🚀 server listening on {addr}");
    let handle = HttpServer(service).start(&addr)?;
    handle
        .run_until_shutdown()
        .map_err(|e| io::Error::other(format!("Server error: {e:?}")))?;

    Ok(())
}
