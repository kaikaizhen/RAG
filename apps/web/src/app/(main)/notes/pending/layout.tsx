import type { Metadata } from "next"

export const metadata: Metadata = { title: "筆記暫存區" }

export default function Layout({ children }: { children: React.ReactNode }) {
  return children
}
