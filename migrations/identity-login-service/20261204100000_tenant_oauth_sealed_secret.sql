-- Story 10.22 (Task 33, ADR-011): a tenant's own social sign-in app, configured by the tenant's administrators. The
-- client secret is sealed under the tenant-credential KEK (ADR-009 envelope: per-secret data key wrapped by the KEK)
-- instead of read from an environment variable the platform names. `secret_env_key` stays for configurations made the
-- old way; it is empty for sealed ones.
ALTER TABLE sesame_idam.tenant_oauth_providers
    ADD COLUMN IF NOT EXISTS client_secret_ciphertext TEXT,
    ADD COLUMN IF NOT EXISTS client_secret_nonce TEXT,
    ADD COLUMN IF NOT EXISTS client_secret_dek_wrapped TEXT;
