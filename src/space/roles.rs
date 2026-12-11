//! 空間內的角色與權限。角色名稱區分大小寫；不認得的角色沒有任何權限，等同不是成員。

pub mod permissions {
    pub const SPACE_READ: &str = "space.read";
    pub const SPACE_MANAGE: &str = "space.manage";
    pub const KNOWLEDGE_READ: &str = "knowledge.read";
    pub const KNOWLEDGE_WRITE: &str = "knowledge.write";
}

pub const OWNER: &str = "owner";
pub const MEMBER: &str = "member";
pub const VIEWER: &str = "viewer";

use permissions::*;

/// 角色的權限；不認得的角色回 `None`。
pub fn permissions_of(role: &str) -> Option<&'static [&'static str]> {
    match role {
        OWNER => Some(&[SPACE_READ, SPACE_MANAGE, KNOWLEDGE_READ, KNOWLEDGE_WRITE]),
        MEMBER => Some(&[SPACE_READ, KNOWLEDGE_READ, KNOWLEDGE_WRITE]),
        VIEWER => Some(&[SPACE_READ, KNOWLEDGE_READ]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_role_has_the_documented_permissions() {
        assert_eq!(permissions_of("owner"), Some(&["space.read", "space.manage", "knowledge.read", "knowledge.write"][..]));
        assert_eq!(permissions_of("member"), Some(&["space.read", "knowledge.read", "knowledge.write"][..]));
        assert_eq!(permissions_of("viewer"), Some(&["space.read", "knowledge.read"][..]));
    }

    #[test]
    fn only_owners_manage_and_viewers_cannot_write() {
        assert!(permissions_of(OWNER).unwrap().contains(&SPACE_MANAGE));
        assert!(!permissions_of(MEMBER).unwrap().contains(&SPACE_MANAGE));
        assert!(!permissions_of(VIEWER).unwrap().contains(&KNOWLEDGE_WRITE));
    }

    #[test]
    fn unknown_roles_have_no_permissions_and_names_are_case_sensitive() {
        for role in ["", "Owner", "OWNER", "admin", " owner", "owner "] {
            assert_eq!(permissions_of(role), None, "{role:?}");
        }
    }
}
