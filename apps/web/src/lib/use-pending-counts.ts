"use client"

import * as React from "react"
import { getClient } from "@/lib/rag"

/**
 * 待處理的數量：Q&A 暫存區的待審題數、筆記暫存區裡有自動更新版本的筆記數。
 * 手機版底部導覽的「我的」徽章與「我的」頁的暫存區區塊共用；換空間、處理完（inboxUpdated / notePendingUpdated）時自動更新
 */
export function usePendingCounts() {
  const [counts, setCounts] = React.useState({ inbox: 0, notes: 0 })

  React.useEffect(() => {
    const rag = getClient()
    let alive = true
    const load = () =>
      Promise.all([
        rag.inbox.list().then((list) => list.length).catch(() => 0),
        rag.notes.list().then((list) => list.filter((n) => n.hasPending).length).catch(() => 0),
      ]).then(([inbox, notes]) => alive && setCounts({ inbox, notes }))
    void load()
    window.addEventListener("inboxUpdated", load)
    window.addEventListener("notePendingUpdated", load)
    const offSpace = rag.on("space-changed", () => void load())
    return () => {
      alive = false
      window.removeEventListener("inboxUpdated", load)
      window.removeEventListener("notePendingUpdated", load)
      offSpace()
    }
  }, [])

  return { ...counts, total: counts.inbox + counts.notes }
}
