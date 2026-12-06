/**
 * Markdown 裡的網址一律先經過這裡：只放行 http、https、mailto、tel，以及站內的相對路徑與 #錨點。
 * 其他任何協定（javascript:、data:、vbscript:、file: …）一律拒絕，連結與圖片會被當成純文字顯示。
 *
 * 瀏覽器解析網址時會忽略夾在協定裡的 Tab / 換行與前後空白（`java\tscript:` 仍然是 javascript:），
 * 所以比對前先把所有控制字元、空白與看不見的字元移除；只用「看起來是 javascript:」的字串比對是不夠的。
 */
const ALLOWED_PROTOCOLS = new Set(["http:", "https:", "mailto:", "tel:"])

// 控制字元（C0、DEL、C1）、各種空白與零寬字元、行／段分隔符號、BOM
const INVISIBLE = new RegExp("[\\u0000-\\u0020\\u007f-\\u009f\\u00a0\\u1680\\u180e\\u2000-\\u200f\\u2028\\u2029\\u202f\\u205f\\u2060\\u3000\\ufeff]", "g")

export function safeUrl(url: string | null | undefined): string | null {
  if (typeof url !== "string") return null
  const compact = url.replace(INVISIBLE, "")
  if (compact === "") return null

  // 有協定（scheme:）就只能是允許的那幾種
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(compact)
  if (scheme) return ALLOWED_PROTOCOLS.has(`${scheme[1].toLowerCase()}:`) ? url.trim() : null

  // 沒有協定：只接受站內相對路徑與錨點；「//evil.com」（協定相對網址）與反斜線寫法會被瀏覽器當成外部網址，一律拒絕
  if (compact.startsWith("//") || compact.includes("\\")) return null
  return url.trim()
}
