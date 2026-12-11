# RAG（Rust 版）

本分支 `rust-version-main` 只保留 Rust 後端；.NET 版原始碼請見 `main`。

- 共用函式庫：[library-rs](https://github.com/kaikaizhen/library-rs)，以 git 相依（`develop` 分支），不需要另外 clone 就能建置
- 舊版 OpenAPI／Postman 契約：`docs/legacy-dotnet/`，移植時以它為驗收依據
- 啟動：`cargo run`（預設 `0.0.0.0:8006`，`GET /health`）
- 其餘（RAG_Server、apps/notes）未動

## 移植進度

目前只有骨架（日誌、CORS、例外處理、健康檢查）。控制器、EF 資料層、驗證、Webhook 等尚未移植。

## 同時開發 LibraryRs

要同時修改共用函式庫時，把它 clone 到本專案隔壁（`../LibraryRs`），再建立不進版控的 `.cargo/config.toml`，把 git 相依改指向本機目錄：

```toml
[patch."https://github.com/kaikaizhen/library-rs.git"]
lib-app = { path = "../LibraryRs/crates/lib-app" }
# …其餘用到的 lib-* 一併列出（每個 crate 一行，同樣指向 ../LibraryRs/crates/<名稱>）
```

LibraryRs 改完並推上 `develop` 後，在這裡執行 `cargo update -p lib-app` 取得新版。
