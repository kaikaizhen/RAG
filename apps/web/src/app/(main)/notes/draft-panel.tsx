"use client"

import * as React from "react"
import type { Note, PendingNote } from "@rag/client-sdk"
import { Check, Loader2, Pencil, X } from "lucide-react"
import Markdown from "@/components/markdown"
import { DraftTag } from "@/components/version-badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { describeError, getClient } from "@/lib/rag"

export type DraftTab = "official" | "draft" | "split"

export interface PendingEditorProps {
  noteId: number
  pending: PendingNote
  canWrite: boolean
  /** 儲存成功，拿到更新後的筆記 */
  onSaved: (note: Note) => void
  onDirty: (dirty: boolean) => void
  onError: (message: string) => void
  /** 取消編輯，回到查看 */
  onCancel: () => void
  tall?: boolean
}

/**
 * 暫存版本的編輯器：改標題與 Markdown 內文，可預覽；儲存只更新暫存版本，正式版與版號不變。
 * 用 sequence 防止蓋掉自動更新剛寫入的內容（被覆寫時會得到 409，請重新讀取）。
 */
export function PendingEditor({ noteId, pending, canWrite, onSaved, onDirty, onError, onCancel, tall }: PendingEditorProps) {
  const [title, setTitle] = React.useState(pending.title ?? "")
  const [content, setContent] = React.useState(pending.content ?? "")
  // 編輯 / 並排（左邊改、右邊即時看結果）/ 預覽；桌面預設並排，並記住上次的選擇
  const [view, setViewState] = React.useState<"edit" | "split" | "preview">("edit")
  const deferredContent = React.useDeferredValue(content)
  React.useEffect(() => {
    try {
      const saved = window.localStorage.getItem("rag.pending.view")
      if (saved === "edit" || saved === "split") setViewState(saved)
      else if (tall && window.matchMedia("(min-width: 1024px)").matches) setViewState("split")
    } catch {
      /* 瀏覽器封鎖儲存空間時，使用預設 */
    }
  }, [tall])
  const setView = (next: "edit" | "split" | "preview") => {
    setViewState(next)
    try {
      if (next !== "preview") window.localStorage.setItem("rag.pending.view", next)
    } catch {
      /* 不影響使用 */
    }
  }
  const [busy, setBusy] = React.useState(false)
  const dirty = title !== (pending.title ?? "") || content !== (pending.content ?? "")

  React.useEffect(() => onDirty(dirty), [dirty, onDirty])

  const save = async () => {
    if (busy || !dirty || !title.trim()) return
    setBusy(true)
    onError("")
    try {
      const updated = await getClient().notes.editPending(noteId, { title, content, sequence: pending.sequence ?? 0 })
      onSaved(updated)
    } catch (err) {
      onError(describeError(err, "儲存暫存修改失敗"))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2" data-testid="pending-editor">
      <Input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} readOnly={!canWrite} aria-label="暫存版本的標題" className="font-semibold" />
      <div className="flex gap-2" role="tablist" aria-label="暫存版本：編輯、並排或預覽">
        {(
          [
            ["edit", "編輯"],
            ["split", "並排"],
            ["preview", "預覽"],
          ] as const
        ).map(([value, label]) => (
          <Button key={value} size="sm" variant={view === value ? "default" : "outline"} role="tab" aria-selected={view === value} onClick={() => setView(value)}>
            {label}
          </Button>
        ))}
      </div>
      <div className={`min-h-0 flex-1 ${view === "split" ? "grid gap-3 lg:grid-cols-2" : "flex flex-col"}`} data-testid="pending-editor-body" data-view={view}>
        {view !== "preview" && (
          <Textarea
            value={content}
            onChange={(e) => setContent(e.target.value)}
            readOnly={!canWrite}
            spellCheck={false}
            aria-label="暫存版本的 Markdown 內文"
            className={`flex-1 resize-none font-mono text-[13px] ${tall || view === "split" ? "min-h-[20rem]" : "min-h-48"}`}
          />
        )}
        {view !== "edit" && (
          <div
            className={`min-h-0 flex-1 overflow-y-auto scroll-quiet rounded-md border bg-background p-3 ${tall || view === "split" ? "min-h-[20rem]" : "min-h-40"}`}
            data-testid={view === "split" ? "pending-editor-split-preview" : "pending-editor-preview"}
            aria-label="暫存版本預覽"
          >
            {deferredContent.trim() ? <Markdown content={deferredContent} /> : <p className="text-muted-foreground">（沒有內容）</p>}
          </div>
        )}
      </div>
      {canWrite && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" onClick={() => void save()} disabled={busy || !dirty || !title.trim()}>
            {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : null}
            儲存暫存修改
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              if (dirty && !window.confirm("放棄尚未儲存的修改？")) return
              onCancel()
            }}
            disabled={busy}
          >
            取消
          </Button>
          {dirty && <span className="text-xs text-amber-700 dark:text-amber-300">有尚未儲存的修改</span>}
        </div>
      )}
      <p className="text-xs text-muted-foreground">這裡改的只是暫存版本，套用之後才會成為正式版。若自動更新又寫入，會覆寫這份暫存。</p>
    </div>
  )
}


