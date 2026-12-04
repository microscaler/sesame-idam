//! Moving password accounts onto their Google sign-in (4 Dec 2026, Charles: "if a Google user first has a username and
//! password, we should be pushing them to switch to their Google login").
//!
//! Three pieces, all on the hosted sign-in page:
//!
//! * **Suggest** — after a password sign-in, an account whose address is Gmail or a Google Workspace domain (MX at
//!   Google), with no Google link yet, in a tenant that offers Google, is offered "Use Google next time". "Not now"
//!   holds the offer back for [`DISMISS_SECS`].
//! * **Link** — two routes, both proving both sides: a signed-in user starts Google from the offer (the OAuth state
//!   carries their account, and the Google address must be theirs), or a Google sign-in that meets an existing
//!   password account gets a single-use link ticket that only that account, once signed in another way, can redeem.
//! * **Stop using a password** — offered after linking; the password becomes unusable (a reset email still sets one).
//!
//! Linking never lowers assurance: a Google sign-in is a federated first factor (`fed`, aal1) and the account's second
//! factor, if it has one, is still asked for (ADR-008).

use anyhow::{Context, Result};
use redis::Commands;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use sesame_common::http::{fetch_get, HttpFetchOptions};

/// "Not now" holds the offer back this long.
pub const DISMISS_SECS: u64 = 30 * 24 * 3600;
/// A link ticket lives as long as a provider round trip.
const TICKET_SECS: u64 = 600;
/// MX answers are cached a day.
const MX_CACHE_SECS: u64 = 24 * 3600;

fn redis_conn() -> Result<sesame_common::redis_pool::PooledConnection<'static>> {
    Ok(sesame_common::redis_pool::pooled_connection()?)
}

/// Why an account is offered Google.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Gmail,
    Workspace,
}

/// The address's domain, lowercased; `None` for something that is not an address.
#[must_use]
pub fn domain_of(email: &str) -> Option<String> {
    let (_, domain) = email.trim().rsplit_once('@')?;
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    (d.contains('.')
        && !d.starts_with('.')
        && d.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    .then_some(d)
}

/// Gmail by name; otherwise Google Workspace when the domain's mail goes to Google.
pub fn google_mail(email: &str) -> Option<Reason> {
    let domain = domain_of(email)?;
    if domain == "gmail.com" || domain == "googlemail.com" {
        return Some(Reason::Gmail);
    }
    mx_is_google(&domain).then_some(Reason::Workspace)
}

/// Is an MX host Google's mail service?
#[must_use]
pub fn google_mx_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    h == "smtp.google.com"
        || h.ends_with(".google.com")
        || h.ends_with(".googlemail.com")
        || h == "googlemail.com"
}

/// MX lookup through DNS-over-HTTPS (dns.google, JSON), cached in Redis. Any failure answers "no": the offer is a
/// convenience, never worth an error.
fn mx_is_google(domain: &str) -> bool {
    let key = format!("social:mx_google:{domain}");
    if let Ok(mut conn) = redis_conn() {
        if let Ok(Some(v)) = conn.get::<_, Option<String>>(&key) {
            return v == "1";
        }
    }
    let answer = lookup_mx(domain).unwrap_or_default();
    let google = !answer.is_empty() && answer.iter().all(|h| google_mx_host(h));
    if let Ok(mut conn) = redis_conn() {
        let _: Result<(), _> = conn.set_ex(&key, if google { "1" } else { "0" }, MX_CACHE_SECS);
    }
    google
}

fn lookup_mx(domain: &str) -> Result<Vec<String>> {
    let url = format!("https://dns.google/resolve?name={domain}&type=MX");
    let options = HttpFetchOptions {
        timeout: Duration::from_secs(3),
        max_body_bytes: 64 * 1024,
        extra_headers: vec![("accept".to_string(), "application/dns-json".to_string())],
    };
    let (status, bytes) = fetch_get(&url, &options).map_err(|e| anyhow::anyhow!("doh: {e}"))?;
    if !(200..300).contains(&status) {
        anyhow::bail!("doh HTTP {status}");
    }
    let v: serde_json::Value = serde_json::from_slice(&bytes).context("doh json")?;
    Ok(v["Answer"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r["type"].as_u64() == Some(15))
                .filter_map(|r| r["data"].as_str())
                // "10 aspmx.l.google.com."
                .filter_map(|d| d.split_whitespace().nth(1).map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

fn dismiss_key(tenant_id: &str, user_id: &uuid::Uuid) -> String {
    format!("social:nudge_dismissed:{tenant_id}:{user_id}")
}

/// "Not now".
///
/// # Errors
///
/// Redis unavailable.
pub fn dismiss(tenant_id: &str, user_id: &uuid::Uuid) -> Result<()> {
    let mut conn = redis_conn()?;
    let _: () = conn.set_ex(dismiss_key(tenant_id, user_id), "1", DISMISS_SECS)?;
    Ok(())
}

#[must_use]
pub fn dismissed(tenant_id: &str, user_id: &uuid::Uuid) -> bool {
    redis_conn()
        .ok()
        .and_then(|mut c| c.exists::<_, bool>(dismiss_key(tenant_id, user_id)).ok())
        .unwrap_or(false)
}

/// A Google (or Microsoft) account proven at the provider, waiting for the existing account with the same address to
/// prove itself and claim it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinkTicket {
    pub tenant_id: String,
    pub user_id: uuid::Uuid,
    pub provider: String,
    pub provider_user_id: String,
}

/// Store a ticket; the token is returned to the browser once (the 409 of the callback).
///
/// # Errors
///
/// Redis unavailable.
pub fn create_ticket(t: &LinkTicket) -> Result<String> {
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let mut conn = redis_conn()?;
    let _: () = conn.set_ex(
        format!("social:link:{token}"),
        serde_json::to_string(t)?,
        TICKET_SECS,
    )?;
    Ok(token)
}

/// Take a ticket (single use).
///
/// # Errors
///
/// Redis unavailable, or no such ticket.
pub fn take_ticket(token: &str) -> Result<LinkTicket> {
    if token.len() != 64 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        anyhow::bail!("invalid ticket");
    }
    let key = format!("social:link:{token}");
    let mut conn = redis_conn()?;
    let raw: Option<String> = redis::cmd("GETDEL").arg(&key).query(&mut conn)?;
    let raw = raw.ok_or_else(|| anyhow::anyhow!("invalid or expired ticket"))?;
    Ok(serde_json::from_str(&raw)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_and_google_mx_hosts() {
        assert_eq!(domain_of("Ann@Example.COM").as_deref(), Some("example.com"));
        assert_eq!(domain_of("no-at-sign"), None);
        assert_eq!(domain_of("a@localhost"), None);
        assert_eq!(google_mail("x@gmail.com"), Some(Reason::Gmail));
        assert_eq!(google_mail("x@GoogleMail.com"), Some(Reason::Gmail));
        for h in [
            "aspmx.l.google.com.",
            "alt1.aspmx.l.google.com",
            "smtp.google.com",
            "aspmx2.googlemail.com",
        ] {
            assert!(google_mx_host(h), "{h}");
        }
        for h in [
            "mx.example.com",
            "google.com.evil.example",
            "mail.protection.outlook.com",
        ] {
            assert!(!google_mx_host(h), "{h}");
        }
    }
}
