# Story 17.19: Hosted social sign-in that resumes the authorization request

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Built 2026-12-04 (hosted page: `lib/social.ts`, `/social/callback`; API: `GET /auth/social/providers`, `response_mode=json`
on `social_login`). Depends on: 10.22.

How it resumes: the hosted page keeps the issued `state` and the page it left from (which carries the pending
authorization request) in sessionStorage for that tab, refuses a return with any other state, posts the code to
`/auth/social/{provider}/callback`, and finishes exactly like a password sign-in (second step if needed, then
`/oauth/authorize/complete`). No change to the authorization server was needed.

## Summary

The hosted sign-in page offers "Continue with Google" (and Microsoft) when the client's tenant has the provider enabled. Google redirects back to **Sesame's** callback, not to the relying party; the callback verifies the provider's ID token, runs the MFA gate (`after_first_factor`, `amr: ["fed"]`), and resumes the pending `/oauth/authorize` request whose `request_id` rides in `state`, so the relying party's BFF receives an ordinary authorization code. This is ADR-014's "social entry points on the hosted surface"; relying parties never call `/auth/social/*` themselves. The resume path is shared with organisation SSO (17.21) and SAML (17.13).

## Acceptance criteria

- [x] The hosted page shows provider buttons only for providers enabled for the client's tenant (no button, no 503).
- [x] Sesame's callback URL is the only redirect URI the provider sees; `state` is single-use (Redis, server side) and
  bound to the tab that started it (sessionStorage), 10-minute expiry.
- [x] Google: `email_verified` required; the account is found by the provider's stable subject (`social_accounts`), never by email alone after first link.
- [ ] (first cut: refused with 409 `account_exists_link_required` and a message to sign in another way; linking from the
  security page is the follow-up) Linking policy: an existing password account with the same verified email is linked only after the user also proves the existing account (password, passkey or emailed code) — written into ADR-008's recovery section; a new email creates an account when the client's sign-up policy is open.
- [x] An account with a passkey or authenticator app, or in an organisation that requires one, completes the second step before any code is issued.
- [x] The relying party receives a code; no token appears in any URL or page (ADR-014 conformance).
- [ ] pp: a PriceWhisperer test user signs in to the trader app with Google end to end.
