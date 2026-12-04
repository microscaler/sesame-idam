// node --experimental-strip-types --test src/lib/social.test.mjs   (pnpm --filter @sesame/auth test)
import assert from 'node:assert/strict';
import { test } from 'node:test';

const store = new Map();
globalThis.sessionStorage = {
  getItem: (k) => (store.has(k) ? store.get(k) : null),
  setItem: (k, v) => store.set(k, String(v)),
  removeItem: (k) => store.delete(k),
};

const { savePending, socialFailure, takePending } = await import('./social.ts');

const pending = (over = {}) => ({
  provider: 'google',
  state: 's1',
  returnTo: '/authorize?request_id=r1&tenant=pricewhisperer&client_id=c1',
  startedAt: Date.now(),
  ...over,
});

test('a pending sign-in is read once', () => {
  savePending(pending());
  assert.equal(takePending()?.state, 's1');
  assert.equal(takePending(), null);
});

test('a stale, foreign or malformed pending sign-in is refused', () => {
  savePending(pending({ startedAt: Date.now() - 11 * 60 * 1000 }));
  assert.equal(takePending(), null);
  savePending(pending({ returnTo: 'https://evil.example/authorize' }));
  assert.equal(takePending(), null);
  savePending(pending({ returnTo: '//evil.example/authorize' }));
  assert.equal(takePending(), null);
  sessionStorage.setItem('sesame.social.pending', '{not json');
  assert.equal(takePending(), null);
});

test('errors read as what the user can do', () => {
  assert.match(socialFailure('account_exists_link_required', 'google'), /already have an account/);
  assert.match(socialFailure('link_email_mismatch', 'google'), /different email/);
  assert.match(socialFailure('access_denied', 'google'), /cancelled/);
  assert.match(socialFailure('something_else', 'google'), /Google did not complete|with Google did not complete/);
});
