//! 驗證連結用的權杖：把「註冊意圖」（信箱、密碼雜湊、名稱）加密後放進連結，點了連結才建立帳號。
//!
//! 連結裡沒有明文密碼，而且在點擊之前資料庫裡不存在該帳號，所以不會有人搶先用別人的信箱佔住帳號。
//!
//! 明文的二進位格式（小端序；字串為「7 位元編碼的位元組長度 + UTF-8」）：
//!
//! ```text
//! version(=2) · expires(u32, Unix 秒) · flags · email
//! 密碼雜湊：flags 帶 CompactHash 時為 iterations(i32) · saltLen(u8) · salt · hashLen(u8) · hash，否則為整串字串
//! nameZh · [nameEn，除非與 nameZh 相同] · [nameOther，除非與 nameEn 相同]
//! ```
//!
//! 外層由 `Sealer` 加密（金鑰以 HKDF-SHA256 從簽章金鑰衍生，AES-GCM，用途綁定在附加資料裡）；這個格式與舊版後端相同，
//! 遷移當下已經寄出、還沒點的連結仍然有效。

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use lib_app::lib_encryption::Sealer;

const VERSION: u8 = 2;
const HASH_PREFIX: &str = "pbkdf2-sha512$";
const COMPACT_HASH: u8 = 1;
const EN_SAME_AS_ZH: u8 = 2;
const OTHER_SAME_AS_EN: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationIntent {
    pub email: String,
    pub password_hash: String,
    pub name_zh: String,
    pub name_en: String,
    pub name_other: String,
}

/// 以秒為單位的 Unix 時間。
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct RegistrationTokens {
    sealer: Sealer,
    clock: Clock,
}

impl RegistrationTokens {
    pub fn new(signing_key: &[u8], clock: Clock) -> Self {
        Self { sealer: Sealer::new(signing_key, "rag:registration:v1", "rag:registration:v2"), clock }
    }

    pub fn protect(&self, intent: &RegistrationIntent, lifetime: Duration) -> String {
        let expires = (self.clock)() + lifetime.as_secs() as i64;
        // 格式只有 32 位元的到期時間（到 2106 年）；超過就是設定出了問題，不要默默截斷
        let expires = u32::try_from(expires).expect("權杖到期時間超出格式能表示的範圍");
        self.sealer.seal(&pack(intent, expires))
    }

    /// 解不開、已過期、格式不對、尾端有多餘資料，一律回 `None`。
    pub fn try_unprotect(&self, token: &str) -> Option<RegistrationIntent> {
        let plain = self.sealer.open(token)?;
        let (intent, expires) = unpack(&plain)?;
        ((self.clock)() <= i64::from(expires)).then_some(intent)
    }
}

// ── 二進位格式 ────────────────────────────────────────────────────────

fn write_string(out: &mut Vec<u8>, s: &str) {
    let mut len = s.len() as u32;
    loop {
        let byte = (len & 0x7f) as u8;
        len >>= 7;
        if len == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        (self.0.len() >= n).then(|| {
            let (head, tail) = self.0.split_at(n);
            self.0 = tail;
            head
        })
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    fn string(&mut self) -> Option<String> {
        let (mut len, mut shift) = (0usize, 0u32);
        loop {
            let b = self.u8()?;
            len |= usize::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                return None;
            }
        }
        String::from_utf8(self.take(len)?.to_vec()).ok()
    }
}

/// 雜湊能無損還原成「迭代次數 + salt + hash」才用緊湊格式（比 base64 文字短）。
fn parse_hash(value: &str) -> Option<(i32, Vec<u8>, Vec<u8>)> {
    let rest = value.strip_prefix(HASH_PREFIX)?;
    let parts: Vec<&str> = rest.split('$').collect();
    let [iterations, salt_b64, hash_b64] = parts.as_slice() else { return None };
    let iterations: i32 = iterations.parse().ok().filter(|i| *i >= 1)?;
    let (salt, hash) = (B64.decode(salt_b64).ok()?, B64.decode(hash_b64).ok()?);
    let fits = |b: &[u8]| (1..=255).contains(&b.len());
    // 必須能無損還原成原本的文字
    (fits(&salt) && fits(&hash) && B64.encode(&salt) == *salt_b64 && B64.encode(&hash) == *hash_b64).then_some((iterations, salt, hash))
}

