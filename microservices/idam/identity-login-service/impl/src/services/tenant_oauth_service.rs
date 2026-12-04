//! Tenant OAuth metadata + K8s/env secret resolution.

use chrono::Utc;
use lifeguard::active_model::ActiveModelTrait;
use lifeguard::{ColumnTrait, LifeError, LifeExecutor, LifeModelTrait};
use uuid::Uuid;

use crate::models::tenant_oauth_provider::{
    Column as OauthColumn, Entity as OauthEntity, TenantOAuthProviderRecord,
};
use crate::services::envelope::Sealed;
use crate::services::oauth::config::ProviderCredentials;
use crate::services::tenant_service::TenantService;

/// Resolved credentials for an OAuth handshake.
#[derive(Debug, Clone)]
pub struct ResolvedTenantOAuth {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uris: Vec<String>,
    pub config_version: i32,
}

pub struct TenantOAuthService;

impl TenantOAuthService {
    /// Load enabled OAuth config for a registered tenant+provider.
    ///
    /// Secrets are read from the env var named in `secret_env_key` (K8s → pod).
    pub fn resolve<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        exec: &E,
    ) -> Result<Option<ResolvedTenantOAuth>, LifeError> {
        // Caller must run `TenantService::require_active` first.
        let row = OauthEntity::find()
            .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
            .filter(OauthColumn::Provider.eq(provider.to_string()))
            .filter(OauthColumn::Enabled.eq(true))
            .find_one(exec)?;

        let Some(row) = row else {
            return Ok(None);
        };

        let client_id = if let Some(key) = row.client_id_env_key.as_deref() {
            std::env::var(key)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| row.client_id.clone())
        } else {
            row.client_id.clone()
        };

        let client_secret = secret_of(&row)?;

        let redirect_uris = row
            .redirect_uris
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();

        Ok(Some(ResolvedTenantOAuth {
            client_id,
            client_secret,
            redirect_uris,
            config_version: row.config_version,
        }))
    }

    /// Record a rotation event (secret updated in K8s out-of-band; version bumps here).
    pub fn record_rotation<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        rotated_by: &str,
        exec: &E,
    ) -> Result<i32, LifeError> {
        let row = OauthEntity::find()
            .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
            .filter(OauthColumn::Provider.eq(provider.to_string()))
            .find_one(exec)?
            .ok_or_else(|| LifeError::Other("oauth_config_not_found".to_string()))?;

        let new_version = row.config_version.saturating_add(1);
        let now = Utc::now();
        let mut record = TenantOAuthProviderRecord::new();
        record
            .set_id(row.id)
            .set_tenant_slug(row.tenant_slug.clone())
            .set_provider(row.provider.clone())
            .set_client_id(row.client_id.clone())
            .set_redirect_uris(row.redirect_uris.clone())
            .set_secret_env_key(row.secret_env_key.clone())
            .set_client_id_env_key(row.client_id_env_key.clone())
            .set_client_secret_ciphertext(row.client_secret_ciphertext.clone())
            .set_client_secret_nonce(row.client_secret_nonce.clone())
            .set_client_secret_dek_wrapped(row.client_secret_dek_wrapped.clone())
            .set_config_version(new_version)
            .set_last_rotated_at(Some(now))
            .set_last_rotated_by(Some(rotated_by.to_string()))
            .set_enabled(row.enabled)
            .set_created_at(row.created_at)
            .set_updated_at(now);
        record
            .update(exec)
            .map_err(|e| LifeError::Other(e.to_string()))?;
        Ok(new_version)
    }

    /// Upsert metadata row (platform admin / CLI). Does not store secret values.
    pub fn upsert_metadata<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        client_id: &str,
        redirect_uris: &str,
        secret_env_key: &str,
        client_id_env_key: Option<&str>,
        exec: &E,
    ) -> Result<Uuid, LifeError> {
        match TenantService::find_by_slug(tenant_slug, exec) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err(LifeError::Other("tenant_not_found".to_string()));
            }
            Err(e) => return Err(e),
        }

        let now = Utc::now();
        if let Some(existing) = OauthEntity::find()
            .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
            .filter(OauthColumn::Provider.eq(provider.to_string()))
            .find_one(exec)?
        {
            let mut record = TenantOAuthProviderRecord::new();
            record
                .set_id(existing.id)
                .set_tenant_slug(existing.tenant_slug.clone())
                .set_provider(existing.provider.clone())
                .set_client_id(client_id.to_string())
                .set_redirect_uris(redirect_uris.to_string())
                .set_secret_env_key(secret_env_key.to_string())
                .set_client_id_env_key(client_id_env_key.map(ToString::to_string))
                // the operator names an env var: it replaces any sealed secret, so the row has one source
                .set_client_secret_ciphertext(None)
                .set_client_secret_nonce(None)
                .set_client_secret_dek_wrapped(None)
                .set_config_version(existing.config_version)
                .set_last_rotated_at(existing.last_rotated_at)
                .set_last_rotated_by(existing.last_rotated_by.clone())
                .set_enabled(existing.enabled)
                .set_created_at(existing.created_at)
                .set_updated_at(now);
            record
                .update(exec)
                .map_err(|e| LifeError::Other(e.to_string()))?;
            return Ok(existing.id);
        }

        let id = Uuid::new_v4();
        let mut record = TenantOAuthProviderRecord::new();
        record
            .set_id(id)
            .set_tenant_slug(tenant_slug.to_string())
            .set_provider(provider.to_string())
            .set_client_id(client_id.to_string())
            .set_redirect_uris(redirect_uris.to_string())
            .set_secret_env_key(secret_env_key.to_string())
            .set_client_id_env_key(client_id_env_key.map(ToString::to_string))
            .set_client_secret_ciphertext(None)
            .set_client_secret_nonce(None)
            .set_client_secret_dek_wrapped(None)
            .set_config_version(1)
            .set_last_rotated_at(None)
            .set_last_rotated_by(None)
            .set_enabled(true)
            .set_created_at(now)
            .set_updated_at(now);
        record
            .insert(exec)
            .map_err(|e| LifeError::Other(e.to_string()))?;
        Ok(id)
    }

    /// The tenant's own view of one provider (story 10.22): never the secret, only whether one is set and where from.
    pub fn tenant_view<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        exec: &E,
    ) -> Result<Option<TenantOAuthView>, LifeError> {
        Ok(find_row(tenant_slug, provider, exec)?.map(|row| TenantOAuthView::of(&row)))
    }

    /// Create or change the tenant's own provider configuration (story 10.22, ADR-011: the tenant's administrators,
    /// never the platform). A new configuration needs a secret; a change without one keeps the stored secret. A new
    /// secret is sealed under the tenant-credential KEK and replaces any env-var configuration.
    ///
    /// # Errors
    ///
    /// `LifeError::Other` with a stable code: `invalid_client_id`, `invalid_client_secret`, `client_secret_required`,
    /// `invalid_redirect_uri`, `custody_unavailable` (no KEK), or a database error.
    pub fn tenant_upsert<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        change: &TenantOAuthChange,
        actor: &str,
        exec: &E,
    ) -> Result<TenantOAuthView, LifeError> {
        let client_id = change.client_id.trim();
        if client_id.is_empty()
            || client_id.len() > 512
            || client_id.chars().any(char::is_whitespace)
        {
            return Err(LifeError::Other("invalid_client_id".to_string()));
        }
        let secret = change
            .client_secret
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if secret.is_some_and(|s| s.len() > 512 || s.chars().any(char::is_whitespace)) {
            return Err(LifeError::Other("invalid_client_secret".to_string()));
        }
        let redirect_uris = validate_redirect_uris(&change.redirect_uris)?;
        let sealed = match secret {
            Some(s) => Some(
                crate::services::envelope::encrypt(s)
                    .map_err(|_| LifeError::Other("custody_unavailable".to_string()))?,
            ),
            None => None,
        };

        let now = Utc::now();
        let existing = find_row(tenant_slug, provider, exec)?;
        if existing.is_none() && sealed.is_none() {
            return Err(LifeError::Other("client_secret_required".to_string()));
        }
        let mut record = TenantOAuthProviderRecord::new();
        match &existing {
            Some(row) => {
                let (ciphertext, nonce, dek, env_key, version, rotated_at, rotated_by) =
                    match &sealed {
                        Some(s) => (
                            Some(s.ciphertext.clone()),
                            Some(s.nonce.clone()),
                            Some(s.dek_wrapped.clone()),
                            String::new(),
                            row.config_version.saturating_add(1),
                            Some(now),
                            Some(actor.to_string()),
                        ),
                        None => (
                            row.client_secret_ciphertext.clone(),
                            row.client_secret_nonce.clone(),
                            row.client_secret_dek_wrapped.clone(),
                            row.secret_env_key.clone(),
                            row.config_version,
                            row.last_rotated_at,
                            row.last_rotated_by.clone(),
                        ),
                    };
                record
                    .set_id(row.id)
                    .set_tenant_slug(row.tenant_slug.clone())
                    .set_provider(row.provider.clone())
                    .set_client_id(client_id.to_string())
                    .set_redirect_uris(redirect_uris.join(","))
                    .set_secret_env_key(env_key)
                    // the tenant names its client id here; an operator env override would silently win over it
                    .set_client_id_env_key(None)
                    .set_client_secret_ciphertext(ciphertext)
                    .set_client_secret_nonce(nonce)
                    .set_client_secret_dek_wrapped(dek)
                    .set_config_version(version)
                    .set_last_rotated_at(rotated_at)
                    .set_last_rotated_by(rotated_by)
                    .set_enabled(change.enabled)
                    .set_created_at(row.created_at)
                    .set_updated_at(now);
                record
                    .update(exec)
                    .map_err(|e| LifeError::Other(e.to_string()))?;
            }
            None => {
                let s = sealed
                    .as_ref()
                    .ok_or_else(|| LifeError::Other("client_secret_required".to_string()))?;
                record
                    .set_id(Uuid::new_v4())
                    .set_tenant_slug(tenant_slug.to_string())
                    .set_provider(provider.to_string())
                    .set_client_id(client_id.to_string())
                    .set_redirect_uris(redirect_uris.join(","))
                    .set_secret_env_key(String::new())
                    .set_client_id_env_key(None)
                    .set_client_secret_ciphertext(Some(s.ciphertext.clone()))
                    .set_client_secret_nonce(Some(s.nonce.clone()))
                    .set_client_secret_dek_wrapped(Some(s.dek_wrapped.clone()))
                    .set_config_version(1)
                    .set_last_rotated_at(Some(now))
                    .set_last_rotated_by(Some(actor.to_string()))
                    .set_enabled(change.enabled)
                    .set_created_at(now)
                    .set_updated_at(now);
                record
                    .insert(exec)
                    .map_err(|e| LifeError::Other(e.to_string()))?;
            }
        }
        find_row(tenant_slug, provider, exec)?
            .map(|row| TenantOAuthView::of(&row))
            .ok_or_else(|| LifeError::Other("oauth_config_not_found".to_string()))
    }

    /// The providers a sign-in page may offer for this tenant: enabled, with a secret actually available (sealed and
    /// opening, or the named env var set). A provider whose secret cannot be read is left out rather than shown and
    /// failing at the callback.
    pub fn offered_providers<E: LifeExecutor>(
        tenant_slug: &str,
        exec: &E,
    ) -> Result<Vec<String>, LifeError> {
        let rows = OauthEntity::find()
            .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
            .filter(OauthColumn::Enabled.eq(true))
            .all(exec)?;
        let mut out: Vec<String> = rows
            .iter()
            .filter(|row| secret_of(row).is_ok())
            .map(|row| row.provider.clone())
            .collect();
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Serialize stored OAuth metadata (no secret values).
    pub fn metadata_json<E: LifeExecutor>(
        tenant_slug: &str,
        provider: &str,
        exec: &E,
    ) -> Result<Option<serde_json::Value>, LifeError> {
        let row = OauthEntity::find()
            .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
            .filter(OauthColumn::Provider.eq(provider.to_string()))
            .find_one(exec)?;

        Ok(row.map(|row| {
            serde_json::json!({
                "provider": row.provider,
                "client_id": row.client_id,
                "redirect_uris": row.redirect_uris.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                "secret_env_key": row.secret_env_key,
                "client_id_env_key": row.client_id_env_key,
                "config_version": row.config_version,
                "enabled": row.enabled,
            })
        }))
    }
}

