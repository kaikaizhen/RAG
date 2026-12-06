"use client"

import * as React from "react"
import type { QaType, ReadableQaType, Space } from "@rag/client-sdk"
import { Check, Layers, Loader2, Building2 } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { describeError, getClient } from "@/lib/rag"
import { cn } from "@/lib/utils"

export type ChatSpaceScope = "current" | "all"

const typeName = (t: { id?: number; nameZh?: string; nameEn?: string; nameOther?: string }) => t.nameZh || t.nameEn || t.nameOther || `種類 ${t.id}`

interface Row {
  id: string
  name: string
  spaceID: number
  spaceName: string
  isCurrent: boolean
}

interface ChatScopeDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  spaces: Space[]
  currentSpaceId: number | null
  /** 目前空間的種類（已經載入） */
  currentTypes: QaType[]
  scope: ChatSpaceScope
  typeIds: string[]
  onApply: (scope: ChatSpaceScope, typeIds: string[]) => void
}

/**
 * 對話設定（彈出視窗）：選擇檢索的空間範圍與種類。
 * 種類屬於各自的 Workspace；選「所有空間」時列出每個可讀空間的種類，並在每個種類旁標明它屬於哪個空間。
 * 種類可以多選（符合其中任何一個即可）；不選 = 全部種類。按「套用」才生效。
 */
