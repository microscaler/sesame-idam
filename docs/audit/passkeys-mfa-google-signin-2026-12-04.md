# Audit: passkeys, two-factor enforcement and Google sign-in — 2026-12-04

Scope: what Sesame and PriceWhisperer actually do today for passkeys and second factors (and who can be made to use
them), and how far Sesame is from letting a tenant's individual users, and a tenant's organisations, sign in with
Google. Read from the code on `main` (sesame-idam `23d9b53f`, PriceWhisperer `fb16e223`, gcp-infrastructure `main`)
and checked against pre-production (`*.pp.pricewhisperer.ai`).

Epics updated with the outcome: [Epic 10](../Epics/10-platform-tenancy/README.md) (story 10.22),
[Epic 17](../Epics/17-enterprise-sso-saml/README.md) (track G), [story 6.3](../Epics/06-delegation-act/stories/story-6.3.md),
and PriceWhisperer EPIC-31 (`docs/Epics/EPIC-31/IDENTITY-PLANE.md`, US_31_05 and US_31_16–20).

## Summary

| Capability | Sesame | Live in pp | PriceWhisperer |
|---|---|---|---|
| Passkeys (WebAuthn), username-less and as a second step | Built (ADR-008, DESIGN-mfa-passkeys) | Yes — RP ID `pp.pricewhisperer.ai`, "Sign in with a passkey" on the hosted page | No way to reach the security page from the app |
| Authenticator app (TOTP), recovery codes | Built | Yes | Same |
| Truthful `amr` / `acr` / `auth_time` in every token | Built | Yes | Nothing reads them |
| Organisation policy `require_method` = none / mfa / passkey | Built (org-mgmt `GET/PUT /organizations/{org}/auth-policy`) | Yes (API only) | Desk owners cannot set it: no BFF route, no UI |
| Tenant-wide or role-based requirement (e.g. all staff, paid plans) | Not built (DESIGN-mfa-passkeys §7.4) | — | Staff portal accounts are not required to use a second factor |
| Resource-side assurance (a route demands `aal2`) | Not built (BRRTRouter DESIGN-route-auth-assurance: PROPOSED) | — | — |
| Step-up at `/oauth/authorize` (`acr_values`, `max_age`, RFC 9470) | Not built (§7.3) | — | — |
| Dedicated KEK for TOTP secrets | Not built — sealed under `SMS_CREDENTIAL_KEK` (§7.2) | — | — |
| Forced-enrolment race (password holder enrols their own factor) | Open (§7.1); the user is emailed | — | — |
| Google sign-in for a tenant's individual users | Built for clients calling `/auth/social/*` themselves; **not on the hosted page** | **No** — no `SESAME_OAUTH__PRICEWHISPERER__GOOGLE_*` credentials | Trader and portal sign in only through the hosted page, which has no Google button |
| Tenant self-service for its Google app (ADR-011) | **Not built** — operator key only, client secret read from env vars (Task 33) | — | — |
| An organisation's own Google Workspace (OIDC) | **Not built** — `set_oidc_idp_metadata` is an empty generated stub | — | — |
| An organisation's IdP over SAML (Epic 17) | Domains done (17.1, 17.3, 17.4); `dns-probe` and `saml-verifier` services built, **not deployed**; connections, ACS, JIT, UI not started | No | — |

**Bottom line.** Passkeys and authenticator apps are real and running in pp, and an organisation *can* require them —
but only by calling Sesame's API; nothing in PriceWhisperer lets a person enrol, or a desk owner or the platform require
it. Google sign-in exists as a building block for clients that broker it themselves; since the move to the hosted
sign-in (ADR-014, PW US_34_08) that path is not offered anywhere, no Google app is configured for the PriceWhisperer
tenant, and a tenant cannot configure its own. Per-organisation Google (Workspace) sign-in is designed
(DESIGN-org-sso, piece B) but not started.

## 1. Passkeys and second factors

### What is built and live

* Every first factor ends in `services::mfa::after_first_factor`; no token exists until the gate says so (password,
  emailed code, magic link, SMS and **social** first factors all go through it, so a Google sign-in for an account with
  a passkey still asks for it).
* Hosted surfaces: second step (`SecondStep.tsx`), forced enrolment (`Enroll.tsx`), recovery codes, and the security
  page at `/account/security?tenant=&client_id=` (passkeys, authenticator app, recovery codes), behind a 15-minute
  security session that needs a recent sign-in.
* pp configuration (gcp-infrastructure `scripts/sesame-pp-apps-gen.py`): `SESAME_WEBAUTHN_RP_ID=pp.pricewhisperer.ai`,
  origins `https://sesame-idam.pp.pricewhisperer.ai`. Exercised in pp (fixes `3c8b9497`, `7fc574f0`).
* Support reset: `POST /admin/users/{id}/mfa/disable`, audited and emailed.

### Gaps

1. **No way in from PriceWhisperer.** Neither the trader app nor the platform portal links to the security page, so a
   user who did not stumble on it cannot add a passkey. The page needs `tenant` and `client_id`; the BFF knows its
   client id, so a BFF route (`/auth/security` → 302 to the hosted page) keeps the client id out of the SPA.
2. **Policy is API-only.** `org_auth_policies` is set through org-mgmt; the trader BFF's team routes do not proxy it
   and the Team settings page has no control. A desk owner cannot say "everyone on this desk uses a passkey".