impl ResolvedTenantOAuth {
    #[must_use]
    pub fn credentials(&self) -> ProviderCredentials {
        ProviderCredentials {
            client_id: self.client_id.clone(),
            client_secret: self.client_secret.clone(),
        }
    }

    #[must_use]
    pub fn redirect_uri_allowed(&self, redirect_uri: &str) -> bool {
        if self.redirect_uris.is_empty() {
            return super::oauth::config::is_dev_redirect_uri(redirect_uri);
        }
        self.redirect_uris.iter().any(|u| u == redirect_uri)
    }
}

/// A tenant administrator's change to one provider (story 10.22).
#[derive(Debug, Clone)]
pub struct TenantOAuthChange {
    pub client_id: String,
    /// Write-only. `None` (or empty) keeps the stored secret.
    pub client_secret: Option<String>,
    pub redirect_uris: Vec<String>,
    pub enabled: bool,
}

/// What a tenant administrator may see of one provider: never the secret.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TenantOAuthView {
    pub provider: String,
    pub client_id: String,
    pub redirect_uris: Vec<String>,
    pub enabled: bool,
    /// `sealed` (set through the tenant API), `env` (an env var the platform named) or `none`.
    pub secret_source: &'static str,
    /// False when the secret cannot be read now (env var missing, KEK missing or changed).
    pub secret_available: bool,
    pub config_version: i32,
    pub last_rotated_at: Option<String>,
    pub last_rotated_by: Option<String>,
    pub updated_at: String,
}

