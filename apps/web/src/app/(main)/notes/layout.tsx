import type { Metadata } from "next"

export const metadata: Metadata = { title: "Workspace 筆記" }

export default function Layout({ children }: { children: React.ReactNode }) {
  return children
}
