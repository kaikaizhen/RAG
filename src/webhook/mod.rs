//! Webhook 網址與簽章。
pub mod repository;
pub mod service;
use std::net::{IpAddr, Ipv4Addr};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use url::{Host, Url};

/// 依原始位址檢查可供伺服器連線的公開網路範圍。
pub fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let [a,b,c,_] = ip.octets();
            !(a == 0 || a == 10 || (a == 100 && (64..=127).contains(&b)) || a == 127
                || (a == 169 && b == 254) || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 0 && (c == 0 || c == 2)) || (a == 192 && b == 168)
                || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113) || a >= 224)
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() { return is_public_address(v4.into()); }
            let b = ip.octets();
            if ip.is_loopback() || ip.is_unspecified() || ip.is_unicast_link_local() || ip.is_multicast()
                || (b[0] & 0xfe == 0xfc) || (b[0] == 0xfe && b[1] & 0xc0 == 0xc0)
                || b[..4] == [0x20, 0x01, 0x0d, 0xb8] { return false; }
            if b[..2] == [0x20, 0x02] { return is_public_address(Ipv4Addr::new(b[2],b[3],b[4],b[5]).into()); }
            if b[..4] == [0x00, 0x64, 0xff, 0x9b] { return is_public_address(Ipv4Addr::new(b[12],b[13],b[14],b[15]).into()); }
            true
        }
    }
}

pub fn validate_url(input: &str) -> Result<Url, &'static str> {
    if input.trim().is_empty() || input.encode_utf16().count() > 500 { return Err("網址必填，且不能超過 500 個字元"); }
    let url = Url::parse(input.trim()).map_err(|_| "網址格式不正確")?;
    if url.scheme() != "https" { return Err("Webhook 一律要使用 https://"); }
    if !url.username().is_empty() || url.password().is_some() { return Err("網址不能包含帳號密碼"); }
    match url.host() {
        Some(Host::Domain(host)) => {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            if host == "localhost" || [".localhost", ".local", ".internal", ".lan", ".home", ".intranet"].iter().any(|s| host.ends_with(s)) {
                return Err("不能使用 localhost 或內部網域；Webhook 由伺服器發出，只能連到公開網路上的 https 網址");
            }
            if !host.contains('.') { return Err("請使用完整的網域名稱"); }
        }
        Some(Host::Ipv4(ip)) if !is_public_address(ip.into()) => return Err("不能使用內部或保留的 IP 位址"),
        Some(Host::Ipv6(ip)) if !is_public_address(ip.into()) => return Err("不能使用內部或保留的 IP 位址"),
        None => return Err("網址格式不正確"),
        _ => {}
    }
    Ok(url)
}