impl TenantOAuthView {
    fn of(row: &crate::models::tenant_oauth_provider::TenantOAuthProviderModel) -> Self {
        let secret_source = if sealed_of(row).is_some() {
            "sealed"
        } else if !row.secret_env_key.trim().is_empty() {
            "env"
        } else {
            "none"
        };
        Self {
            provider: row.provider.clone(),
            client_id: row.client_id.clone(),
            redirect_uris: split_uris(&row.redirect_uris),
            enabled: row.enabled,
            secret_source,
            secret_available: secret_of(row).is_ok(),
            config_version: row.config_version,
            last_rotated_at: row.last_rotated_at.map(|t| t.to_rfc3339()),
            last_rotated_by: row.last_rotated_by.clone(),
            updated_at: row.updated_at.to_rfc3339(),
        }
    }
}

fn find_row<E: LifeExecutor>(
    tenant_slug: &str,
    provider: &str,
    exec: &E,
) -> Result<Option<crate::models::tenant_oauth_provider::TenantOAuthProviderModel>, LifeError> {
    OauthEntity::find()
        .filter(OauthColumn::TenantSlug.eq(tenant_slug.to_string()))
        .filter(OauthColumn::Provider.eq(provider.to_string()))
        .find_one(exec)
}

fn sealed_of(
    row: &crate::models::tenant_oauth_provider::TenantOAuthProviderModel,
) -> Option<Sealed> {
    match (
        row.client_secret_ciphertext.as_deref(),
        row.client_secret_nonce.as_deref(),
        row.client_secret_dek_wrapped.as_deref(),
    ) {
        (Some(c), Some(n), Some(d)) if !c.is_empty() && !n.is_empty() && !d.is_empty() => {
            Some(Sealed {
                ciphertext: c.to_string(),
                nonce: n.to_string(),
                dek_wrapped: d.to_string(),
            })
        }
        _ => None,
    }
}

