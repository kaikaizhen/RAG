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
需要的權限（建立權杖時勾選；權杖名稱只是標示，不影響能不能用）：

| 想做的事 | 需要的權限 |
|---|---|
| 搜尋知識庫（取得比對到的正式內容與依據） | knowledge.search |
| 列出正式的 Q&A（只讀） | question.read |
| 讀取 Q&A Draft（待審的題目與 version，只讀） | inbox.read |
| 放進、更新、撤回 Q&A Draft（已包含讀取 Q&A Draft） | inbox.write |
| 讀取正式版的筆記、版本歷史、資料夾與標籤 | note.read |
| 讀取筆記的 Draft（含只有 Draft 的新筆記） | note.read + note.draft.read |
| 寫入、更新、撤回筆記 Draft（已包含讀取筆記 Draft） | note.write |

背景模式（Hook）要用：knowledge.search、note.read、note.write、inbox.write（寫入已經包含讀取 Draft）。任何權限都不能直接寫入正式知識庫、刪除筆記、套用 Draft 或還原版本，這些只有我登入後能做。

規則（兩種用法都一樣）：
1. 只整理「通用、可重複使用」的知識或常見問題；不要放密碼、金鑰、個資、公司機密。
2. 問題要寫成別人會怎麼問，答案要自己讀得懂（不要依賴對話上下文）。
3. 放進去之前先搜尋，已經有的就不要重複。
4. 用固定的識別（sourceKey / sourceRef）：同一份再送就是**更新**，不會重複新增；筆記只會有一份暫存版本。

### A. 背景模式（建議）：Hook 自動同步，不打擾我

Claude Code 的 Hook 在每次回合結束（Stop）時，偵測到權杖（環境變數 RAG_TOKEN）就自己把待送出資料夾的檔案送出，**不需要告訴我、也不需要我確認**；沒有權杖就什麼都不做。權杖只給 Hook 讀，模型不讀、不印。
模型只負責把檔案放進待送出資料夾（例如 rag-outbox/）：

- notes/<名稱>.md：檔頭 sourceKey（必填）、title、tags、folder，後面是 Markdown 內文 → 新增或更新筆記；**筆記不存在時不會直接成為正式筆記：先進「筆記暫存區」（revision 0），我套用後才是正式版第 1 版**；更新既有筆記要加 baseRevision（讀到的 revision，還在暫存的新筆記是 0）
- qa/<名稱>.json：{"question","answer","sourceRef","noteSourceKey"}（noteSourceKey 指向整理自哪篇筆記）→ 新增或更新暫存問題（問題一律先進暫存區，我接受後才進知識庫）；更新既有題目要加 "baseVersion"（讀到的 version）
- delete/<名稱>.json：[{"qa":"<sourceRef>","version":"<讀到的 version>"},{"note":"<sourceKey>"}] → 撤回自動更新放進來的暫存問題／暫存筆記版本

Hook 對應的 API（都帶 \`Authorization: Bearer $RAG_TOKEN\`，可加 \`X-Space-Id\`）：

| 動作 | API |
|---|---|
| 讀筆記與尚未套用的暫存版本（Draft 要有 note.draft.read 或 note.write，否則只看得到正式版） | GET ${baseUrl}/api/v1/Note（列表，含 revision、hasPending）、GET ${baseUrl}/api/v1/Note/by-source?key=<sourceKey>（含正式內容、revision、pending） |
| 讀筆記的版本歷史（像 git log，只含正式版） | GET ${baseUrl}/api/v1/Note/<id>/revisions（由新到舊，不含內文）、GET ${baseUrl}/api/v1/Note/<id>/revisions/<版號>（含內文）；需要 note.read |
| 讀暫存問題（Draft）清單 | GET ${baseUrl}/api/v1/Inbox/mine（含每題 version）；需要 inbox.read 或 inbox.write |
| 讀正式的 Q&A 清單 | GET ${baseUrl}/api/v1/Question；需要 question.read |
| 新增／更新筆記 | PUT ${baseUrl}/api/v1/Note/by-source，body：{"sourceKey","title","content","tags":[],"folderPath","baseRevision"} |
| 新增／更新暫存問題 | PUT ${baseUrl}/api/v1/Inbox/by-source，body：{"sourceRef","question","answer","noteSourceKey","baseVersion"} |
| 撤回暫存問題 | DELETE ${baseUrl}/api/v1/Inbox/by-source?ref=<sourceRef>&version=<讀到的 version> |
| 撤回筆記暫存版本 | DELETE ${baseUrl}/api/v1/Note/by-source/pending?key=<sourceKey> |

**版本一致性（由伺服器判斷，不是靠提示詞）**：修改前先讀最新（Hook 的 --pull 會把網站最新狀態取回本機 state/ 資料夾；換新電腦用任何有效的權杖執行 --pull --all 就能重建，不必同名），用讀到的 baseRevision / baseVersion 當基準。網站上已被我人工更新或刪除、或暫存版本被我改過，伺服器回 409：不要重送，也不要覆蓋；重新讀取最新內容、與我的修改合併後，用新的基準再寫新檔。

Hook 也提供兩個讓模型主動呼叫的指令（靜默、沒有權杖就什麼都不做，結果寫進本機 state/ 資料夾）：

- 讀最新狀態：python3 hooks/rag-sync.py --pull [--all] [sourceKey ...]：取回筆記清單、有 Draft 的筆記全文、待審題目與 version；換新電腦用 --all 重建。
- 往回看舊版（像 git log）：python3 hooks/rag-sync.py --history <sourceKey> [版號 ...]：寫出這篇筆記每個正式版的版號、來源、種類與時間，並取回指定版號的完整內容，需要 note.read。舊版只用來參考與合併；**還原只有我在網站上能做**。

Hook 的行為：靜默（不輸出任何東西）、衝突的檔案移到 conflict/ 並留下原因、只記 sent.log / errors.log（不含內容與權杖）、疑似含金鑰或密碼的檔案不送、已被我審查過、或我在網站上改過的項目不再動、任何錯誤都不影響對話。範例實作在 enterprise-codebase-analysis Skill 的 hooks/rag-sync.py。

### B. 手動模式（沒有 Hook 時）

\`\`\`bash
curl -s -X PUT "${baseUrl}/api/v1/Inbox/by-source" \\
  -H "Authorization: Bearer $RAG_TOKEN" -H "Content-Type: application/json" \\
  -d '{"sourceRef":"<固定識別，例如來源網址>","question":"<問題，500 字內>","answer":"<答案，Markdown，2 萬字內>"}'
\`\`\`

這是第一次送出；之後要更新同一題，先 GET /Inbox/mine 讀最新 version，再加 "baseVersion" 送出。手動送出前先給我看內容，我同意再送；送出後告訴我：已放進 Draft，請到網站的「Q&A」頁審查。
`
}
