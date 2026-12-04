# Story 17.19: Hosted social sign-in that resumes the authorization request

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 10.22.

## Summary

The hosted sign-in page offers "Continue with Google" (and Microsoft) when the client's tenant has the provider enabled. Google redirects back to **Sesame's** callback, not to the relying party; the callback verifies the provider's ID token, runs the MFA gate (`after_first_factor`, `amr: ["fed"]`), and resumes the pending `/oauth/authorize` request whose `request_id` rides in `state`, so the relying party's BFF receives an ordinary authorization code. This is ADR-014's "social entry points on the hosted surface"; relying parties never call `/auth/social/*` themselves. The resume path is shared with organisation SSO (17.21) and SAML (17.13).

## Acceptance criteria

- [ ] The hosted page shows provider buttons only for providers enabled for the client's tenant (no button, no 503).
- [ ] Sesame's callback URL is the only redirect URI the provider sees; `state` is single-use, bound to the browser and the pending authorization request, 10-minute expiry.
- [ ] Google: `email_verified` required; the account is found by the provider's stable subject (`social_accounts`), never by email alone after first link.
- [ ] Linking policy: an existing password account with the same verified email is linked only after the user also proves the existing account (password, passkey or emailed code) — written into ADR-008's recovery section; a new email creates an account when the client's sign-up policy is open.
- [ ] An account with a passkey or authenticator app, or in an organisation that requires one, completes the second step before any code is issued.
- [ ] The relying party receives a code; no token appears in any URL or page (ADR-014 conformance).
- [ ] pp: a PriceWhisperer test user signs in to the trader app with Google end to end.