/// The row's client secret: sealed first (story 10.22), else the env var the platform named.
fn secret_of(
    row: &crate::models::tenant_oauth_provider::TenantOAuthProviderModel,
) -> Result<String, LifeError> {
    let secret = match sealed_of(row) {
        Some(sealed) => crate::services::envelope::decrypt(&sealed)
            .map_err(|_| LifeError::Other("oauth_secret_unavailable".to_string()))?,
        None if !row.secret_env_key.trim().is_empty() => std::env::var(&row.secret_env_key)
            .map_err(|_| LifeError::Other("oauth_secret_unavailable".to_string()))?,
        None => return Err(LifeError::Other("oauth_secret_unavailable".to_string())),
    };
    if secret.trim().is_empty() {
        return Err(LifeError::Other("oauth_secret_unavailable".to_string()));
    }
    Ok(secret)
}

fn split_uris(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// Redirect URIs a tenant may register: 1 to 10, exact strings, https (http only for localhost development), no
/// fragment, no commas (they are stored comma-separated).
fn validate_redirect_uris(uris: &[String]) -> Result<Vec<String>, LifeError> {
    let bad = || LifeError::Other("invalid_redirect_uri".to_string());
    let out: Vec<String> = uris
        .iter()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .collect();
    if out.is_empty() || out.len() > 10 {
        return Err(bad());
    }
    for u in &out {
        let ok_scheme = u.starts_with("https://")
            || u.starts_with("http://localhost:")
            || u.starts_with("http://localhost/")
            || u.starts_with("http://127.0.0.1:");
        if !ok_scheme
            || u.len() > 512
            || u.contains(',')
            || u.contains('#')
            || u.chars().any(char::is_whitespace)
        {
            return Err(bad());
        }
        let host = u
            .split("://")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap_or("");
        if host.is_empty() {
            return Err(bad());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tenant_upsert_tests {
    use super::*;

    #[test]
    fn redirect_uris_are_https_exact_strings() {
        let ok = validate_redirect_uris(&[
            "https://sesame-idam.pp.pricewhisperer.ai/social/callback".to_string(),
        ])
        .unwrap();
        assert_eq!(
            ok,
            vec!["https://sesame-idam.pp.pricewhisperer.ai/social/callback".to_string()]
        );
        assert!(
            validate_redirect_uris(&["http://localhost:5173/social/callback".to_string()]).is_ok()
        );
        for bad in [
            "http://example.com/cb",
            "https://example.com/cb#x",
            "https://a.example/cb,https://b.example/cb",
            "https:///cb",
            "javascript:alert(1)",
        ] {
            assert!(validate_redirect_uris(&[bad.to_string()]).is_err(), "{bad}");
        }
        assert!(validate_redirect_uris(&[]).is_err());
        assert!(validate_redirect_uris(&vec!["https://a.example/cb".to_string(); 11]).is_err());
    }
}
