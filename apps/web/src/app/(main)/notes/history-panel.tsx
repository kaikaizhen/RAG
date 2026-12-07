"use client"

import * as React from "react"
import type { Note, NoteRevision } from "@rag/client-sdk"
import { History, Loader2, RotateCcw, X } from "lucide-react"
import Markdown from "@/components/markdown"
import { DraftTag } from "@/components/version-badge"
import { Button } from "@/components/ui/button"
import { diffLines, diffStat } from "@/lib/line-diff"
import { describeError, getClient } from "@/lib/rag"

const KIND_LABEL: Record<string, string> = {
  create: "建立",
  edit: "使用者儲存",
  apply: "套用 Draft",
  restore: "還原舊版",
  baseline: "升級前的版本",
}

type Compare = "view" | "current" | "previous"

/**
 * 版本歷史（像 git log）：每次成為正式版的紀錄由新到舊排成時間軸，可以查看舊版內容、
 * 和目前版或上一版逐行比較，並還原成舊版（用舊內容產生新的正式版，不改寫歷史）。
 * 還沒套用的 Draft 是時間軸最上面的「工作中」節點，不是版本。
 */
export function HistoryPanel({ note, canWrite, onRestored, onClose, onError }: { note: Note; canWrite: boolean; onRestored: (updated: Note) => void; onClose: () => void; onError: (message: string) => void }) {
  const id = note.id as number
  const [revisions, setRevisions] = React.useState<NoteRevision[] | null>(null)
  // 選到哪個節點：版號，或 "draft"
  const [selected, setSelected] = React.useState<number | "draft" | null>(null)
  const [compare, setCompare] = React.useState<Compare>("view")
  const [cache, setCache] = React.useState<Record<number, NoteRevision>>({})
  const [busy, setBusy] = React.useState(false)

  React.useEffect(() => {
    let alive = true
    getClient()
      .notes.revisions(id)
      .then((rows) => {
        if (!alive) return
        setRevisions(rows)
        setSelected((current) => current ?? rows[0]?.revision ?? (note.pending ? "draft" : null))
      })
      .catch((err) => onError(describeError(err)))
    return () => {
      alive = false
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, note.revision])

  const need = React.useMemo(() => {
    const wanted = new Set<number>()
    if (typeof selected === "number") {
      wanted.add(selected)
      if (compare === "previous") wanted.add(selected - 1)
      if (compare === "current") wanted.add(note.revision as number)
    }
    return [...wanted].filter((r) => r > 0 && !cache[r] && revisions?.some((x) => x.revision === r))
  }, [selected, compare, cache, revisions, note.revision])

  React.useEffect(() => {
    if (need.length === 0) return
    let alive = true
    Promise.all(need.map((r) => getClient().notes.getRevision(id, r)))
      .then((loaded) => alive && setCache((prev) => ({ ...prev, ...Object.fromEntries(loaded.map((x) => [x.revision as number, x])) })))
      .catch((err) => onError(describeError(err)))
    return () => {
      alive = false
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [need.join(","), id])

  const row = typeof selected === "number" ? revisions?.find((r) => r.revision === selected) : undefined
  const isHead = typeof selected === "number" && selected === note.revision
  const content: string | undefined = selected === "draft" ? (note.pending?.content ?? "") : (cache[selected as number]?.content ?? undefined)
  const title = selected === "draft" ? note.pending?.title : (cache[selected as number]?.title ?? undefined)

  // 比較的基準：目前正式版（HEAD）、或上一版
  const baseText =
    selected === "draft" ? (note.content ?? undefined) : compare === "current" ? (cache[note.revision as number]?.content ?? undefined) : compare === "previous" ? (cache[(selected as number) - 1]?.content ?? undefined) : undefined
  const baseLabel = selected === "draft" ? `v${note.revision}（目前正式版）` : compare === "current" ? `v${note.revision}（目前）` : `v${(selected as number) - 1}（上一版）`
  const diff = content !== undefined && baseText !== undefined && compare !== "view" ? diffLines(baseText, content) : null
  const stat = diff ? diffStat(diff) : null
  const effectiveCompare: Compare = selected === "draft" && compare === "view" ? "view" : compare

  const restore = async () => {
    if (typeof selected !== "number" || busy) return
    const warning = note.hasPending ? "\n\n注意：目前這份 Draft 會隨之失效。" : ""
    if (!window.confirm(`還原成 v${selected}？\n會用 v${selected} 的內容產生新的正式版 v${(note.revision ?? 0) + 1}，歷史不會被改寫。${warning}`)) return
    setBusy(true)
    onError("")
    try {
      const latest = await getClient().notes.get(id)
      onRestored(await getClient().notes.restoreRevision(id, selected, latest.version as string))
    } catch (err) {
      onError(describeError(err, "還原失敗"))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="space-y-3 rounded-md border p-3" data-testid="history-panel">
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-1.5 font-semibold">
          <History className="h-4 w-4" />
          版本歷史
        </h3>
        <Button size="sm" variant="ghost" onClick={onClose} aria-label="關閉版本歷史">
          <X className="mr-1 h-4 w-4" />
          關閉
        </Button>
      </div>
      {revisions === null ? (
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
        </div>
      ) : (
        <div className="grid gap-3 md:grid-cols-[15rem_minmax(0,1fr)]">
          <ol className="max-h-[28rem] space-y-1 overflow-y-auto scroll-quiet" aria-label="版本時間軸" data-testid="history-timeline">
            {note.pending && (
              <li>
                <button
                  type="button"
                  onClick={() => {
                    setSelected("draft")
                    setCompare("view")
                  }}
                  aria-current={selected === "draft"}
                  className={`flex w-full items-start gap-2 rounded-md border border-dashed border-amber-300 px-2 py-1.5 text-left text-xs dark:border-amber-500/50 ${selected === "draft" ? "bg-amber-100 dark:bg-amber-500/20" : "hover:bg-muted/60"}`}
                  data-testid="history-draft"
                >
                  <span className="mt-1 h-2.5 w-2.5 shrink-0 rounded-full border-2 border-amber-500 bg-background" aria-hidden="true" />
                  <span className="min-w-0">
                    <span className="flex flex-wrap items-center gap-1.5">
                      <DraftTag />
                      <span className="font-medium">工作中</span>
                    </span>
                    <span className="mt-0.5 block text-muted-foreground">尚未成為正式版 · 來源：{note.pending.source ?? "未知"}</span>
                  </span>
                </button>
              </li>
            )}
            {revisions.map((r) => (
              <li key={r.revision}>
                <button
                  type="button"
                  onClick={() => {
                    setSelected(r.revision as number)
                    setCompare("view")
                  }}
                  aria-current={selected === r.revision}
                  className={`flex w-full items-start gap-2 rounded-md border px-2 py-1.5 text-left text-xs ${selected === r.revision ? "border-primary/60 bg-primary/15" : "hover:bg-muted/60"}`}
                  data-testid={`history-v${r.revision}`}
                >
                  <span className={`mt-1 h-2.5 w-2.5 shrink-0 rounded-full border-2 ${r.isCurrent ? "border-primary bg-primary" : "border-muted-foreground bg-background"}`} aria-hidden="true" />
                  <span className="min-w-0">
                    <span className="flex flex-wrap items-center gap-1.5">
                      <span className="font-semibold">v{r.revision}</span>
                      {r.isCurrent && <span className="rounded bg-primary px-1 text-[10px] font-medium text-primary-foreground">目前</span>}
                      <span className="text-muted-foreground">{KIND_LABEL[r.kind ?? ""] ?? r.kind}</span>
                    </span>
                    <span className="mt-0.5 block text-muted-foreground">
                      {r.source} · {r.createAt ? new Date(r.createAt).toLocaleString("zh-TW") : ""}
                    </span>
                  </span>
                </button>
              </li>
            ))}
            {revisions.length === 0 && !note.pending && <li className="text-xs text-muted-foreground">還沒有任何正式版。</li>}
          </ol>

          <div className="min-w-0 space-y-2">
            {selected === null ? (
              <p className="text-sm text-muted-foreground">選一個版本查看。</p>
            ) : (
              <>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-semibold">{selected === "draft" ? "Draft（工作中）" : `v${selected}`}</span>
                  {row && <span className="text-xs text-muted-foreground">{KIND_LABEL[row.kind ?? ""] ?? row.kind} · {row.source}</span>}
                  <div className="ml-auto flex flex-wrap gap-1" role="tablist" aria-label="查看方式">
                    {selected === "draft" ? (
                      <>
                        <Button size="sm" variant={compare === "view" ? "default" : "outline"} role="tab" aria-selected={compare === "view"} onClick={() => setCompare("view")}>
                          內容
                        </Button>
                        <Button size="sm" variant={compare === "current" ? "default" : "outline"} role="tab" aria-selected={compare === "current"} onClick={() => setCompare("current")}>
                          與目前正式版比較
                        </Button>
                      </>
                    ) : (
                      <>
                        <Button size="sm" variant={compare === "view" ? "default" : "outline"} role="tab" aria-selected={compare === "view"} onClick={() => setCompare("view")}>
                          內容
                        </Button>
                        {!isHead && (
                          <Button size="sm" variant={compare === "current" ? "default" : "outline"} role="tab" aria-selected={compare === "current"} onClick={() => setCompare("current")}>
                            與目前版比較
                          </Button>
                        )}
                        {(selected as number) > 1 && revisions.some((r) => r.revision === (selected as number) - 1) && (
                          <Button size="sm" variant={compare === "previous" ? "default" : "outline"} role="tab" aria-selected={compare === "previous"} onClick={() => setCompare("previous")}>
                            與上一版比較
                          </Button>
                        )}
                      </>
                    )}
                  </div>
                </div>

                {content === undefined ? (
                  <div className="flex items-center gap-2 text-sm text-muted-foreground">
                    <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
                  </div>
                ) : effectiveCompare === "view" || compare === "view" ? (
                  <div className="max-h-[24rem] overflow-auto scroll-quiet rounded-md border bg-background p-3 text-sm" data-testid="history-content">
                    {title && <p className="mb-2 text-base font-semibold">{title}</p>}
                    {content.trim() ? <Markdown content={content} /> : <p className="text-muted-foreground">（沒有內容）</p>}
                  </div>
                ) : diff === null ? (
                  <div className="flex items-center gap-2 text-sm text-muted-foreground">
                    <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
                  </div>
                ) : (
                  <div data-testid="history-diff">
                    <p className="mb-1 text-xs text-muted-foreground">
                      {baseLabel} → {selected === "draft" ? "Draft" : `v${selected}`}：<span className="text-green-700 dark:text-green-300">+{stat?.added}</span> / <span className="text-red-700 dark:text-red-300">-{stat?.removed}</span> 行
                    </p>
                    <pre className="max-h-[24rem] overflow-auto scroll-quiet rounded-md border bg-background p-2 font-mono text-xs leading-5">
                      {diff.map((line, index) => (
                        <div
                          key={index}
                          className={line.type === "add" ? "bg-green-100 text-green-900 dark:bg-green-500/20 dark:text-green-100" : line.type === "del" ? "bg-red-100 text-red-900 dark:bg-red-500/20 dark:text-red-100" : ""}
                          data-diff={line.type}
                        >
                          <span className="inline-block w-4 select-none text-muted-foreground">{line.type === "add" ? "+" : line.type === "del" ? "-" : " "}</span>
                          {line.text || " "}
                        </div>
                      ))}
                    </pre>
                  </div>
                )}

                {canWrite && typeof selected === "number" && !isHead && (
                  <Button size="sm" variant="outline" onClick={() => void restore()} disabled={busy} data-testid="history-restore">
                    {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <RotateCcw className="mr-1 h-4 w-4" />}
                    還原成 v{selected}（產生新的正式版 v{(note.revision ?? 0) + 1}）
                  </Button>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
