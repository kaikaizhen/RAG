//! 檢索範圍：只看目前的空間（`current`），或目前空間加上所有讀得到的空間（`all`）。

use std::collections::HashSet;

use lib_app::lib_http::{HttpError, StatusCode};

use super::{
    SpaceContext,
    roles::{permissions, permissions_of},
};
use crate::db::space::SpaceMembership;

pub const CURRENT: &str = "current";
pub const ALL: &str = "all";

/// 沒給就是目前空間；只認得 `current` 與 `all`，大小寫要一致。
pub fn validate(scope: Option<&str>) -> Result<&'static str, HttpError> {
    match scope {
        None | Some(CURRENT) => Ok(CURRENT),
        Some(ALL) => Ok(ALL),
        _ => Err(HttpError::new(StatusCode::BAD_REQUEST, "scope 只能是 current 或 all")),
    }
}

/// 這次要查的空間：目前空間排第一，其餘依空間編號。
/// `all` 只包含有 `knowledge.read` 權限的空間；`token_spaces` 不是空的（受限的存取權杖）時，只留下它允許的空間，目前空間一律保留。
pub fn resolve(current: &SpaceContext, memberships: &[SpaceMembership], scope: &str, token_spaces: &HashSet<i32>) -> Vec<SpaceMembership> {
    let here = SpaceMembership { space_id: current.space_id, space_key: current.space_key.clone(), space_name: current.space_name.clone(), role: current.role.clone(), is_default: false };
    if scope != ALL {
        return vec![here];
    }
    let mut others: Vec<SpaceMembership> = memberships
        .iter()
        .filter(|m| permissions_of(&m.role).is_some_and(|p| p.contains(&permissions::KNOWLEDGE_READ)))
        .filter(|m| token_spaces.is_empty() || token_spaces.contains(&m.space_id))
        .filter(|m| m.space_id != current.space_id)
        .cloned()
        .collect();
    others.sort_by_key(|m| m.space_id);
    others.insert(0, here);
    others
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(space_id: i32) -> SpaceContext {
        SpaceContext { user_id: 1, space_id, space_key: format!("k{space_id}"), space_name: format!("空間{space_id}"), role: "member".into(), permissions: Default::default() }
    }

    fn m(space_id: i32, role: &str) -> SpaceMembership {
        SpaceMembership { space_id, space_key: format!("k{space_id}"), space_name: format!("空間{space_id}"), role: role.into(), is_default: false }
    }

    fn ids(v: &[SpaceMembership]) -> Vec<i32> {
        v.iter().map(|x| x.space_id).collect()
    }

    #[test]
    fn only_current_and_all_are_valid_scopes() {
        assert_eq!(validate(None).unwrap(), CURRENT);
        assert_eq!(validate(Some("current")).unwrap(), CURRENT);
        assert_eq!(validate(Some("all")).unwrap(), ALL);
        for bad in ["", "ALL", "Current", "other"] {
            assert_eq!(validate(Some(bad)).unwrap_err().status, StatusCode::BAD_REQUEST, "{bad}");
        }
    }

    #[test]
    fn current_scope_is_just_the_current_space() {
        let r = resolve(&ctx(5), &[m(1, "owner"), m(5, "member")], CURRENT, &HashSet::new());
        assert_eq!(ids(&r), [5]);
    }

    #[test]
    fn all_scope_puts_the_current_space_first_then_by_id() {
        let r = resolve(&ctx(5), &[m(9, "viewer"), m(1, "owner"), m(5, "member"), m(3, "member")], ALL, &HashSet::new());
        assert_eq!(ids(&r), [5, 1, 3, 9]);
    }

    #[test]
    fn all_scope_skips_unknown_roles_and_keeps_the_current_space_even_without_a_membership_row() {
        let r = resolve(&ctx(5), &[m(1, "admin"), m(2, "viewer")], ALL, &HashSet::new());
        assert_eq!(ids(&r), [5, 2]);
    }

    #[test]
    fn a_restricted_token_only_reads_its_allowed_spaces_plus_the_current_one() {
        let allowed: HashSet<i32> = [2].into();
        let r = resolve(&ctx(5), &[m(1, "owner"), m(2, "member"), m(3, "member")], ALL, &allowed);
        assert_eq!(ids(&r), [5, 2]);
    }
}
