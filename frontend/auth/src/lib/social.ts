/**
 * Social sign-in on the hosted page (story 17.19).
 *
 * The provider returns the browser to this page's own `/social/callback`, not to the application. Before leaving, the
 * page keeps (sessionStorage, this tab only) the state Sesame issued and the sign-in page it left from, which carries the
 * application's pending authorization request. On return the state must match - a return this tab did not start is
 * refused (login CSRF) - and the sign-in continues on that request, so the application receives an ordinary code.
 */

const KEY = 'sesame.social.pending';
/** A provider round trip that takes longer than this is abandoned. */
const MAX_AGE_MS = 10 * 60 * 1000;

export interface PendingSocial {
  provider: string;
  state: string;
  /** The sign-in page (path and query) the user left from. */
  returnTo: string;
  startedAt: number;
  /** `connect`: a signed-in account connecting the provider to itself (the return offers to drop the password). */
  mode?: 'signin' | 'connect';
}

export const callbackUrl = (): string => `${window.location.origin}/social/callback`;

export const PROVIDER_LABEL: Record<string, string> = { google: 'Google', microsoft: 'Microsoft' };

export function savePending(p: PendingSocial): void {
  try {
    sessionStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    /* storage unavailable: the return is refused as unknown, which is safe */
  }
}

/** The pending sign-in, removed as it is read: a state is used once. */
export function takePending(): PendingSocial | null {
  try {
    const raw = sessionStorage.getItem(KEY);
    sessionStorage.removeItem(KEY);
    if (!raw) return null;
    const p = JSON.parse(raw) as PendingSocial;
    if (typeof p.state !== 'string' || typeof p.provider !== 'string' || typeof p.returnTo !== 'string') return null;
    if (!p.returnTo.startsWith('/') || p.returnTo.startsWith('//')) return null;
    if (Date.now() - p.startedAt > MAX_AGE_MS) return null;
    return p;
  } catch {
    return null;
  }
}

/** What an error from the provider round trip means for the user. */
export function socialFailure(code: string, provider: string): string {
  const name = PROVIDER_LABEL[provider] ?? provider;
  switch (code) {
    case 'account_exists_link_required':
      return `You already have an account with this email. Sign in once below with your password, a passkey or an emailed code, and ${name} will be connected to it.`;
    case 'link_email_mismatch':
      return `That ${name} account uses a different email address from this account, so it was not connected.`;
    case 'provider_account_in_use':
      return `That ${name} account is already connected to another account.`;
    case 'email_not_verified':
      return `${name} has not verified this email address, so it cannot be used to sign in.`;
    case 'account_not_active':
      return 'This account is not active. Contact support.';
    case 'oauth_not_configured':
    case 'redirect_uri_not_allowed':
      return `Sign-in with ${name} is not available for this application.`;
    case 'access_denied':
      return `${name} sign-in was cancelled.`;
    default:
      return `Sign-in with ${name} did not complete. Try again, or use your email.`;
  }
}
