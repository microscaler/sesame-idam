# Story 17.22: Identifier-first SSO discovery and domain enforcement

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 17.21 (shared with 17.15).

## Summary

The hosted page asks for the email first, calls `/auth/sso/discover`, and sends users of a domain with an enabled connection to their IdP; the relying party may pass `login_hint`/`org`. With `require_for_domain` on, password and emailed-code sign-in are refused for that domain except for the organisation's owners (break-glass).

## Acceptance criteria

- [ ] No discovery result leaks whether an account exists.
- [ ] `require_for_domain` refuses password, emailed code and magic link for the domain; owners keep password and passkey.
- [ ] Passkey (username-less) sign-in still works for members whose organisation does not require SSO.
