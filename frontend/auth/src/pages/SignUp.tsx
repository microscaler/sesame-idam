import { createSignal, Show } from 'solid-js';
import { Button, Card, Field } from '@sesame/shared';
import { AuthError, register } from '../lib/api';
import type { TokenResponse } from '../lib/api';

/** The service's own rule (identity-login-service `validate_password_strength`, RegisterRequest minLength). */
const MIN_PASSWORD = 8;

export interface SignUpProps {
  tenantId: string;
  /** The registered client of the sign-in request: it names the tenant the account is created in. */
  clientId: string;
  tenantName?: string;
  /** The new account's tokens: the page finishes the same sign-in request a sign-in would. */
  onAuthenticated: (tokens: TokenResponse) => void;
  /** Back to signing in with an existing account (the same request). */
  onSignIn: () => void;
}

/**
 * Hosted sign-up (3 Dec 2026): a new user creates an account inside the application's own sign-in request, so the
 * application gets them back signed in, exactly as after a sign-in. `POST /auth/register` binds the account to the
 * request's client (and with it the tenant) and answers tokens; the page then completes the request.
 *
 * Shown only where the deployment opens it (`/config.json` `signUp: "open"`). Unlike the sign-in sends, registration
 * does say when an email is taken: the API answers `email_in_use`, and the user needs to know to sign in instead.
 */
export function SignUp(props: SignUpProps) {
  const [firstName, setFirstName] = createSignal('');
  const [lastName, setLastName] = createSignal('');
  const [email, setEmail] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [confirm, setConfirm] = createSignal('');
  const [error, setError] = createSignal('');
  const [taken, setTaken] = createSignal(false);
  const [busy, setBusy] = createSignal(false);

  const mismatch = () => confirm().length > 0 && password() !== confirm();
  const short = () => password().length > 0 && password().length < MIN_PASSWORD;
  const ready = () =>
    !!email().trim() && password().length >= MIN_PASSWORD && password() === confirm() && !busy();

  const submit = async () => {
    setBusy(true);
    setError('');
    setTaken(false);
    try {
      const tokens = await register(props.tenantId, props.clientId, {
        email: email().trim(),
        password: password(),
        first_name: firstName().trim() || null,
        last_name: lastName().trim() || null,
      });
      props.onAuthenticated(tokens);
    } catch (e) {
      if (e instanceof AuthError && e.code === 'email_in_use') {
        setTaken(true);
        setError('An account with this email already exists.');
      } else if (e instanceof AuthError && e.code === 'invalid_client') {
        setError('This application does not accept new accounts. Go back to the application and start again.');
      } else if (e instanceof AuthError && e.code !== 'request_failed') {
        setError(e.message);
      } else {
        setError('Your account could not be created. Check the details and try again.');
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={props.tenantName ? `Create your ${props.tenantName} account` : 'Create your account'}
      subtitle="You'll be signed in as soon as it's created."
    >
      <Show when={error()}>
        <div class="mb-4 rounded-lg bg-error-50 px-4 py-3 text-theme-sm text-error-700" role="alert">
          {error()}
          <Show when={taken()}>
            {' '}
            <button type="button" class="underline" onClick={() => props.onSignIn()}>
              Sign in instead
            </button>
          </Show>
        </div>
      </Show>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (ready()) void submit();
        }}
      >
        <div class="grid grid-cols-1 gap-x-3 sm:grid-cols-2">
          <Field
            label="First name"
            autocomplete="given-name"
            maxlength={100}
            value={firstName()}
            onInput={(e) => setFirstName(e.currentTarget.value)}
          />
          <Field
            label="Last name"
            autocomplete="family-name"
            maxlength={100}
            value={lastName()}
            onInput={(e) => setLastName(e.currentTarget.value)}
          />
        </div>
        <Field
          label="Email"
          type="email"
          autocomplete="email"
          required
          value={email()}
          onInput={(e) => setEmail(e.currentTarget.value)}
        />
        <Field
          label="Password"
          type="password"
          autocomplete="new-password"
          required
          maxlength={128}
          value={password()}
          onInput={(e) => setPassword(e.currentTarget.value)}
          hint={`At least ${MIN_PASSWORD} characters.`}
          error={short() ? `Use at least ${MIN_PASSWORD} characters` : undefined}
        />
        <Field
          label="Confirm password"
          type="password"
          autocomplete="new-password"
          required
          value={confirm()}
          onInput={(e) => setConfirm(e.currentTarget.value)}
          error={mismatch() ? 'Passwords do not match' : undefined}
        />
        <Button type="submit" full loading={busy()} disabled={!ready()}>
          Create account
        </Button>
      </form>
      <p class="mt-4 text-center text-theme-sm text-gray-500">
        Already have an account?{' '}
        <button type="button" class="underline hover:text-gray-700" onClick={() => props.onSignIn()}>
          Sign in
        </button>
      </p>
    </Card>
  );
}
