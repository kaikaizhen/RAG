"use client"

import * as React from "react"
import type { ApiToken, CreatedApiToken, Space } from "@rag/client-sdk"
import { AlertCircle, Check, Copy, KeyRound, Loader2, Plus, Trash2 } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { API_BASE_URL, describeError, getClient } from "@/lib/rag"
import { skillBaseUrl, skillTemplate } from "./skill-template"
import { WebhooksSection } from "./webhooks"

const SCOPES = [
  { value: "knowledge.search", label: "搜尋知識庫", hint: "只讀：用問題去檢索，取得比對到的正式內容與依據，不會改動任何東西" },
  { value: "question.read", label: "讀取 Q&A（正式）", hint: "只讀：列出知識庫裡的正式問答；不能新增、修改或刪除" },
  { value: "inbox.read", label: "讀取 Q&A Draft", hint: "只讀：看到自動更新放進來、仍待審的題目與目前的 version；不能新增、更新或撤回" },
  { value: "inbox.write", label: "寫入 Q&A Draft", hint: "把問答放進暫存區（Draft）、更新或撤回自己放進去的待審題目（已包含讀取 Q&A Draft）；你審查接受後才會成為正式知識" },
  { value: "space.read", label: "查詢空間", hint: "列出可使用的空間" },
  { value: "note.read", label: "讀取筆記（正式）", hint: "讀取正式版的筆記清單與內容、版本歷史，以及資料夾與標籤；看不到 Draft" },
  { value: "note.draft.read", label: "讀取筆記 Draft", hint: "另外讀取尚未套用的 Draft（包含只有 Draft 的新筆記）；要搭配「讀取筆記（正式）」，會自動一起勾選" },
  { value: "note.write", label: "寫入筆記 Draft", hint: "新筆記先成為 Draft（還不是正式版）、更新或撤回 Draft，並整理資料夾與標籤（已包含讀取筆記 Draft）；不會直接改正式版，也不能刪除筆記或還原版本" },
] as const

/** 這個權限已經被另一個涵蓋：寫入 Q&A Draft 一定要能讀（更新前要先讀到最新的 version），所以不用另外勾「讀取 Q&A Draft」 */
const IMPLIED_BY: Record<string, string> = { "inbox.read": "inbox.write", "note.draft.read": "note.write" }

/** 這個權限要搭配另一個才有用：勾它就一起勾上、取消另一個也一併取消 */
const REQUIRES: Record<string, string> = { "note.draft.read": "note.read" }

const toggleScope = (current: string[], value: string): string[] => {
  const on = current.includes(value)
  if (!on) return REQUIRES[value] && !current.includes(REQUIRES[value]!) ? [...current, REQUIRES[value]!, value] : [...current, value]
  return current.filter((x) => x !== value && REQUIRES[x] !== value)
}

/** 常用組合：一鍵選好，再視需要微調 */
const PRESETS = [
  { label: "Skill／Hook 背景同步（建議）", hint: "搜尋、讀寫筆記 Draft、讀寫 Q&A Draft：自動更新筆記與問答需要這幾項", scopes: ["knowledge.search", "note.read", "note.write", "inbox.write"] },
  { label: "全部只讀", hint: "搜尋、讀正式 Q&A 與 Draft、讀正式筆記與 Draft：只能看，不能寫入任何東西", scopes: ["knowledge.search", "question.read", "inbox.read", "note.read", "note.draft.read"] },
  { label: "只搜尋知識庫", hint: "最小權限", scopes: ["knowledge.search"] },
] as const

const sameScopes = (a: readonly string[], b: readonly string[]) => a.length === b.length && b.every((x) => a.includes(x))

const EXPIRIES = [
  { value: "30", label: "30 天" },
  { value: "90", label: "90 天" },
  { value: "365", label: "1 年" },
  { value: "", label: "不過期" },
]

function CopyButton({ text, label = "複製" }: { text: string; label?: string }) {
  const [copied, setCopied] = React.useState(false)
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(true)
      setTimeout(() => setCopied(false), 1500)
    } catch {
      /* 剪貼簿被封鎖時不做任何事 */
    }
  }
  return (
    <Button type="button" variant="outline" size="sm" onClick={copy}>
      {copied ? <Check className="mr-1 h-4 w-4" /> : <Copy className="mr-1 h-4 w-4" />}
      {copied ? "已複製" : label}
    </Button>
  )
}

