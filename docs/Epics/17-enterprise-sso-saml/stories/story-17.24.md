# Story 17.24: Live acceptance: Google Workspace and Entra ID

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 17.17, 17.23.

## Summary

A test organisation for each IdP, each holding a verified domain in pp, signs in to the PriceWhisperer trader app; JIT provisioning, linking, `require_for_domain` and `trust_idp_mfa` exercised; evidence recorded in this epic.

## Acceptance criteria

- [ ] Both IdPs sign in end to end in pp; tokens carry the organisation and honest `amr`/`acr`.
- [ ] A lapsed domain stops new provisioning; existing links keep working through GRACE and stop at REVOKED.
- [ ] Evidence (requests, tokens with secrets removed, audit events) recorded under Implementation evidence.
