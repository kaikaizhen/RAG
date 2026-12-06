"use client"

import * as React from "react"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { BookOpen, FileText, History, MessageSquare, User } from "lucide-react"
import { cn } from "@/lib/utils"
import { usePendingCounts } from "@/lib/use-pending-counts"
import { canWriteKnowledge, getClient } from "@/lib/rag"

interface NavItem {
  href: string
  label: string
  icon: React.ComponentType<{ className?: string; strokeWidth?: number }>
  /** 這些路徑底下的頁面也算在這個分頁 */
  match: (pathname: string) => boolean
  /** 需要目前空間的編輯權限才顯示（正式知識庫的管理只給能編輯的人） */
  requiresWrite?: boolean
}

const ITEMS: NavItem[] = [
  { href: "/", label: "問答", icon: MessageSquare, match: (p) => p === "/" },
  { href: "/history", label: "歷史", icon: History, match: (p) => p.startsWith("/history") },
  // 筆記：筆記本身
  { href: "/notes", label: "筆記", icon: FileText, match: (p) => (p === "/notes" || p.startsWith("/notes/")) && !p.startsWith("/notes/pending") },
  // Q&A：正式的問答（知識庫管理：新增、編輯、管理已經在知識庫裡的問答）。暫存的 Q&A 在「我的」的暫存區
  { href: "/admin-settings", label: "Q&A", icon: BookOpen, match: (p) => p === "/admin-settings" || p.startsWith("/admin-settings/"), requiresWrite: true },
  {
    href: "/me",
    label: "我的",
    icon: User,
    // 筆記暫存區放在「我的」的「暫存區」區塊裡
    match: (p) => ["/me", "/profile", "/developer", "/inbox", "/notes/pending"].some((base) => p === base || p.startsWith(base + "/")),
  },
]

/**
 * 手機版（含 PWA）底部分頁列：只在窄螢幕顯示，取代桌面版的側邊欄。
 * 點擊區至少 64px 高；底部避開 iOS 的 Home Indicator；輸入文字時（鍵盤開啟）暫時隱藏，把空間讓給輸入。
 */
export function BottomNav() {
  const pathname = usePathname()
  // 暫存的 Q&A 與暫存的筆記（待處理）合計，顯示在「我的」——暫存區集中在那一頁
  const { total: pendingTotal } = usePendingCounts()
  const badgeFor = (href: string) => (href === "/me" ? pendingTotal : 0)

  // 正式問答的管理只給有編輯權限的人；換空間時權限會變
  const [canManage, setCanManage] = React.useState(false)
  React.useEffect(() => {
    let alive = true
    const load = () => canWriteKnowledge().then((ok) => alive && setCanManage(ok)).catch(() => alive && setCanManage(false))
    void load()
    const off = getClient().on("space-changed", () => void load())
    return () => {
      alive = false
      off()
    }
  }, [])
  const items = ITEMS.filter((item) => !item.requiresWrite || canManage)

  // 鍵盤：輸入框取得焦點 = 鍵盤開啟。用 html 的屬性讓 CSS 一併調整版面（見 globals.css 的 .mobile-main）
  React.useEffect(() => {
    const root = document.documentElement
    const isTextField = (el: EventTarget | null) =>
      el instanceof HTMLElement && (el.tagName === "TEXTAREA" || (el.tagName === "INPUT" && !["checkbox", "radio", "button", "submit"].includes((el as HTMLInputElement).type)))
    const onIn = (e: FocusEvent) => {
      if (isTextField(e.target)) root.dataset.kb = "open"
    }
    const onOut = () => {
      // 在兩個輸入框之間移動焦點時 focusout 後馬上會 focusin，延後一下避免閃動
      setTimeout(() => {
        if (!isTextField(document.activeElement)) delete root.dataset.kb
      }, 50)
    }
    document.addEventListener("focusin", onIn)
    document.addEventListener("focusout", onOut)
    return () => {
      document.removeEventListener("focusin", onIn)
      document.removeEventListener("focusout", onOut)
      delete root.dataset.kb
    }
  }, [])

  return (
    <nav
      aria-label="主要導航"
      className="mobile-nav fixed inset-x-0 bottom-0 z-30 grid border-t bg-background pb-[env(safe-area-inset-bottom)] md:hidden"
      style={{ gridTemplateColumns: `repeat(${items.length}, minmax(0, 1fr))` }}
    >
      {items.map((item) => {
        const active = item.match(pathname)
        const Icon = item.icon
        return (
          <Link
            key={item.href}
            href={item.href}
            aria-current={active ? "page" : undefined}
            className={cn(
              "flex min-h-16 flex-col items-center justify-center gap-1 py-2 text-muted-foreground transition-colors",
              active && "text-foreground",
            )}
          >
            <span
              className={cn(
                "relative flex h-8 w-14 items-center justify-center rounded-full transition-[background-color,transform] duration-200 active:scale-90",
                active && "bg-muted",
              )}
            >
              <Icon className="h-6 w-6" strokeWidth={active ? 2.4 : 2} />
              {badgeFor(item.href) > 0 && (
                <span
                  className="absolute right-1.5 top-0 min-w-4 rounded-full bg-primary px-1 text-center text-[10px] font-semibold leading-4 text-primary-foreground"
                  aria-label={`${badgeFor(item.href)} 項待處理`}
                  data-testid="me-badge"
                >
                  {badgeFor(item.href) > 99 ? "99+" : badgeFor(item.href)}
                </span>
              )}
            </span>
            <span className={cn("text-xs", active ? "font-semibold" : "font-medium")}>{item.label}</span>
          </Link>
        )
      })}
    </nav>
  )
}
