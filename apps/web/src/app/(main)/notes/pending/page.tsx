"use client"

import * as React from "react"
import type { Note, NoteSummary, PendingNote } from "@rag/client-sdk"
import { AlertCircle, Check, FileClock, Loader2, Pencil, X } from "lucide-react"
import Markdown from "@/components/markdown"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { canWriteKnowledge, describeError, getClient } from "@/lib/rag"

/**
 * 筆記暫存區：自動更新（Hook）寫進來的筆記版本。每篇筆記最多一份，再次自動更新是覆寫，不會越積越多；
 * 它還不是正式版，正式版號只有你「套用」（或在筆記頁自己儲存）時才會增加。
 */
/** 桌面版（>= lg）與手機版用不同的版面，而不是把手機版拉寬 */
function useIsDesktop() {
  const [desktop, setDesktop] = React.useState(false)
  React.useEffect(() => {
    const query = window.matchMedia("(min-width: 1024px)")
    const update = () => setDesktop(query.matches)
    update()
    query.addEventListener("change", update)
    return () => query.removeEventListener("change", update)
  }, [])
  return desktop
}

export default function NotePendingPage() {
  const [items, setItems] = React.useState<NoteSummary[]>([])
  const [canWrite, setCanWrite] = React.useState(true)
  const [loading, setLoading] = React.useState(true)
  const [error, setError] = React.useState("")
  const [notice, setNotice] = React.useState("")
  const [selectedId, setSelectedId] = React.useState<number | null>(null)
  const desktop = useIsDesktop()

  const load = React.useCallback(async () => {
    try {
      const [list, write] = await Promise.all([getClient().notes.list(), canWriteKnowledge()])
      const pending = list.filter((n) => n.hasPending)
      setItems(pending)
      setSelectedId((current) => (pending.some((n) => n.id === current) ? current : ((pending[0]?.id as number | undefined) ?? null)))
      setCanWrite(write)
      setError("")
    } catch (err) {
      setError(describeError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    void load()
    return getClient().on("space-changed", () => void load())
  }, [load])

  const changed = () => window.dispatchEvent(new Event("notePendingUpdated"))

  return (
    <div className="mx-auto w-full max-w-3xl space-y-4 px-4 pb-8 pt-6 md:p-8 lg:flex lg:h-dvh lg:max-w-none lg:flex-col lg:gap-4 lg:space-y-0 lg:overflow-hidden lg:p-6">
      <div>
        <h1 className="flex items-center gap-2 text-[28px] font-bold leading-tight tracking-tight md:text-2xl">
          <FileClock className="hidden h-6 w-6 md:block" />
          筆記暫存區
        </h1>
        <p className="mt-1 text-sm text-muted-foreground">
          你的 AI 或服務自動更新筆記時，內容會先放在這裡，不會直接覆蓋正式版。每篇筆記只會有一份暫存，你套用或捨棄之前，它只會被覆寫。
        </p>
      </div>

      {error && (
        <div role="alert" className="flex items-start gap-2 rounded border border-red-200 dark:border-red-500/40 bg-red-50 dark:bg-red-500/10 p-3 text-sm text-red-600 dark:text-red-300">
          <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
          <span>{error}</span>
        </div>
      )}
      {notice && !error && (
        <div role="status" className="rounded border border-green-200 dark:border-green-500/40 bg-green-50 dark:bg-green-500/10 p-3 text-sm text-green-700 dark:text-green-300">
          {notice}
        </div>
      )}

      {loading ? (
        <div className="flex items-center gap-2 text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
        </div>
      ) : items.length === 0 ? (
        <p className="rounded-md border border-dashed p-8 text-center text-sm text-muted-foreground">沒有等待處理的筆記暫存版本。</p>
      ) : desktop ? (
        // 桌面：左邊清單、右邊大範圍並排比對
        <div className="grid min-h-0 flex-1 gap-4 lg:grid-cols-[20rem_minmax(0,1fr)]">
          <ul className="min-h-0 space-y-2 overflow-y-auto pr-1" aria-label="有暫存版本的筆記">
            {items.map((item) => (
              <li key={item.id}>
                <button
                  type="button"
                  onClick={() => setSelectedId(item.id as number)}
                  aria-current={selectedId === item.id}
                  className={`w-full rounded-md border px-3 py-2 text-left text-sm transition-colors hover:bg-muted/70 ${selectedId === item.id ? "border-primary/60 bg-primary/15 font-medium" : ""}`}
                >
                  <span className="block truncate">{item.title}</span>
                  <span className="text-xs text-muted-foreground">
                    正式版 v{item.revision} · 暫存更新於 {item.pendingUpdateAt ? new Date(item.pendingUpdateAt).toLocaleString("zh-TW") : ""}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {items.filter((n) => n.id === selectedId).map((item) => (
            <PendingDetail
              key={`${item.id}:${item.version}:${item.pendingUpdateAt}`}
              summary={item}
              canWrite={canWrite}
              onResolved={(message) => {
                setNotice(message)
                changed()
                void load()
              }}
              onError={setError}
            />
          ))}
        </div>
      ) : (
        items.map((item) => (
          <PendingCard
            key={`${item.id}:${item.version}:${item.pendingUpdateAt}`}
            summary={item}
            canWrite={canWrite}
            onResolved={(message) => {
              setNotice(message)
              changed()
              void load()
            }}
            onError={setError}
          />
        ))
      )}
    </div>
  )
}

interface PendingEditorProps {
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
function PendingEditor({ noteId, pending, canWrite, onSaved, onDirty, onError, onCancel, tall }: PendingEditorProps) {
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
            className={`min-h-0 flex-1 overflow-y-auto rounded-md border bg-background p-3 ${tall || view === "split" ? "min-h-[20rem]" : "min-h-40"}`}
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

interface PendingCardProps {
  summary: NoteSummary
  canWrite: boolean
  onResolved: (message: string) => void
  onError: (message: string) => void
}

function PendingCard({ summary, canWrite, onResolved, onError }: PendingCardProps) {
  const [note, setNote] = React.useState<Note | null>(null)
  const [open, setOpen] = React.useState(false)
  const [editing, setEditing] = React.useState(false)
  const [dirty, setDirtyState] = React.useState(false)
  const [saved, setSaved] = React.useState(false)
  const setDirty = React.useCallback((value: boolean) => { setDirtyState(value); if (value) setSaved(false) }, [])
  const [busy, setBusy] = React.useState(false)
  const busyRef = React.useRef(false)
  const id = summary.id as number

  const read = async () => {
    const loaded = await getClient().notes.get(id)
    setNote(loaded)
    return loaded
  }

  // 一進來就讀取，來源與更新次數才能直接顯示在卡片上
  React.useEffect(() => {
    void read().catch((err) => onError(describeError(err)))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, summary.pendingUpdateAt])

  const toggle = async () => {
    if (!open && !note) {
      try {
        await read()
      } catch (err) {
        onError(describeError(err))
        return
      }
    }
    setOpen((v) => !v)
  }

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
      const latest = await read()
      const updated = await getClient().notes.applyPending(id, latest.version as string)
      onResolved(`已套用「${updated.title}」的暫存版本，正式版 v${updated.revision}`)
    }, "套用失敗")

  const discard = () =>
    run(async () => {
      if (!window.confirm("捨棄這份暫存版本？正式版不會改變。")) return
      await getClient().notes.discardPending(id)
      onResolved(`已捨棄「${summary.title}」的暫存版本`)
    }, "捨棄失敗")

  const pending = note?.pending

  return (
    <Card>
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-semibold">{summary.title}</span>
          <span className="rounded-md bg-muted px-2 py-0.5 text-xs text-muted-foreground">正式版 v{summary.revision}</span>
          <span className="text-xs text-muted-foreground">
            暫存更新於 {summary.pendingUpdateAt ? new Date(summary.pendingUpdateAt).toLocaleString("zh-TW") : ""}
          </span>
        </div>
      </CardHeader>
      <CardContent className="space-y-3">
        {pending && (
          <p className="text-sm text-muted-foreground">
            來源：{pending.source ?? "未知"}，已更新 {pending.sequence} 次
            {pending.stale && `；根據較舊的正式版 v${pending.baseRevision} 產生，正式版之後你已經改過`}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="outline" onClick={() => void toggle()} disabled={busy}>
            {open ? "收起內容" : "查看暫存內容"}
          </Button>
          {canWrite && (
            <>
              <Button size="sm" onClick={() => void apply()} disabled={busy || editing} title={editing ? "請先儲存或取消暫存修改" : undefined}>
                {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Check className="mr-1 h-4 w-4" />}
                套用為正式版 v{(summary.revision ?? 1) + 1}
              </Button>
              <Button size="sm" variant="ghost" className="text-destructive" onClick={() => void discard()} disabled={busy}>
                <X className="mr-1 h-4 w-4" />
                捨棄
              </Button>
            </>
          )}
          <Button size="sm" variant="ghost" asChild>
            <a href="/notes">到筆記頁</a>
          </Button>
        </div>
        {open && pending && (
          <div className="space-y-3" data-testid="pending-compare">
            <div className="rounded-md border p-3">
              <p className="mb-2 text-xs font-medium text-muted-foreground">正式版 v{note?.revision}</p>
              <p className="mb-1 font-semibold">{note?.title}</p>
              <Markdown content={note?.content ?? ""} />
            </div>
            <div className="rounded-md border border-amber-200 dark:border-amber-500/40 bg-amber-50/50 dark:bg-amber-500/10 p-3" data-testid="pending-content">
              <div className="mb-2 flex items-center justify-between gap-2">
                <p className="text-xs font-medium text-amber-800 dark:text-amber-200">暫存版本</p>
                {canWrite && !editing && (
                  <Button size="sm" variant="outline" onClick={() => setEditing(true)} aria-label="編輯暫存版本" title="編輯暫存版本">
                    <Pencil className="mr-1 h-4 w-4" />
                    編輯
                  </Button>
                )}
              </div>
              {editing ? (
                <PendingEditor key={`${pending.sequence}`} noteId={id} pending={pending} canWrite={canWrite} onSaved={(n) => { setNote(n); setSaved(true); setEditing(false) }} onDirty={setDirty} onError={onError} onCancel={() => { setEditing(false); setDirty(false) }} />
              ) : (
                <div data-testid="pending-reading">
                  <p className="mb-1 font-semibold">{pending.title}</p>
                  <Markdown content={pending.content ?? ""} />
                </div>
              )}
              {saved && !dirty && <p role="status" className="mt-2 text-sm text-green-700 dark:text-green-300">已儲存暫存修改</p>}
            </div>
          </div>
        )}
      </CardContent>
    </Card>
  )
}

/** 桌面版的處理區：標題與動作在上，下面是正式版與暫存版本的並排比對，各自捲動 */
function PendingDetail({ summary, canWrite, onResolved, onError }: PendingCardProps) {
  const [note, setNote] = React.useState<Note | null>(null)
  const [editing, setEditing] = React.useState(false)
  const [saved, setSaved] = React.useState(false)
  const [busy, setBusy] = React.useState(false)
  const busyRef = React.useRef(false)
  const id = summary.id as number
  const setDirty = React.useCallback((value: boolean) => { if (value) setSaved(false) }, [])

  const read = React.useCallback(async () => {
    const loaded = await getClient().notes.get(id)
    setNote(loaded)
    return loaded
  }, [id])

  React.useEffect(() => {
    void read().catch((err) => onError(describeError(err)))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [read])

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
      const latest = await read()
      const updated = await getClient().notes.applyPending(id, latest.version as string)
      onResolved(`已套用「${updated.title}」的暫存版本，正式版 v${updated.revision}`)
    }, "套用失敗")

  const discard = () =>
    run(async () => {
      if (!window.confirm("捨棄這份暫存版本？正式版不會改變。")) return
      await getClient().notes.discardPending(id)
      onResolved(`已捨棄「${summary.title}」的暫存版本`)
    }, "捨棄失敗")

  const pending = note?.pending

  return (
    <section className="flex min-h-0 flex-col gap-3" data-testid="pending-detail">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border p-3">
        <div className="min-w-0 flex-1">
          <p className="truncate font-semibold">{summary.title}</p>
          {pending && (
            <p className="text-sm text-muted-foreground">
              正式版 v{note?.revision} · 來源：{pending.source ?? "未知"} · 已更新 {pending.sequence} 次
              {pending.stale && ` · 根據較舊的正式版 v${pending.baseRevision} 產生，正式版之後你已經改過`}
            </p>
          )}
        </div>
        {canWrite && (
          <>
            <Button onClick={() => void apply()} disabled={busy || editing} title={editing ? "請先儲存或取消暫存修改" : undefined}>
              {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Check className="mr-1 h-4 w-4" />}
              套用為正式版 v{(summary.revision ?? 1) + 1}
            </Button>
            <Button variant="ghost" className="text-destructive" onClick={() => void discard()} disabled={busy}>
              <X className="mr-1 h-4 w-4" />
              捨棄
            </Button>
          </>
        )}
        <Button variant="outline" asChild>
          <a href="/notes">到筆記頁</a>
        </Button>
      </div>
      {pending ? (
        // 編輯時把寬度讓給並排編輯：正式版參考欄只在很寬的螢幕（>= 2xl）才一起顯示
        <div className={`grid min-h-0 flex-1 gap-3 ${editing ? "2xl:grid-cols-[minmax(14rem,22rem)_minmax(0,1fr)]" : "xl:grid-cols-2"}`} data-testid="pending-compare">
          <div className={`min-h-0 overflow-y-auto rounded-md border p-4 ${editing ? "hidden 2xl:block" : ""}`} data-testid="pending-official">
            <p className="mb-2 text-xs font-medium text-muted-foreground">正式版 v{note?.revision}</p>
            <p className="mb-2 text-lg font-semibold">{note?.title}</p>
            <Markdown content={note?.content ?? ""} />
          </div>
          <div className="flex min-h-0 flex-col overflow-y-auto rounded-md border border-amber-200 dark:border-amber-500/40 bg-amber-50/40 dark:bg-amber-500/10 p-4" data-testid="pending-content">
            <div className="mb-2 flex items-center justify-between gap-2">
              <p className="text-xs font-medium text-amber-800 dark:text-amber-200">暫存版本</p>
              {canWrite && !editing && (
                <Button size="sm" variant="outline" onClick={() => setEditing(true)} aria-label="編輯暫存版本" title="編輯暫存版本">
                  <Pencil className="mr-1 h-4 w-4" />
                  編輯
                </Button>
              )}
            </div>
            {saved && !editing && (
              <p role="status" className="mb-2 rounded border border-green-200 dark:border-green-500/40 bg-green-50 dark:bg-green-500/10 p-2 text-sm text-green-700 dark:text-green-300" data-testid="pending-saved">
                已儲存暫存修改（正式版不變，套用後才會成為正式版）
              </p>
            )}
            {editing ? (
              <PendingEditor key={`${pending.sequence}`} noteId={id} pending={pending} canWrite={canWrite} onSaved={(n) => { setNote(n); setSaved(true); setEditing(false) }} onDirty={setDirty} onError={onError} onCancel={() => setEditing(false)} tall />
            ) : (
              <div data-testid="pending-reading">
                <p className="mb-2 text-lg font-semibold">{pending.title}</p>
                <Markdown content={pending.content ?? ""} />
              </div>
            )}
          </div>
        </div>
      ) : (
        <div className="flex items-center gap-2 text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
        </div>
      )}
    </section>
  )
}
