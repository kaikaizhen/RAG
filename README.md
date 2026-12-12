<div align="center">

# RAG 應用平台

**以語意檢索驅動的團隊知識問答平台**

Rust API、Python 向量服務與獨立前端，讓個人與團隊在各自的空間管理知識。

![Rust](https://img.shields.io/badge/Rust-2024_edition-000000?style=flat-square&logo=rust&logoColor=white)
![axum](https://img.shields.io/badge/axum-0.8-5B5BD6?style=flat-square)
![FastAPI](https://img.shields.io/badge/FastAPI-Python-009688?style=flat-square&logo=fastapi&logoColor=white)
![MariaDB](https://img.shields.io/badge/MariaDB-Database-003545?style=flat-square&logo=mariadb&logoColor=white)
![Qdrant](https://img.shields.io/badge/Qdrant-Vector_DB-DC244C?style=flat-square)
![Ollama](https://img.shields.io/badge/Ollama-Embedding-000000?style=flat-square&logo=ollama&logoColor=white)

</div>

---

## 📖 簡介

在知識庫維護問題、答案與分類，系統將問題轉成向量，依語意相似度搜尋相關內容。使用者可以在自己的空間提問、管理筆記與草稿，也可以透過應用程式權杖和 Webhook 整合其他服務。

前端與 TypeScript SDK 位於 [doraeyi/ragence](https://github.com/doraeyi/ragence)。

## ✨ 功能特色

- 🔍 **語意檢索**：搜尋目前或所有有權讀取的空間，依問題種類篩選，回傳相關知識。
- 🗂️ **知識庫管理**：管理分類、分類項目與問答內容；新增、更新及刪除時同步向量服務。
- 🏠 **空間與權限**：依成員資格與 `owner`、`member`、`viewer` 角色限制存取。
- 💬 **聊天**：一般回應與 SSE 串流，依使用者及空間保存對話紀錄。
- 📝 **筆記**：資料夾、標籤、引用、關聯、草稿與版本歷史。
- 🧩 **開放平台**：應用程式權杖、收件匣審查、Webhook、Skills 與工具能力。
- ✉️ **帳號與註冊**：登入、換發權杖、使用者資料管理與選用的信箱驗證註冊。

## 🏗️ 系統架構

```mermaid
flowchart TD
    User["使用者 / 外部服務"] --> Web["前端 / SDK"]
    Web --> API["RAG API<br/>驗證・空間・知識庫・筆記・聊天"]
    API --> DB[("MariaDB / MySQL")]
    API -->|HTTP| AI["RAG_Server<br/>向量化・語意檢索"]
    AI --> Qdrant[("Qdrant")]
    AI --> Ollama["Ollama"]
```

## 🧰 技術棧

| 類別 | 技術 |
| --- | --- |
| API | Rust、axum、SQLx、OpenAPI、Swagger UI |
| 資料庫 | MariaDB / MySQL |
| 驗證 | JWT、PBKDF2-SHA512、應用程式權杖 |
| 向量服務 | Python、FastAPI、Qdrant、Ollama |

## 📂 專案結構

```text
src/                    API 路由、服務、資料存取與應用程式組裝
tests/                  單元、API 與資料庫整合測試
tests/schema/           整合測試使用的資料表結構
Configuration/          工具能力設定
RAG_Server/             向量服務與測試
apps/notes/             獨立的筆記服務
```

## ⚙️ 環境需求

- 支援 Rust 2024 edition 的 Rust 工具鏈與 Cargo。
- 已建立應用程式資料表的 MariaDB / MySQL 資料庫。
- 可連線的 RAG_Server，以及其所需的 Qdrant 和 Ollama。
- Docker 可用於執行隔離的資料庫整合測試。

目前 `tests/schema/` 提供測試結構；請先確認部署資料庫的結構與資料準備，勿將測試建表腳本當成正式環境遷移工具。

## 🚀 快速開始

### 1. 啟動向量服務

```bash
cd RAG_Server
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
cp .env.example .env
# 編輯 .env，設定 Qdrant、Ollama 與內部 API 金鑰
uvicorn main:app --env-file .env --host 0.0.0.0 --port 8007
```

向量服務需要可用的 Qdrant 與 Ollama；設定項目及預設值請參考 `RAG_Server/.env.example`。

### 2. 啟動 API

在專案根目錄設定資料庫連線、JWT 簽章金鑰及向量服務金鑰，然後啟動：

```bash
export ConnectionStrings__DefaultConnection='<資料庫連線字串>'
export Jwt__SigningKey='<至少 32 位元組的隨機簽章金鑰>'
export RagOption__InternalApiKey='<向量服務的內部 API 金鑰>'
cargo run
```

預設監聽 `0.0.0.0:8006`，健康檢查為 `GET /health`。API 文件介面位於 `/swagger/`，規格文件位於 `/openapi/v1.0.json`。文件提供 API 規格參考；部分欄位與狀態碼已有測試核對，完整行為仍需逐項驗證。

## 🔧 設定說明

設定可放在 `appsettings.json`、對應環境的設定檔或環境變數中；巢狀設定以雙底線分隔。

| 環境變數 | 說明 |
| --- | --- |
| `ConnectionStrings__DefaultConnection` | 資料庫連線字串 |
| `Jwt__SigningKey` | JWT 簽章金鑰，至少 32 位元組；也可從 `encryption_config.json` 的 `JWT_SECRET_KEY` 讀取 |
| `RagOption__BaseUrl` | 向量服務位址，預設 `http://localhost:8007` |
| `RagOption__InternalApiKey` | 向量服務的內部 API 金鑰 |
| `BIND` | API 監聽位址，預設 `0.0.0.0:8006` |
| `Library__ClientIp__TrustedProxies__0`、`__1`… | 受信任的代理位址範圍（CIDR），由使用的人依自己的部署填入；沒設定時用戶端 IP 就是連線的對端位址 |
| `Library__ClientIp__Header` | 代理轉送用戶端位址的標頭，預設 `X-Forwarded-For`（也可用 `X-Real-IP`、`CF-Connecting-IP`）；需要同時設定 `TrustedProxies`。連線的對端不是受信任的代理就不採信標頭，否則由右往左略過受信任的代理。請求日誌的 `clientIp` 與依用戶端 IP 的流量上限都用這個結果 |
| `Registration__Enabled` | 開放信箱註冊，預設 `false` |
| `Registration__VerifyUrlBase` | 前端信箱驗證頁的完整網址；啟用註冊時必填 |
| `Library__Mail__Host`、`Library__Mail__Account`、`Library__Mail__Password` | SMTP 設定；啟用註冊時必填 |
| `SkillRuntime__Root` | Skills 設定目錄；未設定時停用 |
| `SkillRuntime__MaxFileBytes` | 技能檔案大小上限，預設 262144 |
| `ToolRuntime__CapabilitiesFile` | 工具能力設定檔，預設 `Configuration/capabilities.json` |
| `Webhooks__DispatcherEnabled` | Webhook 背景投遞，預設 `true` |
| `Inbox__WritePerMinute` | 收件匣寫入上限，預設每人每分鐘 60 次 |

金鑰與密碼請以環境變數或未納入版控的設定檔提供。簽章金鑰未設定或長度不足時，API 會在啟動時回報錯誤。

## 🔐 空間與權限

需要空間內容的端點可使用 `X-Space-Id` 指定空間。未指定時，系統依有效成員資格與預設空間選擇；指定的空間不屬於使用者時回傳 403。查詢字串與請求內容中的空間編號不能取代授權判斷。

| 角色 | 權限 |
| --- | --- |
| `owner` | 讀取與管理空間、讀取及寫入知識 |
| `member` | 讀取空間、讀取及寫入知識 |
| `viewer` | 讀取空間與知識 |

知識搜尋與聊天可使用 `scope: "current"` 或 `"all"`；實際範圍仍由成員資格及權杖的空間限制決定。

## 🔌 API 一覽

以下路徑以 `/api/v1` 為前綴。規格列出的 API 固定路徑以 ASCII 字母不分大小寫比對；路徑參數和查詢字串保留原值。

| 路徑 | 說明 |
| --- | --- |
| `/Auth` | 登入、換發、註冊與信箱驗證 |
| `/Space` | 空間清單、目前空間、建立及重新命名 |
| `/QaType`、`/QaTypeItem` | 問答分類與項目 |
| `/Question`、`/Knowledge/search` | 問答管理與知識搜尋 |
| `/Chat`、`/Chat/ChatStream` | 對話紀錄、提問與串流回應 |
| `/Note`、`/NoteFolder`、`/NoteTag` | 筆記、版本歷史、資料夾與標籤 |
| `/ApiToken`、`/Inbox`、`/Webhook` | 應用程式權杖、草稿審查與事件通知 |
| `/Skill`、`/Capability` | 技能與工具能力 |
| `/User` | 使用者資料管理 |

完整路徑與請求格式請參考 `/swagger/`。

## ✉️ 自行註冊

註冊預設關閉。啟用後，`POST /api/v1/Auth/Register` 寄送驗證連結；使用者完成 `VerifyEmail` 後才建立帳號與個人空間。驗證連結預設有效 24 小時，相同信箱的寄信冷卻時間預設為 60 秒。

## 🛠️ 開發與測試

```bash
cargo test
```

資料庫測試預設略過；需要執行時，使用獨立且用完即丟的容器。測試會刪除及重建資料表，**不可使用正式資料庫**。

```bash
docker run -d --name rag-test-mariadb -e MARIADB_ROOT_PASSWORD='<臨時測試密碼>' -e MARIADB_DATABASE=rag_test -p 127.0.0.1:13306:3306 mariadb:10.11 --sql-mode=""
RAG_TEST_MYSQL='Server=127.0.0.1;Port=13306;Database=rag_test;User=root;Password=<臨時測試密碼>;CharSet=utf8mb4;' cargo test
docker rm -f rag-test-mariadb
```
