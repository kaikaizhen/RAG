//! 註冊流程。
//!
//! `register`：驗證輸入 → 同一信箱冷卻期內只處理一次 → 信箱已有帳號就寄「已註冊」通知，否則寄驗證信。
//! 不論信箱是否已註冊，回應都一樣，避免被用來探測哪些信箱有帳號。
//! `verify_email`：解開連結，**這時才建立帳號**與個人 Space；同一個連結點兩次無害。

use std::{str::FromStr, sync::Arc, time::Duration};

use lib_app::{
    lib_cache::{Cache, EntryOptions, Instance, NoStore},
    lib_http::{ApiError, HttpError, StatusCode},
    lib_mail::MailError,
    lib_password::PasswordHasher,
};

use super::{
    mailer::RegistrationMailer,
    options::RegistrationOptions,
    token::{RegistrationIntent, RegistrationTokens},
};
use crate::db::{
    space::truncate_utf16,
    user::{CreateOutcome, NewUser, UserRepository},
};

const MAX_EMAIL_LENGTH: usize = 254;
const MAX_NAME_LENGTH: usize = 50;
/// 與密碼雜湊器的上限一致；超過的密碼之後也無法登入，所以註冊時就擋下。
pub(crate) const MAX_PASSWORD_LENGTH: usize = 128;

pub struct RegistrationService {
    users: Arc<dyn UserRepository>,
    options: RegistrationOptions,
    hasher: Arc<PasswordHasher>,
    tokens: RegistrationTokens,
    mailer: RegistrationMailer,
    /// 同一信箱的冷卻期，放在記憶體（單一程序內有效）。
    cooldown: Cache<NoStore>,
}

