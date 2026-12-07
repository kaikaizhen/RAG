"use client"

import * as React from "react"
import type { Draft, KnowledgeStatus, QaType, QaTypeItem } from "@rag/client-sdk"
import { Check, Loader2, Pencil, Trash2, X } from "lucide-react"
import { AssistantMessage } from "@/components/assistant-message"
import { DraftTag } from "@/components/version-badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { KNOWLEDGE_STATUSES } from "@/lib/knowledge-status"

export type DraftRow = Draft & { id: number }

const itemLabel = (item: QaTypeItem) => item.nameZh || item.nameEn || item.nameOther || `細項 ${item.id}`

interface DraftCardProps {
  draft: DraftRow
  types: QaType[]
  items: QaTypeItem[]
  canWrite: boolean
  busy: boolean
  onAccept: (draft: DraftRow, qaItemTypeID: number, status: KnowledgeStatus) => void
  onReject: (draft: DraftRow) => void
  onDelete: (draft: DraftRow) => void
  onSave: (draft: DraftRow, question: string, answer: string, qaItemTypeID?: number) => Promise<boolean>
}

export function DraftCard({ draft, types, items, canWrite, busy, onAccept, onReject, onDelete, onSave }: DraftCardProps) {
  const [editing, setEditing] = React.useState(false)
  const [question, setQuestion] = React.useState(draft.question ?? "")
  const [answer, setAnswer] = React.useState(draft.answer ?? "")
  const [itemId, setItemId] = React.useState<string>(draft.qaItemTypeID ? String(draft.qaItemTypeID) : "")
  const [status, setStatus] = React.useState<KnowledgeStatus>("Inferred")

  const saveEdit = async () => {
    if (await onSave(draft, question, answer, itemId ? Number(itemId) : undefined)) setEditing(false)
  }

  return (
    <Card>
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <DraftTag />
          <span className="rounded-md bg-primary/10 px-2 py-1 font-medium text-primary">來源：{draft.source}</span>
          {draft.sourceRef && <span className="break-all">{draft.sourceRef}</span>}
          <span>{draft.createAt ? new Date(draft.createAt).toLocaleString("zh-TW") : ""}</span>
        </div>
      </CardHeader>
      <CardContent className="space-y-4">
        {editing ? (
          <div className="space-y-3">
            <Input value={question} onChange={(e) => setQuestion(e.target.value)} maxLength={500} aria-label="問題" />
            <Textarea value={answer} onChange={(e) => setAnswer(e.target.value)} className="min-h-40" maxLength={20000} aria-label="答案" />
          </div>
        ) : (
          <div className="space-y-2">
            <p className="font-semibold">{draft.question}</p>
            <div className="rounded-md bg-muted/50 p-3 text-sm">
              <AssistantMessage content={draft.answer ?? ""} />
            </div>
          </div>
        )}

        <div className="grid gap-3 sm:grid-cols-2">
          <label className="space-y-1 text-sm">
            <span className="font-medium">寫入哪個種類</span>
            <select value={itemId} onChange={(e) => setItemId(e.target.value)} className="h-10 w-full rounded-md border bg-background px-3 text-sm">
              <option value="">請選擇</option>
              {types.map((type) => (
                <optgroup key={type.id} label={type.nameZh || type.nameEn || `類型 ${type.id}`}>
                  {items.filter((item) => item.qaTypeID === type.id).map((item) => (
                    <option key={item.id} value={item.id}>
                      {itemLabel(item)}
                    </option>
                  ))}
                </optgroup>
              ))}
            </select>
            {items.length === 0 && (
              <span className="block text-xs text-amber-700 dark:text-amber-300" data-testid="no-qa-types">
                這個 Workspace 還沒有問題種類（種類是各個 Workspace 自己的）。請先到{" "}
                <a href="/admin-settings" className="underline">
                  知識庫管理
                </a>{" "}
                建立種類與細項，才能接受草稿。
              </span>
            )}
          </label>
          <label className="space-y-1 text-sm">
            <span className="font-medium">知識狀態</span>
            <select value={status} onChange={(e) => setStatus(e.target.value as KnowledgeStatus)} className="h-10 w-full rounded-md border bg-background px-3 text-sm">
              {KNOWLEDGE_STATUSES.filter((s) => s.value !== "Superseded").map((s) => (
                <option key={s.value} value={s.value}>
                  {s.label}（{s.hint}）
                </option>
              ))}
            </select>
          </label>
        </div>

        <div className="flex flex-wrap gap-2">
          {editing ? (
            <>
              <Button size="sm" onClick={saveEdit} disabled={busy || !question.trim() || !answer.trim()}>
                儲存修改
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setEditing(false)} disabled={busy}>
                取消
              </Button>
            </>
          ) : (
            <>
              <Button size="sm" onClick={() => onAccept(draft, Number(itemId), status)} disabled={busy || !canWrite || !itemId}>
                {busy ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Check className="mr-1 h-4 w-4" />}
                接受並寫入知識庫
              </Button>
              <Button size="sm" variant="outline" onClick={() => setEditing(true)} disabled={busy || !canWrite}>
                <Pencil className="mr-1 h-4 w-4" />
                編輯
              </Button>
              <Button size="sm" variant="ghost" className="text-destructive" onClick={() => onReject(draft)} disabled={busy}>
                <X className="mr-1 h-4 w-4" />
                拒絕
              </Button>
              <Button size="sm" variant="ghost" className="text-destructive" onClick={() => onDelete(draft)} disabled={busy || !canWrite}>
                <Trash2 className="mr-1 h-4 w-4" />
                刪除
              </Button>
            </>
          )}
        </div>
      </CardContent>
    </Card>
  )
}
