# RAG（Rust 版）

本分支 `rust-version-main` 只保留 Rust 後端；.NET 版原始碼請見 `main`。

- 共用函式庫：`../LibraryRs`（本地 git，以 path 相依）
- 舊版 OpenAPI／Postman 契約：`docs/legacy-dotnet/`，移植時以它為驗收依據
- 啟動：`cargo run`（預設 `0.0.0.0:8006`，`GET /health`）
- 其餘（RAG_Server、apps/notes）未動

## 移植進度

目前只有骨架（日誌、CORS、例外處理、健康檢查）。控制器、EF 資料層、驗證、Webhook 等尚未移植。
