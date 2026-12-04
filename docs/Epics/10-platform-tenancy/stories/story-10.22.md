# Story 10.22: Tenant self-service social sign-in providers (Task 33)

## Epic

[10-platform-tenancy](../README.md) · [ADR-011](../../../ADR-011-platform-tenant-authority-separation.md) ·
[DESIGN-org-sso §5](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Prerequisite for hosted Google sign-in (story 17.19) and organisation OIDC SSO
(Epic 17 track G).

## Summary

A tenant administrator configures the tenant's own Google (and Microsoft) app without the platform: client id, client
secret and allowed redirect URIs, through `GET/PUT /tenant/oauth/{provider}` and `POST …/rotate`, authorised by a
bearer token whose tenant is the token's own (never a header or path). Client secrets move from env-var names
(`SESAME_OAUTH__{TENANT}__GOOGLE_CLIENT_SECRET`) into envelope custody under the ADR-009 KEK; the platform operator
endpoints (10.4, 10.5) keep working for bootstrap and read the same store.

## Acceptance criteria

- [ ] `GET /tenant/oauth/{provider}` returns the configuration without the secret; `PUT` creates or updates it; the
      secret is write-only and sealed (AES-256-GCM, tenant and provider as associated data).
- [ ] Only tenant administrators (ADR-011 tenant authority) may write; another tenant's token is refused (RLS test).
- [ ] `TenantOAuthService::resolve` reads sealed secrets first and env vars only as a migration fallback, logged once
      at start-up; the fallback is removed once pp and production are migrated.
- [ ] Redirect URIs are exact-match, https only, and include Sesame's own social callback (story 17.19).
- [ ] Every change is audited (`tenant_oauth_changed`, actor, provider, config_version), never logging the secret.
- [ ] The runbook `docs/runbooks/google-social-oauth-credentials.md` describes the self-service path; the env-var
      path is marked legacy.
