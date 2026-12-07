using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.Tests.Infrastructure;
using System.Net;
using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Text.Json;

namespace RAG.Tests.Platform
{
    /// <summary>
    /// Workspace Markdown 筆記與 Q&amp;A 草稿：筆記與草稿的 CRUD 都不碰向量索引，只有接受草稿才會
    /// </summary>
    public class NoteTests : IClassFixture<RagApiFactory>, IAsyncLifetime
    {
        private const int Space1 = SeedData.DefaultSpace;
        private const int Space2 = 2;
        private const int UserViewer = 5;

        private const string Markdown = "# 標題\r\n\r\n| 欄位 | 說明 |\r\n|---|---|\r\n| a | b |\r\n\r\n- 項目一\r\n    - 縮排項目\r\n\r\n```csharp\r\nif (x)\r\n{\r\n\tDo();\r\n}\r\n```\r\n  尾端兩個空白  ";

        private readonly RagApiFactory _factory;

        public NoteTests(RagApiFactory factory) => _factory = factory;

        public async Task InitializeAsync()
        {
            await SeedData.ResetAsync(_factory);
            await _factory.WithDbAsync(async db =>
            {
                db.UserCache.Add(new UserCache { ID = UserViewer, Account = "viewer", Password = "v", IsActive = true, Manage = "free" });
                db.Space.Add(new Space { ID = Space2, Key = "team-2", Name = "Team 2", IsActive = true });
                db.AccountSpace.AddRange(
                    new AccountSpace { UserID = UserViewer, SpaceID = Space1, Role = "viewer", IsActive = true, IsDefault = true },
                    new AccountSpace { UserID = SeedData.UserA, SpaceID = Space2, Role = "member", IsActive = true, IsDefault = false });
                await db.SaveChangesAsync();
            });
        }

        public Task DisposeAsync() => Task.CompletedTask;

        private HttpClient Login(int userId, int? spaceId = Space1)
        {
            var client = _factory.CreateClientWithToken(TestTokens.Create(_factory.SecretKey, subject: userId.ToString()));
            if (spaceId is int id) client.DefaultRequestHeaders.Add("X-Space-Id", id.ToString());
            return client;
        }

        private async Task<HttpClient> TokenClientAsync(string[] scopes, int userId = SeedData.UserA)
        {
            var created = await Login(userId, null).PostAsJsonAsync("/api/v1/ApiToken", new { name = "hook", scopes });
            Assert.Equal(HttpStatusCode.OK, created.StatusCode);
            var token = (await created.Content.ReadFromJsonAsync<JsonElement>()).GetProperty("token").GetString()!;
            var client = _factory.CreateClient();
            client.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token);
            client.DefaultRequestHeaders.Add("X-Space-Id", Space1.ToString());
            return client;
        }

        private static async Task<JsonElement> Body(HttpResponseMessage response) => await response.Content.ReadFromJsonAsync<JsonElement>();

        private async Task<JsonElement> CreateNoteAsync(HttpClient client, string title = "筆記", string content = Markdown, string? sourceKey = null)
        {
            var response = await client.PostAsJsonAsync("/api/v1/Note", new { title, content, sourceKey });
            Assert.True(response.IsSuccessStatusCode, await response.Content.ReadAsStringAsync());
            return await Body(response);
        }

        private int Calls(string operation) => _factory.RagGateway.Calls.Count(c => c.Operation == operation);

