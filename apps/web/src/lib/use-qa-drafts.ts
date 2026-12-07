"use client"

import * as React from "react"
import type { KnowledgeStatus, QaType, QaTypeItem } from "@rag/client-sdk"
import type { DraftRow } from "@/components/qa-draft-card"
import { canWriteKnowledge, describeError, getClient } from "@/lib/rag"

/**
 * 待審的 Q&A 草稿（Draft）：和正式的 Q&A 放在同一個頁面。接受之後才會寫入知識庫並建立向量。
 * 換空間時自動重新載入；處理完會通知側邊欄與底部分頁的數字更新。
 */
export function useQaDrafts(enabled = true) {
  const [drafts, setDrafts] = React.useState<DraftRow[]>([])
  const [types, setTypes] = React.useState<QaType[]>([])
  const [items, setItems] = React.useState<QaTypeItem[]>([])
  const [canWrite, setCanWrite] = React.useState(true)
  const [loading, setLoading] = React.useState(true)
  const [error, setError] = React.useState("")
  const [notice, setNotice] = React.useState("")
  const [busyId, setBusyId] = React.useState<number | null>(null)
  // 同步的處理中鎖：連點兩次時，第二次發生在 busyId 更新之前。伺服器也會擋（409）
  const busyRef = React.useRef(false)

  const load = React.useCallback(async () => {
    try {
      const rag = getClient()
      const [list, t, i, write] = await Promise.all([rag.inbox.list(), rag.qaTypes.list(), rag.qaTypeItems.list(), canWriteKnowledge()])
      setDrafts(list.filter((d): d is DraftRow => typeof d.id === "number"))
      setTypes(t)
      setItems(i.filter((item) => item.isActive))
      setCanWrite(write)
      setError("")
    } catch (err) {
      setError(describeError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    if (!enabled) return
    void load()
    const off = getClient().on("space-changed", () => void load())
    return off
  }, [enabled, load])

  const changed = () => window.dispatchEvent(new Event("inboxUpdated"))

  const run = async (draft: DraftRow, action: () => Promise<void>, fallback: string) => {
    if (busyRef.current) return false
    busyRef.current = true
    setBusyId(draft.id)
    setError("")
    try {
      await action()
      return true
    } catch (err) {
      setError(describeError(err, fallback))
      return false
    } finally {
      busyRef.current = false
      setBusyId(null)
    }
  }

  const drop = (id: number) => setDrafts((prev) => prev.filter((d) => d.id !== id))

  return {
    drafts,
    types,
    items,
    canWrite,
    loading,
    error,
    notice,
    busyId,
    reload: load,
    clearMessages: () => {
      setError("")
      setNotice("")
    },
    accept: (draft: DraftRow, qaItemTypeID: number, status: KnowledgeStatus) =>
      run(draft, async () => {
        await getClient().inbox.accept(draft.id, { qaItemTypeID, status })
        setNotice("已寫入知識庫（現在是正式 Q&A）")
        drop(draft.id)
        changed()
      }, "接受失敗"),
    reject: (draft: DraftRow) =>
      run(draft, async () => {
        await getClient().inbox.reject(draft.id)
        setNotice("已拒絕，不會進知識庫")
        drop(draft.id)
        changed()
      }, "拒絕失敗"),
    remove: async (draft: DraftRow) => {
      if (!window.confirm("刪除這筆 Draft？刪除後無法復原（已加入知識庫的內容不受影響）。")) return false
      return run(draft, async () => {
        await getClient().inbox.delete(draft.id, draft.version)
        setNotice("已刪除 Draft")
        drop(draft.id)
        changed()
      }, "刪除失敗")
    },
    save: (draft: DraftRow, question: string, answer: string, qaItemTypeID?: number) =>
      run(draft, async () => {
        const updated = await getClient().inbox.update(draft.id, { question, answer, qaItemTypeID, version: draft.version })
        setDrafts((prev) => prev.map((d) => (d.id === draft.id ? { ...d, ...updated, id: draft.id } : d)))
      }, "儲存失敗"),
  }
}