const formatDate = (value?: string | null) => (value ? new Date(value).toLocaleDateString("zh-TW") : "—")

export default function DeveloperPage() {
  const [tokens, setTokens] = React.useState<ApiToken[]>([])
  const [spaces, setSpaces] = React.useState<Space[]>([])
  const [loading, setLoading] = React.useState(true)
  const [error, setError] = React.useState("")
  const [creating, setCreating] = React.useState(false)
  const creatingRef = React.useRef(false) // 同步鎖：連點「建立權杖」不會建出兩把
  const [created, setCreated] = React.useState<CreatedApiToken | null>(null)
  const [revoking, setRevoking] = React.useState<ApiToken | null>(null)

  const [name, setName] = React.useState("")
  const [scopes, setScopes] = React.useState<string[]>([...PRESETS[0].scopes])
  const [limitSpaces, setLimitSpaces] = React.useState(false)
  const [spaceIds, setSpaceIds] = React.useState<number[]>([])
  const [expiry, setExpiry] = React.useState("90")

  const baseUrl = skillBaseUrl(API_BASE_URL || (typeof window === "undefined" ? "" : window.location.origin))

  const load = React.useCallback(async () => {
    try {
      const rag = getClient()
      const [list, mine] = await Promise.all([rag.apiTokens.list(), rag.spaces.list()])
      setTokens(list)
      setSpaces(mine)
    } catch (err) {
      setError(describeError(err))
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    void load()
  }, [load])

  const toggle = <T,>(list: T[], value: T): T[] => (list.includes(value) ? list.filter((v) => v !== value) : [...list, value])

  const create = async (e: React.FormEvent) => {
    e.preventDefault()
    if (creatingRef.current) return
    creatingRef.current = true
    setError("")
    setCreating(true)
    try {
      const result = await getClient().apiTokens.create({
        name: name.trim(),
        // 寫入 Q&A Draft 已涵蓋讀取，不重複送
        scopes: scopes.filter((scope) => !(IMPLIED_BY[scope] && scopes.includes(IMPLIED_BY[scope]!))),
        spaceIDs: limitSpaces && spaceIds.length > 0 ? spaceIds : undefined,
        expiresInDays: expiry ? Number(expiry) : undefined,
      })
      setCreated(result)
      setName("")
      await load()
    } catch (err) {
      setError(describeError(err, "建立權杖失敗"))
    } finally {
      creatingRef.current = false
      setCreating(false)
    }
  }

  const revoke = async () => {
    const token = revoking
    setRevoking(null)
    if (!token || token.id === undefined) return
    try {
      await getClient().apiTokens.revoke(token.id)
      if (created?.id === token.id) setCreated(null)
      await load()
    } catch (err) {
      setError(describeError(err, "撤銷失敗"))
    }
  }

  const spaceName = (id: number) => spaces.find((s) => s.spaceID === id)?.name ?? `空間 ${id}`
  const selectableSpaces = spaces.filter((s): s is Space & { spaceID: number } => typeof s.spaceID === "number")
  const canCreate = name.trim().length > 0 && scopes.length > 0 && (!limitSpaces || spaceIds.length > 0)

  return (
    <div className="mx-auto max-w-3xl space-y-6 px-4 pb-8 pt-4 md:p-8">
      <div>
        <h1 className="hidden text-2xl font-bold md:block">開發者</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          用應用程式權杖，讓你自己的 AI 或服務搜尋知識庫，並把整理好的內容放進暫存區。權杖不能直接寫入知識庫，一定由你審查接受。
        </p>
      </div>

      {error && (
        <div role="alert" className="flex items-start gap-2 rounded border border-red-200 dark:border-red-500/40 bg-red-50 dark:bg-red-500/10 p-3 text-sm text-red-600 dark:text-red-300">
          <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
          <span>{error}</span>
        </div>
      )}

      {created && (
        <Card className="border-primary">
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <KeyRound className="h-5 w-5" />
              請立刻複製你的權杖
            </CardTitle>
            <CardDescription>這是唯一一次會顯示完整權杖，離開或重新整理後就看不到了。請放進環境變數（例如 RAG_TOKEN），不要貼到對話或程式碼裡。</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            <code className="block break-all rounded-md bg-muted p-3 text-sm">{created.token ?? ""}</code>
            <div className="flex gap-2">
              <CopyButton text={created.token ?? ""} label="複製權杖" />
              <Button type="button" variant="ghost" size="sm" onClick={() => setCreated(null)}>
                我已保存
              </Button>
            </div>
          </CardContent>
        </Card>
      )}

      <Card>
        <CardHeader>
          <CardTitle>建立權杖</CardTitle>
        </CardHeader>
        <CardContent>
          <form onSubmit={create} className="space-y-5">
            <div className="space-y-2">
              <Label htmlFor="token-name">名稱</Label>
              <Input id="token-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={50} placeholder="例如：我的筆記網站" disabled={creating} />
            </div>

            <fieldset className="space-y-2">
              <legend className="text-sm font-medium">權限</legend>
              <div className="flex flex-wrap gap-2" role="group" aria-label="常用組合">
                {PRESETS.map((preset) => (
                  <Button key={preset.label} type="button" size="sm" variant={sameScopes(scopes, preset.scopes) ? "default" : "outline"} onClick={() => setScopes([...preset.scopes])} title={preset.hint} disabled={creating}>
                    {preset.label}
                  </Button>
                ))}
              </div>
              <p className="text-xs text-muted-foreground">任何權限都不能直接寫入正式知識庫、刪除筆記或還原版本：套用 Draft、接受問答、還原都只有你登入後才能做。</p>
              {SCOPES.map((scope) => (
                <label key={scope.value} className="flex cursor-pointer items-start gap-3 rounded-md border p-3">
                  <Checkbox
                    checked={scopes.includes(scope.value) || (IMPLIED_BY[scope.value] !== undefined && scopes.includes(IMPLIED_BY[scope.value]!))}
                    disabled={IMPLIED_BY[scope.value] !== undefined && scopes.includes(IMPLIED_BY[scope.value]!)}
                    onCheckedChange={() => setScopes(toggleScope(scopes, scope.value))}
                    className="mt-0.5"
                  />
                  <span>
                    <span className="block text-sm font-medium">{scope.label}</span>
                    <span className="block text-xs text-muted-foreground">{scope.hint}</span>
                  </span>
                </label>
              ))}
            </fieldset>

            <fieldset className="space-y-2">
              <legend className="text-sm font-medium">可使用的空間</legend>
              {/* 和上面的「權限」同一種選項卡片：一眼看出選了哪個、各代表什麼 */}
              {(
                [
                  [false, "我所有的空間", "包含之後新建立的空間；實際能做什麼仍依你在各空間的角色"],
                  [true, "只限指定的空間", "只能存取勾選的空間，其他空間一律拒絕"],
                ] as const
              ).map(([limited, title, hint]) => (
                <label key={title} className={`flex cursor-pointer items-start gap-3 rounded-md border p-3 transition-colors ${limitSpaces === limited ? "border-primary/60 bg-primary/5" : ""}`}>
                  <input type="radio" name="token-space-mode" checked={limitSpaces === limited} onChange={() => setLimitSpaces(limited)} className="mt-1" disabled={creating} />
                  <span>
                    <span className="block text-sm font-medium">{title}</span>
                    <span className="block text-xs text-muted-foreground">{hint}</span>
                  </span>
                </label>
              ))}
              {limitSpaces && (
                <div className="space-y-2 rounded-md border p-3" data-testid="token-space-list">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                    <span>
                      已選 {spaceIds.length} / {selectableSpaces.length} 個空間{spaceIds.length === 0 && <span className="ml-1 text-destructive">（至少選一個）</span>}
                    </span>
                    <span className="flex gap-1">
                      <Button type="button" size="sm" variant="ghost" className="h-7 px-2" onClick={() => setSpaceIds(selectableSpaces.map((x) => x.spaceID))} disabled={creating || spaceIds.length === selectableSpaces.length}>
                        全選
                      </Button>
                      <Button type="button" size="sm" variant="ghost" className="h-7 px-2" onClick={() => setSpaceIds([])} disabled={creating || spaceIds.length === 0}>
                        清除
                      </Button>
                    </span>
                  </div>
                  <div className="grid gap-2 sm:grid-cols-2">
                    {selectableSpaces.map((space) => (
                      <label key={space.spaceID} className={`flex cursor-pointer items-center gap-3 rounded-md border p-2.5 text-sm transition-colors ${spaceIds.includes(space.spaceID) ? "border-primary/60 bg-primary/5" : "hover:bg-muted/60"}`}>
                        <Checkbox checked={spaceIds.includes(space.spaceID)} onCheckedChange={() => setSpaceIds(toggle(spaceIds, space.spaceID))} disabled={creating} />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-medium">{space.name}</span>
                          {space.role && <span className="block text-xs text-muted-foreground">{space.role}</span>}
                        </span>
                      </label>
                    ))}
                  </div>
                  {selectableSpaces.length === 0 && <p className="text-sm text-muted-foreground">沒有可選的空間。</p>}
                </div>
              )}
            </fieldset>

            <div className="space-y-2">
              <Label htmlFor="token-expiry">有效期限</Label>
              <select
                id="token-expiry"
                value={expiry}
                onChange={(e) => setExpiry(e.target.value)}
                className="h-10 w-full rounded-md border bg-background px-3 text-sm md:w-48"
              >
                {EXPIRIES.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>

            <Button type="submit" disabled={!canCreate || creating}>
              {creating ? <Loader2 className="mr-2 h-4 w-4 animate-spin" /> : <Plus className="mr-2 h-4 w-4" />}
              建立權杖
            </Button>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>我的權杖</CardTitle>
        </CardHeader>
        <CardContent>
          {loading ? (
            <div className="flex items-center gap-2 text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" /> 載入中...
            </div>
          ) : tokens.length === 0 ? (
            <p className="text-sm text-muted-foreground">還沒有任何權杖。</p>
          ) : (
            <ul className="divide-y">
              {tokens.map((token) => (
                <li key={token.id} className="flex items-start justify-between gap-3 py-3">
                  <div className="min-w-0 space-y-1.5" data-testid="token-row">
                    <p className="flex flex-wrap items-center gap-2 font-medium">
                      {token.name}
                      <code className="rounded bg-muted px-1.5 py-0.5 text-xs font-normal text-muted-foreground">{token.tokenPrefix}…</code>
                    </p>
                    <div className="flex flex-wrap items-center gap-1.5 text-xs">
                      <span className="text-muted-foreground">權限</span>
                      {(token.scopes ?? []).map((s) => (
                        <span key={s} className="rounded-md bg-primary/10 px-1.5 py-0.5 font-medium text-primary">
                          {SCOPES.find((x) => x.value === s)?.label ?? s}
                        </span>
                      ))}
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5 text-xs">
                      <span className="text-muted-foreground">空間</span>
                      {!token.spaceIDs?.length ? (
                        <span className="rounded-md bg-muted px-1.5 py-0.5 font-medium">全部</span>
                      ) : (
                        token.spaceIDs.map((id) => (
                          <span key={id} className="rounded-md bg-muted px-1.5 py-0.5 font-medium">
                            {spaceName(id)}
                          </span>
                        ))
                      )}
                    </div>
                    <p className="text-xs text-muted-foreground">
                      建立 {formatDate(token.createAt)} · 到期 {token.expiresAt ? formatDate(token.expiresAt) : "不過期"} · 最近使用 {formatDate(token.lastUsedAt)}
                    </p>
                  </div>
                  <Button variant="ghost" size="icon" className="text-destructive" onClick={() => setRevoking(token)} aria-label={`撤銷 ${token.name}`}>
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>

      <WebhooksSection />

      <Card>
        <CardHeader>
          <CardTitle>給你的 AI 用的 Skill</CardTitle>
          <CardDescription>
            把這份存成你機器上的 Skill（例如 Claude Code 的 SKILL.md）。平台只負責存放與檢索，整理與判斷交給你自己的 AI；它放進暫存區的內容，你審查接受後才會成為知識。
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3">
          <CopyButton text={skillTemplate(baseUrl)} label="複製 Skill 範本" />
          <pre className="max-h-72 overflow-auto rounded-md bg-muted p-3 text-xs">{skillTemplate(baseUrl)}</pre>
        </CardContent>
      </Card>

      <AlertDialog open={revoking !== null} onOpenChange={(open) => !open && setRevoking(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>撤銷這把權杖？</AlertDialogTitle>
            <AlertDialogDescription>「{revoking?.name}」會立刻失效，使用它的 AI 或服務都會被拒絕，無法復原。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction onClick={revoke}>撤銷</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
