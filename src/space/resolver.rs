//! 決定「這個請求在哪個空間裡做事」。
//!
//! - 請求帶了空間編號（`X-Space-Id`）：必須是自己有效的成員資格，否則拒絕，**絕不退回預設空間**；
//! - 沒帶：只有一個成員資格就用它；有多個時用「唯一的預設」；沒有或有多個預設就要求明確選擇；
//! - 角色不認得的成員資格視同不存在。

use std::collections::BTreeSet;

use crate::db::space::SpaceMembership;

use super::roles::permissions_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceResolutionFailure {
    /// 指定的空間不是自己的有效成員資格。
    SelectionForbidden,
    /// 有多個空間又沒有唯一的預設，必須明確指定。
    SelectionRequired,
    /// 沒有任何有效的成員資格。
    NoMembership,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceContext {
    pub user_id: i32,
    pub space_id: i32,
    pub space_key: String,
    pub space_name: String,
    pub role: String,
    pub permissions: BTreeSet<&'static str>,
}

impl SpaceContext {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }
}

fn context(user_id: i32, m: &SpaceMembership) -> SpaceContext {
    SpaceContext {
        user_id,
        space_id: m.space_id,
        space_key: m.space_key.clone(),
        space_name: m.space_name.clone(),
        role: m.role.clone(),
        permissions: permissions_of(&m.role).unwrap_or_default().iter().copied().collect(),
    }
}

/// `memberships` 是該使用者「有效」的成員資格（成員資格與空間都啟用）。
pub fn resolve(user_id: i32, hint: Option<i32>, memberships: &[SpaceMembership]) -> Result<SpaceContext, SpaceResolutionFailure> {
    if user_id <= 0 {
        return Err(SpaceResolutionFailure::NoMembership);
    }
    let valid: Vec<&SpaceMembership> = memberships.iter().filter(|m| permissions_of(&m.role).is_some()).collect();
    if let Some(hint) = hint {
        let selected: Vec<_> = valid.iter().filter(|m| m.space_id == hint).collect();
        return match selected.as_slice() {
            [one] => Ok(context(user_id, one)),
            _ => Err(SpaceResolutionFailure::SelectionForbidden),
        };
    }
    match valid.as_slice() {
        [] => Err(SpaceResolutionFailure::NoMembership),
        [only] => Ok(context(user_id, only)),
        many => {
            let defaults: Vec<_> = many.iter().filter(|m| m.is_default).collect();
            match defaults.as_slice() {
                [one] => Ok(context(user_id, one)),
                _ => Err(SpaceResolutionFailure::SelectionRequired),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: i32, role: &str, default: bool) -> SpaceMembership {
        SpaceMembership { space_id: id, space_key: format!("k{id}"), space_name: format!("空間{id}"), role: role.into(), is_default: default }
    }

    #[test]
    fn a_hint_for_a_membership_resolves_that_space_with_the_roles_permissions() {
        let c = resolve(1, Some(2), &[m(1, "owner", true), m(2, "viewer", false)]).unwrap();
        assert_eq!((c.space_id, c.space_key.as_str(), c.role.as_str(), c.user_id), (2, "k2", "viewer", 1));
        assert_eq!(c.permissions.iter().copied().collect::<Vec<_>>(), ["knowledge.read", "space.read"]);
        assert!(c.has_permission("knowledge.read") && !c.has_permission("knowledge.write"));
    }

    #[test]
    fn a_hint_for_a_non_membership_is_forbidden_and_never_downgrades_to_the_default() {
        assert_eq!(resolve(1, Some(99), &[m(1, "owner", true)]), Err(SpaceResolutionFailure::SelectionForbidden));
        assert_eq!(resolve(1, Some(1), &[]), Err(SpaceResolutionFailure::SelectionForbidden));
    }

    #[test]
    fn a_membership_with_an_unknown_role_is_forbidden_when_selected_and_ignored_otherwise() {
        assert_eq!(resolve(1, Some(1), &[m(1, "admin", true)]), Err(SpaceResolutionFailure::SelectionForbidden));
        assert_eq!(resolve(1, None, &[m(1, "admin", true)]), Err(SpaceResolutionFailure::NoMembership), "只有不認得的角色，等同沒有成員資格");
        assert_eq!(resolve(1, None, &[m(1, "admin", true), m(2, "member", false)]).unwrap().space_id, 2, "不認得的不算，剩一個就用它");
    }

    #[test]
    fn without_a_hint_a_single_membership_is_used_even_if_it_is_not_the_default() {
        assert_eq!(resolve(1, None, &[m(5, "member", false)]).unwrap().space_id, 5);
    }

    #[test]
    fn without_a_hint_multiple_memberships_use_the_unique_default() {
        assert_eq!(resolve(1, None, &[m(1, "member", false), m(2, "owner", true), m(3, "viewer", false)]).unwrap().space_id, 2);
    }

    #[test]
    fn without_a_hint_multiple_memberships_without_a_unique_default_require_selection() {
        assert_eq!(resolve(1, None, &[m(1, "member", false), m(2, "owner", false)]), Err(SpaceResolutionFailure::SelectionRequired));
        assert_eq!(resolve(1, None, &[m(1, "member", true), m(2, "owner", true)]), Err(SpaceResolutionFailure::SelectionRequired), "兩個預設也是含糊");
    }

    #[test]
    fn no_membership_never_falls_back_and_an_invalid_user_fails_closed() {
        assert_eq!(resolve(1, None, &[]), Err(SpaceResolutionFailure::NoMembership));
        for bad in [0, -1] {
            assert_eq!(resolve(bad, None, &[m(1, "owner", true)]), Err(SpaceResolutionFailure::NoMembership), "{bad}");
            assert_eq!(resolve(bad, Some(1), &[m(1, "owner", true)]), Err(SpaceResolutionFailure::NoMembership), "{bad}");
        }
    }

    #[test]
    fn duplicate_memberships_for_the_same_space_are_ambiguous_not_arbitrary() {
        assert_eq!(resolve(1, Some(1), &[m(1, "owner", true), m(1, "viewer", false)]), Err(SpaceResolutionFailure::SelectionForbidden));
    }
}
