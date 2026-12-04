import { createResource, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { applyTenantTheme, runtimeConfig } from '@sesame/shared';
import { SignIn } from './pages/SignIn';
import { ResetPassword } from './pages/ResetPassword';
import { Security } from './pages/Security';
import { SignUp } from './pages/SignUp';
import {
  AuthError,
  completeOidcAuthorize,
  isChallenge,
  mintSessionCode,
  passwordRemove,
  socialCallback,
  socialConnect,
  socialLink,
  socialProviders,
  socialSuggest,
  socialSuggestDismiss,
  tokenMethods,
  verifyMagicLink,
} from './lib/api';
import { callbackUrl, PROVIDER_LABEL, savePending, socialFailure, takePending } from './lib/social';
import { Button, Card } from '@sesame/shared';
import type { MfaChallenge, TokenResponse } from './lib/api';
import { decide, fetchAuthorizeStatus, restartTarget } from './lib/oidcRequest';

/**
 * Hosted auth surface shell (ADR-010 + OIDC authorize/complete).
 *
 * Routes (query-driven):
 *   /authorize?request_id=&tenant=&client_id=     → OIDC hosted login
 *   /authorize?tenant=&redirect_uri=&state=       → ADR-010 session-code handoff
 *   /verify-magic?tenant=&token=&state=           → magic-link "click"
 *   /account/security?tenant=&client_id=          → sign-in security (passkeys, authenticator app, recovery codes)
 *   /social/callback?code=&state=                 → a provider (Google) returning; continues the page it left from
 *
 * OIDC path: after password/OTP, POST /oauth/authorize/complete and follow the
 * 302 to the registered RP redirect with `code` + `state`.
 * ADR-010 path: mint session code and return to `redirect_uri`.
 */
/**
 * What a failed handoff means for the user. An OIDC sign-in request lives for 30 minutes and is used once. When the
 * application registered a sign-in start (`initiate_login_uri`) the page restarts there instead (lib/oidcRequest.ts);
 * this message is for applications that did not.
 */
function handoffFailure(e: unknown): string {
  const code = e instanceof AuthError ? e.code : '';
  if (code === 'invalid_request') {
    return 'Signed in, but this sign-in request has expired or was already used. Go back to the application and sign in again.';
  }
  if (code === 'temporarily_unavailable') {
    return 'Signed in, but the sign-in service is briefly unavailable. Go back to the application and try again in a moment.';
  }
  return 'Signed in, but the handoff to the application failed.';
}

export function App() {
  // Story 17.19: a provider returns here with its code; the page the sign-in left from (its request, tenant and client)
  // was kept for this tab (lib/social.ts) and this page continues as that one.
  const isSocialReturn = window.location.pathname === '/social/callback';
  const providerReturn = new URLSearchParams(window.location.search);
  const pendingSocial = isSocialReturn ? takePending() : null;
  const resumed = pendingSocial ? new URL(pendingSocial.returnTo, window.location.origin) : null;
  const params = resumed ? resumed.searchParams : new URLSearchParams(window.location.search);
  const requestId = params.get('request_id') ?? '';
  // The request names its tenant and client; a deployment may set defaults in /config.json. Never a built-in one.
  const tenantId = params.get('tenant') ?? runtimeConfig().defaultTenant ?? '';
  const clientId = params.get('client_id') ?? runtimeConfig().defaultClientId ?? '';
  const redirectUri = params.get('redirect_uri') ?? '';
  const state = params.get('state') ?? '';
  const magicToken = params.get('token');
  const path = resumed ? resumed.pathname : window.location.pathname;
  const isReset = path.includes('reset-password') || path.includes('forgot-password');
  const isSecurity = path.includes('account/security');
  const isOidc = requestId.length > 0;
  // The request this page serves, carried by every link that leaves it and comes back (forgot password, "Back to sign
  // in"): a link that drops it strands the user on "this sign-in link is incomplete".
  const carried = new URLSearchParams();
  if (requestId) carried.set('request_id', requestId);
  if (tenantId) carried.set('tenant', tenantId);
  if (params.get('client_id')) carried.set('client_id', clientId);
  if (redirectUri) carried.set('redirect_uri', redirectUri);
  if (state) carried.set('state', state);
  const signInHref = `/authorize?${carried.toString()}`;
  const forgotHref = `/forgot-password?${carried.toString()}`;
  // A visit with no request at all (the host typed in, a bookmark): the tenant's application starts one and comes back.
  const home = restartTarget(runtimeConfig().homeUrl);
  const bareVisit =
    !isOidc && !redirectUri && !isReset && !isSecurity && !path.includes('verify-magic') && !params.get('client_id');
  const goHome = bareVisit && home ? home : null;
  const signUpOpen = runtimeConfig().signUp === 'open';
  const [screen, setScreen] = createSignal<'signin' | 'signup'>(
    signUpOpen && params.get('screen') === 'signup' ? 'signup' : 'signin',
  );
  // A magic link whose account has a second factor: the sign-in continues with its second step (ADR-008).
  const [magicChallenge, setMagicChallenge] = createSignal<MfaChallenge | undefined>();

  const [socialError, setSocialError] = createSignal('');
  // Moving password accounts onto Google (social_link.rs): a ticket from a Google sign-in that met this account, the
  // offer after a password sign-in, and the "connected" step that offers to drop the password.
  let linkToken: string | null = null;
  type Interstitial =
    | { kind: 'offer'; provider: string; reason: string | null; tokens: TokenResponse }
    | { kind: 'connected'; provider: string; tokens: TokenResponse };
  const [interstitial, setInterstitial] = createSignal<Interstitial | null>(null);
  const [interstitialBusy, setInterstitialBusy] = createSignal(false);
  const [interstitialError, setInterstitialError] = createSignal('');
  const [providers] = createResource(
    () => (clientId && !isReset && !isSecurity ? clientId : false),
    (id) => socialProviders(id),
  );

  const [status, setStatus] = createSignal<'ready' | 'verifying' | 'leaving' | 'error'>(
    isSocialReturn && !pendingSocial
      ? 'error'
      : goHome
      ? 'leaving'
      : pendingSocial && tenantId && clientId
      ? 'verifying'
      : !tenantId || (!isReset && !clientId)
      ? 'error'
      : path.includes('verify-magic') && magicToken
        ? 'verifying'
        : 'ready',
  );
  const [error, setError] = createSignal(
    isSocialReturn && !pendingSocial
      ? 'This sign-in was not started on this page, or took too long. Go back to the application and sign in again.'
      : !tenantId || (!isReset && !clientId)
      ? 'This sign-in link is incomplete: it does not name the application. Start again from the application.'
      : '',
  );

  // OIDC: never leave the user on a request that can no longer complete (lib/oidcRequest.ts). Checked on load, when the
  // tab is shown again, and when the request is due to expire; an expired one goes straight to the application's
  // registered sign-in start, which begins a fresh request and comes back here.
  let leaving = false;
  let recheckTimer: number | undefined;
  let lastCheck = 0;
  const restartAt = (to: string) => {
    leaving = true;
    window.clearTimeout(recheckTimer);
    window.location.replace(to);
  };
  const checkRequest = async (force = false): Promise<void> => {
    if (!isOidc || leaving || status() !== 'ready') return;
    const now = Date.now();
    if (!force && now - lastCheck < 5_000) return;
    lastCheck = now;
    const check = decide(await fetchAuthorizeStatus(requestId, clientId));
    if (leaving || status() !== 'ready') return;
    if (check.kind === 'restart') {
      restartAt(check.to);
    } else if (check.kind === 'expired') {
      setError('This sign-in request has expired. Go back to the application and sign in again.');
      setStatus('error');
    } else if (check.kind === 'ok') {
      window.clearTimeout(recheckTimer);
      recheckTimer = window.setTimeout(() => void checkRequest(true), check.recheckInMs);
    }
  };
  const onShown = () => {
    if (document.visibilityState === 'visible') void checkRequest();
  };

  onMount(async () => {
    applyTenantTheme({ displayName: tenantId });
    if (goHome) {
      window.location.replace(goHome);
      return;
    }

    if (isOidc) {
      document.addEventListener('visibilitychange', onShown);
      window.addEventListener('focus', onShown);
      window.addEventListener('pageshow', onShown);
      onCleanup(() => {
        document.removeEventListener('visibilitychange', onShown);
        window.removeEventListener('focus', onShown);
        window.removeEventListener('pageshow', onShown);
        window.clearTimeout(recheckTimer);
      });
      void checkRequest(true);
    }

    if (status() === 'verifying' && pendingSocial) {
      // the code is single-use: a reload must not post it again
      window.history.replaceState(null, '', pendingSocial.returnTo);
      const provider = pendingSocial.provider;
      const providerError = providerReturn.get('error');
      if (providerError) {
        setSocialError(socialFailure(providerError, provider));
        setStatus('ready');
        return;
      }
      const code = providerReturn.get('code') ?? '';
      const returnedState = providerReturn.get('state') ?? '';
      if (!code || returnedState !== pendingSocial.state) {
        setSocialError(socialFailure('invalid_state', provider));
        setStatus('ready');
        return;
      }
      try {
        const result = await socialCallback(tenantId, provider, code, returnedState, callbackUrl());
        if (isChallenge(result)) {
          setMagicChallenge(result);
          setStatus('ready');
          return;
        }
        void complete(result);
      } catch (e) {
        const code = e instanceof AuthError ? e.code : 'request_failed';
        // the address has an account already: sign in to it once here, then the ticket connects the provider
        if (code === 'account_exists_link_required' && e instanceof AuthError && typeof e.data.link_token === 'string') {
          linkToken = e.data.link_token;
        }
        setSocialError(socialFailure(code, provider));
        setStatus('ready');
      }
      return;
    }

    if (status() === 'verifying' && magicToken) {
      try {
        const result = await verifyMagicLink(tenantId, magicToken);
        if (isChallenge(result)) {
          setMagicChallenge(result);
          setStatus('ready');
          return;
        }
        void complete(result);
      } catch {
        setError('This sign-in link is invalid, expired, or already used.');
        setStatus('error');
      }
    }
  });

  /**
   * After a sign-in, before handing off to the application (social_link.rs): redeem a waiting ticket, show "connected"
   * after a connect round trip, or offer Google to a password sign-in of a Gmail or Workspace address. Anything that
   * fails here is skipped: it never stands between the user and the application.
   */
  const complete = async (tokens: TokenResponse) => {
    if (linkToken) {
      const ticket = linkToken;
      linkToken = null;
      try {
        const { provider } = await socialLink(tenantId, tokens.access_token, ticket);
        setInterstitial({ kind: 'connected', provider, tokens });
        setStatus('ready');
        return;
      } catch {
        /* expired or already used: carry on */
      }
    }
    if (pendingSocial?.mode === 'connect' && !connectShown) {
      connectShown = true;
      setInterstitial({ kind: 'connected', provider: pendingSocial.provider, tokens });
      setStatus('ready');
      return;
    }
    if (!isSecurity && tokenMethods(tokens.access_token).includes('pwd')) {
      const offer = await socialSuggest(tenantId, tokens.access_token).catch(() => null);
      if (offer?.provider) {
        setInterstitial({ kind: 'offer', provider: offer.provider, reason: offer.reason, tokens });
        setStatus('ready');
        return;
      }
    }
    await handoff(tokens);
  };
  let connectShown = false;

  const connectProvider = async (provider: string, tokens: TokenResponse) => {
    setInterstitialBusy(true);
    setInterstitialError('');
    try {
      const { authorize_url, state: st } = await socialConnect(tenantId, tokens.access_token, provider, clientId, callbackUrl());
      savePending({
        provider,
        state: st,
        returnTo: (resumed ? resumed.pathname + resumed.search : window.location.pathname + window.location.search),
        startedAt: Date.now(),
        mode: 'connect',
      });
      window.location.assign(authorize_url);
    } catch (e) {
      setInterstitialError(e instanceof AuthError ? socialFailure(e.code, provider) : 'Could not start. Continue for now.');
      setInterstitialBusy(false);
    }
  };
  const notNow = async (tokens: TokenResponse) => {
    setInterstitialBusy(true);
    await socialSuggestDismiss(tenantId, tokens.access_token).catch(() => undefined);
    setInterstitial(null);
    await handoff(tokens);
  };
  const dropPassword = async (tokens: TokenResponse) => {
    setInterstitialBusy(true);
    setInterstitialError('');
    try {
      await passwordRemove(tenantId, tokens.access_token);
      setInterstitial(null);
      await handoff(tokens);
    } catch (e) {
      setInterstitialError(e instanceof AuthError ? e.message : 'Your password could not be removed. You can do it later.');
      setInterstitialBusy(false);
    }
  };
  const keepPassword = async (tokens: TokenResponse) => {
    setInterstitial(null);
    await handoff(tokens);
  };

  const handoff = async (tokens: TokenResponse) => {
    try {
      if (isOidc) {
        const { redirect } = await completeOidcAuthorize(
          tenantId,
          tokens.access_token,
          requestId,
        );
        if (!redirect) {
          throw new Error('missing redirect');
        }
        window.location.assign(redirect);
        return;
      }

      if (!redirectUri) {
        setError('Signed in, but no return destination was supplied.');
        setStatus('error');
        return;
      }
      const { code } = await mintSessionCode(
        tenantId,
        tokens.access_token,
        tokens.refresh_token,
        redirectUri,
      );
      const url = new URL(redirectUri);
      url.searchParams.set('code', code);
      if (state) url.searchParams.set('state', state);
      window.location.assign(url.toString());
    } catch (e) {
      // The request expired or was used while the user signed in: restart at the application when it registered a
      // sign-in start, rather than ending on a message.
      if (isOidc && e instanceof AuthError && e.code === 'invalid_request') {
        const check = decide(await fetchAuthorizeStatus(requestId, clientId));
        if (check.kind === 'restart') {
          restartAt(check.to);
          return;
        }
      }
      setError(handoffFailure(e));
      setStatus('error');
    }
  };

  return (
    <main class="flex min-h-screen items-center justify-center bg-gray-50 px-4 dark:bg-gray-950">
      <Show when={status() === 'ready' && isReset}>
        <ResetPassword
          tenantId={tenantId}
          clientId={clientId}
          signInHref={!isOidc && !redirectUri && home ? home : signInHref}
          token={path.includes('reset-password') ? (magicToken ?? undefined) : undefined}
        />
      </Show>
      <Show when={status() === 'ready' && isSecurity}>
        <Security tenantId={tenantId} clientId={clientId} />
      </Show>
      <Show when={interstitial()}>
        {(i) => (
          <Card
            title={
              i().kind === 'offer'
                ? `Sign in with ${PROVIDER_LABEL[i().provider] ?? i().provider} next time?`
                : `${PROVIDER_LABEL[i().provider] ?? i().provider} is connected`
            }
            subtitle={
              i().kind === 'offer'
                ? `Your email is ${(i() as { reason: string | null }).reason === 'workspace' ? 'a Google Workspace address' : 'a Gmail address'}. Connect it and you sign in with one click, without a password to remember.`
                : `You can now sign in with ${PROVIDER_LABEL[i().provider] ?? i().provider}. You no longer need a password: "Forgot your password?" can always set one again.`
            }
          >
            <Show when={interstitialError()}>
              <div class="mb-4 rounded-lg bg-error-50 px-4 py-3 text-theme-sm text-error-700" role="alert">{interstitialError()}</div>
            </Show>
            <Show
              when={i().kind === 'offer'}
              fallback={
                <div class="flex flex-col gap-2">
                  <Button full loading={interstitialBusy()} onClick={() => void dropPassword(i().tokens)}>
                    Stop using a password
                  </Button>
                  <Button variant="ghost" full disabled={interstitialBusy()} onClick={() => void keepPassword(i().tokens)}>
                    Keep my password too
                  </Button>
                </div>
              }
            >
              <div class="flex flex-col gap-2">
                <Button full loading={interstitialBusy()} onClick={() => void connectProvider(i().provider, i().tokens)}>
                  Connect {PROVIDER_LABEL[i().provider] ?? i().provider}
                </Button>
                <Button variant="ghost" full disabled={interstitialBusy()} onClick={() => void notNow(i().tokens)}>
                  Not now
                </Button>
              </div>
            </Show>
          </Card>
        )}
      </Show>
      <Show when={status() === 'ready' && !interstitial() && !isReset && !isSecurity && screen() === 'signin'}>
        <SignIn
          tenantId={tenantId}
          clientId={clientId}
          tenantName={tenantId}
          initialChallenge={magicChallenge()}
          initialError={socialError() || undefined}
          socialProviders={providers() ?? []}
          onAuthenticated={(t) => void complete(t)}
          forgotHref={forgotHref}
          magicLink={!isOidc}
          onSignUp={signUpOpen ? () => setScreen('signup') : undefined}
        />
      </Show>
      <Show when={status() === 'ready' && !interstitial() && !isReset && !isSecurity && screen() === 'signup'}>
        <SignUp
          tenantId={tenantId}
          clientId={clientId}
          tenantName={tenantId}
          onAuthenticated={(t) => void complete(t)}
          onSignIn={() => setScreen('signin')}
        />
      </Show>
      <Show when={status() === 'leaving'}>
        <p class="text-theme-sm text-gray-600 dark:text-gray-300">Opening the application…</p>
      </Show>
      <Show when={status() === 'verifying'}>
        <p class="text-theme-sm text-gray-600 dark:text-gray-300">Signing you in…</p>
      </Show>
      <Show when={status() === 'error'}>
        <div class="max-w-md rounded-2xl border border-gray-200 bg-white p-8 text-center shadow-theme-lg dark:border-gray-700 dark:bg-gray-900">
          <p class="text-theme-sm text-error-600">{error()}</p>
          <a
            href={isOidc || clientId || !home ? signInHref : home}
            class="mt-4 inline-block text-theme-sm text-brand-primary underline"
          >
            Back to sign in
          </a>
        </div>
      </Show>
    </main>
  );
}
