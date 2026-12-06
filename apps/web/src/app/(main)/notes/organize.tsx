"use client"

import * as React from "react"
import type { NoteFolder, NoteSummary, NoteTag } from "@rag/client-sdk"
import { Check, ChevronDown, ChevronRight, Folder, FolderOpen, FolderPlus, Inbox, Pencil, Tag, Trash2, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { describeError, getClient } from "@/lib/rag"

/** 左邊選的範圍：全部、最上層（未分類）、某個資料夾（含子資料夾） */
export type FolderScope = "all" | "none" | number

export const TAG_COLORS: Record<string, string> = {
  // 亮色：淡底深字；暗色：深色半透明底 + 淺字 + 細邊，各色相之間才分得出來（淡色粉彩在暗底上又刺眼又彼此相近）
  gray: "bg-gray-200 text-gray-800 dark:bg-gray-500/25 dark:text-gray-100 dark:ring-1 dark:ring-inset dark:ring-gray-400/40",
  red: "bg-red-100 text-red-800 dark:bg-red-500/25 dark:text-red-200 dark:ring-1 dark:ring-inset dark:ring-red-400/40",
  orange: "bg-orange-100 text-orange-800 dark:bg-orange-500/25 dark:text-orange-200 dark:ring-1 dark:ring-inset dark:ring-orange-400/40",
  yellow: "bg-yellow-100 text-yellow-800 dark:bg-yellow-500/25 dark:text-yellow-200 dark:ring-1 dark:ring-inset dark:ring-yellow-400/40",
  green: "bg-green-100 text-green-800 dark:bg-green-500/25 dark:text-green-200 dark:ring-1 dark:ring-inset dark:ring-green-400/40",
  teal: "bg-teal-100 text-teal-800 dark:bg-teal-500/25 dark:text-teal-200 dark:ring-1 dark:ring-inset dark:ring-teal-400/40",
  blue: "bg-blue-100 text-blue-800 dark:bg-blue-500/25 dark:text-blue-200 dark:ring-1 dark:ring-inset dark:ring-blue-400/40",
  purple: "bg-purple-100 text-purple-800 dark:bg-purple-500/25 dark:text-purple-200 dark:ring-1 dark:ring-inset dark:ring-purple-400/40",
  pink: "bg-pink-100 text-pink-800 dark:bg-pink-500/25 dark:text-pink-200 dark:ring-1 dark:ring-inset dark:ring-pink-400/40",
}
const COLOR_LABELS: Record<string, string> = { gray: "灰", red: "紅", orange: "橘", yellow: "黃", green: "綠", teal: "青", blue: "藍", purple: "紫", pink: "粉" }
// 色票的圓點（比標籤底色深一點，才看得清楚）
const SWATCH: Record<string, string> = {
  gray: "bg-gray-400",
  red: "bg-red-500",
  orange: "bg-orange-500",
  yellow: "bg-yellow-400",
  green: "bg-green-500",
  teal: "bg-teal-500",
  blue: "bg-blue-500",
  purple: "bg-purple-500",
  pink: "bg-pink-500",
}
// 沒指定顏色的標籤，依名稱固定配一個顏色（不用灰色：灰色會和被選取的列、卡片底色融在一起，看起來像沒有顏色）
const AUTO_COLORS = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"]
const HEX = /^#[0-9a-f]{6}$/i

function readableOn(hex: string) {
  const n = parseInt(hex.slice(1), 16)
  const luminance = (0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255
  return luminance > 0.6 ? "#111827" : "#ffffff"
}

/** 標籤的顯示樣式：預設色票、自訂的 #RRGGBB，或（沒指定時）依名稱自動配色 */
export function tagProps(color: string | null | undefined, name = ""): { className: string; style?: React.CSSProperties } {
  if (color && TAG_COLORS[color]) return { className: TAG_COLORS[color] }
  if (color && HEX.test(color)) return { className: "", style: { backgroundColor: color, color: readableOn(color) } }
  let hash = 0
  for (const ch of name.toLowerCase()) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0
  return { className: TAG_COLORS[AUTO_COLORS[hash % AUTO_COLORS.length]] }
}

export interface FolderNode extends NoteFolder {
  children: FolderNode[]
  /** 這個資料夾與所有子孫資料夾裡的筆記總數 */
  total: number
}

/** 平面清單 → 樹，並算出每個資料夾（含子孫）的筆記數 */
export function buildTree(folders: NoteFolder[], notes: NoteSummary[]): { roots: FolderNode[]; byId: Map<number, FolderNode>; unfiled: number } {
  const byId = new Map<number, FolderNode>()
  for (const f of folders) byId.set(f.id as number, { ...f, children: [], total: 0 })
  const roots: FolderNode[] = []
  for (const node of byId.values()) {
    const parent = node.parentID == null ? undefined : byId.get(node.parentID)
    if (parent) parent.children.push(node)
    else roots.push(node)
  }
  const direct = new Map<number, number>()
  let unfiled = 0
  for (const n of notes) {
    if (n.folderID == null || !byId.has(n.folderID)) unfiled++
    else direct.set(n.folderID, (direct.get(n.folderID) ?? 0) + 1)
  }
  const sum = (node: FolderNode): number => {
    node.children.sort((a, b) => (a.name ?? "").localeCompare(b.name ?? "", "zh-Hant"))
    node.total = (direct.get(node.id as number) ?? 0) + node.children.reduce((s, c) => s + sum(c), 0)
    return node.total
  }
  roots.sort((a, b) => (a.name ?? "").localeCompare(b.name ?? "", "zh-Hant"))
  roots.forEach(sum)
  return { roots, byId, unfiled }
}

/** 某資料夾與它所有子孫的編號 */
export function subtreeIds(byId: Map<number, FolderNode>, id: number): Set<number> {
  const result = new Set<number>()
  const walk = (n: FolderNode) => {
    result.add(n.id as number)
    n.children.forEach(walk)
  }
  const root = byId.get(id)
  if (root) walk(root)
  return result
}

/** 下拉選單用的「後端 / 資料庫」縮排清單；excluded 內的（自己與子孫）不列出 */
export function folderOptions(roots: FolderNode[], excluded: Set<number> = new Set()): { id: number; label: string }[] {
  const out: { id: number; label: string }[] = []
  const walk = (nodes: FolderNode[], depth: number) => {
    for (const n of nodes) {
      if (excluded.has(n.id as number)) continue
      out.push({ id: n.id as number, label: `${"　".repeat(depth)}${n.name}` })
      walk(n.children, depth + 1)
    }
  }
  walk(roots, 0)
  return out
}

interface FolderTreeProps {
  folders: NoteFolder[]
  notes: NoteSummary[]
  scope: FolderScope
  canWrite: boolean
  onScope: (scope: FolderScope) => void
  onChanged: () => void
  onError: (message: string) => void
}

/** 資料夾樹：點資料夾看裡面（含子資料夾）的筆記；可新增子資料夾、改名、搬移、刪除（裡面的東西會移到上一層） */
export function FolderTree({ folders, notes, scope, canWrite, onScope, onChanged, onError }: FolderTreeProps) {
  const { roots, byId, unfiled } = React.useMemo(() => buildTree(folders, notes), [folders, notes])
  const [open, setOpen] = React.useState<Set<number>>(new Set())
  // 預設只能瀏覽；按標題旁的筆形圖示才出現新增、改名、搬移、刪除
  const [managing, setManaging] = React.useState(false)
  // 編輯中的資料夾：{ id } = 改名/搬移；{ parent } = 在這個上層底下新增（null = 最上層）
  const [editing, setEditing] = React.useState<{ id: number } | { parent: number | null } | null>(null)

  // 選到某個資料夾時，展開它所有的上層，才看得到被選的那一列
  React.useEffect(() => {
    if (typeof scope !== "number") return
    setOpen((prev) => {
      const next = new Set(prev)
      for (let cursor = byId.get(scope)?.parentID; cursor != null; cursor = byId.get(cursor)?.parentID) next.add(cursor)
      return next
    })
  }, [scope, byId])

  const toggle = (id: number) =>
    setOpen((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })

  const remove = async (node: FolderNode) => {
    if (!window.confirm(`刪除資料夾「${node.name}」？裡面的子資料夾與筆記會移到上一層，不會被刪除。`)) return
    try {
      await getClient().noteFolders.delete(node.id as number)
      if (scope === node.id) onScope(node.parentID ?? "all")
      onChanged()
    } catch (err) {
      onError(describeError(err, "刪除失敗"))
    }
  }

  const row = (active: boolean) =>
    `group flex items-center gap-1 rounded-md px-2 py-1.5 text-sm transition-colors hover:bg-muted/70 ${active ? "bg-primary/15 font-medium ring-1 ring-inset ring-primary/50" : ""}`

  const renderNodes = (nodes: FolderNode[], depth: number): React.ReactNode =>
    nodes.map((node) => {
      const id = node.id as number
      const expanded = open.has(id)
      const isEditing = editing !== null && "id" in editing && editing.id === id
      return (
        <li key={id}>
          {isEditing ? (
            <div style={{ paddingLeft: depth * 14 }}>
              <FolderEditor
                initialName={node.name ?? ""}
                initialParent={node.parentID ?? null}
                excluded={subtreeIds(byId, id)}
                roots={roots}
                onCancel={() => setEditing(null)}
                onSubmit={async (name, parent) => {
                  await getClient().noteFolders.update(id, { name, parentID: parent })
                  setEditing(null)
                  onChanged()
                }}
                onError={onError}
              />
            </div>
          ) : (
            <div className={row(scope === id)} style={{ paddingLeft: 8 + depth * 14 }}>
              <button type="button" aria-label={expanded ? "收合" : "展開"} className="shrink-0 text-muted-foreground" onClick={() => toggle(id)} disabled={node.children.length === 0}>
                {node.children.length === 0 ? <span className="inline-block w-4" /> : expanded ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
              </button>
              <button type="button" onClick={() => onScope(id)} aria-current={scope === id} className="flex min-w-0 flex-1 items-center gap-1.5 text-left" data-testid={`folder-${node.name}`}>
                {scope === id ? <FolderOpen className="h-4 w-4 shrink-0 text-primary" /> : <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />}
                <span className="truncate">{node.name}</span>
                <span className="ml-auto shrink-0 text-xs text-muted-foreground">{node.total}</span>
              </button>
              {canWrite && managing && (
                <span className="flex shrink-0 gap-0.5">
                  <button type="button" title="新增子資料夾" aria-label={`在「${node.name}」底下新增資料夾`} className="rounded p-1 hover:bg-background" onClick={() => { setOpen((p) => new Set(p).add(id)); setEditing({ parent: id }) }}>
                    <FolderPlus className="h-3.5 w-3.5" />
                  </button>
                  <button type="button" title="改名或搬移" aria-label={`編輯資料夾「${node.name}」`} className="rounded p-1 hover:bg-background" onClick={() => setEditing({ id })}>
                    <Pencil className="h-3.5 w-3.5" />
                  </button>
                  <button type="button" title="刪除" aria-label={`刪除資料夾「${node.name}」`} className="rounded p-1 text-destructive hover:bg-background" onClick={() => void remove(node)}>
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </span>
              )}
            </div>
          )}
          {expanded && (
            <ul>
              {renderNodes(node.children, depth + 1)}
              {editing !== null && "parent" in editing && editing.parent === id && (
                <li style={{ paddingLeft: 8 + (depth + 1) * 14 }}>
                  <FolderEditor
                    initialName=""
                    initialParent={id}
                    excluded={new Set()}
                    roots={roots}
                    lockParent
                    onCancel={() => setEditing(null)}
                    onSubmit={async (name, parent) => {
                      await getClient().noteFolders.create({ name, parentID: parent })
                      setEditing(null)
                      onChanged()
                    }}
                    onError={onError}
                  />
                </li>
              )}
            </ul>
          )}
        </li>
      )
    })

  return (
    <nav aria-label="資料夾" className="space-y-1" data-testid="folder-tree">
      <div className="flex items-center justify-between px-2">
        <span className="text-xs font-medium uppercase tracking-wide text-muted-foreground">資料夾</span>
        {canWrite && (
          <span className="flex items-center gap-1">
            {managing && (
              <Button variant="ghost" size="sm" className="h-7 px-2" onClick={() => setEditing({ parent: null })} aria-label="新增資料夾">
                <FolderPlus className="mr-1 h-4 w-4" />
                新增
              </Button>
            )}
            <Button
              variant={managing ? "default" : "ghost"}
              size="sm"
              className="h-7 px-2"
              onClick={() => { setManaging((v) => !v); setEditing(null) }}
              aria-label={managing ? "完成資料夾管理" : "管理資料夾"}
              aria-pressed={managing}
              title={managing ? "完成" : "管理資料夾"}
            >
              {managing ? <Check className="h-4 w-4" /> : <Pencil className="h-4 w-4" />}
            </Button>
          </span>
        )}
      </div>
      <ul>
        <li>
          <button type="button" onClick={() => onScope("all")} aria-current={scope === "all"} className={`${row(scope === "all")} w-full text-left`} data-testid="folder-all">
            <span className="inline-block w-4 shrink-0" />
            <Inbox className="h-4 w-4 shrink-0 text-muted-foreground" />
            <span>全部筆記</span>
            <span className="ml-auto text-xs text-muted-foreground">{notes.length}</span>
          </button>
        </li>
        <li>
          <button type="button" onClick={() => onScope("none")} aria-current={scope === "none"} className={`${row(scope === "none")} w-full text-left`} data-testid="folder-none">
            <span className="inline-block w-4 shrink-0" />
            <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />
            <span>未分類</span>
            <span className="ml-auto text-xs text-muted-foreground">{unfiled}</span>
          </button>
        </li>
        {renderNodes(roots, 0)}
        {editing !== null && "parent" in editing && editing.parent === null && (
          <li className="px-2">
            <FolderEditor
              initialName=""
              initialParent={null}
              excluded={new Set()}
              roots={roots}
              lockParent
              onCancel={() => setEditing(null)}
              onSubmit={async (name, parent) => {
                await getClient().noteFolders.create({ name, parentID: parent })
                setEditing(null)
                onChanged()
              }}
              onError={onError}
            />
          </li>
        )}
      </ul>
    </nav>
  )
}

interface FolderEditorProps {
  initialName: string
  initialParent: number | null
  excluded: Set<number>
  roots: FolderNode[]
  lockParent?: boolean
  onCancel: () => void
  onSubmit: (name: string, parent: number | null) => Promise<void>
  onError: (message: string) => void
}

function FolderEditor({ initialName, initialParent, excluded, roots, lockParent, onCancel, onSubmit, onError }: FolderEditorProps) {
  const [name, setName] = React.useState(initialName)
  const [parent, setParent] = React.useState<string>(initialParent === null ? "" : String(initialParent))
  const [busy, setBusy] = React.useState(false)
  const options = React.useMemo(() => folderOptions(roots, excluded), [roots, excluded])

  const submit = async () => {
    if (!name.trim() || busy) return
    setBusy(true)
    try {
      await onSubmit(name.trim(), parent === "" ? null : Number(parent))
    } catch (err) {
      onError(describeError(err, "儲存失敗"))
      setBusy(false)
    }
  }

  return (
    <div className="space-y-1.5 rounded-md border bg-background p-2" data-testid="folder-editor">
      <Input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") void submit()
          if (e.key === "Escape") onCancel()
        }}
        maxLength={100}
        placeholder="資料夾名稱"
        aria-label="資料夾名稱"
        className="h-8"
      />
      {!lockParent && (
        <select value={parent} onChange={(e) => setParent(e.target.value)} className="h-8 w-full rounded-md border bg-background px-2 text-sm" aria-label="放在哪個資料夾底下">
          <option value="">（最上層）</option>
          {options.map((o) => (
            <option key={o.id} value={o.id}>
              {o.label}
            </option>
          ))}
        </select>
      )}
      <div className="flex gap-1.5">
        <Button size="sm" className="h-7" onClick={() => void submit()} disabled={busy || !name.trim()}>
          儲存
        </Button>
        <Button size="sm" variant="ghost" className="h-7" onClick={onCancel} disabled={busy}>
          取消
        </Button>
      </div>
    </div>
  )
}

interface ColorPickerProps {
  /** ""＝沒指定（自動配色）；預設色票名稱；或自訂的 #RRGGBB */
  value: string
  onChange: (value: string) => void
}

/** 選標籤顏色：預設色票、「自動」、或用顏色選擇器自訂任意顏色 */
function ColorPicker({ value, onChange }: ColorPickerProps) {
  const custom = HEX.test(value)
  return (
    <div className="space-y-1.5" role="group" aria-label="標籤顏色">
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          onClick={() => onChange("")}
          aria-pressed={value === ""}
          aria-label="顏色：自動"
          className={`h-6 rounded-full border px-2 text-xs ${value === "" ? "ring-2 ring-primary" : ""}`}
        >
          自動
        </button>
        {Object.keys(TAG_COLORS).map((c) => (
          <button
            key={c}
            type="button"
            onClick={() => onChange(c)}
            aria-pressed={value === c}
            aria-label={`顏色：${COLOR_LABELS[c]}`}
            title={COLOR_LABELS[c]}
            className={`h-6 w-6 rounded-full ${SWATCH[c]} ${value === c ? "ring-2 ring-primary ring-offset-1" : ""}`}
          />
        ))}
        <label className={`flex h-6 cursor-pointer items-center gap-1 rounded-full border px-2 text-xs ${custom ? "ring-2 ring-primary" : ""}`}>
          自訂
          <input
            type="color"
            value={custom ? value : "#3b82f6"}
            onChange={(e) => onChange(e.target.value.toUpperCase())}
            aria-label="自訂顏色"
            className="h-4 w-5 cursor-pointer border-0 bg-transparent p-0"
          />
        </label>
      </div>
    </div>
  )
}

interface TagBarProps {
  tags: NoteTag[]
  selected: string[]
  canWrite: boolean
  onToggle: (name: string) => void
  onChanged: () => void
  onError: (message: string) => void
}

/** 標籤篩選與管理：點標籤篩選（同時有）；可自己建立、改名、換色、刪除。標籤只屬於目前的 Workspace */
export function TagBar({ tags, selected, canWrite, onToggle, onChanged, onError }: TagBarProps) {
  const [draft, setDraft] = React.useState("")
  // 預設只能點標籤篩選；按標題旁的筆形圖示才出現建立、改名、換色、刪除
  const [managing, setManaging] = React.useState(false)
  const [editingId, setEditingId] = React.useState<number | null>(null)
  const [name, setName] = React.useState("")
  const [color, setColor] = React.useState("")

  const create = async () => {
    const value = draft.trim()
    if (!value) return
    try {
      await getClient().noteTags.create({ name: value })
      setDraft("")
      onChanged()
    } catch (err) {
      onError(describeError(err, "建立標籤失敗"))
    }
  }

  const save = async (id: number) => {
    try {
      // 空字串＝清除，回到依名稱自動配色
      await getClient().noteTags.update(id, { name, color: color || undefined })
      setEditingId(null)
      onChanged()
    } catch (err) {
      onError(describeError(err, "儲存標籤失敗"))
    }
  }

  const remove = async (tag: NoteTag) => {
    if (!window.confirm(`刪除標籤「${tag.name}」？只會從筆記上移除標籤，筆記不會被刪除。`)) return
    try {
      await getClient().noteTags.delete(tag.id as number)
      if (selected.includes(tag.name ?? "")) onToggle(tag.name ?? "")
      onChanged()
    } catch (err) {
      onError(describeError(err, "刪除標籤失敗"))
    }
  }

  return (
    <section aria-label="標籤" className="space-y-2" data-testid="tag-bar">
      <div className="flex items-center justify-between px-2">
        <span className="flex items-center gap-1 text-xs font-medium uppercase tracking-wide text-muted-foreground">
          <Tag className="h-3.5 w-3.5" />
          標籤
        </span>
        {canWrite && (
          <Button
            variant={managing ? "default" : "ghost"}
            size="sm"
            className="h-7 px-2"
            onClick={() => { setManaging((v) => !v); setEditingId(null) }}
            aria-label={managing ? "完成標籤管理" : "管理標籤"}
            aria-pressed={managing}
            title={managing ? "完成" : "管理標籤"}
          >
            {managing ? <Check className="h-4 w-4" /> : <Pencil className="h-4 w-4" />}
          </Button>
        )}
      </div>
      {tags.length === 0 && <p className="px-2 text-xs text-muted-foreground">還沒有標籤。</p>}
      <ul className="flex flex-wrap gap-1.5 px-1">
        {tags.map((tag) => {
          const id = tag.id as number
          const on = selected.some((s) => s.toLowerCase() === (tag.name ?? "").toLowerCase())
          return editingId === id ? (
            <li key={id} className="w-full space-y-1.5 rounded-md border bg-background p-2">
              <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={50} aria-label="標籤名稱" className="h-8" />
              <ColorPicker value={color} onChange={setColor} />
              <div className="flex gap-1.5">
                <Button size="sm" className="h-7" onClick={() => void save(id)} disabled={!name.trim()}>
                  儲存
                </Button>
                <Button size="sm" variant="ghost" className="h-7" onClick={() => setEditingId(null)}>
                  取消
                </Button>
              </div>
            </li>
          ) : (
            <li key={id} className="group flex items-center">
              <button
                type="button"
                onClick={() => onToggle(tag.name ?? "")}
                aria-pressed={on}
                data-testid={`tag-${tag.name}`}
                className={`rounded-full px-2.5 py-1 text-xs ${tagProps(tag.color, tag.name ?? "").className} ${on ? "ring-2 ring-primary ring-offset-1" : ""}`}
                style={tagProps(tag.color, tag.name ?? "").style}
              >
                {tag.name} <span className="opacity-60">{tag.noteCount}</span>
              </button>
              {canWrite && managing && (
                <span className="ml-0.5 flex">
                  <button type="button" title="改名或換色" aria-label={`編輯標籤「${tag.name}」`} className="rounded p-0.5 hover:bg-muted" onClick={() => { setEditingId(id); setName(tag.name ?? ""); setColor(tag.color ?? "") }}>
                    <Pencil className="h-3 w-3" />
                  </button>
                  <button type="button" title="刪除標籤" aria-label={`刪除標籤「${tag.name}」`} className="rounded p-0.5 text-destructive hover:bg-muted" onClick={() => void remove(tag)}>
                    <X className="h-3 w-3" />
                  </button>
                </span>
              )}
            </li>
          )
        })}
      </ul>
      {canWrite && managing && (
        <div className="px-1">
          <Input
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void create()}
            maxLength={50}
            placeholder="新增標籤，按 Enter"
            aria-label="新增標籤"
            className="h-8 text-sm"
          />
        </div>
      )}
    </section>
  )
}