        [Fact]
        public async Task Crud_round_trips_markdown_exactly_and_never_touches_vectors()
        {
            var client = Login(SeedData.UserA);

            var created = await client.PostAsJsonAsync("/api/v1/Note", new { title = "  我的筆記  ", content = Markdown });
            Assert.Equal(HttpStatusCode.Created, created.StatusCode);
            var note = await Body(created);
            var id = note.GetProperty("id").GetInt32();
            Assert.Equal("我的筆記", note.GetProperty("title").GetString());
            Assert.False(string.IsNullOrEmpty(note.GetProperty("version").GetString()));

            // 讀回的原文與送出的一字不差（CRLF、Tab、縮排、行尾空白都在）
            var read = await Body(await client.GetAsync($"/api/v1/Note/{id}"));
            Assert.Equal(Markdown, read.GetProperty("content").GetString());

            var list = await Body(await client.GetAsync("/api/v1/Note"));
            var row = Assert.Single(list.EnumerateArray());
            Assert.False(row.TryGetProperty("content", out _));
            Assert.Equal(Markdown.Length, row.GetProperty("contentLength").GetInt32());

            var updated = await client.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "改過的標題", content = "新內容\n  縮排", version = note.GetProperty("version").GetString() });
            Assert.Equal(HttpStatusCode.OK, updated.StatusCode);
            var after = await Body(updated);
            Assert.Equal(id, after.GetProperty("id").GetInt32());
            Assert.NotEqual(note.GetProperty("version").GetString(), after.GetProperty("version").GetString());
            Assert.Equal("新內容\n  縮排", (await Body(await client.GetAsync($"/api/v1/Note/{id}"))).GetProperty("content").GetString());

            Assert.Equal(HttpStatusCode.NoContent, (await client.DeleteAsync($"/api/v1/Note/{id}?version={after.GetProperty("version").GetString()}")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await client.GetAsync($"/api/v1/Note/{id}")).StatusCode);

            Assert.Empty(_factory.RagGateway.Calls);
        }

        [Fact]
        public async Task Resending_a_create_request_keeps_a_single_note()
        {
            var client = Login(SeedData.UserA);

            var first = await client.PostAsJsonAsync("/api/v1/Note", new { title = "t", content = "c", sourceKey = "skill/docs/a.md" });
            var second = await client.PostAsJsonAsync("/api/v1/Note", new { title = "t", content = "c", sourceKey = "skill/docs/a.md" });
            Assert.Equal(HttpStatusCode.Created, first.StatusCode);
            Assert.Equal(HttpStatusCode.OK, second.StatusCode);
            Assert.Equal((await Body(first)).GetProperty("id").GetInt32(), (await Body(second)).GetProperty("id").GetInt32());

            // 沒有 sourceKey 時，同一份內容也不會重複
            await CreateNoteAsync(client, "x", "y");
            await CreateNoteAsync(client, "x", "y");

            Assert.Equal(2, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync()));

            // 同一個 sourceKey 但內容不同：不能默默覆蓋，也不能新增第二篇
            var clash = await client.PostAsJsonAsync("/api/v1/Note", new { title = "t", content = "different", sourceKey = "skill/docs/a.md" });
            Assert.Equal(HttpStatusCode.Conflict, clash.StatusCode);
            Assert.Equal(2, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync()));
        }

        [Fact]
        public async Task Source_key_finds_the_same_note_even_after_the_title_changes()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });

            var created = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "proj/readme", title = "舊標題", content = "v1" });
            Assert.Equal(HttpStatusCode.Created, created.StatusCode);
            var note = await Body(created);
            Assert.Equal(0, note.GetProperty("revision").GetInt32()); // 新筆記先進暫存，還沒有正式版

            // 改標題與內容：仍是同一篇（同一個 ID），只是更新那份暫存（基準版號 0）
            var staged = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "proj/readme", title = "新標題", content = "v2", baseRevision = 0 });
            Assert.Equal(HttpStatusCode.OK, staged.StatusCode);
            var after = await Body(staged);
            Assert.Equal(note.GetProperty("id").GetInt32(), after.GetProperty("id").GetInt32());
            Assert.Equal(1, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync()));
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync("/api/v1/Note/by-source?key=missing")).StatusCode);
        }

        [Fact]
        public async Task Hook_updates_overwrite_one_pending_copy_and_never_touch_the_official_version()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var user = Login(SeedData.UserA);

            var first = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "k", title = "標題", content = "正式內容" }));
            var id = first.GetProperty("id").GetInt32();
            var version = first.GetProperty("version").GetString();

            // 使用者都沒儲存，Hook 連續更新三次 → 仍然只有一份暫存，正式內容、版號、version 都不動
            JsonElement latest = default;
            foreach (var n in new[] { 1, 2, 3 })
            {
                var r = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "k", title = "標題", content = $"Hook 第 {n} 版", baseRevision = 1 });
                Assert.Equal(HttpStatusCode.OK, r.StatusCode);
                latest = await Body(r);
            }

            Assert.Equal(1, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync()));
            Assert.Equal("正式內容", latest.GetProperty("content").GetString());
            Assert.Equal(1, latest.GetProperty("revision").GetInt32());
            Assert.Equal(version, latest.GetProperty("version").GetString());
            var pending = latest.GetProperty("pending");
            Assert.Equal("Hook 第 3 版", pending.GetProperty("content").GetString());
            Assert.Equal(3, pending.GetProperty("sequence").GetInt32());
            Assert.Equal("hook", pending.GetProperty("source").GetString());
            Assert.False(pending.GetProperty("stale").GetBoolean());

            // 完全相同的內容重送：不算新的一次
            var again = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "k", title = "標題", content = "Hook 第 3 版", baseRevision = 1 }));
            Assert.Equal(3, again.GetProperty("pending").GetProperty("sequence").GetInt32());

            // 列表顯示有暫存
            var row = (await Body(await user.GetAsync("/api/v1/Note"))).EnumerateArray().Single();
            Assert.True(row.GetProperty("hasPending").GetBoolean());
            Assert.Equal(1, row.GetProperty("revision").GetInt32());

            // 使用者在 Hook 更新之後用原本讀到的 version 儲存：不會被暫存的寫入擋下，正式版號 +1，暫存清空
            var saved = await user.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "標題", content = "使用者的內容", version });
            Assert.Equal(HttpStatusCode.OK, saved.StatusCode);
            var savedBody = await Body(saved);
            Assert.Equal(2, savedBody.GetProperty("revision").GetInt32());
            Assert.False(savedBody.GetProperty("hasPending").GetBoolean());
            Assert.Equal(JsonValueKind.Null, savedBody.GetProperty("pending").ValueKind);

            // 之後 Hook 再更新：重新開始一份暫存，且知道它是根據第 2 版產生的
            // 網站正式版已經是第 2 版：還拿第 1 版當基準的更新被拒（409），不會覆蓋使用者的修改
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "k", title = "標題", content = "Hook 新一輪", baseRevision = 1 })).StatusCode);
            var next = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "k", title = "標題", content = "Hook 新一輪", baseRevision = 2 }));
            Assert.Equal(2, next.GetProperty("revision").GetInt32());
            Assert.Equal("使用者的內容", next.GetProperty("content").GetString());
            Assert.Equal(1, next.GetProperty("pending").GetProperty("sequence").GetInt32());
            Assert.Equal(2, next.GetProperty("pending").GetProperty("baseRevision").GetInt32());
        }

        [Fact]
        public async Task Applying_discarding_and_unchanged_content_resolve_the_pending_copy()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var user = Login(SeedData.UserA);
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "a", title = "T", content = "v1" }));
            var id = created.GetProperty("id").GetInt32();

            // 套用：暫存成為正式版，版號 +1，暫存清空；舊 version 不能再套用
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "T2", content = "v2", baseRevision = 1 }));
            var version = staged.GetProperty("version").GetString();
            var applied = await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version });
            Assert.Equal(HttpStatusCode.OK, applied.StatusCode);
            var body = await Body(applied);
            Assert.Equal("v2", body.GetProperty("content").GetString());
            Assert.Equal("T2", body.GetProperty("title").GetString());
            Assert.Equal(2, body.GetProperty("revision").GetInt32());
            Assert.False(body.GetProperty("hasPending").GetBoolean());
            Assert.Equal(HttpStatusCode.Conflict, (await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = body.GetProperty("version").GetString() })).StatusCode);

            // 捨棄：正式版不變
            await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "T2", content = "v3 不要的", baseRevision = 2 });
            var discarded = await Body(await user.DeleteAsync($"/api/v1/Note/{id}/pending"));
            Assert.Equal("v2", discarded.GetProperty("content").GetString());
            Assert.False(discarded.GetProperty("hasPending").GetBoolean());
            Assert.Equal(2, discarded.GetProperty("revision").GetInt32());

            // 套用時正式版已被改過：409，暫存保留
            await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "T2", content = "v4", baseRevision = 2 });
            var current = await Body(await user.GetAsync($"/api/v1/Note/{id}"));
            Assert.Equal(HttpStatusCode.Conflict, (await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = "stale" })).StatusCode);
            Assert.True((await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("hasPending").GetBoolean());

            // Hook 送回與正式版相同的內容：暫存視為過時而清除
            var same = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "T2", content = "v2", baseRevision = 2 }));
            Assert.False(same.GetProperty("hasPending").GetBoolean());
            Assert.Equal(current.GetProperty("version").GetString(), same.GetProperty("version").GetString());
        }

        [Fact]
        public async Task User_can_edit_the_pending_copy_without_touching_the_official_version()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var user = Login(SeedData.UserA);
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "e", title = "T", content = "正式" }));
            var id = created.GetProperty("id").GetInt32();
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "e", title = "T", content = "Hook 內容", baseRevision = 1 }));
            var seq = staged.GetProperty("pending").GetProperty("sequence").GetInt32();

            // 使用者改暫存：正式版、版號、version 都不變；sequence 前進，來源記為 web
            var edited = await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T2", content = "使用者改過的暫存", sequence = seq });
            Assert.Equal(HttpStatusCode.OK, edited.StatusCode);
            var body = await Body(edited);
            Assert.Equal("正式", body.GetProperty("content").GetString());
            Assert.Equal(1, body.GetProperty("revision").GetInt32());
            Assert.Equal(created.GetProperty("version").GetString(), body.GetProperty("version").GetString());
            var pending = body.GetProperty("pending");
            Assert.Equal("使用者改過的暫存", pending.GetProperty("content").GetString());
            Assert.Equal("T2", pending.GetProperty("title").GetString());
            Assert.Equal("web", pending.GetProperty("source").GetString());
            Assert.Equal(seq + 1, pending.GetProperty("sequence").GetInt32());

            // 用舊的 sequence 再改（例如另一個分頁、或期間被自動更新覆寫）→ 409，不會蓋掉
            Assert.Equal(HttpStatusCode.Conflict, (await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "x", content = "x", sequence = seq })).StatusCode);

            // 使用者改過的暫存，自動更新不能蓋掉（409），暫存仍是使用者的內容
            var blocked = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "e", title = "T", content = "Hook 又來了", baseRevision = 1 });
            Assert.Equal(HttpStatusCode.Conflict, blocked.StatusCode);
            var kept = (await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("pending");
            Assert.Equal("使用者改過的暫存", kept.GetProperty("content").GetString());
            Assert.Equal(seq + 1, kept.GetProperty("sequence").GetInt32());
            // 內容完全相同的重送視為已完成，不報錯
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "e", title = "T2", content = "使用者改過的暫存", baseRevision = 1 })).StatusCode);

            // 編輯後套用：正式版成為使用者編輯後的內容
            var latest = await Body(await user.GetAsync($"/api/v1/Note/{id}"));
            var again = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "使用者最後的版本", sequence = latest.GetProperty("pending").GetProperty("sequence").GetInt32() }));
            var applied = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = again.GetProperty("version").GetString() }));
            Assert.Equal("使用者最後的版本", applied.GetProperty("content").GetString());
            Assert.Equal(2, applied.GetProperty("revision").GetInt32());
        }

        [Fact]
        public async Task Editing_the_pending_copy_has_guards()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var user = Login(SeedData.UserA);
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "g", title = "T", content = "正式" }));
            var id = created.GetProperty("id").GetInt32();

            // 沒有暫存可編輯 → 409
            Assert.Equal(HttpStatusCode.Conflict, (await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "x", sequence = 0 })).StatusCode);

            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "g", title = "T", content = "暫存", baseRevision = 1 }));
            var seq = staged.GetProperty("pending").GetProperty("sequence").GetInt32();

            // 權杖不能編輯暫存（審查是使用者的事）；唯讀成員不行；其他 Space 找不到
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "x", sequence = seq })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(UserViewer).PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "x", sequence = seq })).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await Login(SeedData.UserA, Space2).PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "x", sequence = seq })).StatusCode);

            // 編輯成與正式版相同 → 暫存清除
            var same = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "正式", sequence = seq }));
            Assert.False(same.GetProperty("hasPending").GetBoolean());
            Assert.Equal(JsonValueKind.Null, same.GetProperty("pending").ValueKind);
        }

        [Fact]
        public async Task Tags_work_like_folders_and_are_created_by_typing_them()
        {
            var user = Login(SeedData.UserA);
            var backend = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "API 設計", content = "x", tags = new[] { "後端", "重要" } }));
            var front = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "元件庫", content = "y", tags = new[] { "前端" } }));
            var plain = await CreateNoteAsync(user, "雜記", "z");
            var backendId = backend.GetProperty("id").GetInt32();

            Assert.Equal(new[] { "後端", "重要" }, backend.GetProperty("tags").EnumerateArray().Select(t => t.GetString()).OrderBy(t => t, StringComparer.Ordinal).ToArray());

            // 以標籤（資料夾）篩選；多個標籤是「同時有」
            var inBackend = await Body(await user.GetAsync("/api/v1/Note?tag=後端"));
            Assert.Equal(new[] { "API 設計" }, inBackend.EnumerateArray().Select(n => n.GetProperty("title").GetString()).ToArray());
            Assert.Equal(new[] { "API 設計" }, (await Body(await user.GetAsync("/api/v1/Note?tag=後端&tag=重要"))).EnumerateArray().Select(n => n.GetProperty("title").GetString()).ToArray());
            Assert.Empty((await Body(await user.GetAsync("/api/v1/Note?tag=後端&tag=前端"))).EnumerateArray());
            Assert.Equal(3, (await Body(await user.GetAsync("/api/v1/Note"))).GetArrayLength());

            // 取代標籤集合：大小寫不同、前面多一個 # 都視為同一個，不會產生第二個標籤
            var updated = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{backendId}/tags", new { tags = new[] { "後端", "#後端", "DB", "db" } }));
            Assert.Equal(new[] { "DB", "後端" }, updated.GetProperty("tags").EnumerateArray().Select(t => t.GetString()).OrderBy(t => t, StringComparer.Ordinal).ToArray());
            var names = await _factory.WithDbAsync(db => db.NoteTag.Select(t => t.Name).ToListAsync());
            Assert.Equal(4, names.Count); // 後端、重要、前端、DB
            Assert.Single(names, n => string.Equals(n, "db", StringComparison.OrdinalIgnoreCase));

            var tags = await Body(await user.GetAsync("/api/v1/NoteTag"));
            var back = tags.EnumerateArray().Single(t => t.GetProperty("name").GetString() == "後端");
            Assert.Equal(1, back.GetProperty("noteCount").GetInt32());

            // 改名、換色；與其他標籤同名 → 409；不支援的顏色 → 400
            var tagId = back.GetProperty("id").GetInt32();
            var renamed = await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發", color = "blue" });
            Assert.Equal(HttpStatusCode.OK, renamed.StatusCode);
            Assert.Equal("blue", (await Body(renamed)).GetProperty("color").GetString());
            Assert.Equal(HttpStatusCode.Conflict, (await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "db" })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發", color = "neon" })).StatusCode);

            // 自訂顏色（#RRGGBB，統一存成大寫）；格式不對 → 400；不帶顏色 = 清除，回到自動配色
            var custom = await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發", color = "#12ab34" });
            Assert.Equal(HttpStatusCode.OK, custom.StatusCode);
            Assert.Equal("#12AB34", (await Body(custom)).GetProperty("color").GetString());
            foreach (var bad in new[] { "#12", "#GGGGGG", "12ab34", "#12ab34ff", "javascript:x" })
            {
                Assert.Equal(HttpStatusCode.BadRequest, (await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發", color = bad })).StatusCode);
            }
            Assert.Equal(JsonValueKind.Null, (await Body(await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發" }))).GetProperty("color").ValueKind);
            Assert.Equal(HttpStatusCode.OK, (await user.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "後端開發", color = "blue" })).StatusCode);
            Assert.Equal("後端開發", (await Body(await user.GetAsync($"/api/v1/Note/{backendId}"))).GetProperty("tags").EnumerateArray().Select(t => t.GetString()).First(t => t!.StartsWith("後")));

            // 標籤只屬於自己的 Space
            Assert.Empty((await Body(await Login(SeedData.UserA, Space2).GetAsync("/api/v1/NoteTag"))).EnumerateArray());
            Assert.Equal(HttpStatusCode.NotFound, (await Login(SeedData.UserA, Space2).DeleteAsync($"/api/v1/NoteTag/{tagId}")).StatusCode);

            // 刪除標籤：從筆記移除，筆記還在
            Assert.Equal(HttpStatusCode.NoContent, (await user.DeleteAsync($"/api/v1/NoteTag/{tagId}")).StatusCode);
            Assert.DoesNotContain("後端開發", (await Body(await user.GetAsync($"/api/v1/Note/{backendId}"))).GetProperty("tags").EnumerateArray().Select(t => t.GetString()));
            Assert.Equal(3, (await Body(await user.GetAsync("/api/v1/Note"))).GetArrayLength());
            Assert.Equal("元件庫", front.GetProperty("title").GetString());
            Assert.Equal("雜記", plain.GetProperty("title").GetString());

            // 唯讀成員不能改標籤；權杖要有 note.write
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(UserViewer).PutAsJsonAsync($"/api/v1/Note/{backendId}/tags", new { tags = new[] { "x" } })).StatusCode);
            var reader = await TokenClientAsync(new[] { "note.read" });
            Assert.Equal(HttpStatusCode.OK, (await reader.GetAsync("/api/v1/NoteTag")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.PutAsJsonAsync($"/api/v1/Note/{backendId}/tags", new { tags = new[] { "x" } })).StatusCode);
        }

        [Fact]
        public async Task Related_notes_are_two_way_and_never_duplicated()
        {
            var user = Login(SeedData.UserA);
            var a = (await CreateNoteAsync(user, "A", "a")).GetProperty("id").GetInt32();
            var b = (await CreateNoteAsync(user, "B", "b")).GetProperty("id").GetInt32();
            var c = (await CreateNoteAsync(user, "C", "c")).GetProperty("id").GetInt32();

            var fromA = await Body(await user.PutAsync($"/api/v1/Note/{a}/related/{b}", null));
            Assert.Equal(new[] { "B" }, fromA.GetProperty("related").EnumerateArray().Select(r => r.GetProperty("title").GetString()).ToArray());

            // 對方也看得到（雙向），反向再加一次、重複加都不會變成第二筆
            var fromB = await Body(await user.GetAsync($"/api/v1/Note/{b}"));
            Assert.Equal(new[] { "A" }, fromB.GetProperty("related").EnumerateArray().Select(r => r.GetProperty("title").GetString()).ToArray());
            await user.PutAsync($"/api/v1/Note/{b}/related/{a}", null);
            await user.PutAsync($"/api/v1/Note/{a}/related/{b}", null);
            Assert.Equal(1, await _factory.WithDbAsync(db => db.NoteRelation.CountAsync()));
            await user.PutAsync($"/api/v1/Note/{a}/related/{c}", null);
            Assert.Equal(2, (await Body(await user.GetAsync($"/api/v1/Note/{a}"))).GetProperty("related").GetArrayLength());

            // 不能關聯自己、不存在的、其他 Space 的
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PutAsync($"/api/v1/Note/{a}/related/{a}", null)).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await user.PutAsync($"/api/v1/Note/{a}/related/9999", null)).StatusCode);
            var other = (await CreateNoteAsync(Login(SeedData.UserA, Space2), "別的空間", "x")).GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.NotFound, (await user.PutAsync($"/api/v1/Note/{a}/related/{other}", null)).StatusCode);

            // 取消關聯：兩邊都消失；重複取消也成功
            Assert.Equal(0, (await Body(await user.DeleteAsync($"/api/v1/Note/{b}/related/{a}"))).GetProperty("related").GetArrayLength());
            Assert.Equal(HttpStatusCode.OK, (await user.DeleteAsync($"/api/v1/Note/{b}/related/{a}")).StatusCode);
            Assert.Equal(new[] { "C" }, (await Body(await user.GetAsync($"/api/v1/Note/{a}"))).GetProperty("related").EnumerateArray().Select(r => r.GetProperty("title").GetString()).ToArray());

            // 刪除筆記時，它的標籤連結與關聯一併清掉
            await user.PutAsJsonAsync($"/api/v1/Note/{c}/tags", new { tags = new[] { "暫時" } });
            Assert.Equal(HttpStatusCode.NoContent, (await user.DeleteAsync($"/api/v1/Note/{c}")).StatusCode);
            Assert.Equal(0, (await Body(await user.GetAsync($"/api/v1/Note/{a}"))).GetProperty("related").GetArrayLength());
            Assert.Equal(0, await _factory.WithDbAsync(db => db.NoteRelation.CountAsync()));
            Assert.Equal(0, await _factory.WithDbAsync(db => db.NoteTagLink.CountAsync()));

            // 唯讀成員不能改關聯，但看得到
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(UserViewer).PutAsync($"/api/v1/Note/{a}/related/{b}", null)).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await Login(UserViewer).GetAsync($"/api/v1/Note/{a}")).StatusCode);
        }

        [Fact]
        public async Task Hook_tags_apply_only_when_it_creates_the_note()
        {
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var user = Login(SeedData.UserA);

            var created = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "t", title = "T", content = "v1", tags = new[] { "自動" } }));
            Assert.Equal(new[] { "自動" }, created.GetProperty("tags").EnumerateArray().Select(x => x.GetString()).ToArray());

            // 使用者套用（成為正式版）並整理成自己的分類之後，Hook 再更新不會改動標籤
            var id = created.GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.OK, (await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = created.GetProperty("version").GetString() })).StatusCode);
            await user.PutAsJsonAsync($"/api/v1/Note/{id}/tags", new { tags = new[] { "後端" } });
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "t", title = "T", content = "v2", baseRevision = 1, tags = new[] { "自動", "亂加" } }));
            Assert.Equal(new[] { "後端" }, staged.GetProperty("tags").EnumerateArray().Select(x => x.GetString()).ToArray());
        }

        [Fact]
        public async Task Folders_nest_and_notes_inside_are_found_with_their_subfolders()
        {
            var user = Login(SeedData.UserA);
            async Task<JsonElement> Folder(string name, int? parent = null) => await Body(await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name, parentID = parent }));

            var backend = await Folder("後端");
            var db = await Folder("資料庫", backend.GetProperty("id").GetInt32());
            var index = await Folder("索引", db.GetProperty("id").GetInt32());
            var front = await Folder("前端");
            int Id(JsonElement e) => e.GetProperty("id").GetInt32();

            // 以路徑建立筆記：沒有的資料夾逐層建立，已經有的沿用
            var note = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "資料表設計", content = "x", folderPath = "後端/資料庫" }));
            Assert.Equal(Id(db), note.GetProperty("folderID").GetInt32());
            Assert.Equal("後端 / 資料庫", note.GetProperty("folderPath").GetString());
            Assert.Equal(4, (await Body(await user.GetAsync("/api/v1/NoteFolder"))).GetArrayLength());
            var top = await CreateNoteAsync(user, "最上層筆記", "y");
            var inIndex = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "索引策略", content = "z", folderID = Id(index) }));

            // 點「後端」看裡面的筆記：預設連同所有子資料夾；subfolders=false 只看這一層
            string[] Titles(JsonElement list) => list.EnumerateArray().Select(n => n.GetProperty("title").GetString()!).OrderBy(t => t, StringComparer.Ordinal).ToArray();
            Assert.Equal(new[] { "索引策略", "資料表設計" }, Titles(await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(backend)}"))));
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(backend)}&subfolders=false"))).EnumerateArray());
            Assert.Equal(new[] { "索引策略", "資料表設計" }, Titles(await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(db)}"))));
            Assert.Equal(new[] { "索引策略" }, Titles(await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(index)}"))));
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(front)}"))).EnumerateArray());
            Assert.Equal(new[] { "最上層筆記" }, Titles(await Body(await user.GetAsync("/api/v1/Note?unfiled=true"))));
            Assert.Equal("後端 / 資料庫 / 索引", (await Body(await user.GetAsync("/api/v1/Note"))).EnumerateArray().Single(n => n.GetProperty("title").GetString() == "索引策略").GetProperty("folderPath").GetString());

            // 筆記數：只算直接放在該層的
            var tree = (await Body(await user.GetAsync("/api/v1/NoteFolder"))).EnumerateArray().ToDictionary(f => f.GetProperty("name").GetString()!, f => f);
            Assert.Equal(0, tree["後端"].GetProperty("noteCount").GetInt32());
            Assert.Equal(1, tree["資料庫"].GetProperty("noteCount").GetInt32());
            Assert.Equal(1, tree["後端"].GetProperty("childCount").GetInt32());

            // 同層同名（不分大小寫）→ 409；不同上層可以同名；名稱不可含斜線
            Assert.Equal(HttpStatusCode.Conflict, (await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "資料庫", parentID = Id(backend) })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "資料庫", parentID = Id(front) })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "a/b" })).StatusCode);

            // 搬移：不能搬進自己或子孫；可以搬到別處；筆記跟著走
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PutAsJsonAsync($"/api/v1/NoteFolder/{Id(backend)}", new { name = "後端", parentID = Id(index) })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PutAsJsonAsync($"/api/v1/NoteFolder/{Id(backend)}", new { name = "後端", parentID = Id(backend) })).StatusCode);
            // 搬去「前端」底下時，那裡已經有同名的「資料庫」→ 409；改名成 DB 就可以
            Assert.Equal(HttpStatusCode.Conflict, (await user.PutAsJsonAsync($"/api/v1/NoteFolder/{Id(db)}", new { name = "資料庫", parentID = Id(front) })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await user.PutAsJsonAsync($"/api/v1/NoteFolder/{Id(index)}", new { name = "索引", parentID = (int?)null })).StatusCode);
            Assert.Equal(new[] { "索引策略" }, Titles(await Body(await user.GetAsync($"/api/v1/Note?folderId={Id(index)}"))));
            Assert.Equal("索引", (await Body(await user.GetAsync($"/api/v1/Note/{Id(inIndex)}"))).GetProperty("folderPath").GetString());

            // 把筆記移到別的資料夾／移回最上層
            var relocated = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{Id(top)}/folder", new { folderID = Id(front) }));
            Assert.Equal("前端", relocated.GetProperty("folderPath").GetString());
            Assert.Equal(JsonValueKind.Null, (await Body(await user.PutAsJsonAsync($"/api/v1/Note/{Id(top)}/folder", new { folderID = (int?)null }))).GetProperty("folderID").ValueKind);
            Assert.Equal(HttpStatusCode.NotFound, (await user.PutAsJsonAsync($"/api/v1/Note/{Id(top)}/folder", new { folderID = 9999 })).StatusCode);

            // 刪除資料夾：裡面的資料夾與筆記移到上一層，不會被刪
            await user.PutAsJsonAsync($"/api/v1/NoteFolder/{Id(index)}", new { name = "索引", parentID = Id(db) });
            Assert.Equal(HttpStatusCode.NoContent, (await user.DeleteAsync($"/api/v1/NoteFolder/{Id(db)}")).StatusCode);
            var after = await Body(await user.GetAsync($"/api/v1/Note/{Id(note)}"));
            Assert.Equal(Id(backend), after.GetProperty("folderID").GetInt32());
            Assert.Equal("後端 / 索引", (await Body(await user.GetAsync($"/api/v1/Note/{Id(inIndex)}"))).GetProperty("folderPath").GetString());
        }

        [Fact]
        public async Task Folder_depth_is_limited_and_delete_never_creates_duplicate_names()
        {
            var user = Login(SeedData.UserA);
            int? parent = null;
            for (var depth = 1; depth <= 8; depth++)
            {
                var r = await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = $"L{depth}", parentID = parent });
                Assert.Equal(HttpStatusCode.OK, r.StatusCode);
                parent = (await Body(r)).GetProperty("id").GetInt32();
            }
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "L9", parentID = parent })).StatusCode);

            // 刪除後子資料夾上移，若會與上一層同名 → 409，什麼都不動
            var x = (await Body(await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "X" }))).GetProperty("id").GetInt32();
            await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "A", parentID = x });
            await user.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "a" });
            Assert.Equal(HttpStatusCode.Conflict, (await user.DeleteAsync($"/api/v1/NoteFolder/{x}")).StatusCode);
            Assert.Contains((await Body(await user.GetAsync("/api/v1/NoteFolder"))).EnumerateArray(), f => f.GetProperty("id").GetInt32() == x);
        }

        [Fact]
        public async Task Folders_and_tags_belong_to_the_workspace_and_are_not_shared_across_spaces()
        {
            var one = Login(SeedData.UserA);
            var two = Login(SeedData.UserA, Space2);

            // 自己建立標籤（不必掛在筆記上）；重複建立回傳原本那個
            var firstResponse = await one.PostAsJsonAsync("/api/v1/NoteTag", new { name = "後端", color = "blue" });
            Assert.Equal(HttpStatusCode.Created, firstResponse.StatusCode);
            var tagId = (await Body(firstResponse)).GetProperty("id").GetInt32();
            var again = await one.PostAsJsonAsync("/api/v1/NoteTag", new { name = "後端" });
            Assert.Equal(HttpStatusCode.OK, again.StatusCode);
            Assert.Equal(tagId, (await Body(again)).GetProperty("id").GetInt32());

            // 另一個 Workspace 看不到，也不能碰
            Assert.Empty((await Body(await two.GetAsync("/api/v1/NoteTag"))).EnumerateArray());
            Assert.Equal(HttpStatusCode.NotFound, (await two.PutAsJsonAsync($"/api/v1/NoteTag/{tagId}", new { name = "偷改" })).StatusCode);

            // 同名標籤在另一個 Workspace 是完全獨立的另一個
            var other = await Body(await two.PostAsJsonAsync("/api/v1/NoteTag", new { name = "後端", color = "red" }));
            Assert.NotEqual(tagId, other.GetProperty("id").GetInt32());
            Assert.Equal("blue", (await Body(await one.GetAsync("/api/v1/NoteTag"))).EnumerateArray().Single().GetProperty("color").GetString());
            Assert.Equal("red", (await Body(await two.GetAsync("/api/v1/NoteTag"))).EnumerateArray().Single().GetProperty("color").GetString());

            // 不是該 Workspace 的成員，連列表都不行
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(SeedData.UserB, Space2).GetAsync("/api/v1/NoteTag")).StatusCode);

            // 資料夾同理
            await one.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "只在空間一" });
            Assert.Empty((await Body(await two.GetAsync("/api/v1/NoteFolder"))).EnumerateArray());
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(SeedData.UserB, Space2).GetAsync("/api/v1/NoteFolder")).StatusCode);

            // 唯讀成員看得到、不能建；權杖要有 note.write；刪除與改名只有登入使用者
            Assert.Equal(HttpStatusCode.OK, (await Login(UserViewer).GetAsync("/api/v1/NoteFolder")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(UserViewer).PostAsJsonAsync("/api/v1/NoteTag", new { name = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(UserViewer).PostAsJsonAsync("/api/v1/NoteFolder", new { name = "x" })).StatusCode);
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            Assert.Equal(HttpStatusCode.OK, (await hook.PostAsJsonAsync("/api/v1/NoteFolder", new { name = "Hook 資料夾" })).StatusCode);
            var folderId = (await Body(await one.GetAsync("/api/v1/NoteFolder"))).EnumerateArray().First(f => f.GetProperty("name").GetString() == "Hook 資料夾").GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.DeleteAsync($"/api/v1/NoteFolder/{folderId}")).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.DeleteAsync($"/api/v1/NoteTag/{tagId}")).StatusCode);
        }

        [Fact]
        public async Task Markdown_can_reference_other_notes_and_backlinks_are_tracked()
        {
            var user = Login(SeedData.UserA);
            int Id(JsonElement e) => e.GetProperty("id").GetInt32();
            string[] Titles(JsonElement list) => list.EnumerateArray().Select(n => n.GetProperty("title").GetString()!).OrderBy(t => t, StringComparer.Ordinal).ToArray();

            var target = await CreateNoteAsync(user, "資料表設計", "內容");
            var other = await CreateNoteAsync(user, "索引策略", "內容");

            // 用編號、用標題（不分大小寫）、帶顯示文字都算；程式碼區塊與行內程式碼裡的、找不到的、引用自己的都不算
            var content = $"參考 [[#{Id(target)}|設計]] 與 [[索引策略]]\n\n`[[#{Id(other)}]]` 與 [[不存在的筆記]]\n\n```md\n[[資料表設計]]\n```\n";
            var source = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "總覽", content }));
            Assert.Equal(new[] { "索引策略", "資料表設計" }, Titles(source.GetProperty("references")));

            // 被引用的那一篇看得到反向連結
            Assert.Equal(new[] { "總覽" }, Titles((await Body(await user.GetAsync($"/api/v1/Note/{Id(target)}"))).GetProperty("backlinks")));
            Assert.Equal(new[] { "總覽" }, Titles((await Body(await user.GetAsync($"/api/v1/Note/{Id(other)}"))).GetProperty("backlinks")));
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note/{Id(source)}"))).GetProperty("backlinks").EnumerateArray());

            // 改內文：不再引用的移除、新的加入；自己引用自己忽略
            var version = (await Body(await user.GetAsync($"/api/v1/Note/{Id(source)}"))).GetProperty("version").GetString();
            var edited = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{Id(source)}", new { title = "總覽", content = $"只剩 [[資料表設計]]，自己 [[#{Id(source)}]]", version }));
            Assert.Equal(new[] { "資料表設計" }, Titles(edited.GetProperty("references")));
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note/{Id(other)}"))).GetProperty("backlinks").EnumerateArray());

            // 同一個目標引用多次只算一筆；其他 Space 的筆記不會被標題解析到
            var twice = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "重複引用", content = "[[資料表設計]] [[#" + Id(target) + "]] [[資料表設計|再一次]]" }));
            Assert.Single(twice.GetProperty("references").EnumerateArray());
            var elsewhere = await Body(await Login(SeedData.UserA, Space2).PostAsJsonAsync("/api/v1/Note", new { title = "別的空間", content = "[[資料表設計]] [[#" + Id(target) + "]]" }));
            Assert.Empty(elsewhere.GetProperty("references").EnumerateArray());
            Assert.Equal(2, (await Body(await user.GetAsync($"/api/v1/Note/{Id(target)}"))).GetProperty("backlinks").GetArrayLength());

            // 自動更新的暫存內容在套用前不算；套用之後才計入
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "ref", title = "Hook 筆記", content = "沒有引用" }));
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "ref", title = "Hook 筆記", content = "新增 [[索引策略]]", baseRevision = 1 }));
            Assert.Empty(staged.GetProperty("references").EnumerateArray());
            var applied = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{Id(created)}/pending/apply", new { version = staged.GetProperty("version").GetString() }));
            Assert.Equal(new[] { "索引策略" }, Titles(applied.GetProperty("references")));

            // 刪除被引用的筆記：引用一併清掉，引用它的筆記還在
            Assert.Equal(HttpStatusCode.NoContent, (await user.DeleteAsync($"/api/v1/Note/{Id(target)}")).StatusCode);
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note/{Id(source)}"))).GetProperty("references").EnumerateArray());
            var targetId = Id(target);
            Assert.Equal(0, await _factory.WithDbAsync(db => db.NoteLink.CountAsync(l => l.TargetNoteID == targetId)));
        }

        [Fact]
        public void Reference_parser_ignores_code_and_handles_both_forms()
        {
            var refs = RAG.Notes.NoteLinkParser.Parse("[[#3|三]] [[ 標題 ]] [[標題|別名]] `[[#9]]`\n~~~\n[[#8]]\n~~~\n[[#0]] [[#abc]] [[]] [[a|b|c]]");
            Assert.Equal(new[] { "#3", "標題", "a" }, refs.Select(r => r.Id is int i ? $"#{i}" : r.Title!).ToArray());
            Assert.Empty(RAG.Notes.NoteLinkParser.Parse("沒有任何引用 [單括號] [[未結束"));
            Assert.Empty(RAG.Notes.NoteLinkParser.Parse(null));
        }

        [Fact]
        public async Task Application_tokens_cannot_change_the_official_version_or_delete()
        {
            var user = Login(SeedData.UserA);
            var note = await CreateNoteAsync(user, "正式", "內容", "k");
            var id = note.GetProperty("id").GetInt32();
            var hook = await TokenClientAsync(new[] { "note.read", "note.write" });

            // 權杖只能建立與寫暫存；正式版的儲存、套用、捨棄、刪除都只有登入的使用者
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "x", content = "x", version = note.GetProperty("version").GetString() })).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.DeleteAsync($"/api/v1/Note/{id}/pending")).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.DeleteAsync($"/api/v1/Note/{id}")).StatusCode);
            Assert.Equal("內容", (await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("content").GetString());
        }

        [Fact]
        public async Task A_stale_version_cannot_overwrite_a_newer_edit()
        {
            var client = Login(SeedData.UserA);
            var note = await CreateNoteAsync(client, "t", "原文");
            var id = note.GetProperty("id").GetInt32();
            var v1 = note.GetProperty("version").GetString();

            // 使用者在網頁改了一次
            Assert.Equal(HttpStatusCode.OK, (await client.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "t", content = "使用者的修改", version = v1 })).StatusCode);

            // Hook 拿著舊版本想蓋掉
            var stale = await client.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "t", content = "Hook 的內容", version = v1 });
            Assert.Equal(HttpStatusCode.Conflict, stale.StatusCode);
            Assert.Equal("使用者的修改", (await Body(await client.GetAsync($"/api/v1/Note/{id}"))).GetProperty("content").GetString());

            var staleDelete = await client.DeleteAsync($"/api/v1/Note/{id}?version={v1}");
            Assert.Equal(HttpStatusCode.Conflict, staleDelete.StatusCode);

            // 同一個更新因回應遺失而重送：視為已完成，不報衝突
            var current = await Body(await client.GetAsync($"/api/v1/Note/{id}"));
            var retry = await client.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "t", content = "使用者的修改", version = v1 });
            Assert.Equal(HttpStatusCode.OK, retry.StatusCode);
            Assert.Equal(current.GetProperty("version").GetString(), (await Body(retry)).GetProperty("version").GetString());
        }

        [Fact]
        public async Task Notes_are_isolated_by_workspace_and_permission()
        {
            var note = await CreateNoteAsync(Login(SeedData.UserA), "機密", "內容", "k1");
            var id = note.GetProperty("id").GetInt32();
            var version = note.GetProperty("version").GetString();

            // 同一位使用者在另一個 Space：看不到、改不到、刪不到，sourceKey 也不通用
            var other = Login(SeedData.UserA, Space2);
            Assert.Equal(HttpStatusCode.NotFound, (await other.GetAsync($"/api/v1/Note/{id}")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await other.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "x", content = "x", version })).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await other.DeleteAsync($"/api/v1/Note/{id}")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await other.GetAsync("/api/v1/Note/by-source?key=k1")).StatusCode);
            Assert.Empty((await Body(await other.GetAsync("/api/v1/Note"))).EnumerateArray());

            // 不是該 Space 成員
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(SeedData.UserB, Space2).GetAsync($"/api/v1/Note/{id}")).StatusCode);

            // 唯讀成員：能讀、不能寫
            var viewer = Login(UserViewer);
            Assert.Equal(HttpStatusCode.OK, (await viewer.GetAsync($"/api/v1/Note/{id}")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.PostAsJsonAsync("/api/v1/Note", new { title = "x", content = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "x", content = "x", version })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.DeleteAsync($"/api/v1/Note/{id}")).StatusCode);

            Assert.Equal("內容", await _factory.WithDbAsync(async db => (await db.WorkspaceNote.AsNoTracking().SingleAsync()).Content));
        }

        [Fact]
        public async Task Application_tokens_need_note_scopes()
        {
            var searchOnly = await TokenClientAsync(new[] { "knowledge.search" });
            Assert.Equal(HttpStatusCode.Forbidden, (await searchOnly.GetAsync("/api/v1/Note")).StatusCode);

            var reader = await TokenClientAsync(new[] { "note.read" });
            Assert.Equal(HttpStatusCode.OK, (await reader.GetAsync("/api/v1/Note")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.PostAsJsonAsync("/api/v1/Note", new { title = "x", content = "x" })).StatusCode);

            var writer = await TokenClientAsync(new[] { "note.read", "note.write" });
            var created = await writer.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "hook/a", title = "t", content = "c" });
            Assert.Equal(HttpStatusCode.Created, created.StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await writer.GetAsync("/api/v1/Note/by-source?key=hook%2Fa")).StatusCode);

            // 權杖不能管理草稿（審查是本人的事），也沒有寫入知識庫的範圍
            Assert.Equal(HttpStatusCode.Unauthorized, (await writer.GetAsync("/api/v1/Inbox")).StatusCode);
            Assert.Empty(_factory.RagGateway.Calls);
        }

        [Fact]
        public async Task Drafts_from_a_note_are_editable_deletable_and_only_the_accepted_one_is_indexed()
        {
            var client = Login(SeedData.UserA);
            var note = await CreateNoteAsync(client, "筆記", "內文", "src/n");
            var noteId = note.GetProperty("id").GetInt32();

            var d1 = await Body(await client.PostAsJsonAsync($"/api/v1/Note/{noteId}/drafts", new { question = "問題一？", answer = "答案一" }));
            var d2 = await Body(await client.PostAsJsonAsync($"/api/v1/Note/{noteId}/drafts", new { question = "問題二？", answer = "答案二" }));
            Assert.Equal(noteId, d1.GetProperty("noteID").GetInt32());
            Assert.Equal("src/n", d1.GetProperty("sourceRef").GetString());
            Assert.Equal(2, (await Body(await client.GetAsync($"/api/v1/Note/{noteId}/drafts"))).GetArrayLength());

            // 編輯：帶版本才安全；過期版本 409；舊式不帶版本仍可用
            var id1 = d1.GetProperty("id").GetInt32();
            var v1 = d1.GetProperty("version").GetString();
            var edit = await client.PutAsJsonAsync($"/api/v1/Inbox/{id1}", new { question = "問題一（改）？", answer = "答案一（改）", version = v1 });
            Assert.Equal(HttpStatusCode.OK, edit.StatusCode);
            Assert.Equal(HttpStatusCode.Conflict, (await client.PutAsJsonAsync($"/api/v1/Inbox/{id1}", new { question = "x", answer = "x", version = v1 })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await client.PutAsJsonAsync($"/api/v1/Inbox/{id1}", new { question = "問題一（再改）？", answer = "答案一（再改）" })).StatusCode);

            // 刪除第二組（版本過期先被擋）
            var id2 = d2.GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.Conflict, (await client.DeleteAsync($"/api/v1/Inbox/{id2}?version=stale")).StatusCode);
            Assert.Equal(HttpStatusCode.NoContent, (await client.DeleteAsync($"/api/v1/Inbox/{id2}")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await client.DeleteAsync($"/api/v1/Inbox/{id2}")).StatusCode);

            // 到此為止都沒有任何索引動作
            Assert.Equal(0, Calls("upsert"));
            Assert.Equal(0, await _factory.WithDbAsync(db => db.Questions.CountAsync(q => q.Question.StartsWith("問題"))));

            var d3 = await Body(await client.PostAsJsonAsync($"/api/v1/Note/{noteId}/drafts", new { question = "問題三？", answer = "答案三" }));

            // 明確按下「加入向量索引」：只接受第一組
            var accepted = await client.PostAsJsonAsync($"/api/v1/Inbox/{id1}/accept", new { qaItemTypeID = SeedData.QaItemType });
            Assert.Equal(HttpStatusCode.OK, accepted.StatusCode);
            Assert.Equal(1, Calls("upsert"));
            Assert.Equal("Pending", (await Body(await client.GetAsync($"/api/v1/Note/{noteId}/drafts"))).EnumerateArray().Single().GetProperty("status").GetString());
            Assert.Equal(d3.GetProperty("id").GetInt32(), (await Body(await client.GetAsync($"/api/v1/Note/{noteId}/drafts"))).EnumerateArray().Single().GetProperty("id").GetInt32());

            // 已接受的草稿不能再編輯
            Assert.Equal(HttpStatusCode.Conflict, (await client.PutAsJsonAsync($"/api/v1/Inbox/{id1}", new { question = "x", answer = "x" })).StatusCode);
        }

        [Fact]
        public async Task Deleting_note_or_drafts_leaves_indexed_questions_untouched()
        {
            var client = Login(SeedData.UserA);
            var note = await CreateNoteAsync(client, "筆記", "內文");
            var noteId = note.GetProperty("id").GetInt32();
            var draft = await Body(await client.PostAsJsonAsync($"/api/v1/Note/{noteId}/drafts", new { question = "會被索引的問題？", answer = "會被索引的答案" }));
            var pending = await Body(await client.PostAsJsonAsync($"/api/v1/Note/{noteId}/drafts", new { question = "沒索引的問題？", answer = "沒索引的答案" }));
            var draftId = draft.GetProperty("id").GetInt32();

            var accepted = await Body(await client.PostAsJsonAsync($"/api/v1/Inbox/{draftId}/accept", new { qaItemTypeID = SeedData.QaItemType }));
            var questionId = accepted.GetProperty("acceptedQuestionID").GetInt32();
            var upserts = Calls("upsert");

            // 刪來源筆記、再刪已接受的草稿：問答、向量都在，也沒有任何向量刪除動作
            Assert.Equal(HttpStatusCode.NoContent, (await client.DeleteAsync($"/api/v1/Note/{noteId}")).StatusCode);
            Assert.Equal(HttpStatusCode.NoContent, (await client.DeleteAsync($"/api/v1/Inbox/{draftId}")).StatusCode);

            var question = await SeedData.GetQuestionAsync(_factory, questionId) ?? throw new Xunit.Sdk.XunitException("indexed question was removed");
            Assert.Equal("會被索引的答案", question!.Answer);
            Assert.False(string.IsNullOrEmpty(question.VectorID));
            Assert.Equal(upserts, Calls("upsert"));
            Assert.Equal(0, Calls("delete"));

            // 沒被接受的草稿保留，只是不再指向筆記
            var remaining = await Body(await client.GetAsync("/api/v1/Inbox"));
            var row = Assert.Single(remaining.EnumerateArray());
            Assert.Equal(pending.GetProperty("id").GetInt32(), row.GetProperty("id").GetInt32());
            Assert.Equal(JsonValueKind.Null, row.GetProperty("noteID").ValueKind);

            // 已索引內容仍可被檢索
            var search = await client.PostAsJsonAsync("/api/v1/Knowledge/search", new { query = "會被索引" });
            Assert.Equal(HttpStatusCode.OK, search.StatusCode);
        }

        [Fact]
        public async Task Legacy_inbox_contract_still_works()
        {
            var client = Login(SeedData.UserA);

            var created = await Body(await client.PostAsJsonAsync("/api/v1/Inbox", new { question = "舊問題？", answer = "舊答案", sourceRef = "legacy" }));
            Assert.Equal("Pending", created.GetProperty("status").GetString());
            Assert.Equal(JsonValueKind.Null, created.GetProperty("noteID").ValueKind);
            var id = created.GetProperty("id").GetInt32();

            // 不帶 version 的舊式修改
            Assert.Equal(HttpStatusCode.OK, (await client.PutAsJsonAsync($"/api/v1/Inbox/{id}", new { question = "舊問題（改）？", answer = "舊答案（改）" })).StatusCode);

            Assert.Equal(HttpStatusCode.OK, (await client.PostAsJsonAsync($"/api/v1/Inbox/{id}/accept", new { qaItemTypeID = SeedData.QaItemType })).StatusCode);
            Assert.Equal(1, Calls("upsert"));

            var rejected = await Body(await client.PostAsJsonAsync("/api/v1/Inbox", new { question = "要拒絕？", answer = "x" }));
            Assert.Equal(HttpStatusCode.OK, (await client.PostAsJsonAsync($"/api/v1/Inbox/{rejected.GetProperty("id").GetInt32()}/reject", new { })).StatusCode);
        }
    }
}