3. **No requirement above the organisation.** Retail users have no organisation, and PriceWhisperer staff are not
   required to use a second factor for the platform portal (which can read every customer's support tickets,
   billing and logs). Two ways, not exclusive:
   * a tenant/role rule in the policy lookup (Sesame: "accounts holding role X must have method Y"), so the gate
     forces enrolment at the next sign-in;
   * resource-side: the platformBFF refuses tokens below `aal2` (BRRTRouter route assurance is only PROPOSED; the BFF
     can check `acr` itself in its request hook meanwhile).
4. **Step-up** for high-consequence actions (live-broker orders, changing payout or broker credentials, org owner
   transfer) has no mechanism: `acr_values`/`max_age` are not accepted at `/oauth/authorize`.
5. **Open decisions** from DESIGN-mfa-passkeys §7 are still open: enrolment race (1), dedicated `MFA_SECRET_KEK` (2),
   retail default (4).

## 2. Google sign-in for a tenant's individual users

### What exists

* `GET /auth/social/{provider}/login` + `POST /auth/social/{provider}/callback` (identity-login-service), Google and
  Microsoft, keyed by the client's tenant (`TenantOAuthService::resolve`), redirect URIs allow-listed per tenant, the
  MFA gate applied after the callback, `amr: ["fed"]`.
* Configuration: `tenant_oauth_providers` rows via the **platform operator key** only
  (`PUT /platform/tenants/{slug}/oauth/{provider}`, Epic 10 stories 10.4–10.5); the client id and secret come from env
  vars `SESAME_OAUTH__{TENANT}__GOOGLE_CLIENT_ID|SECRET` on identity-login-service. Runbook:
  `docs/runbooks/google-social-oauth-credentials.md`.

### Why nobody can use it today

1. **The hosted page has no social entry point.** `frontend/auth` SignIn offers email, passkey and emailed code only.
   The callback returns tokens to whoever called it (the old "product BFF receives the Google redirect" flow); it does
   not resume a pending `/oauth/authorize` request. ADR-014 §4 lists "social and SAML entry points on the hosted
   surface" as still to do, and its conformance rules forbid relying parties from calling `/auth/social/*`
   themselves. So for PriceWhisperer (US_34_08: every method through the hosted page) Google needs: a button on the
   hosted page, Sesame's own callback URL registered with Google, and the callback resuming the authorization request
   (the `request_id` riding in `state`) so the trader BFF receives an ordinary code. The same resume path is what
   organisation SSO needs (DESIGN-org-sso §4), so it is built once.
2. **No Google app in pp.** No `SESAME_OAUTH__PRICEWHISPERER__GOOGLE_*` anywhere in gcp-infrastructure, and no
   `tenant_oauth_providers` configuration step in the pp GitOps flow.
3. **Secrets in env vars, operator-only (Task 33, ADR-011 violation).** A tenant cannot bring its own Google app, and
   adding one means a platform deploy. DESIGN-org-sso §5 sizes the fix at 2–3 days: `/tenant/oauth/{provider}`
   GET/PUT/rotate for tenant admins, client secrets in envelope custody (the ADR-009 KEK).
4. **Account linking policy** for an existing password account with the same verified email is not written down
   (EPIC-31 US_31_05 asked for one). Linking must require the Google `email_verified` claim and, for an account that
   has a second factor, still run the gate.

## 3. Google for an organisation (Google Workspace)

* **OIDC (DESIGN-org-sso piece B)**: not built. `POST /organizations/{org}/oidc-metadata` is an empty generated stub;
  there is no `org_sso_connections` table. Recommended first IdPs are Google Workspace and Entra ID (both OIDC).
  Estimate in the design: ≈ 3–4 weeks including Task 33, egress/SSRF guard, the hosted discovery and resume path, and
  the admin API and UI.
* **SAML (Epic 17)**: domain proof done (17.1, 17.3, 17.4); `dns-probe` (17.2) and `saml-verifier` (17.6) built, the
  verifier relocked to the current BRRTRouter and building in CI (`6c067e68`, `c0964526`), neither deployed (no
  manifests in `clusters/hub/apps/pp/sesame-idam`). Daily re-verification (17.5) not built — required before any
  routing or just-in-time provisioning relies on a verified domain.
* **Decisions still open** (DESIGN-org-sso §9): OIDC before SAML; first IdPs; `trust_idp_mfa` default;
  `require_for_domain` in the first cut; where PriceWhisperer exposes setup (trader Team settings via the BFF, the
  tenant console, or both).

## 4. Recommended order

1. **Hosted Google for individuals** (fastest visible win): Task 33 (story 10.22) → hosted social entry + authorize
   resume (story 17.19) → pp Google app and tenant config via GitOps (PW US_31_19).
2. **Make second factors reachable and enforceable in PriceWhisperer**: security page link (US_31_16), desk policy in
   Team settings (US_31_17), staff must use a passkey for the platform portal (US_31_18).
3. **Organisation Google Workspace over OIDC** (Epic 17 track G, 17.20–17.24; PW US_31_20), reusing 1's resume path.
4. **SAML** (rest of Epic 17) on the same connection model; step-up (story 6.3) when the first high-consequence action
   (live-broker orders) needs it.
