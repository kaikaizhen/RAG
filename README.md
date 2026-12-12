# RAG（Rust 版）

本分支提供 Rust 後端。

- 共用函式庫：[library-rs](https://github.com/kaikaizhen/library-rs)，以 git 相依（`develop` 分支），不需要另外 clone 就能建置
- 舊版 OpenAPI／Postman 契約：`docs/legacy-dotnet/`，移植時以它為驗收依據
- 啟動：`cargo run`（預設 `0.0.0.0:8006`，`GET /health`）
- 其餘（RAG_Server、apps/notes）未動

## 移植進度

| 範圍 | 狀態 |
| --- | --- |
| 骨架：設定、日誌、例外處理、CORS、`/health` | ✅ |
| 驗證：`POST /api/v1/Auth/Login`、`Refresh`；目前使用者（`CurrentUser`） | ✅ 既有使用者的密碼與登入狀態不用重設 |
| 自行註冊：`POST /api/v1/Auth/Register`、`VerifyEmail`（驗證信、點連結才建立帳號與個人 Space、同信箱冷卻、流量上限） | ✅ 舊系統已寄出、尚未點擊的驗證連結仍然有效 |
| 空間：`GET /api/v1/Space`、`POST`（每人最多擁有 10 個，每分鐘 5 次）、`PUT /{id}`、`GET /current`；用 `X-Space-Id` 選擇空間，依成員資格決定權限 | ✅ |
| 問題種類與細項：`/api/v1/QaType`（含跨空間的 `GET /readable`）、`/api/v1/QaTypeItem`；缺的語言名稱由其他語言補上，仍有問題使用就不能刪（409） | ✅ |
| 問題：`/api/v1/Question`；依使用者與空間隔離，寫入同步向量服務 | ✅ |
| 知識檢索：`POST /api/v1/Knowledge/search`；依成員資格選擇空間、回查內容並區分證據與類似答案 | ✅（支援應用程式權杖空間範圍） |
| 聊天：`/api/v1/Chat`、`/ChatStream`；依使用者及空間保存對話與串流答案 | ✅ |
| 筆記：`/api/v1/Note`、`/NoteFolder`、`/NoteTag`；版本歷史、暫存、引用、關聯及筆記建立草稿 | ✅ 支援應用程式權杖與草稿審查 |
| Webhook：訂閱、簽章、投遞紀錄、重試與自動停用；筆記草稿事件 | ✅ 包含收件匣審查事件 |
| 應用程式權杖：建立、列出、撤銷、範圍與空間限制；知識搜尋、問題與筆記授權 | ✅ 含收件匣端點 |
| 收件匣：草稿去重、來源更新、版本保護、審查及知識索引 | ✅ |
| Skills：受控載入、繼承與依空間解析、預算限制 | ✅ |
| 工具能力：空間允許清單、參數驗證、逾時與稽核 | ✅ |
| 使用者：本人查詢、更新、刪除，刪除前同步各空間向量 | ✅ |
| API 合約：已保存規格中的路由、主要回應欄位及成功／錯誤狀態碼 | ✅ 持續由測試檢查 |
| API 文件：`/openapi/v1.0.json` 與 `/swagger/` | ✅ 提供保存的規格供參考；部分回應及狀態碼已由測試核對，完整行為仍待逐項驗證 |
| API 路由：固定路徑大小寫相容 | ✅ 規格列出的 API 路徑以 ASCII 字母不分大小寫比對，路徑參數及查詢字串保留原值 |

## 同時開發 LibraryRs

預設從 GitHub 拉 library-rs，版本由 `Cargo.lock` 固定；LibraryRs 有更新並推上 `develop` 後，在這裡執行 `cargo update -p lib-app` 取得新版。

要同時修改兩邊、不想每次先推上去時，把 library-rs clone 到本專案隔壁（`../LibraryRs`），建立**不進版控**的設定檔（例如 `.cargo/local.toml`），並在建置時明確指定：

```toml
[patch."https://github.com/kaikaizhen/library-rs.git"]
lib-app = { path = "../LibraryRs/crates/lib-app" }
# …其餘用到的 lib-* 一併列出（每個 crate 一行，同樣指向 ../LibraryRs/crates/<名稱>）
```

```bash
cargo --config .cargo/local.toml test
```

> 不要讓 patch 常駐在 `.cargo/config.toml`：那樣 `Cargo.lock` 會記錄本機路徑而不是 GitHub 上的版本，提交出去協作者就拿不到固定的版本。

## 執行

```bash
# 需要 MariaDB / MySQL（資料表結構見 tests/schema/）與 JWT 簽章金鑰（至少 32 位元組）
export ConnectionStrings__DefaultConnection='Server=127.0.0.1;Port=3306;Database=…;User=…;Password=…;CharSet=utf8mb4;'
export Jwt__SigningKey='…'      # 或放在 encryption_config.json：{"JWT_SECRET_KEY": "…"}
export RagOption__InternalApiKey='…'  # 與向量服務使用相同的內部金鑰
cargo run                       # 預設 0.0.0.0:8006，GET /health
```

金鑰不會由程式自動產生；找不到或太短會在啟動時直接失敗。

工具能力預設讀取 `Configuration/capabilities.json`；可用 `ToolRuntime__CapabilitiesFile` 指定其他設定檔，設定錯誤時不會啟動。技能預設關閉；設定 `SkillRuntime__Root` 後會在啟動時驗證 `spaces.json` 與所有技能和工作流程，`SkillRuntime__MaxFileBytes` 預設為 262144。

Webhook 背景投遞預設啟用；`Webhooks__DispatcherEnabled=false` 可以關閉，寫入額度由 `Inbox__WritePerMinute` 設定，每人每分鐘預設 60 次。

## 測試

```bash
cargo test                      # 不需要任何外部服務
```

對真實 MariaDB 的整合測試預設跳過；要執行請先起一個用完即丟的資料庫（**不要指向正式資料庫**，測試會刪除並重建 `UserCache`、`Space`、`AccountSpace`）：

```bash
docker run -d --name rag-test-mariadb -p 127.0.0.1:13306:3306 -e MARIADB_ROOT_PASSWORD=testpw -e MARIADB_DATABASE=rag_test mariadb:10.11 --sql-mode="" --character-set-server=utf8mb4
RAG_TEST_MYSQL='Server=127.0.0.1;Port=13306;Database=rag_test;User=root;Password=testpw;CharSet=utf8mb4;' cargo test --test mariadb
docker rm -f rag-test-mariadb
```

## 自行註冊

預設**關閉**。開啟時需要同時設定寄信與驗證頁網址，缺一個就啟動失敗：

| 設定 | 說明 |
| --- | --- |
| `Registration:Enabled` | `true` 才開放 |
| `Registration:VerifyUrlBase` | 前端驗證頁的完整網址，信中連結是「此網址?token=…」 |
| `Registration:TokenLifetimeHours` | 連結有效時數，預設 24 |
| `Registration:ResendCooldownSeconds` | 同一信箱的冷卻時間，預設 60 |
| `Registration:PasswordMinLength` | 密碼最短長度，預設 8（最長固定 128） |
| `Registration:ServiceName` | 信件上的服務名稱，預設 RAGence |
| `Library:Mail:Host` / `Account` / `Password`（`Port`、`UseSsl`、`DefaultFromName`） | SMTP 寄信 |

流程：`Register` 收到信箱與密碼後寄驗證信（不論信箱是否已註冊，回應都相同，避免被用來探測帳號）→ 使用者點信中連結，前端呼叫 `VerifyEmail` → **這時才建立帳號**，並在同一個交易裡建立個人 Space（`u-<使用者編號>`，角色 owner、預設）。註冊資料（含密碼雜湊）加密放在連結內，點擊之前資料庫裡不存在該帳號。

`Register` 全域每分鐘最多 30 次，`VerifyEmail` 依用戶端 IP 每分鐘最多 60 次，超過回 429。放在反向代理後面時看到的多半是代理的位址，所以寄信的 `Register` 以全域為單位。

> **已知限制**：`UserCache.NameEn` 與 `NameOther` 在資料庫裡是 latin1 欄位，非 latin1 的字元（例如韓文）寫入時會變成 `?`；`NameZh` 是 utf8mb4，中文名稱不受影響。要完整保存請先把這兩個欄位改成 utf8mb4。

## 空間與權限

知識庫、聊天、筆記都屬於某個空間，授權一律由伺服器依成員資格判斷。需要空間內容的端點用 `X-Space-Id` 標頭選擇空間：

- 沒帶標頭：只有一個成員資格就用它；有多個就用唯一的預設；沒有或有多個預設時要明確指定（403 `Space selection required`）。
- 帶了標頭：必須是自己有效的成員資格，否則 403 `Forbidden space`，**絕不退回預設空間**；格式不對或重複（不是純數字、0、負數、有空白、多個值）回 400。
- 查詢字串與請求內容裡的空間編號不影響結果，不能用來越權。
- `X-Repository-Id` / `X-Project-Id` 目前沒有任何授權來源，帶了就是 403 `Forbidden resource scope`。

角色與權限：

| 角色 | 權限 |
| --- | --- |
| `owner` | `space.read`、`space.manage`、`knowledge.read`、`knowledge.write` |
| `member` | `space.read`、`knowledge.read`、`knowledge.write` |
| `viewer` | `space.read`、`knowledge.read` |

不認得的角色視同不是成員。需要登入但沒帶有效權杖的請求回 401，內容 `{"error":"Unauthorized"}` 並附 `WWW-Authenticate: Bearer`。

建立空間的流量上限是每人每分鐘 5 次，可用 `SpaceManagement:CreatePerMinute` 調整；每人最多擁有 10 個空間（以資料列鎖序列化，同時建立也不會超過）。
