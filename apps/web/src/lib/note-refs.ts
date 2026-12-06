/**
 * Markdown 內文裡的筆記引用（像 Notion 的提及 / wiki 連結）：
 * `[[#12]]`、`[[#12|顯示文字]]`（用編號，筆記改標題也不會斷）、`[[標題]]`、`[[標題|顯示文字]]`。
 * 顯示時轉成站內連結；程式碼區塊與行內程式碼裡的不轉換。伺服器儲存正式內容時用同一套規則計算「被引用」。
 */
export const NOTE_LINK_PREFIX = "/notes?note="

export interface NoteRefTarget {
  id?: number
  title?: string
}

const REFERENCE = /\[\[([^[\]\r\n|]{1,200})(?:\|([^[\]\r\n]{0,200}))?\]\]/g
// 圍欄程式碼區塊（```、~~~）與行內程式碼：保持原樣
const CODE = /(^|\n)[ \t]{0,3}(`{3,}|~{3,})[^\n]*\n[\s\S]*?(?:\n[ \t]{0,3}\2[`~]*[ \t]*(?=\n|$)|$)|(`+)(?!`)[\s\S]*?(?<!`)\3(?!`)/g

const escapeLabel = (label: string) => label.replace(/([[\]\\])/g, "\\$1")

/** 插入編輯器的筆記連結文字（用編號，最穩定） */
export const noteRefText = (id: number, title: string) => `[[#${id}|${title.replace(/[[\]|]/g, " ").trim()}]]`

export function linkifyNoteRefs(content: string, notes: NoteRefTarget[]): string {
  if (!content.includes("[[")) return content

  const byId = new Map<number, string>()
  const byTitle = new Map<string, number>()
  for (const n of [...notes].sort((a, b) => (a.id ?? 0) - (b.id ?? 0))) {
    if (typeof n.id !== "number") continue
    byId.set(n.id, n.title ?? "")
    const key = (n.title ?? "").toLowerCase()
    if (!byTitle.has(key)) byTitle.set(key, n.id)
  }

  const convert = (text: string) =>
    text.replace(REFERENCE, (_all, rawTarget: string, alias?: string) => {
      const target = rawTarget.trim()
      let id: number | undefined
      if (target.startsWith("#")) {
        const parsed = Number(target.slice(1))
        if (Number.isInteger(parsed) && parsed > 0 && byId.has(parsed)) id = parsed
      } else {
        id = byTitle.get(target.toLowerCase())
      }
      const label = alias?.trim() || (id !== undefined ? byId.get(id) : undefined) || target
      return id === undefined ? `「${label}」（找不到這篇筆記）` : `[${escapeLabel(label)}](${NOTE_LINK_PREFIX}${id})`
    })

  let result = ""
  let last = 0
  for (const match of content.matchAll(CODE)) {
    const start = match.index ?? 0
    result += convert(content.slice(last, start)) + match[0]
    last = start + match[0].length
  }
  return result + convert(content.slice(last))
}
