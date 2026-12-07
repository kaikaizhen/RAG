import { BadgeCheck, FilePenLine, GitCommitHorizontal } from "lucide-react"

/**
 * 筆記／Q&A 的版本標示，正式區塊與暫存（Draft）合併在同一個清單裡，靠這個小標一眼分辨：
 * - 有正式版：版本 icon + v3
 * - 另外還有等待處理的 Draft：旁邊多一個 Draft 標籤
 * - 只有 Draft（還沒有正式版）：只顯示 Draft 標籤，並註明尚未有正式版
 */
export function NoteVersionBadge({ revision, hasDraft, isNew, className = "" }: { revision?: number; hasDraft?: boolean; isNew?: boolean; className?: string }) {
  const draftOnly = Boolean(isNew) || revision === 0
  return (
    <span className={`inline-flex shrink-0 items-center gap-1 ${className}`} data-testid="version-badge">
      {!draftOnly && revision !== undefined && (
        <span
          className="inline-flex items-center gap-0.5 rounded-md bg-muted px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground"
          title="正式版號：只有你儲存或套用 Draft 時才會增加"
          data-testid="note-revision"
        >
          <GitCommitHorizontal className="h-3 w-3" aria-hidden="true" />v{revision}
        </span>
      )}
      {(hasDraft || draftOnly) && <DraftTag title={draftOnly ? "只有 Draft，還沒有正式版（套用後才成為 v1）" : "有一份等待處理的 Draft（還不是正式版）"} />}
    </span>
  )
}

/** Draft 標籤：自動更新放進來、還沒有被你套用／接受的內容 */
export function DraftTag({ title = "Draft：還沒有成為正式內容", className = "" }: { title?: string; className?: string }) {
  return (
    <span
      className={`inline-flex items-center gap-0.5 rounded-md bg-amber-100 px-1.5 py-0.5 text-[11px] font-medium text-amber-800 dark:bg-amber-500/20 dark:text-amber-200 ${className}`}
      title={title}
      data-testid="draft-tag"
    >
      <FilePenLine className="h-3 w-3" aria-hidden="true" />
      Draft
    </span>
  )
}

/** 正式標籤：已經在知識庫裡、會被檢索與回答使用的 Q&A */
export function OfficialTag({ className = "" }: { className?: string }) {
  return (
    <span
      className={`inline-flex items-center gap-0.5 rounded-md bg-green-100 px-1.5 py-0.5 text-[11px] font-medium text-green-800 dark:bg-green-500/20 dark:text-green-200 ${className}`}
      title="正式：已在知識庫裡"
      data-testid="official-tag"
    >
      <BadgeCheck className="h-3 w-3" aria-hidden="true" />
      正式
    </span>
  )
}