pub fn signature(secret: &str, timestamp: i64, body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC 接受任意長度金鑰");
    mac.update(format!("{timestamp}.{body}").as_bytes());
    format!("sha256={}", mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsafe_destinations_and_embedded_private_addresses_are_rejected() {
        for url in ["http://example.com", "https://localhost", "https://router.local", "https://127.0.0.1", "https://169.254.169.254", "https://[::ffff:127.0.0.1]", "https://[2002:0a00:0001::]", "https://user:pass@example.com"] {
            assert!(validate_url(url).is_err(), "{url}");
        }
        assert!(validate_url("https://example.com/webhook").is_ok());
        assert!(validate_url("https://8.8.8.8").is_ok());
        assert!(!is_public_address("64:ff9b::a00:1".parse().unwrap()));
    }
    #[test]
    fn signature_covers_timestamp_and_the_exact_body() {
        assert_eq!(signature("secret", 123, "hello"), "sha256=f89c0a0e96fa6304a7ebd5ecaf13bc1beb859577cd7cafb7bdbc43c3bc2f6afa");
        assert_ne!(signature("secret", 123, "hello"), signature("secret", 124, "hello"));
    }
}

#[derive(Debug)]
pub struct SendResult { pub status: Option<u16>, pub error: Option<String>, pub permanent: bool }

/// 每次送出都重新解析並檢查所有位址，連線固定使用檢查過的結果。
pub async fn send(url: &str, event: &str, delivery_id: i32, body: &str, secret: &str, timestamp: i64) -> SendResult {
    let target = match validate_url(url) { Ok(v) => v, Err(e) => return SendResult { status: None, error: Some(e.into()), permanent: true } };
    let host = target.host_str().unwrap_or_default();
    let port = target.port_or_known_default().unwrap_or(443);
    let addresses: Vec<_> = match tokio::net::lookup_host((host.trim_matches(['[', ']']), port)).await {
        Ok(iter) => iter.collect(),
        Err(_) => return SendResult { status: None, error: Some("網域解析失敗".into()), permanent: false },
    };
    if addresses.is_empty() || addresses.iter().any(|a| !is_public_address(a.ip())) {
        return SendResult { status: None, error: Some("這個網域指向內部或保留的位址，已拒絕連線".into()), permanent: true };
    }
    let client = match reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(5)).timeout(std::time::Duration::from_secs(10))
        .resolve_to_addrs(host, &addresses).build() {
        Ok(client) => client,
        Err(_) => return SendResult { status: None, error: Some("無法建立連線".into()), permanent: false },
    };
    match client.post(target).header("User-Agent", "RAG-Webhook/1.0")
        .header("Content-Type", "application/json").header("X-RAG-Event", event)
        .header("X-RAG-Delivery", delivery_id.to_string()).header("X-RAG-Timestamp", timestamp.to_string())
        .header("X-RAG-Signature", signature(secret, timestamp, body)).body(body.to_owned()).send().await {
        Ok(response) => { let status = response.status().as_u16(); SendResult { status: Some(status), error: if response.status().is_success() { None } else { Some(format!("對方回應 HTTP {status}")) }, permanent: false } }
        Err(error) => SendResult { status: None, error: Some(if error.is_timeout() { "逾時（10 秒內沒有回應）".into() } else { "連線失敗".into() }), permanent: false },
    }
}

