//! 自行註冊：信箱加密碼 → 寄驗證信 → 點連結後才建立帳號與個人 Space。

pub mod mailer;
pub mod options;
pub mod service;
pub mod token;

pub use options::RegistrationOptions;
pub use service::RegistrationService;
