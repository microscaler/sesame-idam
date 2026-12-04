# Story 17.23: Connection test, enablement and administration

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 17.20, 17.21.

## Summary

Admins run a test sign-in (their own account only) before enabling; `GET …/setup` shows what to paste into the IdP (redirect URI, or ACS and SP metadata for SAML). Administration in Sesame's tenant console, and through the relying party: PriceWhisperer's Team settings via the trader BFF (PW EPIC-31 US_31_20).

## Acceptance criteria

- [ ] A connection cannot be enabled before a successful test sign-in.
- [ ] Setup details are copyable and match what the callback accepts.
- [ ] The relying-party admin path uses org-mgmt with the caller's own token (no platform or service key).