interface DraftBarProps {
  note: Note
  canWrite: boolean
  tab: DraftTab
  onTab: (tab: DraftTab) => void
  editing: boolean
  onEditing: (editing: boolean) => void
  /** 套用或捨棄之後：message 要顯示給使用者；removed = 這篇本來只有 Draft，捨棄後整篇不見了 */
  onResolved: (message: string, removed: boolean) => void
  onError: (message: string) => void
}

/**
 * 筆記裡的 Draft 區：自動更新（Hook）放進來、還沒成為正式版的內容。
 * 看正式版、看 Draft、並排比較，並在這裡套用、編輯或捨棄；只有 Draft（新筆記）時沒有正式版可比，也不顯示版號。
 */
export function DraftBar({ note, canWrite, tab, onTab, editing, onEditing, onResolved, onError }: DraftBarProps) {
  const [busy, setBusy] = React.useState(false)
  const busyRef = React.useRef(false)
  const pending = note.pending
  const id = note.id as number
  const draftOnly = Boolean(note.isNew)

  const run = async (action: () => Promise<void>, fallback: string) => {
    if (busyRef.current) return
    busyRef.current = true
    setBusy(true)
    onError("")
    try {
      await action()
    } catch (err) {
      onError(describeError(err, fallback))
    } finally {
      busyRef.current = false
      setBusy(false)
    }
  }

  const apply = () =>
    run(async () => {
      // 以最新的正式版 version 套用：讀到的版本若已過期，伺服器會拒絕（409），不會蓋掉你剛存的內容
      const latest = await getClient().notes.get(id)
      const updated = await getClient().notes.applyPending(id, latest.version as string)
      onResolved(`已套用「${updated.title}」的 Draft，正式版 v${updated.revision}`, false)
    }, "套用失敗")

  const discard = () =>
    run(async () => {
      if (!window.confirm(draftOnly ? "捨棄這篇新筆記？它還沒有正式版，捨棄後就整篇消失。" : "捨棄這份 Draft？正式版不會改變。")) return
      await getClient().notes.discardPending(id)
      onResolved(`已捨棄「${note.title}」的 Draft`, draftOnly)
    }, "捨棄失敗")

  if (!pending) return null
  return (
    <div className="space-y-2 rounded-md border border-amber-200 bg-amber-50/60 p-3 text-sm dark:border-amber-500/40 dark:bg-amber-500/10" data-testid="draft-bar">
      <div className="flex flex-wrap items-center gap-2">
        <DraftTag />
        <span className="text-amber-900 dark:text-amber-100">
          {draftOnly ? "這篇筆記只有 Draft，還沒有正式版" : "這篇筆記有一份 Draft，還不是正式版"}
        </span>
        <span className="text-xs text-muted-foreground">
          來源：{pending.source ?? "未知"} · 已更新 {pending.sequence} 次
          {pending.stale && ` · 根據較舊的正式版 v${pending.baseRevision} 產生，正式版之後你已經改過`}
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {!draftOnly && !editing && (
          <div className="flex gap-1" role="tablist" aria-label="查看正式版、Draft 或並排比較">
            {(
              [
                ["official", `正式版 v${note.revision}`],
                ["draft", "Draft"],
                ["split", "並排比較"],
              ] as const
            ).map(([value, label]) => (
              <Button key={value} size="sm" variant={tab === value ? "default" : "outline"} role="tab" aria-selected={tab === value} onClick={() => onTab(value)}>
                {label}
              </Button>
            ))}
          </div>
        )}
        {canWrite && !editing && (
          <>
            <Button size="sm" onClick={() => void apply()} disabled={busy} data-testid="draft-apply">
              {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Check className="mr-1 h-4 w-4" />}
              套用為正式版 v{(note.revision ?? 0) + 1}
            </Button>
            <Button size="sm" variant="outline" onClick={() => onEditing(true)} disabled={busy} aria-label="編輯 Draft" data-testid="draft-edit">
              <Pencil className="mr-1 h-4 w-4" />
              編輯 Draft
            </Button>
            <Button size="sm" variant="ghost" className="text-destructive" onClick={() => void discard()} disabled={busy} data-testid="draft-discard">
              <X className="mr-1 h-4 w-4" />
              {draftOnly ? "捨棄（整篇移除）" : "捨棄 Draft"}
            </Button>
          </>
        )}
      </div>
    </div>
  )
}

/** 唯讀顯示一份版本（正式版或 Draft）的標題與 Markdown */
export function VersionPane({ label, title, children, tone }: { label: React.ReactNode; title?: string | null; children: React.ReactNode; tone: "official" | "draft" }) {
  return (
    <div
      className={`min-h-40 overflow-auto scroll-quiet rounded-md border p-4 text-sm ${tone === "draft" ? "border-amber-200 bg-amber-50/40 dark:border-amber-500/40 dark:bg-amber-500/10" : "bg-background"}`}
      data-testid={tone === "draft" ? "draft-pane" : "official-pane"}
    >
      <p className="mb-2 flex items-center gap-1.5 text-xs font-medium text-muted-foreground">{label}</p>
      {title ? <p className="mb-2 text-base font-semibold">{title}</p> : null}
      {children}
    </div>
  )
}

export { Markdown }