fn pack(intent: &RegistrationIntent, expires: u32) -> Vec<u8> {
    let compact = parse_hash(&intent.password_hash);
    let mut flags = 0u8;
    if compact.is_some() {
        flags |= COMPACT_HASH;
    }
    if intent.name_en == intent.name_zh {
        flags |= EN_SAME_AS_ZH;
    }
    if intent.name_other == intent.name_en {
        flags |= OTHER_SAME_AS_EN;
    }
    let mut out = vec![VERSION];
    out.extend_from_slice(&expires.to_le_bytes());
    out.push(flags);
    write_string(&mut out, &intent.email);
    match compact {
        Some((iterations, salt, hash)) => {
            out.extend_from_slice(&iterations.to_le_bytes());
            out.push(salt.len() as u8);
            out.extend_from_slice(&salt);
            out.push(hash.len() as u8);
            out.extend_from_slice(&hash);
        }
        None => write_string(&mut out, &intent.password_hash),
    }
    write_string(&mut out, &intent.name_zh);
    if flags & EN_SAME_AS_ZH == 0 {
        write_string(&mut out, &intent.name_en);
    }
    if flags & OTHER_SAME_AS_EN == 0 {
        write_string(&mut out, &intent.name_other);
    }
    out
}

fn unpack(plain: &[u8]) -> Option<(RegistrationIntent, u32)> {
    let mut r = Reader(plain);
    if r.u8()? != VERSION {
        return None;
    }
    let expires = r.u32()?;
    let flags = r.u8()?;
    let email = r.string()?;
    let password_hash = if flags & COMPACT_HASH != 0 {
        let iterations = r.i32()?;
        let salt_len = usize::from(r.u8()?);
        let salt = r.take(salt_len)?;
        let hash_len = usize::from(r.u8()?);
        let hash = r.take(hash_len)?;
        format!("{HASH_PREFIX}{iterations}${}${}", B64.encode(salt), B64.encode(hash))
    } else {
        r.string()?
    };
    let name_zh = r.string()?;
    let name_en = if flags & EN_SAME_AS_ZH != 0 { name_zh.clone() } else { r.string()? };
    let name_other = if flags & OTHER_SAME_AS_EN != 0 { name_en.clone() } else { r.string()? };
    // 不允許尾端多餘資料
    r.0.is_empty().then_some((RegistrationIntent { email, password_hash, name_zh, name_en, name_other }, expires))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    const KEY: &[u8] = b"0123456789abcdef0123456789abcdef-oracle-key";
    const HASH: &str = "pbkdf2-sha512$210000$fjH5YQeItpbyM89tY7hZsA==$MYHuuce25PSYfPV1Drubju6u/biQWpcHsOww8grAKX4=";

    fn tokens_at(now: i64) -> (RegistrationTokens, Arc<AtomicI64>) {
        let t = Arc::new(AtomicI64::new(now));
        let n = t.clone();
        (RegistrationTokens::new(KEY, Arc::new(move || n.load(Ordering::SeqCst))), t)
    }

    fn intent(email: &str, hash: &str, zh: &str, en: &str, other: &str) -> RegistrationIntent {
        RegistrationIntent { email: email.into(), password_hash: hash.into(), name_zh: zh.into(), name_en: en.into(), name_other: other.into() }
    }

    // 既有系統（RAG 的舊版後端）簽發的真實權杖，有效期 70 年；用來證明新舊兩邊互通。
    include!("token_vectors.rs");

    #[test]
    fn accepts_links_issued_by_the_legacy_system() {
        let (t, _) = tokens_at(LEGACY_NOW);
        assert_eq!(t.try_unprotect(DISTINCT), Some(intent("new.user@example.com", HASH, "小明", "Ming", "명")));
        assert_eq!(t.try_unprotect(SAME_NAMES), Some(intent("same@example.com", HASH, "Same", "Same", "Same")), "三個名稱相同時只存一份");
        assert_eq!(t.try_unprotect(EN_OTHER_SAME), Some(intent("eo@example.com", HASH, "乙", "E", "E")));
        assert_eq!(t.try_unprotect(PLAIN_HASH), Some(intent("odd@example.com", "not-a-hash", "A", "A", "B")), "不是 PBKDF2 格式的雜湊以整串字串存放");
    }

    #[test]
    fn expired_links_from_the_legacy_system_are_rejected() {
        assert_eq!(tokens_at(LEGACY_NOW).0.try_unprotect(EXPIRED), None);
    }

    #[test]
    fn what_we_issue_has_the_same_plaintext_layout_as_the_legacy_system() {
        // 同樣的內容，明文逐位元組相同（外層加密有隨機 nonce，所以比對的是解密後的明文）
        let (t, _) = tokens_at(LEGACY_NOW);
        let ours = pack(&intent("new.user@example.com", HASH, "小明", "Ming", "명"), 1_000_000);
        let theirs = t.sealer.open(DISTINCT).unwrap();
        assert_eq!(ours.len(), theirs.len());
        assert_eq!(ours[0], theirs[0], "版本");
        assert_eq!(ours[5..], theirs[5..], "到期時間之後的內容完全相同");
    }

    #[test]
    fn round_trips_every_shape_of_intent() {
        let (t, _) = tokens_at(1_700_000_000);
        for i in [
            intent("a@example.com", HASH, "名", "Name", "名前"),
            intent("a@example.com", HASH, "Same", "Same", "Same"),
            intent("a@example.com", HASH, "A", "B", "B"),
            intent("a@example.com", HASH, "A", "A", "C"),
            intent("a@example.com", "plain-text-hash", "A", "B", "C"),
            intent("a@example.com", "pbkdf2-sha512$0$AA==$AA==", "A", "B", "C"),
            intent("a@example.com", "pbkdf2-sha512$1000$AA$AA==", "A", "B", "C"),
            intent(&format!("{}@example.com", "x".repeat(200)), HASH, &"長".repeat(50), "e", "o"),
            intent("a@example.com", HASH, "", "", ""),
        ] {
            let token = t.protect(&i, Duration::from_secs(3600));
            assert_eq!(t.try_unprotect(&token).as_ref(), Some(&i), "{i:?}");
        }
    }

    #[test]
    fn links_expire_exactly_after_their_lifetime() {
        let (t, now) = tokens_at(1_700_000_000);
        let token = t.protect(&intent("a@example.com", HASH, "A", "A", "A"), Duration::from_secs(86_400));
        now.store(1_700_000_000 + 86_400, Ordering::SeqCst);
        assert!(t.try_unprotect(&token).is_some(), "到期當秒仍有效");
        now.store(1_700_000_000 + 86_401, Ordering::SeqCst);
        assert!(t.try_unprotect(&token).is_none());
    }

    #[test]
    fn tampered_wrong_key_and_garbage_links_are_rejected() {
        let (t, _) = tokens_at(1_700_000_000);
        let token = t.protect(&intent("a@example.com", HASH, "A", "A", "A"), Duration::from_secs(60));
        for bad in ["", "garbage", "aaaa.bbbb", &format!("{token}x"), &token[1..], &token.replace(&token[10..11], if &token[10..11] == "A" { "B" } else { "A" })] {
            assert_eq!(t.try_unprotect(bad), None, "{bad:?}");
        }
        let other = RegistrationTokens::new(b"another-key-another-key-another-key-xx", Arc::new(|| 1_700_000_000));
        assert_eq!(other.try_unprotect(&token), None, "金鑰不同");
    }

    #[test]
    fn a_login_session_token_is_not_a_registration_link() {
        // 用同一把簽章金鑰簽的登入權杖不能當驗證連結
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ0b2tlbl91c2UiOiJhY2Nlc3MifQ.abc";
        assert_eq!(tokens_at(1).0.try_unprotect(jwt), None);
    }

    #[test]
    fn plaintext_with_trailing_data_or_wrong_version_is_rejected() {
        let (t, _) = tokens_at(1_700_000_000);
        let i = intent("a@example.com", HASH, "A", "A", "A");
        let mut extra = pack(&i, 2_000_000_000);
        extra.push(0);
        assert_eq!(t.try_unprotect(&t.sealer.seal(&extra)), None, "尾端多餘資料");
        let mut wrong = pack(&i, 2_000_000_000);
        wrong[0] = 1;
        assert_eq!(t.try_unprotect(&t.sealer.seal(&wrong)), None, "版本不對");
        assert_eq!(t.try_unprotect(&t.sealer.seal(&pack(&i, 2_000_000_000)[..10])), None, "被截斷");
        assert!(t.try_unprotect(&t.sealer.seal(&pack(&i, 2_000_000_000))).is_some(), "對照組");
    }

    #[test]
    fn seven_bit_length_prefix_handles_long_strings() {
        let mut out = Vec::new();
        write_string(&mut out, &"x".repeat(200));
        assert_eq!(&out[..2], &[0xC8, 0x01], "200 = 0b1_1001000 → 兩個位元組");
        assert_eq!(Reader(&out).string().unwrap().len(), 200);
        assert_eq!(Reader(&[0x80]).string(), None, "長度沒收完");
        assert_eq!(Reader(&[0x05, b'a']).string(), None, "宣告的長度比實際資料長");
        assert_eq!(Reader(&[0xff, 0xff, 0xff, 0xff, 0xff, 0x01]).string(), None, "長度編碼過長");
    }
}
