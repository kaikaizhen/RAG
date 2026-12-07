"use client"

import * as React from "react"
import { Search, X } from "lucide-react"
import { cn } from "@/lib/utils"

/**
 * 搜尋框：筆記頁與 Q&A 頁共用，外觀一致。
 * 手機是橢圓（高 48px、好點）；桌面回到一般輸入框的小圓角。
 */
export function SearchField({ value, onChange, placeholder, label, className }: { value: string; onChange: (value: string) => void; placeholder: string; label: string; className?: string }) {
  return (
    <div className={cn("relative", className)}>
      <Search className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground md:left-2.5" />
      <input
        type="search"
        inputMode="search"
        enterKeyHint="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label={label}
        className="h-12 w-full rounded-full border bg-background pl-10 pr-10 text-base outline-none focus-visible:ring-2 focus-visible:ring-ring md:h-9 md:rounded-md md:pl-8 md:text-sm"
      />
      {value && (
        <button type="button" onClick={() => onChange("")} aria-label="清除搜尋" className="absolute right-1.5 top-1/2 flex h-9 w-9 -translate-y-1/2 items-center justify-center rounded-full text-muted-foreground active:bg-muted md:h-7 md:w-7">
          <X className="h-4 w-4" />
        </button>
      )}
    </div>
  )
}
