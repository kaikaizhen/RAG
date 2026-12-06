/**
 * 給使用者自己的 AI（例如 Claude Code）用的 Skill 範本。Skill 放在使用者自己的機器上，平台只負責存放與檢索：
 * AI 想把通用知識存起來時，只能放進暫存區，由使用者在前端審查後才會成為正式知識。
 * 範本不含任何權杖；權杖請放環境變數，不要寫進檔案。
 */
const PUBLIC_BASE_URL = "https://rag.name404.com"

/** 範本裡的網址一律是對外的 rag.name404.com；在本機或內網（localhost、127.x、192.168.x…）開啟時也不要把那個位址寫進範本 */
export function skillBaseUrl(origin: string): string {
  if (!origin) return PUBLIC_BASE_URL
  try {
    const { hostname } = new URL(origin)
    const local = hostname === "localhost" || hostname.endsWith(".local") || /^(127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(hostname) || hostname === "::1"
    return local ? PUBLIC_BASE_URL : origin.replace(/\/$/, "")
  } catch {
    return PUBLIC_BASE_URL
  }
}

export function skillTemplate(baseUrl: string): string {
  return `---
name: rag-notes
description: 搜尋我的 RAG 知識庫；整理出通用知識或常見問題時，放進暫存區讓我審查（不會直接寫入知識庫）
---

# RAG 知識庫

API：${baseUrl}/api/v1
驗證：\`Authorization: Bearer $RAG_TOKEN\`（RAG_TOKEN 是環境變數，不要把權杖寫進任何檔案、對話或程式碼）
指定空間（選用）：加上標頭 \`X-Space-Id: <編號>\`，不加則用權杖預設的空間

## 搜尋知識庫

需要權限 knowledge.search。只檢索、不生成答案；回傳 evidence（可當依據）與 similar（僅供參考）。

\`\`\`bash
curl -s -X POST "${baseUrl}/api/v1/Knowledge/search" \\
  -H "Authorization: Bearer $RAG_TOKEN" -H "Content-Type: application/json" \\
  -d '{"query":"<問題>"}'
\`\`\`

- 預設只找目前的空間；要涵蓋我所有可讀的空間，body 加上 \`"scope":"all"\`（每筆結果會標明所屬空間 spaceKey）。可以搜尋哪些空間由伺服器依我的權限決定，不能自己指定空間編號。
- status 為 Grounded 才能當依據回答；Insufficient 時不要編造，直接告訴我知識庫裡沒有。
- evidence 裡 status 為 Stale / Inferred 的內容可信度較低，回答時要註明。

## 暫存區：筆記與問題（兩種用法）

權杖**只能放進暫存區**：我會在網站審查，接受後才會成為知識；筆記的暫存版本我儲存或套用後才會成為正式版。權杖永遠碰不到正式知識庫，也刪不了筆記本身。
需要權限：筆記 note.read + note.write，問題 inbox.write。

規則（兩種用法都一樣）：
1. 只整理「通用、可重複使用」的知識或常見問題；不要放密碼、金鑰、個資、公司機密。
2. 問題要寫成別人會怎麼問，答案要自己讀得懂（不要依賴對話上下文）。
3. 放進去之前先搜尋，已經有的就不要重複。
4. 用固定的識別（sourceKey / sourceRef）：同一份再送就是**更新**，不會重複新增；筆記只會有一份暫存版本。

### A. 背景模式（建議）：Hook 自動同步，不打擾我

Claude Code 的 Hook 在每次回合結束（Stop）時，偵測到權杖（環境變數 RAG_TOKEN）就自己把待送出資料夾的檔案送出，**不需要告訴我、也不需要我確認**；沒有權杖就什麼都不做。權杖只給 Hook 讀，模型不讀、不印。
模型只負責把檔案放進待送出資料夾（例如 rag-outbox/）：

- notes/<名稱>.md：檔頭 sourceKey（必填）、title、tags、folder，後面是 Markdown 內文 → 新增或更新筆記
- qa/<名稱>.json：{"question","answer","sourceRef","noteSourceKey"}（noteSourceKey 指向整理自哪篇筆記）→ 新增或更新暫存問題
- delete/<名稱>.json：[{"qa":"<sourceRef>"},{"note":"<sourceKey>"}] → 撤回自己放的暫存問題／暫存筆記版本

Hook 對應的 API（都帶 \`Authorization: Bearer $RAG_TOKEN\`，可加 \`X-Space-Id\`）：

| 動作 | API |
|---|---|
| 新增／更新筆記 | PUT ${baseUrl}/api/v1/Note/by-source，body：{"sourceKey","title","content","tags":[],"folderPath"} |
| 新增／更新暫存問題 | PUT ${baseUrl}/api/v1/Inbox/by-source，body：{"sourceRef","question","answer","noteSourceKey"} |
| 撤回暫存問題 | DELETE ${baseUrl}/api/v1/Inbox/by-source?ref=<sourceRef> |
| 撤回筆記暫存版本 | DELETE ${baseUrl}/api/v1/Note/by-source/pending?key=<sourceKey> |

Hook 的行為：靜默（不輸出任何東西）、只記 sent.log / errors.log（不含內容與權杖）、疑似含金鑰或密碼的檔案不送、已被我審查過的項目不再動、任何錯誤都不影響對話。範例實作在 enterprise-codebase-analysis Skill 的 hooks/rag-sync.py。

### B. 手動模式（沒有 Hook 時）

\`\`\`bash
curl -s -X PUT "${baseUrl}/api/v1/Inbox/by-source" \\
  -H "Authorization: Bearer $RAG_TOKEN" -H "Content-Type: application/json" \\
  -d '{"sourceRef":"<固定識別，例如來源網址>","question":"<問題，500 字內>","answer":"<答案，Markdown，2 萬字內>"}'
\`\`\`

手動送出前先給我看內容，我同意再送；送出後告訴我：已放進暫存區，請到「暫存區」頁面審查。
`
}
