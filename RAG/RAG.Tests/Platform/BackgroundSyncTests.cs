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
            var updated = await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "repo:Order.Submit", question = "訂單送出前要檢查什麼？", answer = "檢查庫存、會員狀態與額度。" });
            Assert.Equal(HttpStatusCode.OK, updated.StatusCode);
            var after = await Body(updated);
            Assert.Equal(id, after.GetProperty("id").GetInt32());
            Assert.Equal("檢查庫存、會員狀態與額度。", after.GetProperty("answer").GetString());
            Assert.NotEqual(draft.GetProperty("version").GetString(), after.GetProperty("version").GetString());
            Assert.Equal("hook", after.GetProperty("source").GetString());

            // 完全相同的內容重送：沒有變動（版本不變）
            var same = await Body(await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "repo:Order.Submit", question = "訂單送出前要檢查什麼？", answer = "檢查庫存、會員狀態與額度。" }));
            Assert.Equal(after.GetProperty("version").GetString(), same.GetProperty("version").GetString());
            Assert.Equal(1, await _factory.WithDbAsync(db => db.KnowledgeDraft.CountAsync()));

            // 查得回來；從沒送過的識別是 404
            Assert.Equal(id, (await Body(await hook.GetAsync("/api/v1/Inbox/by-source?ref=repo%3AOrder.Submit"))).GetProperty("id").GetInt32());
            Assert.Equal(HttpStatusCode.NotFound, (await hook.GetAsync("/api/v1/Inbox/by-source?ref=none")).StatusCode);

            // 整個流程沒有碰到向量服務
            Assert.Empty(_factory.RagGateway.Calls);
        }

        [Fact]
        public async Task A_draft_can_be_withdrawn_but_only_by_the_source_that_created_it_and_only_while_pending()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();

            await hook.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k1", question = "問題一？", answer = "答案一" });
            await other.PutAsJsonAsync("/api/v1/Inbox/by-source", new { sourceRef = "k1", question = "別把權杖的同識別？", answer = "答案" });
            var mine = await Body(await user.PostAsJsonAsync("/api/v1/Inbox", new { question = "使用者自己放的？", answer = "x", sourceRef = "k1" }));

            // 撤回：只刪自己的那一題；別的權杖與使用者自己的同一個識別完全不受影響
            Assert.Equal(HttpStatusCode.NoContent, (await hook.DeleteAsync("/api/v1/Inbox/by-source?ref=k1")).StatusCode);
            var left = await _factory.WithDbAsync(db => db.KnowledgeDraft.AsNoTracking().OrderBy(d => d.ID).Select(d => d.Source + ":" + d.Question).ToListAsync());
            Assert.Equal(new[] { "other:別把權杖的同識別？", "web:使用者自己放的？" }, left);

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
        public async Task A_token_can_retract_only_the_staged_note_version_it_wrote_itself()
        {
            var hook = await TokenAsync("hook", AllScopes);
            var other = await TokenAsync("other", AllScopes);
            var user = Login();
            var note = await Body(await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "正式" }));
            var id = note.GetProperty("id").GetInt32();

            // 自己寫入的暫存版本：可以撤回，正式版不動
            await hook.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "暫存一" });
            var retracted = await Body(await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n"));
            Assert.False(retracted.GetProperty("hasPending").GetBoolean());
            Assert.Equal("正式", retracted.GetProperty("content").GetString());
            Assert.Equal(1, retracted.GetProperty("revision").GetInt32());

            // 沒有暫存時：視為完成
            Assert.Equal(HttpStatusCode.OK, (await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n")).StatusCode);

            // 別的權杖寫的、或使用者在網頁編輯過的暫存版本：不能撤回，也不會被動到
            await other.PutAsJsonAsync("/api/v1/Note/by-source", new { sourceKey = "n", title = "T", content = "別人的暫存" });
            Assert.Equal(HttpStatusCode.Conflict, (await hook.DeleteAsync("/api/v1/Note/by-source/pending?key=n")).StatusCode);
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
    }
}
