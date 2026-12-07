"use client"

import * as React from "react"
import { useRouter } from "next/navigation"

/** 筆記暫存區已併入筆記頁：舊連結自動帶到「只看有 Draft 的筆記」 */
export default function NotePendingRedirect() {
  const router = useRouter()
  React.useEffect(() => {
    router.replace("/notes?filter=draft")
  }, [router])
  return <p className="p-6 text-sm text-muted-foreground">筆記暫存區已併入筆記頁，正在前往…</p>
}
