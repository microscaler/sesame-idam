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
- [x] Linking (4 Dec 2026, `services/social_link.rs`): a Google sign-in that meets an existing account with the same
  address answers 409 with a single-use ticket; the hosted page asks the user to sign in once another way and redeems
  it (`POST /auth/social/link`, only that account). Password accounts on Gmail or a Google Workspace domain (MX at
  Google) are offered "Sign in with Google next time?" after a password sign-in (`GET /auth/social/suggest`, "Not
  now" holds it back 30 days); connecting runs the provider round trip bound to the signed-in account and links only
  when Google's verified address is the account's. After connecting, "Stop using a password"
  (`POST /auth/password/remove`, recent sign-in, a connected provider required) makes the password unusable; the
  reset email can set one again. Both changes are audited and emailed.
- [x] An account with a passkey or authenticator app, or in an organisation that requires one, completes the second step before any code is issued.
- [x] The relying party receives a code; no token appears in any URL or page (ADR-014 conformance).
- [ ] pp: a PriceWhisperer test user signs in to the trader app with Google end to end.