export function ChatScopeDialog({ open, onOpenChange, spaces, currentSpaceId, currentTypes, scope, typeIds, onApply }: ChatScopeDialogProps) {
  const [draftScope, setDraftScope] = React.useState<ChatSpaceScope>(scope)
  const [draftTypes, setDraftTypes] = React.useState<Set<string>>(new Set(typeIds))
  const [readable, setReadable] = React.useState<ReadableQaType[] | null>(null)
  const [loading, setLoading] = React.useState(false)
  const [error, setError] = React.useState("")
  const hasManySpaces = spaces.length > 1
  const currentSpaceName = spaces.find((s) => s.spaceID === currentSpaceId)?.name ?? "目前的空間"

  // 每次開啟都從目前生效的設定開始，並重新取得最新的種類
  React.useEffect(() => {
    if (!open) return
    setDraftScope(hasManySpaces ? scope : "current")
    setDraftTypes(new Set(typeIds))
    setReadable(null)
    setError("")
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  React.useEffect(() => {
    if (!open || draftScope !== "all" || readable !== null) return
    let alive = true
    setLoading(true)
    getClient()
      .qaTypes.listReadable()
      .then((list) => alive && setReadable(list))
      .catch((err) => alive && setError(describeError(err, "載入各空間的種類失敗")))
      .finally(() => alive && setLoading(false))
    return () => {
      alive = false
    }
  }, [open, draftScope, readable])

  const rows: Row[] = React.useMemo(() => {
    if (draftScope === "all") {
      return (readable ?? []).map((t) => ({ id: String(t.id), name: typeName(t), spaceID: t.spaceID ?? 0, spaceName: t.spaceName ?? "", isCurrent: !!t.isCurrentSpace }))
    }
    return currentTypes.map((t) => ({ id: String(t.id), name: typeName(t), spaceID: currentSpaceId ?? 0, spaceName: currentSpaceName, isCurrent: true }))
  }, [draftScope, readable, currentTypes, currentSpaceId, currentSpaceName])

  // 依空間分組（目前的空間在最前面）
  const groups = React.useMemo(() => {
    const map = new Map<number, { spaceID: number; spaceName: string; isCurrent: boolean; rows: Row[] }>()
    for (const row of rows) {
      const g = map.get(row.spaceID) ?? { spaceID: row.spaceID, spaceName: row.spaceName, isCurrent: row.isCurrent, rows: [] }
      g.rows.push(row)
      map.set(row.spaceID, g)
    }
    return [...map.values()]
  }, [rows])

  const visibleIds = new Set(rows.map((r) => r.id))
  const selectedCount = [...draftTypes].filter((id) => visibleIds.has(id)).length

  const chooseScope = (next: ChatSpaceScope) => {
    setDraftScope(next)
    // 範圍換了，只留下新範圍內還看得到的種類（目前空間的種類編號在「所有空間」裡仍然有效；反過來要丟掉其他空間的）
    if (next === "current") {
      const keep = new Set(currentTypes.map((t) => String(t.id)))
      setDraftTypes((prev) => new Set([...prev].filter((id) => keep.has(id))))
    }
  }

  const toggle = (id: string) =>
    setDraftTypes((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })

  const toggleGroup = (group: { rows: Row[] }) =>
    setDraftTypes((prev) => {
      const next = new Set(prev)
      const all = group.rows.every((r) => next.has(r.id))
      for (const r of group.rows) {
        if (all) next.delete(r.id)
        else next.add(r.id)
      }
      return next
    })

  const apply = () => {
    onApply(draftScope, [...draftTypes].filter((id) => visibleIds.has(id) || draftScope === "all"))
    onOpenChange(false)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent data-testid="chat-scope-dialog" aria-describedby="chat-scope-desc">
        <DialogHeader>
          <DialogTitle>對話設定</DialogTitle>
          <DialogDescription id="chat-scope-desc">選擇要在哪些空間、哪些種類裡找答案。種類屬於各自的空間。</DialogDescription>
        </DialogHeader>

        <div className="min-h-0 flex-1 space-y-5 overflow-y-auto pr-1">
          {hasManySpaces && (
            <section aria-labelledby="scope-title" className="space-y-2">
              <h3 id="scope-title" className="text-sm font-medium">
                範圍
              </h3>
              <div className="grid gap-2 sm:grid-cols-2" role="radiogroup" aria-label="檢索範圍">
                {(
                  [
                    ["current", `目前的空間`, currentSpaceName, Building2],
                    ["all", "所有可讀的空間", `${spaces.length} 個空間`, Layers],
                  ] as const
                ).map(([value, title, hint, Icon]) => (
                  <button
                    key={value}
                    type="button"
                    role="radio"
                    aria-checked={draftScope === value}
                    onClick={() => chooseScope(value)}
                    className={cn("flex items-start gap-3 rounded-lg border p-3 text-left transition-colors hover:bg-muted/70", draftScope === value && "border-primary/60 bg-primary/15 ring-1 ring-inset ring-primary/40")}
                  >
                    <Icon className="mt-0.5 h-4 w-4 shrink-0" />
                    <span className="min-w-0">
                      <span className="block text-sm font-medium">{title}</span>
                      <span className="block truncate text-xs text-muted-foreground">{hint}</span>
                    </span>
                    {draftScope === value && <Check className="ml-auto mt-0.5 h-4 w-4 shrink-0" />}
                  </button>
                ))}
              </div>
            </section>
          )}

          <section aria-labelledby="types-title" className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <h3 id="types-title" className="text-sm font-medium">
                種類 <span className="font-normal text-muted-foreground">{selectedCount === 0 ? "（不選 = 全部種類）" : `（已選 ${selectedCount} 個）`}</span>
              </h3>
              {selectedCount > 0 && (
                <Button type="button" variant="ghost" size="sm" className="h-7 px-2" onClick={() => setDraftTypes(new Set())}>
                  清除選取
                </Button>
              )}
            </div>

            {loading && (
              <p className="flex items-center gap-2 text-sm text-muted-foreground">
                <Loader2 className="h-4 w-4 animate-spin" /> 載入各空間的種類...
              </p>
            )}
            {error && (
              <p role="alert" className="rounded border border-red-200 bg-red-50 p-2 text-sm text-red-600 dark:border-red-500/40 dark:bg-red-500/10 dark:text-red-300">
                {error}
              </p>
            )}
            {!loading && !error && rows.length === 0 && (
              <p className="rounded-md border border-dashed p-4 text-center text-sm text-muted-foreground">
                {draftScope === "all" ? "這些空間都還沒有問題種類。" : "這個空間還沒有問題種類，會在全部內容裡找。"}
              </p>
            )}

            <div className="space-y-3" data-testid="chat-scope-types">
              {groups.map((group) => (
                <fieldset key={group.spaceID} className="rounded-lg border">
                  {draftScope === "all" && (
                    <legend className="sr-only">{group.spaceName}</legend>
                  )}
                  {draftScope === "all" && (
                    <div className="flex items-center justify-between gap-2 border-b bg-muted/50 px-3 py-1.5 text-xs">
                      <span className="flex items-center gap-1.5 font-medium">
                        <Building2 className="h-3.5 w-3.5" />
                        {group.spaceName}
                        {group.isCurrent && <span className="rounded bg-primary/15 px-1.5 py-0.5 text-[11px] text-primary">目前</span>}
                      </span>
                      <button type="button" className="text-muted-foreground underline-offset-4 hover:underline" onClick={() => toggleGroup(group)}>
                        {group.rows.every((r) => draftTypes.has(r.id)) ? "取消整個空間" : "選整個空間"}
                      </button>
                    </div>
                  )}
                  <ul className="divide-y">
                    {group.rows.map((row) => (
                      <li key={row.id}>
                        <label className="flex cursor-pointer items-center gap-3 px-3 py-2.5 text-sm hover:bg-muted/60">
                          <input type="checkbox" className="h-4 w-4 shrink-0 accent-[var(--primary)]" checked={draftTypes.has(row.id)} onChange={() => toggle(row.id)} data-testid={`scope-type-${row.id}`} />
                          <span className="min-w-0 flex-1 truncate">{row.name}</span>
                          {/* 旁邊標明這個種類屬於哪個空間 */}
                          <span className={cn("shrink-0 rounded-full px-2 py-0.5 text-xs", row.isCurrent ? "bg-primary/15 text-primary" : "bg-muted text-muted-foreground ring-1 ring-inset ring-border")} data-testid="scope-type-space">
                            {row.spaceName}
                          </span>
                        </label>
                      </li>
                    ))}
                  </ul>
                </fieldset>
              ))}
            </div>
          </section>
        </div>

        <DialogFooter>
          <Button type="button" variant="ghost" onClick={() => { setDraftScope("current"); setDraftTypes(new Set()) }}>
            恢復預設
          </Button>
          <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
            取消
          </Button>
          <Button type="button" onClick={apply} data-testid="chat-scope-apply">
            套用
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
