//! JWT 設定：簽發者、受眾、有效期，以及簽章金鑰的來源。
//!
//! 金鑰的來源（依序）：
//! 1. 設定值 `Jwt:SigningKey`（環境變數 `Jwt__SigningKey`）；
//! 2. 密鑰檔：`Jwt:SecretFilePath`，沒設就是執行目錄下的 `encryption_config.json`，內容 `{"JWT_SECRET_KEY": "…"}`。
//!
//! 金鑰**不會由程式自動產生或寫入檔案**：找不到、格式不對、還是範本裡的佔位值（以 `<` 開頭）、短於 32 位元組，一律在啟動時失敗，
//! 既有的密鑰檔也不會被覆寫。

use std::{path::Path, time::Duration};

use lib_app::{lib_auth::SubjectTokenOptions, lib_config::Configuration};

const SECRET_FILE_KEY: &str = "JWT_SECRET_KEY";
const MIN_SECRET_BYTES: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum JwtSettingsError {
    #[error("找不到 JWT 密鑰檔：{0}")]
    FileNotFound(String),
    #[error("JWT 密鑰檔不是合法的 JSON：{0}")]
    InvalidJson(String),
    #[error("{SECRET_FILE_KEY} 不存在，或還是範本裡的佔位值：{0}")]
    MissingOrPlaceholder(String),
    #[error("{SECRET_FILE_KEY} 至少需要 {MIN_SECRET_BYTES} 位元組（HS256 要求 256 bits）")]
    TooShort,
}

fn read_secret_file(path: &Path) -> Result<String, JwtSettingsError> {
    let shown = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|_| JwtSettingsError::FileNotFound(shown.clone()))?;
    let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| JwtSettingsError::InvalidJson(shown.clone()))?;
    match json.get(SECRET_FILE_KEY).and_then(|v| v.as_str()) {
        Some(s) if !s.trim().is_empty() && !s.starts_with('<') => Ok(s.to_owned()),
        _ => Err(JwtSettingsError::MissingOrPlaceholder(shown)),
    }
}

/// 時間值寫成正數才採用，否則用預設（0、負數、不是數字都視為沒設定）。
fn positive(config: &Configuration, key: &str) -> Option<f64> {
    config.get(key).and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite() && *n > 0.0)
}

