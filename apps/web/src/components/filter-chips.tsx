"use client"

import * as React from "react"

/** 篩選標籤（全部／正式／Draft…）：筆記頁與 Q&A 頁共用，外觀一致 */
export function FilterChips<T extends string | boolean>({ options, value, onChange, label }: { options: { value: T; label: string; count: number; testId?: string }[]; value: T; onChange: (next: T) => void; label: string }) {
  return (
    <div className="flex flex-wrap gap-1.5" role="tablist" aria-label={label}>
      {options.map((option) => (
        <button
          key={String(option.value)}
          type="button"
          role="tab"
          aria-selected={value === option.value}
          onClick={() => onChange(option.value)}
          data-testid={option.testId}
          className={`rounded-full border px-3 py-1 text-xs font-medium transition-colors ${value === option.value ? "border-primary bg-primary text-primary-foreground" : "bg-background hover:bg-muted"}`}
        >
          {option.label} {option.count}
        </button>
      ))}
    </div>
  )
}
