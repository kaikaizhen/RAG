//! 建立與重新命名空間。

use std::sync::Arc;

use lib_app::lib_http::{ApiError, HttpError, StatusCode};

use crate::db::space::{CreateSpaceOutcome, RenameOutcome, SpaceMembership, SpaceRepository};

/// 每個使用者最多擁有（owner、啟用）的空間數。
pub const MAX_OWNED_SPACES: usize = 10;

pub struct SpaceManagement {
    spaces: Arc<dyn SpaceRepository>,
    max_owned: usize,
}

fn http(status: StatusCode, message: &str) -> ApiError {
    HttpError::new(status, message).into()
}

/// 去除前後空白後必須是 1–100 個字（以 UTF-16 單位計）。
fn validate_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    match name.encode_utf16().count() {
        1..=100 => Ok(name.to_owned()),
        _ => Err(http(StatusCode::BAD_REQUEST, "空間名稱必須是 1–100 個字")),
    }
}

impl SpaceManagement {
    pub fn new(spaces: Arc<dyn SpaceRepository>) -> Self {
        Self { spaces, max_owned: MAX_OWNED_SPACES }
    }

    pub async fn create(&self, user_id: i32, name: &str) -> Result<SpaceMembership, ApiError> {
        let name = validate_name(name)?;
        match self.spaces.create_owned_space(user_id, &name, self.max_owned).await? {
            CreateSpaceOutcome::Created(m) => Ok(m),
            CreateSpaceOutcome::LimitReached => Err(http(StatusCode::BAD_REQUEST, &format!("最多只能擁有 {} 個空間", self.max_owned))),
        }
    }

