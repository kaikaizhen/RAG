"use client"

import * as React from "react"
import { useRouter } from "next/navigation"

/** Q&A 暫存區已併入 Q&A 頁（正式與 Draft 同一個清單）：舊連結自動帶到「只看 Draft」；帶 noteId 的回到那篇筆記 */
export default function InboxRedirect() {
  const router = useRouter()
  React.useEffect(() => {
    const noteId = new URLSearchParams(window.location.search).get("noteId")
    router.replace(noteId ? `/notes?open=${encodeURIComponent(noteId)}` : "/admin-settings?filter=draft")
  }, [router])
  return <p className="p-6 text-sm text-muted-foreground">Q&amp;A 暫存區已併入 Q&amp;A 頁，正在前往…</p>
}
