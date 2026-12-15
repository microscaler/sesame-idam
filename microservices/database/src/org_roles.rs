//! The roles a user holds in one organisation, for the access token's `org_roles` claim (3 Dec 2026).
//!
//! A token's `roles` are tenant-wide, so an organisation's roles never go there ("owner of org X" must not read as an
//! owner of the tenant: identity-login-service `authz_client`). They travel instead as `org_roles`, beside and only
//! with the token's `org_id`: the roles held in that organisation (`org_memberships.role`). A desk's owner can then
//! act as its owner in the applications (a relying party's billing: start the desk's subscription) without any
//! tenant-wide grant.

use lifeguard::LifeExecutor;
use uuid::Uuid;

/// The roles `user_id` holds in `org_id` (within `tenant_id`) when an active member of it; `None` when not a member
/// (or the lookup failed: the token is then issued without the organisation, never with roles it cannot confirm).
pub fn active_org_roles<E: LifeExecutor>(
    exec: &E,
    user_id: Uuid,
    org_id: Uuid,
    tenant_id: &str,
) -> Option<Vec<String>> {
    let row = exec
        .query_one_values(
            "SELECT om.role FROM sesame_idam.org_memberships om
             INNER JOIN sesame_idam.organizations o ON o.id = om.org_id
             WHERE om.user_id = $1 AND om.org_id = $2 AND om.status = 'active' AND o.tenant_id = $3",
            &sea_query::Values(vec![user_id.into(), org_id.into(), tenant_id.into()]),
        )
        .ok()?;
    let role: String = row.get(0);
    let role = role.trim();
    Some(if role.is_empty() {
        vec![]
    } else {
        vec![role.to_string()]
    })
}

/// [`active_org_roles`] from string ids (as tokens and sessions carry them).
pub fn active_org_roles_str<E: LifeExecutor>(
    exec: &E,
    user_id: &str,
    org_id: &str,
    tenant_id: &str,
) -> Option<Vec<String>> {
    let user = Uuid::parse_str(user_id).ok()?;
    let org = Uuid::parse_str(org_id).ok()?;
    active_org_roles(exec, user, org, tenant_id)
}
