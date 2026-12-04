# Story 17.21: OIDC connection sign-in

## Epic

[17-enterprise-sso-saml](../README.md) · track G · [DESIGN-org-sso](../../../DESIGN-org-sso.md) · audit [2026-12-04](../../../audit/passkeys-mfa-google-signin-2026-12-04.md)

## Status

Not started (added 2026-12-04). Depends on: 17.5, 17.19, 17.20.

## Summary

Sign-in through an organisation's OIDC IdP (Google Workspace, Entra ID first): code + PKCE to the IdP, Sesame's callback, discovery and JWKS fetched through the egress-guarded client, ID token verified (signature, iss, aud, nonce, exp, `email_verified`), link by (connection, sub) or just-in-time provision into the organisation through a VERIFIED domain only, then the MFA gate (`trust_idp_mfa` per connection, DESIGN-org-sso §6) and the 17.19 resume path.

## Acceptance criteria

- [ ] Only a domain in state VERIFIED routes or provisions (17.5 must be live first); GRACE binds nothing new.
- [ ] Existing links follow the IdP subject, never the email.
- [ ] `amr: ["fed"]`, `aal1` by default; `fed mfa`/`aal2` only when the connection trusts IdP MFA and the ID token reports it; never phishing-resistant.
- [ ] pp egress from identity-login to arbitrary IdPs is allowed by policy (gcp-infrastructure) and refused for private ranges.
