"use client"

import * as React from "react"
import type { Draft, Note, NoteFolder, NoteSummary, NoteTag } from "@rag/client-sdk"
import { AlertCircle, ArrowLeft, Folder, History, Inbox, Link2, Loader2, NotebookPen, Pencil, Plus, Save, Trash2 } from "lucide-react"
import Markdown from "@/components/markdown"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { canWriteKnowledge, describeError, getClient } from "@/lib/rag"
import { linkifyNoteRefs, noteRefText } from "@/lib/note-refs"
import { FolderTree, TagBar, buildTree, subtreeIds, tagProps, type FolderScope } from "./organize"
import { NoteProperties } from "./properties"
import { DraftBar, PendingEditor, VersionPane, type DraftTab } from "./draft-panel"
import { HistoryPanel } from "./history-panel"
import { DraftTag, NoteVersionBadge } from "@/components/version-badge"
import { FilterChips } from "@/components/filter-chips"
import { MobileTitle } from "@/components/mobile/list"
import { SearchField } from "@/components/mobile/search-field"

/** 視窗寬度是否達到某個值：用來決定屬性與題目放在哪裡（只渲染一份，不重複掛載） */
function useMinWidth(px: number) {
  const [matches, setMatches] = React.useState(false)
  React.useEffect(() => {
    const query = window.matchMedia(`(min-width: ${px}px)`)
    const update = () => setMatches(query.matches)
    update()
    query.addEventListener("change", update)
    return () => query.removeEventListener("change", update)
  }, [px])
  return matches
}

type EditorView = "edit" | "split" | "preview"

const VIEW_KEY = "rag.notes.view"

/**
 * Workspace 筆記：只存 Markdown 原文與正式版號，不進向量資料庫。
 * 正式版與 Draft（自動更新放進來、還沒成為正式版的內容）在同一個頁面：清單上用版號與 Draft 標籤分辨，
 * 打開一篇可以看正式版、Draft、並排比較，套用或捨棄；也能像 Git 一樣往回看每一個歷史版本。
 * 從筆記整理出的 Q&A Draft 到「Q&A」頁審查，接受後才會寫入知識庫與向量。
 */