fn bad_request(message: impl Into<String>) -> ApiError {
    HttpError::new(StatusCode::BAD_REQUEST, message).into()
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 信箱必須是只含 ASCII 的合法位址（`Account` 欄位是 latin1，非 ASCII 字元要在這裡就擋掉，而不是寫入時才被資料庫拒絕），
/// 網域要有 `.`，而且不能是「顯示名稱 <位址>」或多個位址這類形式。回傳小寫的正規化結果。
pub fn normalize_email(account: &str) -> Option<String> {
    let value = account.trim();
    let valid = !value.is_empty()
        && value.len() <= MAX_EMAIL_LENGTH
        && value.is_ascii()
        && lettre::Address::from_str(value).is_ok_and(|a| a.to_string() == value && a.domain().contains('.'));
    valid.then(|| value.to_ascii_lowercase())
}

fn clean(name: Option<&str>) -> Option<String> {
    let value = name?.trim();
    (!value.is_empty()).then(|| truncate_utf16(value, MAX_NAME_LENGTH))
}

/// 與 `Uri.EscapeDataString` 相同：只保留 RFC 3986 的非保留字元，其餘轉成 `%XX`。
fn escape_data_string(value: &str) -> String {
    value.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

impl RegistrationService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        options: RegistrationOptions,
        hasher: Arc<PasswordHasher>,
        tokens: RegistrationTokens,
        mailer: RegistrationMailer,
        cooldown_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        let cooldown = Cache::with_clock(Default::default(), NoStore, cooldown_clock).expect("預設的快取選項合法");
        Self { users, options, hasher, tokens, mailer, cooldown }
    }

    fn ensure_open(&self) -> Result<(), ApiError> {
        if self.options.enabled && self.mailer.available() {
            Ok(())
        } else {
            Err(HttpError::new(StatusCode::SERVICE_UNAVAILABLE, "目前未開放註冊").into())
        }
    }

    fn cooldown_key(email: &str) -> String {
        format!("register:{email}")
    }

    pub async fn register(&self, account: &str, password: &str, name_zh: Option<&str>, name_en: Option<&str>, name_other: Option<&str>) -> Result<(), ApiError> {
        self.ensure_open()?;
        let email = normalize_email(account).ok_or_else(|| bad_request("請輸入有效的電子信箱"))?;
        if utf16_len(password) < self.options.password_min_length {
            return Err(bad_request(format!("密碼長度至少需要 {} 個字元", self.options.password_min_length)));
        }
        if utf16_len(password) > MAX_PASSWORD_LENGTH {
            return Err(bad_request(format!("密碼長度不可超過 {MAX_PASSWORD_LENGTH} 個字元")));
        }

        // 同一信箱在冷卻期內只處理一次：不重複寄信，也讓回應時間不隨信箱狀態變化
        let key = Self::cooldown_key(&email);
        if self.cooldown.get::<bool>(&key, Instance::Memory).await.map_err(internal)?.is_some() {
            return Ok(());
        }
        let cooldown = EntryOptions { expiration: Some(Duration::from_secs(self.options.resend_cooldown_seconds)), local_expiration: None };
        self.cooldown.set(&key, &true, &cooldown, Instance::Memory).await.map_err(internal)?;

        match self.send_for(&email, password, name_zh, name_en, name_other).await {
            Err(Failure::Delivery) => {
                // 寄信失敗讓使用者可以立即重試，不要把他卡在冷卻期
                let _ = self.cooldown.remove(&key, Instance::Memory).await;
                Err(HttpError::new(StatusCode::SERVICE_UNAVAILABLE, "驗證信寄送失敗，請稍後再試").into())
            }
            Err(Failure::Other(e)) => Err(e),
            Ok(()) => Ok(()),
        }
    }

    async fn send_for(&self, email: &str, password: &str, name_zh: Option<&str>, name_en: Option<&str>, name_other: Option<&str>) -> Result<(), Failure> {
        if self.users.account_exists(email).await.map_err(|e| Failure::Other(e.into()))? {
            return self.mailer.send_already_registered(email).await.map_err(Failure::from);
        }
        let fallback = email.split('@').next().unwrap_or(email).to_owned();
        let zh = clean(name_zh).or_else(|| clean(name_en)).or_else(|| clean(name_other)).unwrap_or(fallback);
        let en = clean(name_en).or_else(|| clean(name_other)).unwrap_or_else(|| zh.clone());
        let other = clean(name_other).unwrap_or_else(|| en.clone());

        let (hasher, pw) = (self.hasher.clone(), password.to_owned());
        let password_hash = tokio::task::spawn_blocking(move || hasher.hash(&pw)).await.map_err(|e| Failure::Other(internal(e)))?;
        let lifetime = Duration::from_secs(u64::from(self.options.token_lifetime_hours) * 3600);
        let token = self.tokens.protect(&RegistrationIntent { email: email.to_owned(), password_hash, name_zh: zh.clone(), name_en: en, name_other: other }, lifetime);
        let separator = if self.options.verify_url_base.contains('?') { '&' } else { '?' };
        let link = format!("{}{separator}token={}", self.options.verify_url_base, escape_data_string(&token));
        self.mailer.send_verification(email, &zh, &link, lifetime).await.map_err(Failure::from)
    }

    pub async fn verify_email(&self, token: &str) -> Result<(), ApiError> {
        self.ensure_open()?;
        let intent = self.tokens.try_unprotect(token).ok_or_else(|| bad_request("驗證連結無效或已過期，請重新註冊"))?;
        // 帳號已存在（例如連結被點了兩次）視為成功
        if self.users.account_exists(&intent.email).await? {
            return Ok(());
        }
        // 同時被點兩次時，輸的那一個會得到 `AlreadyExists`，也視為成功
        let _: CreateOutcome = self
            .users
            .create_with_personal_space(NewUser { account: intent.email, password_hash: intent.password_hash, name_zh: intent.name_zh, name_en: intent.name_en, name_other: intent.name_other })
            .await?;
        Ok(())
    }
}

enum Failure {
    Delivery,
    Other(ApiError),
}

impl From<MailError> for Failure {
    fn from(e: MailError) -> Self {
        match e {
            MailError::Delivery => Failure::Delivery,
            other => Failure::Other(internal(other)),
        }
    }
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(e.to_string())
}