    pub async fn rename(&self, user_id: i32, space_id: i32, name: &str) -> Result<SpaceMembership, ApiError> {
        let name = validate_name(name)?;
        match self.spaces.rename_space(user_id, space_id, &name).await? {
            RenameOutcome::Renamed(m) => Ok(m),
            RenameOutcome::NotFound => Err(http(StatusCode::NOT_FOUND, "查無此空間")),
            RenameOutcome::NotOwner => Err(http(StatusCode::FORBIDDEN, "只有空間的擁有者可以重新命名")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::user::InMemoryUserRepository;

    fn setup() -> (Arc<InMemoryUserRepository>, SpaceManagement) {
        let repo = Arc::new(InMemoryUserRepository::default());
        (repo.clone(), SpaceManagement::new(repo))
    }

    #[test]
    fn names_are_trimmed_and_must_be_1_to_100_utf16_units() {
        assert_eq!(validate_name("  研究筆記  ").unwrap(), "研究筆記");
        assert!(validate_name("a").is_ok() && validate_name(&"a".repeat(100)).is_ok() && validate_name(&"長".repeat(100)).is_ok());
        for bad in ["", "   ", "\t\n", &"a".repeat(101), &"🌏".repeat(51)] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_name(&"🌏".repeat(50)).is_ok(), "emoji 佔 2 個單位，50 個剛好 100");
    }

    #[tokio::test]
    async fn creating_makes_the_creator_an_owner_without_touching_the_default() {
        let (repo, m) = setup();
        let space = repo.add_space("u-1", "個人", true);
        repo.add_membership(1, space, "owner", true, true);
        let created = m.create(1, "  團隊  ").await.unwrap();
        assert_eq!((created.space_name.as_str(), created.role.as_str(), created.is_default), ("團隊", "owner", false));
        assert!(created.space_key.starts_with("t-") && created.space_key.len() == 14, "{}", created.space_key);
        let all = repo.active_memberships(1).await.unwrap();
        assert_eq!(all.iter().filter(|x| x.is_default).map(|x| x.space_id).collect::<Vec<_>>(), [space], "預設空間不變");
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn space_keys_are_unique_random_identifiers() {
        let (_, m) = setup();
        let mut keys = std::collections::HashSet::new();
        for _ in 0..20 {
            // 每次換不同的使用者，避開 10 個的上限
            keys.insert(m.create(keys.len() as i32 + 1, "x").await.unwrap().space_key);
        }
        assert_eq!(keys.len(), 20);
    }

    #[tokio::test]
    async fn each_user_can_own_a_limited_number_of_spaces_and_others_are_unaffected() {
        let (repo, m) = setup();
        for i in 0..MAX_OWNED_SPACES {
            let s = repo.add_space(&format!("seed-{i}"), "s", true);
            repo.add_membership(1, s, "owner", true, false);
        }
        let e = m.create(1, "超過上限").await.unwrap_err();
        assert!(matches!(&e, ApiError::Http(h) if h.status == StatusCode::BAD_REQUEST && h.message == "最多只能擁有 10 個空間"), "{e:?}");
        assert!(m.create(2, "B 的空間").await.is_ok(), "別人的額度不受影響");
    }

    #[tokio::test]
    async fn only_active_owned_spaces_count_toward_the_limit() {
        let (repo, m) = setup();
        for i in 0..MAX_OWNED_SPACES {
            // 一半是停用的空間、成員資格不是 owner、或成員資格停用，都不算
            let (space_active, role, member_active) = match i % 3 {
                0 => (false, "owner", true),
                1 => (true, "member", true),
                _ => (true, "owner", false),
            };
            let s = repo.add_space(&format!("k{i}"), "s", space_active);
            repo.add_membership(1, s, role, member_active, false);
        }
        assert!(m.create(1, "仍可建立").await.is_ok());
    }

    #[tokio::test]
    async fn concurrent_creates_cannot_exceed_the_limit() {
        let (repo, _) = setup();
        let m = Arc::new(SpaceManagement::new(repo.clone()));
        let tasks: Vec<_> = (0..25).map(|_| tokio::spawn({ let m = m.clone(); async move { m.create(1, "x").await.is_ok() } })).collect();
        let mut ok = 0;
        for t in tasks {
            ok += usize::from(t.await.unwrap());
        }
        assert_eq!(ok, MAX_OWNED_SPACES);
    }

    #[tokio::test]
    async fn only_the_owner_can_rename_and_other_peoples_spaces_look_nonexistent() {
        let (repo, m) = setup();
        let mine = m.create(1, "舊名").await.unwrap().space_id;
        assert_eq!(m.rename(1, mine, " 新名 ").await.unwrap().space_name, "新名");
        assert_eq!(repo.space(mine).unwrap().name, "新名");
        let not_found = |e: ApiError| matches!(e, ApiError::Http(h) if h.status == StatusCode::NOT_FOUND && h.message == "查無此空間");
        assert!(not_found(m.rename(2, mine, "被改").await.unwrap_err()), "不是成員：不知道這個空間存在");
        assert!(not_found(m.rename(1, 999, "x").await.unwrap_err()));
        repo.add_membership(2, mine, "member", true, false);
        let e = m.rename(2, mine, "被改").await.unwrap_err();
        assert!(matches!(&e, ApiError::Http(h) if h.status == StatusCode::FORBIDDEN && h.message == "只有空間的擁有者可以重新命名"), "{e:?}");
        assert_eq!(repo.space(mine).unwrap().name, "新名");
    }

    #[tokio::test]
    async fn inactive_spaces_and_memberships_cannot_be_renamed() {
        let (repo, m) = setup();
        let inactive_space = repo.add_space("a", "x", false);
        repo.add_membership(1, inactive_space, "owner", true, false);
        let inactive_member = repo.add_space("b", "x", true);
        repo.add_membership(1, inactive_member, "owner", false, false);
        for id in [inactive_space, inactive_member] {
            assert!(matches!(m.rename(1, id, "y").await.unwrap_err(), ApiError::Http(h) if h.status == StatusCode::NOT_FOUND));
        }
    }

    #[tokio::test]
    async fn invalid_names_are_rejected_before_touching_anything() {
        let (repo, m) = setup();
        assert!(m.create(1, "").await.is_err() && m.create(1, "   ").await.is_err() && m.create(1, &"a".repeat(101)).await.is_err());
        assert!(repo.active_memberships(1).await.unwrap().is_empty());
        let id = m.create(1, "ok").await.unwrap().space_id;
        assert!(m.rename(1, id, "").await.is_err());
        assert_eq!(repo.space(id).unwrap().name, "ok");
    }
}
