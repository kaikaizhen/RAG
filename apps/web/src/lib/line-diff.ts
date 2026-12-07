export interface DiffLine {
  type: "same" | "add" | "del"
  text: string
}

const MAX_CELLS = 4_000_000

/**
 * 逐行比較（像 git diff 的行為）：最長共同子序列，回傳依序的「相同／新增／刪除」。
 * 行數太多（兩邊相乘超過上限）時不做細部比較，改成整段刪除再整段新增，避免卡住畫面。
 */
export function diffLines(before: string, after: string): DiffLine[] {
  const a = before.replace(/\r\n/g, "\n").split("\n")
  const b = after.replace(/\r\n/g, "\n").split("\n")
  // 去掉相同的開頭與結尾，只比中間不同的部分
  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  let endA = a.length
  let endB = b.length
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--
    endB--
  }
  const head = a.slice(0, start).map((text): DiffLine => ({ type: "same", text }))
  const tail = a.slice(endA).map((text): DiffLine => ({ type: "same", text }))
  const midA = a.slice(start, endA)
  const midB = b.slice(start, endB)

  if (midA.length * midB.length > MAX_CELLS) {
    return [...head, ...midA.map((text): DiffLine => ({ type: "del", text })), ...midB.map((text): DiffLine => ({ type: "add", text })), ...tail]
  }

  const n = midA.length
  const m = midB.length
  const table: Uint32Array[] = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1))
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      table[i]![j] = midA[i] === midB[j] ? table[i + 1]![j + 1]! + 1 : Math.max(table[i + 1]![j]!, table[i]![j + 1]!)
    }
  }
  const mid: DiffLine[] = []
  let i = 0
  let j = 0
  while (i < n && j < m) {
    if (midA[i] === midB[j]) {
      mid.push({ type: "same", text: midA[i]! })
      i++
      j++
    } else if (table[i + 1]![j]! >= table[i]![j + 1]!) {
      mid.push({ type: "del", text: midA[i++]! })
    } else {
      mid.push({ type: "add", text: midB[j++]! })
    }
  }
  while (i < n) mid.push({ type: "del", text: midA[i++]! })
  while (j < m) mid.push({ type: "add", text: midB[j++]! })
  return [...head, ...mid, ...tail]
}

export function diffStat(lines: DiffLine[]) {
  return { added: lines.filter((l) => l.type === "add").length, removed: lines.filter((l) => l.type === "del").length }
}
