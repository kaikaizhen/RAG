"use client"

import * as React from "react"
import type { Note, NoteFolder, NoteSummary, NoteTag } from "@rag/client-sdk"
import { CornerDownLeft, Folder, Link2, Quote, Tag, X } from "lucide-react"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { describeError, getClient } from "@/lib/rag"
import { buildTree, folderOptions, tagProps } from "./organize"

interface NotePropertiesProps {
  note: Note
  folders: NoteFolder[]
  allNotes: NoteSummary[]
  tags: NoteTag[]
  canWrite: boolean
  /** 編輯中才能改；查看時只顯示 */
  editable: boolean
  /** 屬性改完後，拿到更新過的筆記 */
  onNote: (note: Note) => void
  onNavigate: (id: number) => void
  /** 清單（資料夾筆記數、標籤、關聯數）需要重新載入 */
  onMeta: () => void
}

/** 像 Notion 的「屬性」：資料夾、標籤（多選，打字即建立）、關聯筆記（雙向）。改這些不會增加正式版號 */
export function NoteProperties({ note, folders, allNotes, tags, canWrite: canWriteNotes, editable, onNote, onNavigate, onMeta }: NotePropertiesProps) {
  const id = note.id as number
  // 查看模式一律唯讀；按筆形圖示進入編輯之後才出現輸入與選單
  const canWrite = canWriteNotes && editable
  const [draft, setDraft] = React.useState("")
  const [error, setError] = React.useState("")
  const [busy, setBusy] = React.useState(false)
  const roots = React.useMemo(() => buildTree(folders, []).roots, [folders])
  const options = React.useMemo(() => folderOptions(roots), [roots])
  const related = note.related ?? []
  const relatedIds = new Set(related.map((r) => r.id as number))
  const candidates = allNotes.filter((n) => n.id !== id && !relatedIds.has(n.id as number))
  const currentTags = note.tags ?? []

  const run = async (action: () => Promise<Note>) => {
    if (busy) return
    setBusy(true)
    setError("")
    try {
      const updated = await action()
      onNote(updated)
      onMeta()
    } catch (err) {
      setError(describeError(err, "儲存失敗"))
    } finally {
      setBusy(false)
    }
  }

  const addTag = () => {
    const value = draft.trim().replace(/^#/, "")
    if (!value) return
    setDraft("")
    if (currentTags.some((t) => t.toLowerCase() === value.toLowerCase())) return
    void run(() => getClient().notes.setTags(id, [...currentTags, value]))
  }

  return (
    <Card data-testid="note-properties">
      <CardHeader className="pb-2">
        <h2 className="font-semibold">屬性</h2>
        {!canWrite && canWriteNotes && <p className="text-xs text-muted-foreground">按筆記右上角的「編輯」才能修改資料夾、標籤與關聯。</p>}
      </CardHeader>
      <CardContent className="space-y-4 text-sm">
        {error && (
          <p role="status" className="rounded border border-red-200 dark:border-red-500/40 bg-red-50 dark:bg-red-500/10 p-2 text-red-600 dark:text-red-300">
            {error}
          </p>
        )}

        <div className="space-y-1.5">
          <label htmlFor="note-folder" className="flex items-center gap-1.5 font-medium">
            <Folder className="h-4 w-4" />
            資料夾
          </label>
          {canWrite ? (
            <select
              id="note-folder"
              value={note.folderID ?? ""}
              onChange={(e) => void run(() => getClient().notes.setFolder(id, e.target.value === "" ? null : Number(e.target.value)))}
              disabled={busy}
              className="h-9 w-full rounded-md border bg-background px-2"
            >
              <option value="">（最上層，未分類）</option>
              {options.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.label}
                </option>
              ))}
            </select>
          ) : (
            <p className="text-muted-foreground" data-testid="note-folder-text">{note.folderPath || "（最上層，未分類）"}</p>
          )}
        </div>

        <div className="space-y-1.5">
          <p className="flex items-center gap-1.5 font-medium">
            <Tag className="h-4 w-4" />
            標籤
          </p>
          <ul className="flex flex-wrap gap-1.5" data-testid="note-tag-list">
            {currentTags.length === 0 && <li className="text-muted-foreground">沒有標籤</li>}
            {currentTags.map((name) => {
              const color = tags.find((t) => (t.name ?? "").toLowerCase() === name.toLowerCase())?.color
              return (
                <li key={name} className={`flex items-center gap-1 rounded-full px-2.5 py-1 text-xs ${tagProps(color, name).className}`} style={tagProps(color, name).style}>
                  {name}
                  {canWrite && (
                    <button type="button" aria-label={`移除標籤 ${name}`} className="rounded-full hover:bg-black/10" onClick={() => void run(() => getClient().notes.setTags(id, currentTags.filter((t) => t !== name)))}>
                      <X className="h-3 w-3" />
                    </button>
                  )}
                </li>
              )
            })}
          </ul>
          {canWrite && (
            <>
              <Input
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={(e) => (e.key === "Enter" || e.key === ",") && (e.preventDefault(), addTag())}
                list="note-tag-suggestions"
                maxLength={50}
                placeholder="輸入標籤，按 Enter（沒有的會建立）"
                aria-label="為這篇筆記加標籤"
                className="h-9"
              />
              <datalist id="note-tag-suggestions">
                {tags.filter((t) => !currentTags.some((c) => c.toLowerCase() === (t.name ?? "").toLowerCase())).map((t) => (
                  <option key={t.id} value={t.name ?? ""} />
                ))}
              </datalist>
            </>
          )}
        </div>

        <div className="space-y-1.5">
          <p className="flex items-center gap-1.5 font-medium">
            <Link2 className="h-4 w-4" />
            關聯筆記
          </p>
          <ul className="space-y-1" data-testid="note-related-list">
            {related.length === 0 && <li className="text-muted-foreground">沒有關聯的筆記</li>}
            {related.map((r) => (
              <li key={r.id} className="flex items-center gap-1 rounded-md border px-2 py-1.5">
                <button type="button" className="min-w-0 flex-1 truncate text-left hover:underline" onClick={() => onNavigate(r.id as number)}>
                  {r.title}
                </button>
                {canWrite && (
                  <button type="button" aria-label={`取消與「${r.title}」的關聯`} className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-muted" onClick={() => void run(() => getClient().notes.removeRelated(id, r.id as number))}>
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </li>
            ))}
          </ul>
          {canWrite && (
            <select
              value=""
              onChange={(e) => e.target.value && void run(() => getClient().notes.addRelated(id, Number(e.target.value)))}
              disabled={busy || candidates.length === 0}
              className="h-9 w-full rounded-md border bg-background px-2"
              aria-label="加入關聯筆記"
            >
              <option value="">{candidates.length === 0 ? "沒有可關聯的筆記" : "加入關聯筆記…"}</option>
              {candidates.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.folderPath ? `${n.title}（${n.folderPath}）` : n.title}
                </option>
              ))}
            </select>
          )}
          <p className="text-xs text-muted-foreground">關聯是雙向的：對方的筆記也會看到這一篇。</p>
        </div>

        <div className="space-y-1.5" data-testid="note-references">
          <p className="flex items-center gap-1.5 font-medium">
            <Quote className="h-4 w-4" />
            內文引用的筆記
          </p>
          <NoteLinks items={note.references ?? []} empty="內文沒有引用其他筆記" onNavigate={onNavigate} testId="note-references-list" />
        </div>

        <div className="space-y-1.5" data-testid="note-backlinks">
          <p className="flex items-center gap-1.5 font-medium">
            <CornerDownLeft className="h-4 w-4" />
            被引用（反向連結）
          </p>
          <NoteLinks items={note.backlinks ?? []} empty="沒有其他筆記引用這一篇" onNavigate={onNavigate} testId="note-backlinks-list" />
        </div>
      </CardContent>
    </Card>
  )
}

function NoteLinks({ items, empty, onNavigate, testId }: { items: { id?: number; title?: string }[]; empty: string; onNavigate: (id: number) => void; testId: string }) {
  return (
    <ul className="space-y-1" data-testid={testId}>
      {items.length === 0 && <li className="text-muted-foreground">{empty}</li>}
      {items.map((n) => (
        <li key={n.id}>
          <button type="button" className="w-full truncate rounded-md border px-2 py-1.5 text-left hover:bg-muted" onClick={() => onNavigate(n.id as number)}>
            {n.title}
          </button>
        </li>
      ))}
    </ul>
  )
}
