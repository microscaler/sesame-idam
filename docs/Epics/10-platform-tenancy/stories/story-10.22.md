# Story 10.22: Tenant self-service social sign-in providers (Task 33)

## Epic

[10-platform-tenancy](../README.md) · [ADR-011](../../../ADR-011-platform-tenant-authority-separation.md) ·
[DESIGN-org-sso §5](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Built 2026-12-04 (`tenant_oauth_get`/`tenant_oauth_set`, migration `20261204100000_tenant_oauth_sealed_secret`, BDD
`tenant_oauth_custody`). Prerequisite for hosted Google sign-in (story 17.19) and organisation OIDC SSO
(Epic 17 track G).

## Summary

A tenant administrator configures the tenant's own Google (and Microsoft) app without the platform: client id, client
secret and allowed redirect URIs, through `GET/POST /tenant/oauth/{provider}` (a new secret is the rotation), authorised by a
bearer token whose tenant is the token's own (never a header or path); a PUT is a full replacement of the
non-secret fields. Client secrets move from env-var names
(`SESAME_OAUTH__{TENANT}__GOOGLE_CLIENT_SECRET`) into envelope custody under the ADR-009 KEK; the platform operator
endpoints (10.4, 10.5) keep working for bootstrap and read the same store.

## Acceptance criteria

- [x] `GET /tenant/oauth/{provider}` returns the configuration without the secret; `POST` creates or updates it; the
      secret is write-only and sealed (ADR-009 envelope: AES-256-GCM under a per-secret data key wrapped by the KEK).
      Not bound to the row by associated data, like the SMS credentials; a swapped secret only breaks that tenant's
      own sign-in.
- [x] Only tenant administrators (ADR-011 tenant authority) may write; another tenant's token is refused (RLS test).
- [x] `TenantOAuthService::resolve` reads the sealed secret first and the named env var only for configurations made
      the old way; the env path goes once pp and production have none left.
- [x] Redirect URIs are exact-match, https only (http for localhost), 1-10, no fragment; the hosted page's callback is
      `<SESAME_AUTH_PUBLIC_URL>/social/callback` (story 17.19).
- [x] Every change is audited (`tenant_config_changed`, WARN, actor, provider, whether the secret changed), never the
      secret.
- [ ] The runbook `docs/runbooks/google-social-oauth-credentials.md` describes the self-service path; the env-var
      path is marked legacy.
