//! 問題種類與細項的規則：權限、只能動自己空間的資料、仍有問題使用就不能刪。

use std::{collections::HashSet, sync::Arc};

use lib_app::lib_http::{ApiError, HttpError, StatusCode};

use crate::{
    db::{
        qa::{DeleteOutcome, Names, QaItemType, QaType, QaTypeRepository},
        space::SpaceRepository,
    },
    space::{
        SpaceContext,
        roles::permissions::{KNOWLEDGE_READ, KNOWLEDGE_WRITE},
        scope,
    },
};

/// 所有可讀空間的種類，附上它屬於哪個空間。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableQaType {
    pub id: i32,
    pub name_zh: String,
    pub name_en: String,
    pub name_other: String,
    pub space_id: i32,
    pub space_name: String,
    pub is_current_space: bool,
}

/// 請求裡的名稱欄位：缺的語言用其他語言補（中文 → 英文 → 其他），都沒有就是空字串。
#[derive(Debug, Clone, Default)]
pub struct NameInput {
    pub zh: Option<String>,
    pub en: Option<String>,
    pub other: Option<String>,
}

fn first_non_empty(values: [&Option<String>; 3]) -> String {
    values.into_iter().flatten().find(|v| !v.is_empty()).cloned().unwrap_or_default()
}

impl NameInput {
    pub fn fill(&self) -> Names {
        Names {
            zh: first_non_empty([&self.zh, &self.en, &self.other]),
            en: first_non_empty([&self.en, &self.other, &self.zh]),
            other: first_non_empty([&self.other, &self.en, &self.zh]),
        }
    }
}

fn http(status: StatusCode, message: &str) -> ApiError {
    HttpError::new(status, message).into()
}

fn require(space: &SpaceContext, permission: &str) -> Result<(), ApiError> {
    space.has_permission(permission).then_some(()).ok_or_else(|| http(StatusCode::FORBIDDEN, "Forbidden"))
}

pub struct QaTypeService {
    qa: Arc<dyn QaTypeRepository>,
    spaces: Arc<dyn SpaceRepository>,
}

impl QaTypeService {
    pub fn new(qa: Arc<dyn QaTypeRepository>, spaces: Arc<dyn SpaceRepository>) -> Self {
        Self { qa, spaces }
    }

    pub async fn types(&self, space: &SpaceContext) -> Result<Vec<QaType>, ApiError> {
        require(space, KNOWLEDGE_READ)?;
        Ok(self.qa.types(space.space_id).await?)
    }

    /// 我所有可讀空間的種類：目前的空間排最前面，其餘依空間編號；同一個空間內依中文名稱（不分大小寫）。
    pub async fn readable_types(&self, space: &SpaceContext, token_spaces: &HashSet<i32>) -> Result<Vec<ReadableQaType>, ApiError> {
        require(space, KNOWLEDGE_READ)?;
        let memberships = self.spaces.active_memberships(space.user_id).await?;
        let searched = scope::resolve(space, &memberships, scope::ALL, token_spaces);
        let ids: Vec<i32> = searched.iter().map(|m| m.space_id).collect();
        let mut out: Vec<ReadableQaType> = self
            .qa
            .types_in_spaces(&ids)
            .await?
            .into_iter()
            .map(|t| ReadableQaType {
                id: t.id,
                name_zh: t.name_zh.unwrap_or_default(),
                name_en: t.name_en.unwrap_or_default(),
                name_other: t.name_other.unwrap_or_default(),
                space_id: t.space_id,
                space_name: searched.iter().find(|m| m.space_id == t.space_id).map(|m| m.space_name.clone()).unwrap_or_default(),
                is_current_space: t.space_id == space.space_id,
            })
            .collect();
        out.sort_by(|a, b| (!a.is_current_space).cmp(&!b.is_current_space).then(a.space_id.cmp(&b.space_id)).then_with(|| a.name_zh.to_lowercase().cmp(&b.name_zh.to_lowercase())));
        Ok(out)
    }

    pub async fn create_type(&self, space: &SpaceContext, names: &NameInput) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        Ok(self.qa.create_type(space.space_id, names.fill()).await?)
    }

    pub async fn update_type(&self, space: &SpaceContext, id: i32, names: &NameInput, is_active: bool) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        match self.qa.update_type(space.space_id, id, names.fill(), is_active).await? {
            true => Ok(()),
            false => Err(http(StatusCode::BAD_REQUEST, "查無問題種類")),
        }
    }

    pub async fn delete_type(&self, space: &SpaceContext, id: i32) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        match self.qa.delete_type(space.space_id, id).await? {
            DeleteOutcome::Deleted => Ok(()),
            DeleteOutcome::NotFound => Err(http(StatusCode::BAD_REQUEST, "查無問題種類")),
            DeleteOutcome::InUse => Err(http(StatusCode::CONFLICT, "仍有問題使用此問題種類，無法刪除")),
        }
    }

    pub async fn items(&self, space: &SpaceContext) -> Result<Vec<QaItemType>, ApiError> {
        require(space, KNOWLEDGE_READ)?;
        Ok(self.qa.items(space.space_id).await?)
    }

    pub async fn create_item(&self, space: &SpaceContext, type_id: i32, names: &NameInput) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        self.ensure_type_in_space(space, type_id).await?;
        Ok(self.qa.create_item(type_id, names.fill()).await?)
    }

    pub async fn update_item(&self, space: &SpaceContext, id: i32, type_id: i32, names: &NameInput, is_active: bool) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        // 先確認細項本身在這個空間（沒有才報「查無細項」），再確認新的種類也在這個空間
        if !self.qa.item_in_space(space.space_id, id).await? {
            return Err(http(StatusCode::BAD_REQUEST, "查無此問題種類細項"));
        }
        self.ensure_type_in_space(space, type_id).await?;
        match self.qa.update_item(space.space_id, id, type_id, names.fill(), is_active).await? {
            true => Ok(()),
            false => Err(http(StatusCode::BAD_REQUEST, "查無此問題種類細項")),
        }
    }

    pub async fn delete_item(&self, space: &SpaceContext, id: i32) -> Result<(), ApiError> {
        require(space, KNOWLEDGE_WRITE)?;
        match self.qa.delete_item(space.space_id, id).await? {
            DeleteOutcome::Deleted => Ok(()),
            DeleteOutcome::NotFound => Err(http(StatusCode::BAD_REQUEST, "查無此問題種類細項")),
            DeleteOutcome::InUse => Err(http(StatusCode::CONFLICT, "仍有問題使用此問題種類細項，無法刪除")),
        }
    }

    /// 細項只能放在這個空間自己的種類底下。
    async fn ensure_type_in_space(&self, space: &SpaceContext, type_id: i32) -> Result<(), ApiError> {
        match self.qa.type_in_space(space.space_id, type_id).await? {
            true => Ok(()),
            false => Err(http(StatusCode::BAD_REQUEST, "查無問題種類")),
        }
    }
}