export default function NotesPage() {
  const [notes, setNotes] = React.useState<NoteSummary[]>([])
  const [folders, setFolders] = React.useState<NoteFolder[]>([])
  const [tags, setTags] = React.useState<NoteTag[]>([])
  // 左邊的篩選：資料夾（含子資料夾）、標籤（同時有）、關鍵字
  const [scope, setScope] = React.useState<FolderScope>("all")
  const [tagFilter, setTagFilter] = React.useState<string[]>([])
  const [query, setQuery] = React.useState("")
  const [showFolders, setShowFolders] = React.useState(false)
  // 只看有 Draft 的筆記（舊的「筆記暫存區」連結會帶 ?filter=draft）
  const [onlyDraft, setOnlyDraft] = React.useState(false)
  const [selected, setSelected] = React.useState<number | "new" | null>(null)
  const [loading, setLoading] = React.useState(true)
  const [canWrite, setCanWrite] = React.useState(true)
  const [error, setError] = React.useState("")

  React.useEffect(() => {
    const params = new URLSearchParams(window.location.search)
    if (params.get("filter") === "draft") setOnlyDraft(true)
    const open = Number(params.get("open"))
    if (Number.isInteger(open) && open > 0) setSelected(open)
  }, [])

  const load = React.useCallback(async () => {
    try {
      const rag = getClient()
      const [list, folderList, tagList, write] = await Promise.all([rag.notes.list(), rag.noteFolders.list(), rag.noteTags.list(), canWriteKnowledge()])
      // 正式版與只有 Draft 的新筆記同一個清單，用版號與 Draft 標籤分辨
      setNotes(list)
      setFolders(folderList)
      setTags(tagList)
      setCanWrite(write)
      setError("")
      // 儲存或刪除筆記會清掉暫存版本：通知「我的」徽章等處更新數量
      window.dispatchEvent(new Event("notePendingUpdated"))
    } catch (err) {
      setError(describeError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    void load()
    // 換 Space 後，筆記與權限都不同
    return getClient().on("space-changed", () => {
      setSelected(null)
      void load()
    })
  }, [load])

  const tree = React.useMemo(() => buildTree(folders, notes), [folders, notes])
  const visibleNotes = React.useMemo(() => {
    const inScope = typeof scope === "number" ? subtreeIds(tree.byId, scope) : null
    const needle = query.trim().toLowerCase()
    return notes.filter((n) => {
      if (onlyDraft && !n.hasPending) return false
      if (scope === "none" && n.folderID != null && tree.byId.has(n.folderID)) return false
      if (inScope && (n.folderID == null || !inScope.has(n.folderID))) return false
      if (tagFilter.length > 0 && !tagFilter.every((t) => (n.tags ?? []).some((x) => x.toLowerCase() === t.toLowerCase()))) return false
      return !needle || (n.title ?? "").toLowerCase().includes(needle)
    })
  }, [notes, scope, tagFilter, query, tree, onlyDraft])
  const draftCount = notes.filter((n) => n.hasPending).length
  const scopeLabel = scope === "all" ? "全部筆記" : scope === "none" ? "未分類" : (tree.byId.get(scope)?.name ?? "資料夾")
  const toggleTag = (name: string) =>
    setTagFilter((prev) => (prev.some((t) => t.toLowerCase() === name.toLowerCase()) ? prev.filter((t) => t.toLowerCase() !== name.toLowerCase()) : [...prev, name]))

  return (
    <div className="mx-auto w-full max-w-5xl space-y-4 px-4 pb-24 pt-6 md:p-8 md:pb-8 lg:flex lg:h-dvh lg:max-w-none lg:flex-col lg:gap-4 lg:space-y-0 lg:overflow-hidden lg:p-6">
      {/* 手機：和「我的」「歷史對話」同一種大標題（進到某篇筆記後讓位給筆記本身） */}
      {selected === null && <MobileTitle title="筆記" />}
      <div className="flex flex-wrap items-center justify-between gap-2 max-md:hidden">
        <div>
          <h1 className="flex items-center gap-2 text-2xl font-bold leading-tight tracking-tight">
            <NotebookPen className="h-6 w-6" />
            Workspace 筆記
          </h1>
          <p className="mt-1 text-sm text-muted-foreground">
            筆記只存原文，不會被拿來回答問題。從筆記整理出 Q&amp;A，再明確加入向量索引，才會成為可檢索的知識。
          </p>
        </div>
        {canWrite && (
          <Button onClick={() => setSelected("new")} className="hidden md:inline-flex">
            <Plus className="mr-1 h-4 w-4" />
            新增筆記
          </Button>
        )}
      </div>

      {/* 手機：和 Q&A 一樣，新增改成右下角的圓形 ＋ 按鈕，浮在底部分頁列上方（只在清單畫面顯示，不擋住筆記內容） */}
      {canWrite && selected === null && !loading && (
        <button
          type="button"
          onClick={() => setSelected("new")}
          aria-label="新增筆記"
          data-testid="note-fab"
          className="fab-above-nav fixed right-4 z-20 flex h-14 w-14 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-lg transition-transform active:scale-90 md:hidden"
        >
          <Plus className="h-6 w-6" />
        </button>
      )}

      {error && <ErrorBox message={error} />}

      {loading ? (
        <div className="flex items-center gap-2 text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
        </div>
      ) : (
        <div className="grid gap-4 md:grid-cols-[16rem_minmax(0,1fr)] lg:min-h-0 lg:flex-1 lg:grid-cols-[18rem_minmax(0,1fr)] 2xl:grid-cols-[18rem_minmax(0,1fr)_24rem]">
          <aside className={`${selected !== null ? "hidden md:flex" : "flex"} flex-col gap-3 lg:min-h-0 lg:overflow-hidden`} aria-label="筆記列表">
            <div className="flex items-center justify-between lg:hidden">
              <span className="text-sm text-muted-foreground">目前：{scopeLabel}</span>
              <Button variant="outline" size="sm" className="max-md:rounded-full" onClick={() => setShowFolders((v) => !v)} aria-expanded={showFolders}>
                <Folder className="mr-1 h-4 w-4" />
                資料夾與標籤
              </Button>
            </div>
            <div className={`${showFolders ? "block" : "hidden"} space-y-4 rounded-md border p-2 lg:block lg:max-h-[42%] lg:shrink-0 lg:overflow-y-auto scroll-quiet lg:border-0 lg:p-0 lg:pr-1`} data-testid="folder-scroll">
              <FolderTree folders={folders} notes={notes} scope={scope} canWrite={canWrite} onScope={(next) => { setScope(next); setShowFolders(false) }} onChanged={() => void load()} onError={setError} />
              <TagBar tags={tags} selected={tagFilter} canWrite={canWrite} onToggle={toggleTag} onChanged={() => void load()} onError={setError} />
            </div>
            <SearchField value={query} onChange={setQuery} placeholder="搜尋標題" label="搜尋筆記" />
            <FilterChips
              label="筆記篩選"
              value={onlyDraft}
              onChange={setOnlyDraft}
              options={[
                { value: false, label: "全部", count: notes.length, testId: "filter-all" },
                { value: true, label: "Draft", count: draftCount, testId: "filter-draft" },
              ]}
            />
            <p className="px-1 text-xs text-muted-foreground" data-testid="note-list-scope">
              {scopeLabel}
              {tagFilter.length > 0 && `・標籤：${tagFilter.join("、")}`}・{visibleNotes.length} 篇
            </p>
            {visibleNotes.length === 0 ? (
              <p className="rounded-md border border-dashed p-6 text-center text-sm text-muted-foreground">{notes.length === 0 ? "還沒有筆記。" : onlyDraft && draftCount === 0 ? "沒有等待處理的 Draft。" : "這裡沒有符合的筆記。"}</p>
            ) : (
              <ul className="space-y-1 max-md:space-y-0 max-md:overflow-hidden max-md:rounded-2xl max-md:bg-background max-md:shadow-sm max-md:[&>*+*]:border-t lg:min-h-0 lg:flex-1 lg:overflow-y-auto scroll-quiet lg:pr-1" data-testid="note-list">
                {visibleNotes.map((note) => (
                  <li key={note.id}>
                    <button
                      type="button"
                      onClick={() => setSelected(note.id as number)}
                      aria-current={selected === note.id}
                      className={`w-full rounded-md border px-3 py-2 text-left text-sm transition-colors hover:bg-muted/70 max-md:rounded-none max-md:border-0 max-md:px-4 max-md:py-3 max-md:active:bg-muted ${selected === note.id ? "border-primary/60 bg-primary/15 font-medium" : ""}`}
                    >
                      <span className="flex items-start justify-between gap-2">
                        <span className="min-w-0 truncate">{note.title}</span>
                        <NoteVersionBadge revision={note.revision} hasDraft={note.hasPending} isNew={note.isNew} />
                      </span>
                      {note.folderPath && <span className="block truncate text-xs text-muted-foreground">📁 {note.folderPath}</span>}
                      {(note.tags ?? []).length > 0 && (
                        <span className="mt-1 flex flex-wrap gap-1">
                          {(note.tags ?? []).map((t) => (
                            <span
                              key={t}
                              className={`rounded-full px-1.5 py-0.5 text-[11px] ${tagProps(tags.find((x) => (x.name ?? "").toLowerCase() === t.toLowerCase())?.color, t).className}`}
                              style={tagProps(tags.find((x) => (x.name ?? "").toLowerCase() === t.toLowerCase())?.color, t).style}
                            >
                              {t}
                            </span>
                          ))}
                        </span>
                      )}
                      <span className="text-xs text-muted-foreground">{note.updateAt ? new Date(note.updateAt).toLocaleString("zh-TW") : ""}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </aside>

          <section className={`${selected === null ? "hidden md:block" : ""} lg:contents`}>
            {selected === null ? (
              <p className="rounded-md border border-dashed p-8 text-center text-sm text-muted-foreground">選一篇筆記，或新增一篇。</p>
            ) : (
              <NoteEditor
                key={String(selected)}
                noteId={selected}
                canWrite={canWrite}
                folders={folders}
                tags={tags}
                allNotes={notes}
                defaultFolder={typeof scope === "number" ? scope : null}
                onNavigate={(id) => setSelected(id)}
                onMeta={() => void load()}
                onBack={() => setSelected(null)}
                onChanged={(id) => {
                  void load()
                  if (id === null) setSelected(null)
                  else setSelected(id)
                }}
              />
            )}
          </section>
        </div>
      )}
    </div>
  )
}

function ErrorBox({ message }: { message: string }) {
  return (
    <div role="alert" className="flex items-start gap-2 rounded border border-red-200 dark:border-red-500/40 bg-red-50 dark:bg-red-500/10 p-3 text-sm text-red-600 dark:text-red-300">
      <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
      <span>{message}</span>
    </div>
  )
}

interface NoteEditorProps {
  noteId: number | "new"
  canWrite: boolean
  folders: NoteFolder[]
  tags: NoteTag[]
  allNotes: NoteSummary[]
  /** 新增筆記時預設放進哪個資料夾（左邊正選著的資料夾） */
  defaultFolder: number | null
  onNavigate: (id: number) => void
  /** 資料夾、標籤、關聯有變動，清單要重新載入 */
  onMeta: () => void
  onBack: () => void
  /** id = 儲存後要開啟的筆記；null = 已刪除 */
  onChanged: (id: number | null) => void
}

function NoteEditor({ noteId, canWrite, folders, tags, allNotes, defaultFolder, onNavigate, onMeta, onBack, onChanged }: NoteEditorProps) {
  const isNew = noteId === "new"
  const [note, setNote] = React.useState<Note | null>(null)
  // 屬性與題目放哪裡取決於視窗寬度（hook 必須放在所有提早 return 之前）
  const isLg = useMinWidth(1024)
  const isWide = useMinWidth(1536)
  const mode: "wide" | "lg" | "sm" = isWide ? "wide" : isLg ? "lg" : "sm"
  const [title, setTitle] = React.useState("")
  const [content, setContent] = React.useState("")
  // 編輯 / 並排（左邊改、右邊即時看結果）/ 預覽。記住使用者上次的選擇
  // 一開始是「查看」：只有按筆形圖示才進入編輯（新筆記直接進入編輯）
  const [editing, setEditing] = React.useState(isNew)
  const [view, setViewState] = React.useState<EditorView>("edit")
  const deferredContent = React.useDeferredValue(content)
  const textareaRef = React.useRef<HTMLTextAreaElement>(null)
  // 插入連結後游標要停在連結後面：等內容更新、畫面提交之後立刻設定（不用 requestAnimationFrame，畫面慢時才不會在使用者開始打字後才跳回去）
  const pendingCaret = React.useRef<number | null>(null)
  React.useLayoutEffect(() => {
    if (pendingCaret.current === null) return
    const caret = pendingCaret.current
    pendingCaret.current = null
    textareaRef.current?.focus()
    textareaRef.current?.setSelectionRange(caret, caret)
  }, [content])
  React.useEffect(() => {
    try {
      const saved = window.localStorage.getItem(VIEW_KEY)
      if (saved === "edit" || saved === "split") setViewState(saved)
      else if (window.matchMedia("(min-width: 1024px)").matches) setViewState("split")
    } catch {
      /* 瀏覽器封鎖儲存空間時，使用預設 */
    }
  }, [])
  const setView = (next: EditorView) => {
    setViewState(next)
    try {
      window.localStorage.setItem(VIEW_KEY, next)
    } catch {
      /* 不影響使用 */
    }
  }
  const [loading, setLoading] = React.useState(!isNew)
  const [busy, setBusy] = React.useState(false)
  const [error, setError] = React.useState("")
  const [notice, setNotice] = React.useState("")
  const [conflict, setConflict] = React.useState(false)
  // Draft 區：看正式版／Draft／並排、編輯 Draft；版本歷史（像 git log）
  const [draftTab, setDraftTab] = React.useState<DraftTab>("official")
  const [editingDraft, setEditingDraft] = React.useState(false)
  const [historyOpen, setHistoryOpen] = React.useState(false)
  const busyRef = React.useRef(false)

  const open = React.useCallback(async () => {
    if (noteId === "new") return
    setLoading(true)
    try {
      const loaded = await getClient().notes.get(noteId)
      setNote(loaded)
      setTitle(loaded.title ?? "")
      setContent(loaded.content ?? "")
      setConflict(false)
      setError("")
    } catch (err) {
      setError(describeError(err))
    } finally {
      setLoading(false)
    }
  }, [noteId])

  React.useEffect(() => {
    void open()
  }, [open])

  const dirty = isNew ? title.trim() !== "" || content !== "" : note !== null && (title !== note.title || content !== note.content)

  // 資料夾、標籤或清單有變動（例如刪除資料夾、別篇改了引用）時，重新取得這篇筆記的屬性，
  // 只更新資料夾、標籤、關聯與引用；不動標題、內文與版本，所以不會洗掉你正在編輯的內容
  const metaKey = React.useMemo(
    () => `${folders.map((f) => `${f.id}:${f.parentID}:${f.name}`).join("|")}#${allNotes.map((n) => `${n.id}:${n.folderID}:${n.title}:${(n.tags ?? []).join(",")}`).join("|")}`,
    [folders, allNotes],
  )
  React.useEffect(() => {
    if (noteId === "new") return
    let alive = true
    getClient()
      .notes.get(noteId)
      .then((fresh) => {
        if (!alive) return
        setNote((prev) =>
          prev && prev.id === fresh.id
            ? { ...prev, folderID: fresh.folderID, folderPath: fresh.folderPath, tags: fresh.tags, related: fresh.related, references: fresh.references, backlinks: fresh.backlinks, hasPending: fresh.hasPending }
            : prev,
        )
      })
      .catch(() => undefined)
    return () => {
      alive = false
    }
  }, [metaKey, noteId])

  const run = async (action: () => Promise<void>) => {
    if (busyRef.current) return
    busyRef.current = true
    setBusy(true)
    setError("")
    setNotice("")
    try {
      await action()
    } catch (err) {
      setError(describeError(err))
      if (err instanceof Error && "status" in err && (err as { status?: number }).status === 409) setConflict(true)
    } finally {
      busyRef.current = false
      setBusy(false)
    }
  }

  const save = () =>
    run(async () => {
      const rag = getClient()
      if (noteId === "new") {
        const created = await rag.notes.create({ title, content, folderID: defaultFolder ?? undefined })
        onChanged(created.id as number)
        return
      }
      if (!note?.version) return
      if (note.hasPending && !window.confirm("儲存會同時捨棄目前的 Draft（自動更新留下、還沒套用的版本），確定儲存？")) return
      const updated = await rag.notes.update(noteId, { title, content, version: note.version })
      setNote(updated)
      setEditing(false)
      setConflict(false)
      setNotice(`已儲存為正式版 v${updated.revision}`)
      onChanged(updated.id as number)
    })

  const linkable = allNotes.filter((n) => typeof noteId !== "number" || n.id !== noteId)

  // 在游標位置插入 [[#編號|標題]]（用編號，之後改標題也不會斷）
  const insertNoteLink = (id: number) => {
    const target = allNotes.find((n) => n.id === id)
    if (!target) return
    const text = noteRefText(id, target.title ?? "")
    const el = textareaRef.current
    const start = el?.selectionStart ?? content.length
    const end = el?.selectionEnd ?? start
    pendingCaret.current = start + text.length
    setContent(content.slice(0, start) + text + content.slice(end))
  }

  const cancelEdit = () => {
    if (isNew) return onBack()
    if (dirty && !window.confirm("放棄尚未儲存的修改？")) return
    setTitle(note?.title ?? "")
    setContent(note?.content ?? "")
    setConflict(false)
    setError("")
    setEditing(false)
  }


  const remove = () =>
    run(async () => {
      if (noteId === "new" || !note) return
      if (!window.confirm(`刪除「${note.title}」？已加入向量索引的問答不會被刪除。`)) return
      await getClient().notes.delete(noteId, note.version)
      onChanged(null)
    })

  if (loading) {
    return (
      <div className="flex items-center gap-2 text-muted-foreground">
        <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
      </div>
    )
  }
  if (!isNew && !note) {
    return (
      <div className="space-y-3">
        {error && <ErrorBox message={error} />}
        <Button variant="outline" onClick={onBack}>
          返回列表
        </Button>
      </div>
    )
  }

  const readOnly = !canWrite
  // 屬性與整理出的題目：寬螢幕（>= 1536）放右邊一欄；中等螢幕放在筆記內容後面（跟著內容一起捲）；手機單欄：屬性 → 內容 → 題目
  const showSide = !isNew && note !== null && !note.isNew
  const propsNode = showSide && note ? <NoteProperties note={note} folders={folders} allNotes={allNotes} tags={tags} canWrite={canWrite} editable={editing} onNote={(updated) => setNote(updated)} onNavigate={onNavigate} onMeta={onMeta} /> : null
  const questionsNode = showSide && typeof noteId === "number" ? <NoteQuestions noteId={noteId} canWrite={canWrite} /> : null
  return (
    // 桌面（lg）：容器捲動；寬螢幕（xl）：編輯器與「整理出的題目」各自成一欄、各自捲動。手機：單欄由上而下
    // 手機（與平板）單欄的順序：屬性 → 內容 → 整理出的題目；寬螢幕（xl）：內容一欄、屬性與題目一欄
    <div className="flex flex-col gap-4 lg:h-full lg:min-h-0 2xl:contents">
      <div className="order-2 flex flex-col 2xl:order-none lg:h-full lg:min-h-0">
      <Card className="lg:flex lg:min-h-0 lg:flex-1 lg:flex-col">
        <CardHeader className="pb-2 lg:shrink-0">
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="ghost" size="sm" className="md:hidden" onClick={onBack}>
              <ArrowLeft className="mr-1 h-4 w-4" />
              列表
            </Button>
            {editing ? (
              <Input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} placeholder="標題" aria-label="標題" readOnly={readOnly} className="min-w-0 flex-1 font-semibold" />
            ) : (
              <h2 className="w-full min-w-0 break-words text-xl font-semibold leading-tight md:w-auto md:flex-1" data-testid="note-title">
                {note?.title}
              </h2>
            )}
            {note && <NoteVersionBadge revision={note.revision} hasDraft={note.hasPending} isNew={note.isNew} />}
            {note && !note.isNew && !editing && (
              <Button variant={historyOpen ? "default" : "outline"} size="sm" onClick={() => setHistoryOpen((v) => !v)} aria-pressed={historyOpen} aria-label="版本歷史" title="像 Git 一樣往回看每一個正式版" data-testid="history-toggle">
                <History className="mr-1 h-4 w-4" />
                歷史
              </Button>
            )}
            {!editing && !readOnly && !note?.isNew && (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  // 進入編輯時一定看得到編輯框：上次停在「預覽」的話，改回「編輯」
                  if (view === "preview") setViewState("edit")
                  setEditing(true)
                }}
                aria-label="編輯筆記"
                title="編輯這篇筆記"
              >
                <Pencil className="mr-1 h-4 w-4" />
                編輯
              </Button>
            )}
          </div>
        </CardHeader>
        <CardContent className="space-y-3 lg:flex lg:min-h-0 lg:flex-1 lg:flex-col lg:gap-3 lg:space-y-0">
          {note && (note.folderPath || (note.tags ?? []).length > 0 || (note.related ?? []).length > 0) && (
            <div className="space-y-1.5 text-sm" data-testid="note-glance">
              <div className="flex flex-wrap items-center gap-2">
                {note.folderPath && (
                  <span className="flex items-center gap-1 text-muted-foreground">
                    <Folder className="h-3.5 w-3.5" />
                    {note.folderPath}
                  </span>
                )}
                {(note.tags ?? []).map((t) => (
                  <span
                    key={t}
                    className={`rounded-full px-2 py-0.5 text-xs ${tagProps(tags.find((x) => (x.name ?? "").toLowerCase() === t.toLowerCase())?.color, t).className}`}
                    style={tagProps(tags.find((x) => (x.name ?? "").toLowerCase() === t.toLowerCase())?.color, t).style}
                  >
                    {t}
                  </span>
                ))}
              </div>
              {(note.related ?? []).length > 0 && (
                <div className="flex flex-wrap items-center gap-1.5" data-testid="note-glance-related">
                  <span className="flex items-center gap-1 text-muted-foreground">
                    <Link2 className="h-3.5 w-3.5" />
                    關聯筆記：
                  </span>
                  {(note.related ?? []).map((r) => (
                    <button key={r.id} type="button" onClick={() => onNavigate(r.id as number)} className="rounded-md border bg-background px-2 py-0.5 text-xs hover:bg-muted">
                      {r.title}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}
          {error && <ErrorBox message={error} />}
          {conflict && (
            <div className="flex flex-wrap items-center gap-2 rounded border border-amber-200 dark:border-amber-500/40 bg-amber-50 dark:bg-amber-500/10 p-3 text-sm text-amber-800 dark:text-amber-200">
              這篇筆記在你編輯時被改過了。
              <Button size="sm" variant="outline" onClick={() => void open()}>
                重新讀取最新版（會放棄目前的修改）
              </Button>
            </div>
          )}
          {notice && !error && (
            <div role="status" className="rounded border border-green-200 dark:border-green-500/40 bg-green-50 dark:bg-green-500/10 p-2 text-sm text-green-700 dark:text-green-300">
              {notice}
            </div>
          )}
          {readOnly && <p className="text-sm text-muted-foreground">你在這個空間沒有編輯權限，只能閱讀。</p>}

          {note?.hasPending && !editing && !historyOpen && (
            <DraftBar
              note={note}
              canWrite={canWrite}
              tab={draftTab}
              onTab={setDraftTab}
              editing={editingDraft}
              onEditing={setEditingDraft}
              onError={setError}
              onResolved={(message, removed) => {
                setEditingDraft(false)
                setDraftTab("official")
                setNotice(message)
                if (removed) onChanged(null)
                else {
                  void open()
                  onChanged(note.id as number)
                }
              }}
            />
          )}

          {/* 筆記內容：整頁只有這一塊在卡片裡捲動，標題、版本標籤、Draft 工具列都固定在畫面上 */}
          <div className="lg:min-h-0 lg:flex-1 lg:overflow-y-auto scroll-quiet lg:pr-1" data-testid="note-scroll">
          {historyOpen && note && !editing && (
            <HistoryPanel
              note={note}
              canWrite={canWrite}
              onError={setError}
              onClose={() => setHistoryOpen(false)}
              onRestored={(updated) => {
                setNote(updated)
                setTitle(updated.title ?? "")
                setContent(updated.content ?? "")
                setHistoryOpen(false)
                setNotice(`已還原，現在是正式版 v${updated.revision}（舊的版本都還在歷史裡）`)
                onChanged(updated.id as number)
              }}
            />
          )}

          {!editing && historyOpen ? null : !editing ? (
            note?.pending && editingDraft ? (
              <PendingEditor
                key={note.pending.sequence}
                noteId={note.id as number}
                pending={note.pending}
                canWrite={canWrite}
                onSaved={(updated) => {
                  setNote(updated)
                  setEditingDraft(false)
                  setNotice("已儲存 Draft（正式版不變，套用後才會成為正式版）")
                  onMeta()
                }}
                onDirty={() => undefined}
                onError={setError}
                onCancel={() => setEditingDraft(false)}
                tall
              />
            ) : (
              (() => {
                const draft = note?.pending
                const showOfficial = !note?.isNew && (!draft || draftTab !== "draft")
                const showDraft = Boolean(draft) && (Boolean(note?.isNew) || draftTab !== "official")
                return (
                  <div className={showOfficial && showDraft ? "grid gap-3 lg:grid-cols-2 2xl:grid-cols-1" : ""} data-testid="note-versions">
                    {showOfficial && (
                      <div className="min-h-40 rounded-md border bg-background p-4 text-sm" data-testid="note-reading">
                        {draft && <p className="mb-2 text-xs font-medium text-muted-foreground">正式版 v{note?.revision}</p>}
                        {note?.content?.trim() ? <Markdown content={linkifyNoteRefs(note.content, allNotes)} onNoteLink={onNavigate} /> : <p className="text-muted-foreground">（這篇筆記還沒有內容）</p>}
                      </div>
                    )}
                    {showDraft && draft && (
                      <VersionPane tone="draft" label={<><DraftTag />{note?.isNew ? "Draft（還沒有正式版）" : "Draft（還不是正式版）"}</>} title={draft.title}>
                        <Markdown content={linkifyNoteRefs(draft.content ?? "", allNotes)} onNoteLink={onNavigate} />
                      </VersionPane>
                    )}
                  </div>
                )
              })()
            )
          ) : (
            <>
          <div className="flex gap-2" role="tablist" aria-label="編輯、並排或預覽">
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

          {view !== "preview" && !readOnly && (
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <label htmlFor="insert-note-link" className="flex items-center gap-1 text-muted-foreground">
                <Link2 className="h-4 w-4" />
                插入筆記連結
              </label>
              <select id="insert-note-link" value="" onChange={(e) => insertNoteLink(Number(e.target.value))} className="h-8 min-w-0 max-w-full flex-1 rounded-md border bg-background px-2 sm:max-w-xs" aria-label="插入筆記連結">
                <option value="">{linkable.length === 0 ? "沒有其他筆記" : "選一篇筆記…"}</option>
                {linkable.map((n) => (
                  <option key={n.id} value={n.id}>
                    {n.folderPath ? `${n.title}（${n.folderPath}）` : n.title}
                  </option>
                ))}
              </select>
              <span className="text-xs text-muted-foreground">也可以直接輸入 [[筆記標題]]</span>
            </div>
          )}

          <div className={view === "split" ? "grid gap-3 lg:grid-cols-2" : ""} data-testid="note-body" data-view={view}>
            {view !== "preview" && (
              <Textarea
                ref={textareaRef}
                value={content}
                onChange={(e) => setContent(e.target.value)}
                className={`font-mono text-[13px] ${view === "split" ? "min-h-[28rem]" : "min-h-72"} lg:h-[calc(100dvh-25rem)] lg:min-h-[22rem]`}
                placeholder="用 Markdown 書寫"
                aria-label="Markdown 內文"
                spellCheck={false}
                readOnly={readOnly}
              />
            )}
            {view !== "edit" && (
              <div
                className="min-h-40 overflow-auto scroll-quiet rounded-md border bg-muted/30 p-4 text-sm lg:h-[calc(100dvh-25rem)] lg:min-h-[22rem]"
                data-testid={view === "split" ? "note-split-preview" : "note-preview"}
                aria-label="預覽"
              >
                {deferredContent.trim() ? <Markdown content={linkifyNoteRefs(deferredContent, allNotes)} onNoteLink={onNavigate} /> : <p className="text-muted-foreground">（沒有內容）</p>}
              </div>
            )}
          </div>

            </>
          )}

          {mode === "lg" && propsNode && (
            <div className="mt-4 space-y-4">
              {propsNode}
              {questionsNode}
            </div>
          )}
          </div>

          {!readOnly && editing && (
            <div className="flex flex-wrap gap-2 lg:shrink-0">
              <Button onClick={() => void save()} disabled={busy || !title.trim() || !dirty}>
                {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Save className="mr-1 h-4 w-4" />}
                {isNew ? "建立筆記" : "儲存"}
              </Button>
              {!isNew && (
                <Button variant="ghost" className="text-destructive" onClick={() => void remove()} disabled={busy}>
                  <Trash2 className="mr-1 h-4 w-4" />
                  刪除筆記
                </Button>
              )}
              <Button variant="ghost" onClick={cancelEdit} disabled={busy}>
                取消
              </Button>
            </div>
          )}
        </CardContent>
      </Card>

      </div>
      {propsNode && mode !== "lg" && (
        // 手機：aside 不產生自己的框（contents），兩張卡直接參與單欄排序；寬螢幕：右邊那一欄（內容太多時才在欄內捲動）
        <aside className={mode === "wide" ? "block min-h-0 space-y-4 overflow-y-auto scroll-quiet" : "contents"} aria-label="筆記屬性與整理出的題目">
          <div className="order-1 2xl:order-none">{propsNode}</div>
          <div className="order-3 2xl:order-none">{questionsNode}</div>
        </aside>
      )}
    </div>
  )
}

type QuestionRow = Draft & { id: number }

const QUESTION_STATUS: Record<string, { label: string; className: string }> = {
  Pending: { label: "Draft（待審，尚未加入向量索引）", className: "bg-amber-100 dark:bg-amber-500/20 text-amber-800 dark:text-amber-200" },
  Accepted: { label: "正式（已加入向量索引）", className: "bg-green-100 dark:bg-green-500/20 text-green-800 dark:text-green-200" },
  Rejected: { label: "已拒絕", className: "bg-muted text-muted-foreground" },
}

/**
 * 這篇筆記已整理出的題目（唯讀）：讓你確認「新增了沒有」、新增到哪個階段。
 * 這裡可以從筆記新增 Q&A Draft；審查、編輯與加入向量索引在「Q&A」頁（正式與 Draft 同一個清單）。
 */
function NoteQuestions({ noteId, canWrite }: { noteId: number; canWrite: boolean }) {
  const [rows, setRows] = React.useState<QuestionRow[] | null>(null)
  const [error, setError] = React.useState("")
  const [question, setQuestion] = React.useState("")
  const [answer, setAnswer] = React.useState("")
  const [adding, setAdding] = React.useState(false)

  const load = React.useCallback(async () => {
    try {
      const rag = getClient()
      const [pending, accepted, rejected] = await Promise.all([rag.notes.drafts(noteId, "Pending"), rag.notes.drafts(noteId, "Accepted"), rag.notes.drafts(noteId, "Rejected")])
      const all = [...pending, ...accepted, ...rejected].filter((d): d is QuestionRow => typeof d.id === "number")
      all.sort((a, b) => new Date(b.createAt ?? 0).getTime() - new Date(a.createAt ?? 0).getTime())
      setRows(all)
      setError("")
    } catch (err) {
      setError(describeError(err))
    }
  }, [noteId])

  React.useEffect(() => {
    void load()
    // 從 Q&A 暫存區回到這一頁（瀏覽器返回或切換分頁）時，重新確認最新狀態
    const onVisible = () => document.visibilityState === "visible" && void load()
    document.addEventListener("visibilitychange", onVisible)
    window.addEventListener("pageshow", onVisible)
    return () => {
      document.removeEventListener("visibilitychange", onVisible)
      window.removeEventListener("pageshow", onVisible)
    }
  }, [load])

  const addDraft = async () => {
    if (adding) return
    setAdding(true)
    try {
      await getClient().notes.createDraft(noteId, { question, answer })
      setQuestion("")
      setAnswer("")
      window.dispatchEvent(new Event("inboxUpdated"))
      await load()
    } catch (err) {
      setError(describeError(err, "新增 Draft 失敗"))
    } finally {
      setAdding(false)
    }
  }

  const count = (status: string) => rows?.filter((r) => r.status === status).length ?? 0

  return (
    <Card data-testid="note-questions">
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-semibold">這篇筆記整理出的題目</h2>
          <Button variant="outline" size="sm" asChild>
            <a href="/admin-settings?filter=draft">
              <Inbox className="mr-1 h-4 w-4" />
              到 Q&amp;A 頁審查 Draft
            </a>
          </Button>
        </div>
        {rows && rows.length > 0 && (
          <p className="text-sm text-muted-foreground" data-testid="note-question-summary">
            共 {rows.length} 題：Draft {count("Pending")}、正式 {count("Accepted")}
            {count("Rejected") > 0 && `、已拒絕 ${count("Rejected")}`}
          </p>
        )}
      </CardHeader>
      <CardContent className="space-y-2">
        {error && <ErrorBox message={error} />}
        {rows === null && !error && (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
          </div>
        )}
        {rows?.length === 0 && <p className="text-sm text-muted-foreground">還沒有從這篇筆記整理出任何題目。</p>}
        {canWrite && (
          <div className="space-y-2 rounded-md border border-dashed p-3" data-testid="note-add-draft">
            <p className="flex items-center gap-1.5 text-sm font-medium">
              <DraftTag />
              從這篇筆記新增一組 Q&amp;A Draft
            </p>
            <Input value={question} onChange={(e) => setQuestion(e.target.value)} maxLength={500} placeholder="問題（一般人會怎麼問）" aria-label="新 Draft 的問題" />
            <Textarea value={answer} onChange={(e) => setAnswer(e.target.value)} className="min-h-24" maxLength={20000} placeholder="答案（Markdown，需能獨立閱讀）" aria-label="新 Draft 的答案" />
            <Button size="sm" variant="outline" onClick={() => void addDraft()} disabled={adding || !question.trim() || !answer.trim()}>
              {adding ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Plus className="mr-1 h-4 w-4" />}
              新增 Draft
            </Button>
            <p className="text-xs text-muted-foreground">Draft 還沒有進知識庫，到 Q&amp;A 頁接受後才會建立向量。</p>
          </div>
        )}
        <ul className="space-y-2" data-testid="note-question-list">
          {rows?.map((row) => {
            const meta = QUESTION_STATUS[row.status ?? ""] ?? { label: row.status ?? "", className: "bg-muted text-muted-foreground" }
            return (
              <li key={row.id} className="flex flex-wrap items-start justify-between gap-2 rounded-md border p-3 text-sm" data-status={row.status}>
                <span className="min-w-0 flex-1 break-words font-medium">{row.question}</span>
                <span className={`shrink-0 rounded-md px-2 py-0.5 text-xs ${meta.className}`}>{meta.label}</span>
              </li>
            )
          })}
        </ul>
      </CardContent>
    </Card>
  )
}
