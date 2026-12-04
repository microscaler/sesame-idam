# Story 17.20: Organisation SSO connection model and admin API

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 17.3, 10.22.

## Summary

`org_sso_connections` (protocol `oidc` | `saml`, status draft → testing → enabled | disabled, `require_for_domain`, `trust_idp_mfa`, sealed client secret) and `org_sso_links` ((connection, subject) → user), tenant-isolated by RLS. org-mgmt endpoints for organisation owners and admins (DESIGN-org-sso §5); the generated `POST /organizations/{org_id}/oidc-metadata` stub is removed from the spec or becomes the create call. SAML connections (17.8) use the same table.

## Acceptance criteria

- [ ] Owners and admins of the organisation only (ADR-011), never the platform key; RLS tests across tenants and organisations.
- [ ] Client secrets write-only, sealed with the envelope custody from 10.22.
- [ ] Issuer URLs: https only, no private or link-local addresses (the SSRF guard 17.9 also needs).
- [ ] Every lifecycle change audited; the stub answering an empty body is gone.
