use serde::Deserialize;

/// 設定檔區段 `Registration`。預設**關閉**。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct RegistrationOptions {
    pub enabled: bool,
    /// 前端驗證頁的完整網址；信中的連結是「此網址?token=…」。
    pub verify_url_base: String,
    pub token_lifetime_hours: u32,
    /// 同一個信箱在這段時間內只處理一次，避免被拿來狂寄信。
    pub resend_cooldown_seconds: u64,
    pub password_min_length: usize,
    pub service_name: String,
}

impl Default for RegistrationOptions {
    fn default() -> Self {
        Self { enabled: false, verify_url_base: String::new(), token_lifetime_hours: 24, resend_cooldown_seconds: 60, password_min_length: 8, service_name: "RAGence".into() }
    }
}

impl RegistrationOptions {
    /// 啟用時一定要設好寄信與驗證頁網址，否則啟動就失敗，而不是等到第一位使用者註冊才發現。
    pub fn validate(&self, mail_configured: bool) -> Result<(), &'static str> {
        if !self.enabled {
            return Ok(());
        }
        if !mail_configured {
            return Err("Registration:Enabled 需要寄信設定；請設定 Library__Mail__Host / Account / Password。");
        }
        let absolute = self.verify_url_base.split_once("://").is_some_and(|(scheme, rest)| !scheme.is_empty() && !rest.is_empty() && !rest.starts_with('/') && !self.verify_url_base.contains(char::is_whitespace));
        if !absolute {
            return Err("Registration:Enabled 需要完整的 Registration:VerifyUrlBase（例如 https://example.com/verify-email）。");
        }
        if self.token_lifetime_hours == 0 {
            return Err("Registration:TokenLifetimeHours 必須大於 0。");
        }
        Ok(())
    }

    /// 前端網站的位址（驗證連結的 scheme://host[:port]），組出其他頁面的連結用，例如登入頁與 logo。
    pub fn site_link(&self, path: &str) -> String {
        match self.verify_url_base.split_once("://") {
            Some((scheme, rest)) => {
                let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
                format!("{scheme}://{authority}{path}")
            }
            None => path.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled() -> RegistrationOptions {
        RegistrationOptions { enabled: true, verify_url_base: "https://web.test/verify-email".into(), ..Default::default() }
    }

    #[test]
    fn defaults_are_closed_and_match_the_documented_values() {
        let d = RegistrationOptions::default();
        assert!(!d.enabled);
        assert_eq!((d.token_lifetime_hours, d.resend_cooldown_seconds, d.password_min_length, d.service_name.as_str()), (24, 60, 8, "RAGence"));
        assert!(d.validate(false).is_ok(), "關閉時不檢查其他設定");
    }

    #[test]
    fn enabling_requires_mail_and_an_absolute_verify_url() {
        assert!(enabled().validate(true).is_ok());
        assert!(enabled().validate(false).unwrap_err().contains("寄信"));
        for bad in ["", "verify-email", "/verify-email", "https://", "://x", "http:// x", "https:///path"] {
            let o = RegistrationOptions { verify_url_base: bad.into(), ..enabled() };
            assert!(o.validate(true).unwrap_err().contains("VerifyUrlBase"), "{bad:?}");
        }
        assert!(RegistrationOptions { token_lifetime_hours: 0, ..enabled() }.validate(true).is_err());
    }

    #[test]
    fn site_links_use_the_scheme_and_authority_of_the_verify_url() {
        assert_eq!(enabled().site_link("/login"), "https://web.test/login");
        let o = RegistrationOptions { verify_url_base: "http://localhost:3000/a/b?x=1#h".into(), ..enabled() };
        assert_eq!(o.site_link("/logo-mark.png"), "http://localhost:3000/logo-mark.png");
        assert_eq!(RegistrationOptions { verify_url_base: "https://web.test".into(), ..enabled() }.site_link("/login"), "https://web.test/login");
    }
}
