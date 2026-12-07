"use client"

import * as React from "react"
import { usePathname, useRouter } from "next/navigation"
import { Code2, FileText, Inbox, NotebookPen, Plus } from "lucide-react"
import { SidebarGroup, SidebarGroupContent, SidebarMenu, SidebarMenuButton, SidebarMenuItem } from "@/components/ui/sidebar"
import { notesUrl } from "@/lib/note-sources"
import { canWriteKnowledge, getClient } from "@/lib/rag"
import { usePendingCounts } from "@/lib/use-pending-counts"

/**
 * 側邊欄的功能入口：一般頁面與 Q&A 管理頁共用同一份，所以順序永遠一樣
 * （新對話 → Q&A → Workspace 筆記 → 開發者），切換功能時不會跳來跳去；目前所在的功能會亮起來。
 * Q&A 與筆記旁的數字是等待處理的 Draft 數量。
 */
export function SidebarNav() {
  const pathname = usePathname()
  const router = useRouter()
  const { inbox: draftQa, notes: draftNotes } = usePendingCounts()
  // Q&A（正式知識庫的管理）只給目前空間有編輯權限的人；換空間時重新判斷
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

  const newChat = () => {
    if (pathname === "/") window.dispatchEvent(new CustomEvent("startNewChat"))
    else router.push("/")
  }

  return (
    <SidebarGroup>
      <SidebarGroupContent>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton onClick={newChat} isActive={pathname === "/"} tooltip="新對話">
              <Plus className="h-4 w-4" />
              <span>新對話</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
          {canManage && (
            <SidebarMenuItem>
              <SidebarMenuButton asChild isActive={pathname.startsWith("/admin-settings")} tooltip="Q&A（正式與 Draft）">
                <a href="/admin-settings">
                  <Inbox className="h-4 w-4" />
                  <span>Q&amp;A</span>
                  {draftQa > 0 && (
                    <span className="ml-auto rounded-full bg-amber-500 px-1.5 text-xs text-white" aria-label={`${draftQa} 筆 Draft 待審`} title="有 Draft 等你審查">
                      {draftQa}
                    </span>
                  )}
                </a>
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
          <SidebarMenuItem>
            <SidebarMenuButton asChild isActive={pathname.startsWith("/notes")} tooltip="Workspace 筆記">
              <a href="/notes">
                <FileText className="h-4 w-4" />
                <span>Workspace 筆記</span>
                {draftNotes > 0 && (
                  <span className="ml-auto rounded-full bg-amber-500 px-1.5 text-xs text-white" aria-label={`${draftNotes} 篇有 Draft`} title="有 Draft 等你處理">
                    {draftNotes}
                  </span>
                )}
              </a>
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton asChild isActive={pathname.startsWith("/developer")} tooltip="開發者">
              <a href="/developer">
                <Code2 className="h-4 w-4" />
                <span>開發者</span>
              </a>
            </SidebarMenuButton>
          </SidebarMenuItem>
          {notesUrl && (
            <SidebarMenuItem>
              <SidebarMenuButton asChild tooltip="我的筆記">
                <a href={notesUrl} target="_blank" rel="noopener noreferrer">
                  <NotebookPen className="h-4 w-4" />
                  <span>我的筆記</span>
                </a>
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
        </SidebarMenu>
      </SidebarGroupContent>
    </SidebarGroup>
  )
}
