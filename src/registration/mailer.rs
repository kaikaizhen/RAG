//! 註冊相關的信件：驗證信與「此信箱已註冊」通知。

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use lib_app::lib_mail::{MailError, MailRequest, MailService};

use super::options::RegistrationOptions;

/// 寄信的實作。正式環境是 SMTP（[`MailService`]），測試換成假的。
#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, request: MailRequest) -> Result<(), MailError>;
}

#[async_trait]
impl Mailer for MailService {
    async fn send(&self, request: MailRequest) -> Result<(), MailError> {
        MailService::send(self, &request).await
    }
}

/// 與 .NET 的 `WebUtility.HtmlEncode` 相同：`& < > " '` 轉成實體，160–255 的字元與非基本平面字元（例如 emoji）轉成數字實體，
/// 其餘（含中日韓文字）原樣保留。
pub fn html_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if (160..=255).contains(&(c as u32)) || (c as u32) > 0xFFFF => out.push_str(&format!("&#{};", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub struct RegistrationMailer {
    mailer: Option<Arc<dyn Mailer>>,
    options: RegistrationOptions,
}

const LOGO_PATH: &str = "/logo-mark.png";
const FONT: &str = "-apple-system,'Segoe UI','PingFang TC','Noto Sans TC','Microsoft JhengHei',Arial,sans-serif";

impl RegistrationMailer {
    pub fn new(mailer: Option<Arc<dyn Mailer>>, options: RegistrationOptions) -> Self {
        Self { mailer, options }
    }

    /// 有沒有設定寄信。沒有就不開放註冊。
    pub fn available(&self) -> bool {
        self.mailer.is_some()
    }

    pub async fn send_verification(&self, email: &str, name: &str, verify_link: &str, valid_for: Duration) -> Result<(), MailError> {
        let hours = valid_for.as_secs().div_ceil(3600);
        let service = html_encode(&self.options.service_name);
        let body = self.layout(
            &format!("點擊連結完成信箱驗證，{hours} 小時內有效。"),
            "請驗證您的信箱",
            &format!(
                r#"<p style="margin:0 0 12px;">{name} 您好，</p>
<p style="margin:0 0 24px;">感謝註冊 {service}。請點擊下方按鈕完成信箱驗證並啟用帳號（{hours} 小時內有效）。</p>
{button}
<p style="margin:24px 0 0;font-size:13px;color:#6b7280;">如果按鈕無法點擊，請複製以下網址到瀏覽器開啟：</p>
<p style="margin:6px 0 0;font-size:12px;line-height:1.5;color:#9ca3af;word-break:break-all;">{link}</p>
<p style="margin:24px 0 0;font-size:13px;color:#6b7280;">如果您沒有註冊過，請忽略這封信，不會建立任何帳號。</p>"#,
                name = html_encode(name),
                button = button(verify_link, "驗證信箱並啟用帳號"),
                link = html_encode(verify_link),
            ),
        );
        self.send(email, format!("請驗證您的 {} 信箱", self.options.service_name), body).await
    }

    pub async fn send_already_registered(&self, email: &str) -> Result<(), MailError> {
        let service = html_encode(&self.options.service_name);
        let body = self.layout(
            "此信箱已經有帳號，請直接登入。",
            "此信箱已經註冊過了",
            &format!(
                r#"<p style="margin:0 0 12px;">您好，</p>
<p style="margin:0 0 24px;">有人嘗試以這個信箱註冊 {service}，但此信箱已經有帳號了，請直接登入；如果忘記密碼，請聯絡管理員。</p>
{button}
<p style="margin:24px 0 0;font-size:13px;color:#6b7280;">如果不是您本人操作，請忽略這封信，您的帳號不會有任何變動。</p>"#,
                button = button(&self.options.site_link("/login"), "前往登入"),
            ),
        );
        self.send(email, format!("此信箱已註冊 {}", self.options.service_name), body).await
    }

    async fn send(&self, email: &str, subject: String, body: String) -> Result<(), MailError> {
        let mailer = self.mailer.as_ref().expect("沒有寄信設定時不會走到這裡（EnsureOpen 已擋下）");
        mailer.send(MailRequest { to: vec![email.to_owned()], subject, body, is_html: true, ..Default::default() }).await
    }

    fn layout(&self, preheader: &str, heading: &str, content: &str) -> String {
        let service = html_encode(&self.options.service_name);
        let logo = html_encode(&self.options.site_link(LOGO_PATH));
        let (preheader, heading) = (html_encode(preheader), html_encode(heading));
        format!(
            r##"<!doctype html>
<html lang="zh-TW">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<title>{heading}</title>
</head>
<body style="margin:0;padding:0;background:#f4f4f5;">
<div style="display:none;max-height:0;overflow:hidden;opacity:0;color:transparent;">{preheader}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background:#f4f4f5;">
<tr><td align="center" style="padding:32px 16px;">
  <table role="presentation" width="560" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:560px;background:#ffffff;border-radius:16px;border:1px solid #e5e7eb;">
    <tr><td align="center" style="padding:32px 32px 8px;">
      <table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin:0 auto;"><tr><td bgcolor="#ffffff" style="background:#ffffff;border-radius:20px;padding:6px;">
      <img src="{logo}" width="72" height="72" alt="{service}" style="display:block;border:0;width:72px;height:72px;">
      </td></tr></table>
      <div style="margin-top:8px;font-family:{FONT};font-size:18px;font-weight:700;color:#111827;">{service}</div>
    </td></tr>
    <tr><td style="padding:16px 40px 40px;font-family:{FONT};font-size:15px;line-height:1.7;color:#374151;">
      <h1 style="margin:0 0 20px;text-align:center;font-size:22px;line-height:1.4;color:#111827;">{heading}</h1>
      {content}
    </td></tr>
  </table>
  <p style="margin:16px 0 0;font-family:{FONT};font-size:12px;line-height:1.6;color:#9ca3af;">這是 {service} 系統自動寄出的信件，請勿直接回覆。</p>
</td></tr>
</table>
</body>
</html>"##
        )
    }
}

fn button(href: &str, label: &str) -> String {
    format!(
        r##"<table role="presentation" align="center" cellpadding="0" cellspacing="0" border="0" style="margin:0 auto;">
<tr><td align="center" bgcolor="#111827" style="border-radius:10px;">
<a href="{href}" style="display:inline-block;padding:14px 32px;font-family:{FONT};font-size:16px;font-weight:700;color:#ffffff;text-decoration:none;border-radius:10px;">{label}</a>
</td></tr>
</table>"##,
        href = html_encode(href),
        label = html_encode(label),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct RecordingMailer {
        pub sent: Mutex<Vec<MailRequest>>,
    }

    #[async_trait]
    impl Mailer for RecordingMailer {
        async fn send(&self, request: MailRequest) -> Result<(), MailError> {
            self.sent.lock().unwrap().push(request);
            Ok(())
        }
    }

    fn options() -> RegistrationOptions {
        RegistrationOptions { enabled: true, verify_url_base: "https://web.test/verify-email".into(), ..Default::default() }
    }

    #[test]
    fn html_encode_matches_the_legacy_encoder() {
        assert_eq!(html_encode("<b>小明</b>"), "&lt;b&gt;小明&lt;/b&gt;");
        assert_eq!(html_encode("a&b \"q\" 'x'"), "a&amp;b &quot;q&quot; &#39;x&#39;");
        assert_eq!(html_encode("é © ñ"), "&#233; &#169; &#241;");
        assert_eq!(html_encode("😀 emoji"), "&#128512; emoji");
        assert_eq!(html_encode("中文 ≠ ※"), "中文 ≠ ※");
        assert_eq!(html_encode("x=1;y>2"), "x=1;y&gt;2");
        assert_eq!(html_encode(""), "");
    }

    #[tokio::test]
    async fn verification_mail_has_the_logo_button_fallback_link_and_escaped_name() {
        let rec = Arc::new(RecordingMailer::default());
        let m = RegistrationMailer::new(Some(rec.clone()), options());
        m.send_verification("a@example.com", "<b>小明</b>", "https://web.test/verify-email?token=abc&x=1", Duration::from_secs(24 * 3600)).await.unwrap();
        let sent = rec.sent.lock().unwrap();
        let mail = &sent[0];
        assert_eq!((mail.to.as_slice(), mail.is_html, mail.subject.as_str()), (&["a@example.com".to_owned()][..], true, "請驗證您的 RAGence 信箱"));
        assert!(mail.body.contains("src=\"https://web.test/logo-mark.png\""));
        assert_eq!(mail.body.matches("https://web.test/verify-email?token=abc&amp;x=1").count(), 2, "按鈕一次、備用網址文字一次，而且 & 要跳脫");
        assert!(mail.body.contains("驗證信箱並啟用帳號") && mail.body.contains("24 小時內有效"));
        assert!(!mail.body.contains("<b>小明</b>") && mail.body.contains("&lt;b&gt;小明&lt;/b&gt;"), "名稱必須跳脫，避免有人用名稱塞進 HTML");
        assert!(mail.body.starts_with("<!doctype html>") && mail.body.contains("lang=\"zh-TW\""));
    }

    #[tokio::test]
    async fn already_registered_mail_links_to_login_and_has_no_verification_link() {
        let rec = Arc::new(RecordingMailer::default());
        RegistrationMailer::new(Some(rec.clone()), options()).send_already_registered("a@example.com").await.unwrap();
        let sent = rec.sent.lock().unwrap();
        assert!(sent[0].body.contains("href=\"https://web.test/login\"") && !sent[0].body.contains("verify-email"));
        assert_eq!(sent[0].subject, "此信箱已註冊 RAGence");
    }

    #[tokio::test]
    async fn validity_hours_round_up_and_service_name_is_escaped() {
        let rec = Arc::new(RecordingMailer::default());
        let o = RegistrationOptions { service_name: "R&D <x>".into(), ..options() };
        RegistrationMailer::new(Some(rec.clone()), o).send_verification("a@example.com", "A", "https://web.test/v?token=1", Duration::from_secs(90 * 60)).await.unwrap();
        let body = rec.sent.lock().unwrap()[0].body.clone();
        assert!(body.contains("2 小時內有效") && body.contains("R&amp;D &lt;x&gt;") && !body.contains("R&D <x>"));
    }

    #[test]
    fn availability_follows_whether_a_mailer_is_configured() {
        assert!(!RegistrationMailer::new(None, options()).available());
        assert!(RegistrationMailer::new(Some(Arc::new(RecordingMailer::default())), options()).available());
    }
}
