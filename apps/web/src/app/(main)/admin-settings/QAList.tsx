"use client"

import * as React from "react"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Trash2, Loader2, Pencil } from "lucide-react"
import type { KnowledgeStatus } from "@rag/client-sdk"
import { statusMeta } from "@/lib/knowledge-status"
import { DraftCard } from "@/components/qa-draft-card"
import { OfficialTag } from "@/components/version-badge"
import { FilterChips } from "@/components/filter-chips"
import type { useQaDrafts } from "@/lib/use-qa-drafts"

export type QaFilter = "all" | "official" | "draft"

/** 正式 Q&A 與 Draft（待審）合併在同一個清單：用標籤分辨，也可以只看其中一種 */
export function QaFilterChips({ filter, onFilter, official, drafts }: { filter: QaFilter; onFilter: (next: QaFilter) => void; official: number; drafts: number }) {
  return (
    <FilterChips
      label="Q&A 篩選"
      value={filter}
      onChange={onFilter}
      options={[
        { value: "all", label: "全部", count: official + drafts },
        { value: "official", label: "正式", count: official },
        { value: "draft", label: "Draft", count: drafts },
      ]}
    />
  )
}

export interface QAPair {
  id: string
  question: string
  answer: string
  type: string
  createdAt: string
  qaItemTypeID?: number
  status?: KnowledgeStatus
}

interface QAListProps {
  qaPairs: QAPair[]
  loadingQAs: boolean
  onDelete: (id: string) => void
  onEdit: (qa: QAPair) => void
  getTypeName?: (typeId: string) => string
  /** 待審的 Draft：和正式 Q&A 同一個清單 */
  draftState: ReturnType<typeof useQaDrafts>
  filter: QaFilter
  onFilter: (next: QaFilter) => void
}

export function QAList({ qaPairs, loadingQAs, onDelete, onEdit, getTypeName, draftState, filter, onFilter }: QAListProps) {
  // 如果沒有提供 getTypeName，使用預設實作
  const defaultGetTypeName = (typeId: string): string => {
    return `類型 ${typeId}`
  }

  const displayTypeName = getTypeName || defaultGetTypeName

  return (
    <Card className="flex flex-col lg:h-full lg:max-h-[calc(100dvh-9rem)]">
      <CardHeader className="flex-shrink-0">
      <CardTitle>Q&A（正式 {qaPairs.length}・Draft {draftState.drafts.length}）</CardTitle>
      <CardDescription>
        目前空間的所有問答。Draft 是你的 AI 或服務送來、還沒進知識庫的內容，接受之後才會成為正式 Q&A
      </CardDescription>
      <QaFilterChips filter={filter} onFilter={onFilter} official={qaPairs.length} drafts={draftState.drafts.length} />
      </CardHeader>
      <CardContent className="p-0 lg:flex-1 lg:overflow-hidden">
      <ScrollArea className="w-full lg:h-full lg:max-h-[calc(100dvh-20rem)]">
        <div className="px-4 pb-4 md:px-6">
        {draftState.error && <p role="alert" className="mb-3 rounded border border-red-200 bg-red-50 p-2 text-sm text-red-600 dark:border-red-500/40 dark:bg-red-500/10 dark:text-red-300">{draftState.error}</p>}
        {draftState.notice && !draftState.error && <p role="status" className="mb-3 rounded border border-green-200 bg-green-50 p-2 text-sm text-green-700 dark:border-green-500/40 dark:bg-green-500/10 dark:text-green-300">{draftState.notice}</p>}
        {loadingQAs ? (
          <div className="flex h-[200px] items-center justify-center">
          <Loader2 className="h-6 w-6 animate-spin" />
          <span className="ml-2">載入中...</span>
          </div>
        ) : (filter === "draft" ? draftState.drafts.length === 0 : filter === "official" ? qaPairs.length === 0 : qaPairs.length + draftState.drafts.length === 0) ? (
          <div className="flex h-[200px] items-center justify-center text-muted-foreground">
          {filter === "draft" ? "沒有等待處理的 Draft" : "目前沒有任何 Q&A"}
          </div>
        ) : (
          <div className="space-y-4">
          {filter !== "official" && draftState.drafts.map((draft) => (
            <DraftCard
              key={`draft-${draft.id}`}
              draft={draft}
              types={draftState.types}
              items={draftState.items}
              canWrite={draftState.canWrite}
              busy={draftState.busyId === draft.id}
              onAccept={draftState.accept}
              onReject={draftState.reject}
              onDelete={draftState.remove}
              onSave={async (d, q, a, t) => draftState.save(d, q, a, t)}
            />
          ))}
          {filter !== "draft" && qaPairs.map((qa) => (
            <Card key={qa.id} className="border-2">
            <CardHeader className="pb-3">
              <div className="flex items-start justify-between">
              <div className="flex-1">
                <div className="flex items-center gap-2 flex-wrap">
                <OfficialTag />
                <span className="rounded-md bg-primary/10 px-2 py-1 text-xs font-medium text-primary">
                  {displayTypeName(qa.type)}
                </span>
                {statusMeta(qa.status) && (
                  <span className={`rounded-md px-2 py-1 text-xs font-medium ${statusMeta(qa.status)!.className}`}>
                    {statusMeta(qa.status)!.label}
                  </span>
                )}
                <span className="text-xs text-muted-foreground">
                  {new Date(qa.createdAt).toLocaleDateString("zh-TW")}
                </span>
                </div>
              </div>
              <div className="flex gap-1">
                <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8 flex-shrink-0 text-blue-600 dark:text-blue-300 hover:bg-blue-50 hover:text-blue-700"
                onClick={() => onEdit(qa)}
                title="編輯"
                >
                <Pencil className="h-4 w-4" />
                </Button>
                <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8 flex-shrink-0 text-destructive hover:bg-destructive/10 hover:text-destructive"
                onClick={() => onDelete(qa.id)}
                title="刪除"
                >
                <Trash2 className="h-4 w-4" />
                </Button>
              </div>
              </div>
            </CardHeader>
            <CardContent className="space-y-3">
              <div>
              <div className="mb-1 text-sm font-semibold text-foreground/70">
                問題：
              </div>
              <p className="text-sm leading-relaxed whitespace-pre-wrap break-words">
                {qa.question}
              </p>
              </div>
              <div>
              <div className="mb-1 text-sm font-semibold text-foreground/70">
                答案：
              </div>
              <p className="text-sm leading-relaxed text-muted-foreground whitespace-pre-wrap break-words">
                {qa.answer}
              </p>
              </div>
            </CardContent>
            </Card>
          ))}
          </div>
        )}
        </div>
      </ScrollArea>
      </CardContent>
    </Card>
  )
}