/// 讀取 `Jwt` 區段。`base_dir` 是預設密鑰檔所在的目錄。
pub fn load_subject_options(config: &Configuration, base_dir: &Path) -> Result<SubjectTokenOptions, JwtSettingsError> {
    let non_blank = |key: &str| config.get(key).map(str::trim).filter(|v| !v.is_empty());
    let secret = match non_blank("Jwt:SigningKey") {
        Some(k) => k.to_owned(),
        None => {
            let path = non_blank("Jwt:SecretFilePath").map(Path::new).map(Path::to_path_buf).unwrap_or_else(|| base_dir.join("encryption_config.json"));
            read_secret_file(&path)?
        }
    };
    if secret.len() < MIN_SECRET_BYTES {
        return Err(JwtSettingsError::TooShort);
    }
    Ok(SubjectTokenOptions {
        issuer: non_blank("Jwt:Issuer").unwrap_or("Kaikai").to_owned(),
        audience: non_blank("Jwt:Audience").unwrap_or("Audience").to_owned(),
        signing_key: secret,
        // 換發權杖每次換發都會重新簽發，等於滑動視窗：連續 N 天內有使用就不會被登出
        access_token_lifetime: Duration::from_secs_f64(positive(config, "Jwt:AccessTokenMinutes").unwrap_or(180.0) * 60.0),
        refresh_token_lifetime: Duration::from_secs_f64(positive(config, "Jwt:RefreshTokenDays").unwrap_or(30.0) * 86_400.0),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef-oracle-key";

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            Self::create_unique(&std::env::temp_dir(), || format!("rag-jwt-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
        }
        fn create_unique(base: &Path, mut name: impl FnMut() -> String) -> Self {
            loop {
                let path = base.join(name());
                match std::fs::create_dir(&path) {
                    Ok(()) => return Dir(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("建立測試目錄失敗：{e}"),
                }
            }
        }
        fn write(&self, name: &str, content: &str) -> std::path::PathBuf {
            let p = self.0.join(name);
            std::fs::write(&p, content).unwrap();
            p
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn cfg(json: &str) -> Configuration {
        let mut c = Configuration::new();
        c.add_json_str(json).unwrap();
        c
    }

    #[test]
    fn an_existing_test_directory_is_never_shared_or_removed() {
        let parent = Dir::new();
        let occupied = parent.0.join("occupied");
        std::fs::create_dir(&occupied).unwrap();
        std::fs::write(occupied.join("keep"), "existing").unwrap();
        let mut names = ["occupied", "available"].into_iter();
        let separate = Dir::create_unique(&parent.0, || names.next().unwrap().into());
        assert_eq!(separate.0, parent.0.join("available"));
        drop(separate);
        assert_eq!(std::fs::read_to_string(occupied.join("keep")).unwrap(), "existing");
    }

    #[test]
    fn reads_the_existing_secret_with_compatible_issuer_audience_and_lifetimes() {
        let d = Dir::new();
        d.write("encryption_config.json", &format!(r#"{{"JWT_SECRET_KEY":"{KEY}"}}"#));
        let o = load_subject_options(&cfg("{}"), &d.0).unwrap();
        assert_eq!((o.issuer.as_str(), o.audience.as_str(), o.signing_key.as_str()), ("Kaikai", "Audience", KEY));
        assert_eq!((o.access_token_lifetime.as_secs(), o.refresh_token_lifetime.as_secs()), (3 * 3600, 30 * 86_400));
        assert!(o.validate().is_ok());
    }

    #[test]
    fn configured_values_override_the_defaults_and_bad_numbers_fall_back() {
        let d = Dir::new();
        let f = d.write("secret.json", &format!(r#"{{"JWT_SECRET_KEY":"{KEY}"}}"#));
        let c = cfg(&format!(r#"{{"Jwt":{{"Issuer":"i","Audience":"a","SecretFilePath":{:?},"AccessTokenMinutes":"15","RefreshTokenDays":"7.5"}}}}"#, f.display().to_string()));
        let o = load_subject_options(&c, &d.0).unwrap();
        assert_eq!((o.issuer.as_str(), o.audience.as_str()), ("i", "a"));
        assert_eq!((o.access_token_lifetime.as_secs(), o.refresh_token_lifetime.as_secs()), (900, 648_000));
        for bad in ["0", "-5", "abc", ""] {
            let c = cfg(&format!(r#"{{"Jwt":{{"SecretFilePath":{:?},"AccessTokenMinutes":"{bad}"}}}}"#, f.display().to_string()));
            assert_eq!(load_subject_options(&c, &d.0).unwrap().access_token_lifetime.as_secs(), 10_800, "{bad:?} 視為沒設定");
        }
    }

    #[test]
    fn a_signing_key_in_configuration_wins_over_the_file() {
        let d = Dir::new();
        let c = cfg(&format!(r#"{{"Jwt":{{"SigningKey":"{KEY}"}}}}"#));
        assert_eq!(load_subject_options(&c, &d.0).unwrap().signing_key, KEY, "沒有密鑰檔也能用設定值（例如環境變數）");
    }

    #[test]
    fn fails_fast_and_never_creates_the_secret_when_the_file_is_missing() {
        let d = Dir::new();
        assert!(matches!(load_subject_options(&cfg("{}"), &d.0), Err(JwtSettingsError::FileNotFound(_))));
        assert!(!d.0.join("encryption_config.json").exists(), "不可自動產生密鑰檔");
        let c = cfg(r#"{"Jwt":{"SecretFilePath":"/nonexistent/secret.json"}}"#);
        assert!(matches!(load_subject_options(&c, &d.0), Err(JwtSettingsError::FileNotFound(_))));
    }

    #[test]
    fn fails_fast_and_never_overwrites_an_invalid_secret_file() {
        let d = Dir::new();
        for content in ["{ not json", "[]", "{}", r#"{"JWT_SECRET_KEY":""}"#, r#"{"JWT_SECRET_KEY":"   "}"#, r#"{"JWT_SECRET_KEY":"<replace-with-a-random-secret-value>"}"#, r#"{"JWT_SECRET_KEY":123}"#, r#"{"JWT_SECRET_KEY":"short"}"#] {
            let p = d.write("encryption_config.json", content);
            assert!(load_subject_options(&cfg("{}"), &d.0).is_err(), "{content}");
            assert_eq!(std::fs::read_to_string(&p).unwrap(), content, "既有檔案不可被改動");
        }
    }

    #[test]
    fn a_utf8_bom_in_the_secret_file_is_tolerated() {
        let d = Dir::new();
        d.write("encryption_config.json", &format!("\u{feff}{{\"JWT_SECRET_KEY\":\"{KEY}\"}}"));
        assert!(load_subject_options(&cfg("{}"), &d.0).is_ok());
    }

    #[test]
    fn the_secret_never_appears_in_error_messages() {
        let d = Dir::new();
        d.write("encryption_config.json", r#"{"JWT_SECRET_KEY":"tooshort-but-secret"}"#);
        let e = load_subject_options(&cfg("{}"), &d.0).unwrap_err().to_string();
        assert!(!e.contains("tooshort-but-secret"), "{e}");
    }
}
