# RAG（Rust 版）

本分支 `rust-version-main` 只保留 Rust 後端；.NET 版原始碼請見 `main`。

- 共用函式庫：[library-rs](https://github.com/kaikaizhen/library-rs)，以 git 相依（`develop` 分支），不需要另外 clone 就能建置
- 舊版 OpenAPI／Postman 契約：`docs/legacy-dotnet/`，移植時以它為驗收依據
- 啟動：`cargo run`（預設 `0.0.0.0:8006`，`GET /health`）
- 其餘（RAG_Server、apps/notes）未動

## 移植進度

| 範圍 | 狀態 |
| --- | --- |
| 骨架：設定、日誌、例外處理、CORS、`/health` | ✅ |
| 驗證：`POST /api/v1/Auth/Login`、`Refresh`；目前使用者（`CurrentUser`） | ✅ 既有使用者的密碼與登入狀態不用重設 |
| 註冊與信箱驗證、速率限制 | 尚未移植 |
| 使用者、Space、知識庫、聊天、筆記、Webhook、應用程式權杖 | 尚未移植 |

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
cargo run                       # 預設 0.0.0.0:8006，GET /health
```

金鑰不會由程式自動產生；找不到或太短會在啟動時直接失敗。

## 測試

```bash
cargo test                      # 不需要任何外部服務
```

對真實 MariaDB 的整合測試預設跳過；要執行請先起一個用完即丟的資料庫（**不要指向正式資料庫**，測試會刪除並重建 `UserCache`）：

```bash
docker run -d --name rag-test-mariadb -p 127.0.0.1:13306:3306 -e MARIADB_ROOT_PASSWORD=testpw -e MARIADB_DATABASE=rag_test mariadb:10.11 --sql-mode="" --character-set-server=utf8mb4
RAG_TEST_MYSQL='Server=127.0.0.1;Port=13306;Database=rag_test;User=root;Password=testpw;CharSet=utf8mb4;' cargo test --test mariadb
docker rm -f rag-test-mariadb
```
