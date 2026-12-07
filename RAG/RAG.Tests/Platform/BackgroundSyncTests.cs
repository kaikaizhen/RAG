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
    /// 背景自動同步（Hook）用的 API：以固定識別新增、更新、撤回暫存區的問題與筆記的暫存版本。
    /// 重點是邊界：權杖只能動「自己建立」的暫存內容，不會碰到使用者或別的權杖的東西，也不會碰到已審查的內容
    /// </summary>
    public class BackgroundSyncTests : IClassFixture<RagApiFactory>, IAsyncLifetime
    {
        private const int Space1 = SeedData.DefaultSpace;
        private const int Space2 = 2;

        private readonly RagApiFactory _factory;

        public BackgroundSyncTests(RagApiFactory factory) => _factory = factory;

        public async Task InitializeAsync()
        {
            await SeedData.ResetAsync(_factory);
            await _factory.WithDbAsync(async db =>
            {
                db.Space.Add(new Space { ID = Space2, Key = "team-2", Name = "Team 2", IsActive = true });
                db.AccountSpace.Add(new AccountSpace { UserID = SeedData.UserA, SpaceID = Space2, Role = "member", IsActive = true, IsDefault = false });
                await db.SaveChangesAsync();
            });
        }

        public Task DisposeAsync() => Task.CompletedTask;

        private HttpClient Login(int space = Space1)
        {
            var client = _factory.CreateClientWithToken(TestTokens.Create(_factory.SecretKey, subject: SeedData.UserA.ToString()));
            client.DefaultRequestHeaders.Add("X-Space-Id", space.ToString());
            return client;
        }

        private async Task<HttpClient> TokenAsync(string name, string[] scopes, int space = Space1)
        {
            var created = await Login().PostAsJsonAsync("/api/v1/ApiToken", new { name, scopes });
            var token = (await created.Content.ReadFromJsonAsync<JsonElement>()).GetProperty("token").GetString()!;
            var client = _factory.CreateClient();
            client.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token);
            client.DefaultRequestHeaders.Add("X-Space-Id", space.ToString());
            return client;
        }

        private static async Task<JsonElement> Body(HttpResponseMessage response) => await response.Content.ReadFromJsonAsync<JsonElement>();

        private static readonly string[] AllScopes = { "note.read", "note.write", "inbox.write" };

        [Fact]
        public async Task A_draft_is_created_then_updated_in_place_by_its_stable_ref()
        {
            var hook = await TokenAsync("hook", AllScopes);

            var first = await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "repo:Order.Submit", question = "訂單送出前要檢查什麼？", answer = "檢查庫存與會員狀態。" });
            Assert.Equal(HttpStatusCode.Created, first.StatusCode);
            var draft = await Body(first);
            var id = draft.GetProperty("id").GetInt32();

            // 內容改了：同一題更新，不會多出第二題；版本前進
            var updated = await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "repo:Order.Submit", question = "訂單送出前要檢查什麼？", answer = "檢查庫存、會員狀態與額度。", baseVersion = draft.GetProperty("version").GetString() });
            Assert.Equal(HttpStatusCode.OK, updated.StatusCode);
            var after = await Body(updated);
            Assert.Equal(id, after.GetProperty("id").GetInt32());
            Assert.Equal("檢查庫存、會員狀態與額度。", after.GetProperty("answer").GetString());
            Assert.NotEqual(draft.GetProperty("version").GetString(), after.GetProperty("version").GetString());
            Assert.Equal("hook", after.GetProperty("source").GetString());

            // 完全相同的內容重送：沒有變動（版本不變）
            var same = await Body(await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "repo:Order.Submit", question = "訂單送出前要檢查什麼？", answer = "檢查庫存、會員狀態與額度。", baseVersion = after.GetProperty("version").GetString() }));
            Assert.Equal(after.GetProperty("version").GetString(), same.GetProperty("version").GetString());
            Assert.Equal(1, await _factory.WithDbAsync(db => db.KnowledgeDraft.CountAsync()));

            // 查得回來；從沒送過的識別是 404
            Assert.Equal(id, (await Body(await hook.GetAsync("/api/v1/Inbox/by-source?ref=repo%3AOrder.Submit"))).GetProperty("id").GetInt32());
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync("/api/v1/Inbox/by-source?ref=none")).StatusCode);

            // 整個流程沒有碰到向量服務
            Assert.Empty(_factory.RagGateway.Calls);
        }

        [Fact]
        public async Task A_draft_can_be_updated_and_withdrawn_by_any_valid_token_but_never_touches_the_users_own_drafts_or_reviewed_ones()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();

            var first = await Body(await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k1", question = "問題一？", answer = "答案一" }));
            var mine = await Body(await user.PostAsJsonAsync("/api/v1/Inbox", new { question = "使用者自己放的？", answer = "x", sourceRef = "k1" }));

            // 不綁權杖名稱：換電腦、換權杖（名稱不同）也能接著更新同一題，不會多出第二題；一樣要帶讀到的 baseVersion
            Assert.Equal(HttpStatusCode.BadRequest, (await other.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k1", question = "問題一？", answer = "別的權杖改的" })).StatusCode);
            var byOther = await other.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k1", question = "問題一？", answer = "別的權杖改的", baseVersion = first.GetProperty("version").GetString() });
            Assert.Equal(HttpStatusCode.OK, byOther.StatusCode);
            Assert.Equal(first.GetProperty("id").GetInt32(), (await Body(byOther)).GetProperty("id").GetInt32());

            // 撤回（任何有效的權杖）：只刪自動更新放進來的那一題；使用者自己在網站放的同一個識別完全不受影響
            Assert.Equal(HttpStatusCode.NoContent, (await other.DeleteAsync("/api/v1/Inbox/by-source?ref=k1")).StatusCode);
            var left = await _factory.WithDbAsync(db => db.KnowledgeDraft.AsNoTracking().OrderBy(d => d.ID).Select(d => d.Source + ":" + d.Question).ToListAsync());
            Assert.Equal(new[] { "web:使用者自己放的？" }, left);

            // 重送撤回：本來就沒有 → 仍是 204
            Assert.Equal(HttpStatusCode.NoContent, (await hook.DeleteAsync("/api/v1/Inbox/by-source?ref=k1")).StatusCode);
            Assert.Equal(HttpStatusCode.NoContent, (await hook.DeleteAsync("/api/v1/Inbox/by-source?ref=never")).StatusCode);

            // 已經被使用者審查的，權杖不能撤回，也不能再更新（不會在使用者拒絕之後又送一份一樣的來打擾）
            await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k2", question = "會被接受？", answer = "會" });
            await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k3", question = "會被拒絕？", answer = "會" });
            var drafts = await _factory.WithDbAsync(db => db.KnowledgeDraft.AsNoTracking().Where(d => d.Source == "hook").ToListAsync());
            var accept = drafts.Single(d => d.SourceRef == "k2").ID;
            var reject = drafts.Single(d => d.SourceRef == "k3").ID;
            Assert.Equal(HttpStatusCode.OK, (await user.PostAsJsonAsync($"/api/v1/Inbox/{accept}/accept", new { qaItemTypeID = SeedData.QaItemType })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await user.PostAsJsonAsync($"/api/v1/Inbox/{reject}/reject", new { })).StatusCode);

            foreach (var key in new[] { "k2", "k3" })
            {
                Assert.Equal(HttpStatusCode.Conflict, (await hook.DeleteAsync($"/api/v1/Inbox/by-source?ref={key}")).StatusCode);
                Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = key, question = "改過了", answer = "改過了" })).StatusCode);
            }
            Assert.Equal(1, await _factory.WithDbAsync(db => db.Questions.CountAsync(q => q.Question == "會被接受？")));
            Assert.NotNull(mine);
        }

        [Fact]
        public async Task A_draft_can_point_to_its_source_note_and_unknown_notes_are_refused()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var note = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "docs/order.md", title = "訂單", content = "內容" }));

            var linked = await Body(await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q1", question = "有來源筆記？", answer = "有", noteSourceKey = "docs/order.md" }));
            Assert.Equal(note.GetProperty("id").GetInt32(), linked.GetProperty("noteID").GetInt32());
            var viaNote = await Body(await Login().GetAsync($"/api/v1/Note/{note.GetProperty("id").GetInt32()}/drafts"));
            Assert.Single(viaNote.EnumerateArray());

            Assert.Equal(HttpStatusCode.NotFound, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q2", question = "沒有這篇筆記？", answer = "x", noteSourceKey = "docs/none.md" })).StatusCode);
            Assert.Equal(1, await _factory.WithDbAsync(db => db.KnowledgeDraft.CountAsync()));
        }

        [Fact]
        public async Task The_same_ref_is_independent_per_workspace_and_needs_the_inbox_scope()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var hook2 = await TokenAsync("hook", AllScopes, Space2);
            await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "same", question = "空間一？", answer = "一" });
            await hook2.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "same", question = "空間二？", answer = "二" });
            Assert.Equal(2, await _factory.WithDbAsync(db => db.KnowledgeDraft.CountAsync()));

            Assert.Equal(HttpStatusCode.NoContent, (await hook.DeleteAsync("/api/v1/Inbox/by-source?ref=same")).StatusCode);
            var left = await _factory.WithDbAsync(db => db.KnowledgeDraft.AsNoTracking().SingleAsync());
            Assert.Equal(Space2, left.SpaceID);

            var noScope = await TokenAsync("narrow", new[] { "note.write" });
            Assert.Equal(HttpStatusCode.Forbidden, (await noScope.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "x", question = "q", answer = "a" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await noScope.DeleteAsync("/api/v1/Inbox/by-source?ref=x")).StatusCode);
            // 權杖仍然不能管理別的暫存草稿（列表、編輯、接受都只給登入的使用者）
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.GetAsync("/api/v1/Inbox")).StatusCode);
        }

        [Fact]
        public async Task Any_valid_token_can_retract_a_staged_note_version_but_not_one_the_user_edited()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();
            var note = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "n", title = "T", content = "正式" }));
            var id = note.GetProperty("id").GetInt32();

            // 自己寫入的暫存版本：可以撤回，正式版不動
            await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "暫存一", baseRevision = 1 });
            var retracted = await Body(await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n"));
            Assert.False(retracted.GetProperty("hasPending").GetBoolean());
            Assert.Equal("正式", retracted.GetProperty("content").GetString());
            Assert.Equal(1, retracted.GetProperty("revision").GetInt32());

            // 沒有暫存時：視為完成
            Assert.Equal(HttpStatusCode.OK, (await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n")).StatusCode);

            // 不綁權杖名稱：別的名稱的權杖寫的暫存，這把權杖也能撤回（換電腦、換權杖的情況）
            await other.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "別的權杖的暫存", baseRevision = 1 });
            Assert.False((await Body(await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n"))).GetProperty("hasPending").GetBoolean());

            // 使用者在網頁編輯過的暫存版本：任何權杖都不能撤回，也不會被動到
            await other.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "又一份暫存", baseRevision = 1 });
            var seq = (await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("pending").GetProperty("sequence").GetInt32();
            await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "使用者改過", sequence = seq });
            Assert.Equal(HttpStatusCode.Conflict, (await other.DeleteAsync("/api/v1/Note/by-source/pending?key=n")).StatusCode);
            Assert.Equal("使用者改過", (await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("pending").GetProperty("content").GetString());

            // 不存在的筆記 404；沒有 note.write 的權杖 403；權杖不能刪整篇筆記
            Assert.Equal(HttpStatusCode.NotFound, (await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=none")).StatusCode);
            var reader = await TokenAsync("reader", new[] { "note.read" });
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.DeleteAsync("/api/v1/Note/by-source/pending?key=n")).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.DeleteAsync($"/api/v1/Note/{id}")).StatusCode);
        }

        [Fact]
        public async Task A_note_update_must_carry_the_revision_it_was_based_on_and_never_overwrites_manual_changes()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var user = Login();
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "v", title = "T", content = "正式 1" }));
            var id = created.GetProperty("id").GetInt32();

            // 已存在的筆記沒帶基準版號：400，什麼都不寫
            Assert.Equal(HttpStatusCode.BadRequest, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "v", title = "T", content = "沒基準" })).StatusCode);
            Assert.False((await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("hasPending").GetBoolean());

            // 帶正確基準：寫入暫存；hook 可以用 GET 讀回暫存版本與它的基準
            var staged = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "v", title = "T", content = "Hook 暫存", baseRevision = 1 });
            Assert.Equal(HttpStatusCode.OK, staged.StatusCode);
            var read = await Body(await hook.GetAsync("/api/v1/Note/by-source?key=v"));
            Assert.Equal("Hook 暫存", read.GetProperty("pending").GetProperty("content").GetString());
            Assert.Equal(1, read.GetProperty("pending").GetProperty("baseRevision").GetInt32());

            // 使用者在網站上儲存（正式版 2）：舊基準（1）的更新被拒，使用者的正式內容與版號都沒被蓋掉
            await user.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "T", content = "使用者人工修改", version = read.GetProperty("version").GetString() });
            var stale = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "v", title = "T", content = "還是舊基準", baseRevision = 1 });
            Assert.Equal(HttpStatusCode.Conflict, stale.StatusCode);
            var now = await Body(await hook.GetAsync("/api/v1/Note/by-source?key=v"));
            Assert.Equal("使用者人工修改", now.GetProperty("content").GetString());
            Assert.Equal(2, now.GetProperty("revision").GetInt32());
            Assert.Equal(JsonValueKind.Null, now.GetProperty("pending").ValueKind);

            // 重新讀取後以最新版（2）為基準才能寫
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "v", title = "T", content = "合併後的新暫存", baseRevision = 2 })).StatusCode);

            // 使用者套用前，暫存版本若是基於舊版本，不能套用（最後一道防線）
            await _factory.WithDbAsync(async db =>
            {
                var note = await db.WorkspaceNote.SingleAsync(n => n.SourceKey == "v");
                note.PendingBaseRevision = 1;
                await db.SaveChangesAsync();
            });
            var current = await Body(await user.GetAsync($"/api/v1/Note/{id}"));
            Assert.Equal(HttpStatusCode.Conflict, (await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = current.GetProperty("version").GetString() })).StatusCode);

            // 筆記被使用者刪除後：帶著基準的更新是 409，不會悄悄重建；不帶基準才是建立新筆記
            await user.DeleteAsync($"/api/v1/Note/{id}");
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "v", title = "T", content = "想重建", baseRevision = 2 })).StatusCode);
            Assert.Equal(0, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync()));
        }

        [Fact]
        public async Task A_pending_edit_by_the_user_is_never_overwritten_but_another_valid_token_can_continue_the_staged_copy()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();
            var id = (await Body(await user.PostAsJsonAsync("/api/v1/Note", new { sourceKey = "w", title = "T", content = "正式" }))).GetProperty("id").GetInt32();

            await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "w", title = "T", content = "hook 暫存", baseRevision = 1 });
            // 暫存可以繼續覆寫；不綁權杖名稱，換一把權杖（名稱不同）也能接著寫同一份暫存
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "w", title = "T", content = "hook 暫存二", baseRevision = 1 })).StatusCode);
            var continued = await Body(await other.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "w", title = "T", content = "別的權杖接著寫", baseRevision = 1 }));
            Assert.Equal("別的權杖接著寫", continued.GetProperty("pending").GetProperty("content").GetString());
            Assert.Equal("other", continued.GetProperty("pending").GetProperty("source").GetString());

            // 使用者在網站編輯暫存後，任何權杖都不能蓋
            var seq = (await Body(await user.GetAsync($"/api/v1/Note/{id}"))).GetProperty("pending").GetProperty("sequence").GetInt32();
            await user.PutAsJsonAsync($"/api/v1/Note/{id}/pending", new { title = "T", content = "使用者改過的暫存", sequence = seq });
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "w", title = "T", content = "hook 想蓋", baseRevision = 1 })).StatusCode);
            var kept = await Body(await hook.GetAsync("/api/v1/Note/by-source?key=w"));
            Assert.Equal("使用者改過的暫存", kept.GetProperty("pending").GetProperty("content").GetString());
            Assert.Equal("web", kept.GetProperty("pending").GetProperty("source").GetString());
        }

        [Fact]
        public async Task A_staged_question_can_be_listed_and_is_never_overwritten_after_a_manual_edit()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();

            var first = await Body(await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "答案一" }));
            Assert.Equal(HttpStatusCode.BadRequest, (await other.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "別人的？", answer = "別人" })).StatusCode);
            await user.PostAsJsonAsync("/api/v1/Inbox", new { question = "使用者自己的？", answer = "自己的" });

            // 清單：自動更新放進來、仍待審的（不含使用者自己在網站建立的），含 version
            var mine = (await Body(await hook.GetAsync("/api/v1/Inbox/mine"))).EnumerateArray().ToList();
            var row = Assert.Single(mine);
            Assert.Equal("q", row.GetProperty("sourceRef").GetString());
            Assert.Equal(first.GetProperty("version").GetString(), row.GetProperty("version").GetString());
            var noScope = await TokenAsync("reader", new[] { "note.read" });
            Assert.Equal(HttpStatusCode.Forbidden, (await noScope.GetAsync("/api/v1/Inbox/mine")).StatusCode);

            // 既有的題目、內容不同、沒帶基準 version：400；內容完全相同的重送視為已完成（200，不覆蓋任何東西）
            Assert.Equal(HttpStatusCode.BadRequest, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "沒基準" })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "答案一" })).StatusCode);

            // 使用者在網站改了這題：舊 version 的更新與撤回都被拒，使用者的內容保留
            var id = first.GetProperty("id").GetInt32();
            var edited = await user.PutAsJsonAsync($"/api/v1/Inbox/{id}", new { question = "問題？", answer = "使用者改過", version = first.GetProperty("version").GetString() });
            Assert.Equal(HttpStatusCode.OK, edited.StatusCode);
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "hook 想蓋", baseVersion = first.GetProperty("version").GetString() })).StatusCode);
            Assert.Equal(HttpStatusCode.Conflict, (await hook.DeleteAsync($"/api/v1/Inbox/by-source?ref=q&version={first.GetProperty("version").GetString()}")).StatusCode);
            var latest = await Body(await hook.GetAsync("/api/v1/Inbox/by-source?ref=q"));
            Assert.Equal("使用者改過", latest.GetProperty("answer").GetString());

            // 重新讀取最新 version 後才能更新
            var ok = await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "合併後", baseVersion = latest.GetProperty("version").GetString() });
            Assert.Equal(HttpStatusCode.OK, ok.StatusCode);

            // 題目被使用者刪除後：帶基準的更新不會重建
            await user.DeleteAsync($"/api/v1/Inbox/{id}");
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "q", question = "問題？", answer = "想重建", baseVersion = latest.GetProperty("version").GetString() })).StatusCode);
        }

        [Fact]
        public void Revision_zero_survives_inserts_because_the_model_has_no_default_value_for_it()
        {
            // 資料庫的欄位預設值是 1：模型若設了 HasDefaultValue(1)，EF 會把 revision 0 當成沒填，真實資料庫存成 1（測試用的資料庫不會發現）
            var property = _factory.WithDbAsync(db => Task.FromResult(db.Model.FindEntityType(typeof(WorkspaceNote))!.FindProperty(nameof(WorkspaceNote.Revision))!.TryGetDefaultValue(out _))).GetAwaiter().GetResult();
            Assert.False(property);
        }

        [Fact]
        public async Task A_missing_note_goes_to_staging_first_and_only_becomes_official_when_the_user_applies()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var user = Login();

            // 沒有這篇：先進暫存區（revision 0、isNew），不是正式筆記
            var created = await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "# 新筆記\n暫存內容", tags = new[] { "自動" } });
            Assert.Equal(HttpStatusCode.Created, created.StatusCode);
            var note = await Body(created);
            var id = note.GetProperty("id").GetInt32();
            Assert.Equal(0, note.GetProperty("revision").GetInt32());
            Assert.True(note.GetProperty("isNew").GetBoolean());
            Assert.True(note.GetProperty("hasPending").GetBoolean());
            Assert.Equal("", note.GetProperty("content").GetString());
            Assert.Equal("# 新筆記\n暫存內容", note.GetProperty("pending").GetProperty("content").GetString());
            Assert.Equal(0, note.GetProperty("pending").GetProperty("baseRevision").GetInt32());

            // 讀得到（hook 取回最新狀態用），標示為新筆記；還不能被其他筆記引用
            var row = (await Body(await hook.GetAsync("/api/v1/Note"))).EnumerateArray().Single();
            Assert.True(row.GetProperty("isNew").GetBoolean());
            var referrer = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "引用者", content = "看 [[新筆記]]" }));
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note/{referrer.GetProperty("id").GetInt32()}"))).GetProperty("references").EnumerateArray());

            // 同樣的內容重送（不帶基準）視為已完成；不同內容不帶基準 400；帶 0 才能更新
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "# 新筆記\n暫存內容" })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "改過" })).StatusCode);
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "改過", baseRevision = 1 })).StatusCode);
            var updated = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "改過", baseRevision = 0 }));
            Assert.Equal(2, updated.GetProperty("pending").GetProperty("sequence").GetInt32());
            Assert.Equal(0, updated.GetProperty("revision").GetInt32());

            // 撤回：從來沒有正式版，整篇移除（草稿與標籤不留殘骸）
            Assert.Equal(HttpStatusCode.OK, (await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=new%2Fa")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync("/api/v1/Note/by-source?key=new%2Fa")).StatusCode);
            Assert.Equal(1, await _factory.WithDbAsync(db => db.WorkspaceNote.CountAsync())); // 只剩「引用者」

            // 重新放進暫存；使用者捨棄 → 同樣整篇移除
            var again = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "第二次" }));
            Assert.Equal(HttpStatusCode.OK, (await user.DeleteAsync($"/api/v1/Note/{again.GetProperty("id").GetInt32()}/pending")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync("/api/v1/Note/by-source?key=new%2Fa")).StatusCode);

            // 第三次放進暫存，使用者套用 → 才成為正式版第 1 版，內容與標籤都在
            var third = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "最後的內容", tags = new[] { "自動" } }));
            var applied = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{third.GetProperty("id").GetInt32()}/pending/apply", new { version = third.GetProperty("version").GetString() }));
            Assert.Equal(1, applied.GetProperty("revision").GetInt32());
            Assert.False(applied.GetProperty("isNew").GetBoolean());
            Assert.False(applied.GetProperty("hasPending").GetBoolean());
            Assert.Equal("最後的內容", applied.GetProperty("content").GetString());
            Assert.Equal(new[] { "自動" }, applied.GetProperty("tags").EnumerateArray().Select(x => x.GetString()).ToArray());
            // 之後更新以第 1 版為基準
            Assert.Equal(HttpStatusCode.Conflict, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "舊基準", baseRevision = 0 })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "new/a", title = "新筆記", content = "新基準", baseRevision = 1 })).StatusCode);
        }

        [Fact]
        public async Task Every_official_version_is_kept_like_git_and_can_be_read_compared_and_restored()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var user = Login();

            // v1：使用者建立；v2：使用者儲存；v3：套用 Draft（來源是權杖名稱）
            var created = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "歷史", content = "第一版", sourceKey = "h" }));
            var id = created.GetProperty("id").GetInt32();
            var v2 = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "歷史", content = "第二版", version = created.GetProperty("version").GetString() }));
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "h", title = "歷史", content = "第三版（Draft）", baseRevision = 2 }));
            var v3 = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = v2.GetProperty("version").GetString() }));
            Assert.Equal(3, v3.GetProperty("revision").GetInt32());

            // 歷史：由新到舊，每一版都在，標明誰讓它成為正式版；Draft（還不是正式版）不在裡面
            var log = (await Body(await hook.GetAsync($"/api/v1/Note/{id}/revisions"))).EnumerateArray().ToList();
            Assert.Equal(new[] { 3, 2, 1 }, log.Select(r => r.GetProperty("revision").GetInt32()).ToArray());
            Assert.Equal(new[] { "apply", "edit", "create" }, log.Select(r => r.GetProperty("kind").GetString()).ToArray());
            Assert.Equal(new[] { "hook", "web", "web" }, log.Select(r => r.GetProperty("source").GetString()).ToArray());
            Assert.Equal(new[] { true, false, false }, log.Select(r => r.GetProperty("isCurrent").GetBoolean()).ToArray());
            Assert.All(log, r => Assert.Equal(JsonValueKind.Null, r.GetProperty("content").ValueKind));

            // 讀舊版：內容一字不差；不存在的版本 404
            Assert.Equal("第一版", (await Body(await hook.GetAsync($"/api/v1/Note/{id}/revisions/1"))).GetProperty("content").GetString());
            Assert.Equal("第三版（Draft）", (await Body(await hook.GetAsync($"/api/v1/Note/{id}/revisions/3"))).GetProperty("content").GetString());
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync($"/api/v1/Note/{id}/revisions/9")).StatusCode);

            // 還原：像 git revert，用舊內容產生新的正式版 v4（歷史不被改寫）；舊 version 不能還原
            Assert.Equal(HttpStatusCode.Conflict, (await user.PostAsJsonAsync($"/api/v1/Note/{id}/revisions/1/restore", new { version = v2.GetProperty("version").GetString() })).StatusCode);
            var restored = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{id}/revisions/1/restore", new { version = v3.GetProperty("version").GetString() }));
            Assert.Equal(4, restored.GetProperty("revision").GetInt32());
            Assert.Equal("第一版", restored.GetProperty("content").GetString());
            var log2 = (await Body(await user.GetAsync($"/api/v1/Note/{id}/revisions"))).EnumerateArray().ToList();
            Assert.Equal(new[] { 4, 3, 2, 1 }, log2.Select(r => r.GetProperty("revision").GetInt32()).ToArray());
            Assert.Equal("restore", log2[0].GetProperty("kind").GetString());
            Assert.Equal("第二版", (await Body(await user.GetAsync($"/api/v1/Note/{id}/revisions/2"))).GetProperty("content").GetString());

            // 內容已經相同就什麼都不做；權杖不能還原（只有登入的使用者）
            Assert.Equal(4, (await Body(await user.PostAsJsonAsync($"/api/v1/Note/{id}/revisions/1/restore", new { version = restored.GetProperty("version").GetString() }))).GetProperty("revision").GetInt32());
            Assert.Equal(HttpStatusCode.Unauthorized, (await hook.PostAsJsonAsync($"/api/v1/Note/{id}/revisions/2/restore", new { version = restored.GetProperty("version").GetString() })).StatusCode);

            // 刪除筆記，歷史一起移除
            await user.DeleteAsync($"/api/v1/Note/{id}");
            Assert.Equal(0, await _factory.WithDbAsync(db => db.WorkspaceNoteRevision.CountAsync()));
        }

        [Fact]
        public async Task A_note_that_started_as_a_draft_gets_history_only_from_the_moment_it_becomes_official()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var user = Login();
            var staged = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "d", title = "草稿起家", content = "Draft 內容" }));
            var id = staged.GetProperty("id").GetInt32();

            // 只有 Draft：還沒有任何正式版，歷史是空的（Draft 不算版本）
            Assert.Empty((await Body(await user.GetAsync($"/api/v1/Note/{id}/revisions"))).EnumerateArray());

            var applied = await Body(await user.PostAsJsonAsync($"/api/v1/Note/{id}/pending/apply", new { version = staged.GetProperty("version").GetString() }));
            var log = (await Body(await user.GetAsync($"/api/v1/Note/{id}/revisions"))).EnumerateArray().ToList();
            var first = Assert.Single(log);
            Assert.Equal((1, "apply", "hook"), (first.GetProperty("revision").GetInt32(), first.GetProperty("kind").GetString(), first.GetProperty("source").GetString()));
            Assert.Equal(1, applied.GetProperty("revision").GetInt32());
        }

        [Fact]
        public async Task History_keeps_only_the_most_recent_versions()
        {
            var user = Login();
            var note = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "很多版", content = "v1" }));
            var id = note.GetProperty("id").GetInt32();
            var version = note.GetProperty("version").GetString();
            for (var n = 2; n <= RAG.Notes.NoteService.MaxRevisions + 5; n++)
            {
                var saved = await Body(await user.PutAsJsonAsync($"/api/v1/Note/{id}", new { title = "很多版", content = $"v{n}", version }));
                version = saved.GetProperty("version").GetString();
            }

            var log = (await Body(await user.GetAsync($"/api/v1/Note/{id}/revisions"))).EnumerateArray().Select(r => r.GetProperty("revision").GetInt32()).ToList();
            Assert.Equal(RAG.Notes.NoteService.MaxRevisions, log.Count);
            Assert.Equal(RAG.Notes.NoteService.MaxRevisions + 5, log.First());
            Assert.Equal(6, log.Last()); // 最舊的 5 版已被清掉
            Assert.Equal(HttpStatusCode.NotFound, (await user.GetAsync($"/api/v1/Note/{id}/revisions/1")).StatusCode);
        }

        [Fact]
        public async Task Reading_qa_and_writing_qa_drafts_are_separate_token_scopes()
        {
            var user = Login();
            var reader = await TokenAsync("draft-reader", new[] { "inbox.read" });
            var writer = await TokenAsync("draft-writer", new[] { "inbox.write" });
            var qaReader = await TokenAsync("qa-reader", new[] { "question.read" });
            var notesOnly = await TokenAsync("notes-only", new[] { "note.read" });

            var first = await Body(await writer.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "scope", question = "權限分開？", answer = "是" }));

            // inbox.read：能讀暫存問答（清單與單題，含 version），但不能新增、更新或撤回
            var listed = (await Body(await reader.GetAsync("/api/v1/Inbox/mine"))).EnumerateArray().ToList();
            Assert.Equal(first.GetProperty("version").GetString(), Assert.Single(listed).GetProperty("version").GetString());
            Assert.Equal(HttpStatusCode.OK, (await reader.GetAsync("/api/v1/Inbox/by-source?ref=scope")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "x", question = "q", answer = "a" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.DeleteAsync("/api/v1/Inbox/by-source?ref=scope")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await reader.GetAsync("/api/v1/Question")).StatusCode); // 讀暫存 ≠ 讀正式 Q&A

            // inbox.write：寫入的人更新前要先讀到最新狀態，所以一樣讀得到（既有權杖不受影響）
            Assert.Equal(HttpStatusCode.OK, (await writer.GetAsync("/api/v1/Inbox/mine")).StatusCode);

            // question.read：只讀正式 Q&A 清單；碰不到暫存問答，也不能新增、修改、刪除
            Assert.Equal(HttpStatusCode.OK, (await qaReader.GetAsync("/api/v1/Question")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await qaReader.GetAsync("/api/v1/Inbox/mine")).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await qaReader.PostAsJsonAsync("/api/v1/Question", new { qaItemTypeID = 1, question = "q", answer = "a", status = "Verified" })).StatusCode);
            Assert.Equal(HttpStatusCode.Unauthorized, (await qaReader.DeleteAsync("/api/v1/Question/1")).StatusCode);

            // 沒有相關權限的權杖：都不行；登入的使用者不受權限限制
            Assert.Equal(HttpStatusCode.Forbidden, (await notesOnly.GetAsync("/api/v1/Inbox/mine")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await notesOnly.GetAsync("/api/v1/Question")).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await user.GetAsync("/api/v1/Question")).StatusCode);

            // 建立權杖時可以選這兩個新權限；亂寫的權限仍被拒絕
            var created = await user.PostAsJsonAsync("/api/v1/ApiToken", new { name = "all-read", scopes = new[] { "question.read", "inbox.read", "note.read", "knowledge.search" } });
            Assert.Equal(HttpStatusCode.OK, created.StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await user.PostAsJsonAsync("/api/v1/ApiToken", new { name = "bad", scopes = new[] { "question.write" } })).StatusCode);
        }

        [Fact]
        public async Task Reading_notes_is_split_into_formal_and_draft_scopes()
        {
            var user = Login();
            var writer = await TokenAsync("writer", AllScopes);
            var formal = await TokenAsync("formal-reader", new[] { "note.read" });
            var withDrafts = await TokenAsync("draft-reader", new[] { "note.read", "note.draft.read" });
            var draftOnlyScope = await TokenAsync("draft-scope-only", new[] { "note.draft.read" });

            // A：有正式版 + 一份 Draft；B：只有 Draft（新筆記）
            var a = await Body(await user.PostAsJsonAsync("/api/v1/Note", new { title = "A 正式", content = "正式內容", sourceKey = "a" }));
            var aId = a.GetProperty("id").GetInt32();
            await writer.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "A 正式", content = "Draft 內容", baseRevision = 1 });
            var b = await Body(await writer.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "b", title = "B 草稿", content = "只有 Draft" }));
            var bId = b.GetProperty("id").GetInt32();

            // 只有 note.read：只看得到正式版；Draft 與只有 Draft 的新筆記都像不存在
            var rows = (await Body(await formal.GetAsync("/api/v1/Note"))).EnumerateArray().ToList();
            var row = Assert.Single(rows);
            Assert.Equal("A 正式", row.GetProperty("title").GetString());
            Assert.False(row.GetProperty("hasPending").GetBoolean());
            var aFormal = await Body(await formal.GetAsync($"/api/v1/Note/{aId}"));
            Assert.Equal("正式內容", aFormal.GetProperty("content").GetString());
            Assert.Equal(JsonValueKind.Null, aFormal.GetProperty("pending").ValueKind);
            Assert.False(aFormal.GetProperty("hasPending").GetBoolean());
            Assert.Equal(JsonValueKind.Null, (await Body(await formal.GetAsync("/api/v1/Note/by-source?key=a"))).GetProperty("pending").ValueKind);
            Assert.Equal(HttpStatusCode.NotFound, (await formal.GetAsync($"/api/v1/Note/{bId}")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await formal.GetAsync("/api/v1/Note/by-source?key=b")).StatusCode);
            Assert.Equal(HttpStatusCode.NotFound, (await formal.GetAsync($"/api/v1/Note/{bId}/revisions")).StatusCode);
            Assert.Single((await Body(await formal.GetAsync($"/api/v1/Note/{aId}/revisions"))).EnumerateArray()); // 版本歷史本來就只有正式版

            // note.read + note.draft.read：Draft 也讀得到
            foreach (var client in new[] { withDrafts, writer, user })
            {
                var all = (await Body(await client.GetAsync("/api/v1/Note"))).EnumerateArray().ToList();
                Assert.Equal(2, all.Count);
                var aFull = await Body(await client.GetAsync($"/api/v1/Note/{aId}"));
                Assert.Equal("Draft 內容", aFull.GetProperty("pending").GetProperty("content").GetString());
                Assert.True((await Body(await client.GetAsync($"/api/v1/Note/{bId}"))).GetProperty("isNew").GetBoolean());
            }

            // note.draft.read 一定要搭配 note.read；單獨拿著沒有用；唯讀的 Draft 權限也不能寫
            Assert.Equal(HttpStatusCode.Forbidden, (await draftOnlyScope.GetAsync("/api/v1/Note")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await withDrafts.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "a", title = "t", content = "c", baseRevision = 1 })).StatusCode);
        }
    }
}