/// 密鑰由登入簽章金鑰衍生；資料格式為 nonce、認證標籤、密文。
pub struct SecretProtector(aes_gcm::Aes256Gcm);
impl SecretProtector {
    pub fn new(signing_key: &[u8]) -> Self {
        use aes_gcm::KeyInit;
        let mut key = [0u8; 32];
        hkdf::Hkdf::<Sha256>::new(None, signing_key).expand(b"rag:webhook-secret:v1", &mut key).expect("衍生密鑰長度有效");
        Self(aes_gcm::Aes256Gcm::new_from_slice(&key).expect("密鑰長度有效"))
    }
    pub fn protect(&self, secret: &str) -> Result<String, &'static str> {
        use aes_gcm::aead::{AeadInPlace, generic_array::GenericArray};
        use base64::Engine;
        let mut nonce = [0u8; 12]; getrandom::fill(&mut nonce).map_err(|_| "無法產生隨機數")?;
        let mut cipher = secret.as_bytes().to_vec();
        let tag = self.0.encrypt_in_place_detached(GenericArray::from_slice(&nonce), b"", &mut cipher).map_err(|_| "密鑰加密失敗")?;
        let mut bytes = nonce.to_vec(); bytes.extend_from_slice(&tag); bytes.extend_from_slice(&cipher);
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    }
    pub fn unprotect(&self, protected: &str) -> Result<String, &'static str> {
        use aes_gcm::aead::{AeadInPlace, generic_array::GenericArray};
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(protected).map_err(|_| "密鑰格式錯誤")?;
        if bytes.len() < 28 { return Err("密鑰格式錯誤"); }
        let mut plain = bytes[28..].to_vec();
        self.0.decrypt_in_place_detached(GenericArray::from_slice(&bytes[..12]), b"", &mut plain, GenericArray::from_slice(&bytes[12..28])).map_err(|_| "密鑰解密失敗")?;
        String::from_utf8(plain).map_err(|_| "密鑰格式錯誤")
    }
}
#[cfg(test)]
mod protector_tests {
    use super::*;
    #[test]
    fn secrets_round_trip_and_tampering_is_rejected() {
        let protector = SecretProtector::new(b"signing-key");
        let encrypted = protector.protect("whsec_example").unwrap();
        assert!(!encrypted.contains("whsec_example"));
        assert_eq!(protector.unprotect(&encrypted).unwrap(), "whsec_example");
        assert!(SecretProtector::new(b"different").unprotect(&encrypted).is_err());
        assert!(protector.unprotect("AAAA").is_err());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryState {
    pub status: &'static str,
    pub attempts: u32,
    pub next_attempt_at: Option<i64>,
    pub last_status_code: Option<u16>,
    pub last_error: Option<String>,
    pub delivered_at: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookState { pub is_active: bool, pub consecutive_failures: u32, pub disabled_reason: Option<String> }
impl DeliveryState {
    pub fn record(&mut self, hook: &mut HookState, result: SendResult, now: i64) -> bool {
        self.attempts += 1;
        self.last_status_code = result.status;
        let success = result.status.is_some_and(|s| (200..300).contains(&s));
        self.last_error = if success { None } else { result.error };
        if success {
            self.status = "Succeeded"; self.delivered_at = Some(now); self.next_attempt_at = None;
            hook.consecutive_failures = 0;
        } else if result.permanent || self.attempts >= 6 {
            self.status = "Dead"; self.next_attempt_at = None;
            hook.consecutive_failures += 1;
            if hook.is_active && hook.consecutive_failures >= 5 {
                hook.is_active = false;
                hook.disabled_reason = Some("連續 5 筆通知都送不出去，已自動停用".into());
                return true;
            }
        } else {
            self.status = "Pending";
            self.next_attempt_at = Some(now + [60, 300, 1800, 7200, 43200][(self.attempts - 1) as usize]);
        }
        false
    }
}
#[cfg(test)]
mod delivery_tests {
    use super::*;
    fn pending() -> DeliveryState { DeliveryState { status:"Pending", attempts:0, next_attempt_at:Some(0), last_status_code:None, last_error:None, delivered_at:None } }
    fn failed(permanent: bool) -> SendResult { SendResult { status:Some(500), error:Some("failure".into()), permanent } }
    #[test]
    fn retries_use_backoff_and_five_dead_deliveries_disable_the_hook() {
        let mut hook = HookState { is_active:true, consecutive_failures:0, disabled_reason:None };
        for index in 0..5 {
            let mut delivery = pending();
            for (attempt, delay) in [60,300,1800,7200,43200].into_iter().enumerate() {
                assert!(!delivery.record(&mut hook, failed(false), 100));
                assert_eq!(delivery.attempts, attempt as u32 + 1);
                assert_eq!(delivery.next_attempt_at, Some(100 + delay));
            }
            assert_eq!(delivery.record(&mut hook, failed(false), 100), index == 4);
            assert_eq!(delivery.status, "Dead");
        }
        assert!(!hook.is_active);
    }
    #[test]
    fn success_resets_failures_and_permanent_failure_is_immediately_dead() {
        let mut hook = HookState { is_active:true, consecutive_failures:2, disabled_reason:None };
        let mut delivery = pending();
        delivery.record(&mut hook, SendResult { status:Some(204), error:None, permanent:false }, 20);
        assert_eq!(delivery.status,"Succeeded"); assert_eq!(hook.consecutive_failures,0);
        let mut delivery = pending(); delivery.record(&mut hook, failed(true), 30);
        assert_eq!(delivery.status,"Dead"); assert_eq!(hook.consecutive_failures,1);
    }
}
