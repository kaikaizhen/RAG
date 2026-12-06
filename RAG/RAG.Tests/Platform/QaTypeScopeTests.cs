using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.Tests.Infrastructure;
using System.Net;
using System.Net.Http.Json;
using System.Text.Json;

namespace RAG.Tests.Platform
{
    /// <summary>
    /// 問題種類（與細項）屬於 Workspace：每個空間各自一份，不互相看見、不共用；
    /// 問題與暫存區草稿只能使用「目前這個空間」自己的細項
    /// </summary>
    public class QaTypeScopeTests : IClassFixture<RagApiFactory>, IAsyncLifetime
    {
        private const int Space1 = SeedData.DefaultSpace;
        private const int Space2 = 2;
        private const int UserViewer = 5;

        private readonly RagApiFactory _factory;

        public QaTypeScopeTests(RagApiFactory factory) => _factory = factory;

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

        private HttpClient Login(int userId, int space)
        {
            var client = _factory.CreateClientWithToken(TestTokens.Create(_factory.SecretKey, subject: userId.ToString()));
            client.DefaultRequestHeaders.Add("X-Space-Id", space.ToString());
            return client;
        }

        private static async Task<JsonElement> Body(HttpResponseMessage response) => await response.Content.ReadFromJsonAsync<JsonElement>();

        private static string[] Names(JsonElement list) => list.EnumerateArray().Select(e => e.GetProperty("nameZh").GetString()!).OrderBy(n => n, StringComparer.Ordinal).ToArray();

        private async Task<(int TypeId, int ItemId)> CreateTypeAndItemAsync(HttpClient client, string type, string item)
        {
            Assert.Equal(HttpStatusCode.OK, (await client.PostAsJsonAsync("/api/v1/QaType", new { nameZh = type })).StatusCode);
            var typeId = (await Body(await client.GetAsync("/api/v1/QaType"))).EnumerateArray().Single(t => t.GetProperty("nameZh").GetString() == type).GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.OK, (await client.PostAsJsonAsync("/api/v1/QaTypeItem", new { qaTypeID = typeId, nameZh = item })).StatusCode);
            var itemId = (await Body(await client.GetAsync("/api/v1/QaTypeItem"))).EnumerateArray().Single(t => t.GetProperty("nameZh").GetString() == item).GetProperty("id").GetInt32();
            return (typeId, itemId);
        }

        [Fact]
        public async Task Each_workspace_sees_only_its_own_types_and_items()
        {
            var one = Login(SeedData.UserA, Space1);
            var two = Login(SeedData.UserA, Space2);
            await CreateTypeAndItemAsync(two, "空間二專用類別", "空間二專用細項");

            // 空間一原本的種子種類只在空間一；空間二新建的只在空間二
            Assert.Equal(new[] { "類別" }, Names(await Body(await one.GetAsync("/api/v1/QaType"))));
            Assert.Equal(new[] { "細項" }, Names(await Body(await one.GetAsync("/api/v1/QaTypeItem"))));
            Assert.Equal(new[] { "空間二專用類別" }, Names(await Body(await two.GetAsync("/api/v1/QaType"))));
            Assert.Equal(new[] { "空間二專用細項" }, Names(await Body(await two.GetAsync("/api/v1/QaTypeItem"))));

            // 不同空間可以有同名的種類，彼此獨立
            await CreateTypeAndItemAsync(one, "共同名稱", "共同細項");
            await CreateTypeAndItemAsync(two, "共同名稱", "共同細項");
            var typesOne = await Body(await one.GetAsync("/api/v1/QaType"));
            var typesTwo = await Body(await two.GetAsync("/api/v1/QaType"));
            Assert.NotEqual(
                typesOne.EnumerateArray().Single(t => t.GetProperty("nameZh").GetString() == "共同名稱").GetProperty("id").GetInt32(),
                typesTwo.EnumerateArray().Single(t => t.GetProperty("nameZh").GetString() == "共同名稱").GetProperty("id").GetInt32());

            // 不是該空間的成員：連列表都不行
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(SeedData.UserB, Space2).GetAsync("/api/v1/QaType")).StatusCode);
        }

        [Fact]
        public async Task Another_workspaces_types_cannot_be_read_changed_or_deleted()
        {
            var two = Login(SeedData.UserA, Space2);
            var (typeIdTwo, itemIdTwo) = await CreateTypeAndItemAsync(two, "二的類別", "二的細項");
            var one = Login(SeedData.UserA, Space1);

            // 空間一不能改、不能刪空間二的種類與細項（視為不存在）
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PutAsJsonAsync("/api/v1/QaType", new { id = typeIdTwo, nameZh = "偷改", isActive = true })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await one.DeleteAsync($"/api/v1/QaType/{typeIdTwo}")).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PutAsJsonAsync("/api/v1/QaTypeItem", new { id = itemIdTwo, qaTypeID = typeIdTwo, nameZh = "偷改", isActive = true })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await one.DeleteAsync($"/api/v1/QaTypeItem/{itemIdTwo}")).StatusCode);

            // 不能把細項放進別的空間的種類底下；也不能把自己的細項搬進別人的種類
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync("/api/v1/QaTypeItem", new { qaTypeID = typeIdTwo, nameZh = "塞進去" })).StatusCode);
            var (_, itemOne) = await CreateTypeAndItemAsync(one, "一的類別", "一的細項");
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PutAsJsonAsync("/api/v1/QaTypeItem", new { id = itemOne, qaTypeID = typeIdTwo, nameZh = "一的細項", isActive = true })).StatusCode);

            // 空間二的資料沒有被動到
            Assert.Equal(new[] { "二的類別" }, Names(await Body(await two.GetAsync("/api/v1/QaType"))));
            Assert.Equal(new[] { "二的細項" }, Names(await Body(await two.GetAsync("/api/v1/QaTypeItem"))));
            Assert.Equal(1, await _factory.WithDbAsync(db => db.QaType.CountAsync(t => t.SpaceID == Space2)));
            Assert.Equal(2, await _factory.WithDbAsync(db => db.QaType.CountAsync(t => t.SpaceID == Space1)));
        }

        [Fact]
        public async Task Questions_and_drafts_only_accept_the_current_workspaces_items()
        {
            var one = Login(SeedData.UserA, Space1);
            var two = Login(SeedData.UserA, Space2);
            var (_, itemTwo) = await CreateTypeAndItemAsync(two, "二的類別", "二的細項");

            // 用別的空間的細項建立／修改問題 → 400，什麼都不會被寫入或向量化
            var before = _factory.RagGateway.Calls.Count;
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync("/api/v1/Question", new { qaItemTypeID = itemTwo, question = "跨空間", answer = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PutAsJsonAsync("/api/v1/Question", new { id = SeedData.QuestionA, qaItemTypeID = itemTwo, question = "改", answer = "改" })).StatusCode);
            Assert.Equal(before, _factory.RagGateway.Calls.Count);
            Assert.False(await _factory.WithDbAsync(db => db.Questions.AnyAsync(q => q.Question == "跨空間")));

            // 暫存區草稿的建議種類同理；接受草稿時也不能指定別的空間的細項
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync("/api/v1/Inbox", new { question = "q?", answer = "a", qaItemTypeID = itemTwo })).StatusCode);
            var draft = await Body(await one.PostAsJsonAsync("/api/v1/Inbox", new { question = "可以的", answer = "a" }));
            Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync($"/api/v1/Inbox/{draft.GetProperty("id").GetInt32()}/accept", new { qaItemTypeID = itemTwo })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await one.PostAsJsonAsync($"/api/v1/Inbox/{draft.GetProperty("id").GetInt32()}/accept", new { qaItemTypeID = SeedData.QaItemType })).StatusCode);

            // 自己空間的細項沒問題
            Assert.Equal(HttpStatusCode.OK, (await two.PostAsJsonAsync("/api/v1/Question", new { qaItemTypeID = itemTwo, question = "本空間", answer = "x" })).StatusCode);
        }

        [Fact]
        public async Task Readable_types_list_every_readable_workspaces_types_with_their_space()
        {
            var one = Login(SeedData.UserA, Space1);
            var two = Login(SeedData.UserA, Space2);
            await CreateTypeAndItemAsync(two, "空間二類別", "空間二細項");

            // 從空間一看：兩個空間的種類都在，每個都標明屬於哪個空間；目前的空間排最前面
            var fromOne = (await Body(await one.GetAsync("/api/v1/QaType/readable"))).EnumerateArray().ToList();
            Assert.Equal(new[] { "類別", "空間二類別" }, fromOne.Select(t => t.GetProperty("nameZh").GetString()!).ToArray());
            Assert.Equal(new[] { Space1, Space2 }, fromOne.Select(t => t.GetProperty("spaceID").GetInt32()).ToArray());
            Assert.Equal(new[] { "預設空間", "Team 2" }, fromOne.Select(t => t.GetProperty("spaceName").GetString()!).ToArray());
            Assert.Equal(new[] { true, false }, fromOne.Select(t => t.GetProperty("isCurrentSpace").GetBoolean()).ToArray());

            // 從空間二看：順序以「目前的空間」為準
            var fromTwo = (await Body(await two.GetAsync("/api/v1/QaType/readable"))).EnumerateArray().ToList();
            Assert.Equal(new[] { Space2, Space1 }, fromTwo.Select(t => t.GetProperty("spaceID").GetInt32()).ToArray());
            Assert.True(fromTwo[0].GetProperty("isCurrentSpace").GetBoolean());

            // 只列出自己可讀的空間：唯讀成員只在空間一；不是成員的看不到空間二
            var viewer = (await Body(await Login(UserViewer, Space1).GetAsync("/api/v1/QaType/readable"))).EnumerateArray().ToList();
            Assert.All(viewer, t => Assert.Equal(Space1, t.GetProperty("spaceID").GetInt32()));
            Assert.Equal(HttpStatusCode.Forbidden, (await Login(SeedData.UserB, Space2).GetAsync("/api/v1/QaType/readable")).StatusCode);
            var userB = (await Body(await Login(SeedData.UserB, Space1).GetAsync("/api/v1/QaType/readable"))).EnumerateArray().ToList();
            Assert.DoesNotContain(userB, t => t.GetProperty("spaceID").GetInt32() == Space2);

            // 停用的種類不列出
            var typeIdTwo = (await Body(await two.GetAsync("/api/v1/QaType"))).EnumerateArray().Single().GetProperty("id").GetInt32();
            Assert.Equal(HttpStatusCode.OK, (await two.PutAsJsonAsync("/api/v1/QaType", new { id = typeIdTwo, nameZh = "空間二類別", isActive = false })).StatusCode);
            Assert.DoesNotContain((await Body(await one.GetAsync("/api/v1/QaType/readable"))).EnumerateArray(), t => t.GetProperty("spaceID").GetInt32() == Space2);
        }

        [Fact]
        public async Task The_type_filter_accepts_one_or_several_ids_and_rejects_anything_else()
        {
            var one = Login(SeedData.UserA, Space1);

            Assert.Equal(HttpStatusCode.OK, (await one.PostAsJsonAsync("/api/v1/Knowledge/search", new { query = "x", type = "1" })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await one.PostAsJsonAsync("/api/v1/Knowledge/search", new { query = "x", type = " 1, 2 ,1", scope = "all" })).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await one.PostAsJsonAsync("/api/v1/Knowledge/search", new { query = "x", type = " , " })).StatusCode);

            foreach (var bad in new[] { "abc", "1;drop", "1,abc", "-1", "0", "1.5", string.Join(",", Enumerable.Range(1, 51)) })
            {
                Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync("/api/v1/Knowledge/search", new { query = "x", type = bad })).StatusCode);
                Assert.Equal(HttpStatusCode.BadRequest, (await one.PostAsJsonAsync("/api/v1/Chat", new { question = "x", type = bad })).StatusCode);
            }
        }

        [Fact]
        public async Task Deleting_a_type_in_use_is_refused_and_read_only_members_cannot_manage_types()
        {
            var one = Login(SeedData.UserA, Space1);
            var viewer = Login(UserViewer, Space1);

            // 仍有問題使用的種類不能刪（只算本空間的問題）
            Assert.Equal(HttpStatusCode.Conflict, (await one.DeleteAsync("/api/v1/QaTypeItem/" + SeedData.QaItemType)).StatusCode);
            Assert.Equal(HttpStatusCode.Conflict, (await one.DeleteAsync("/api/v1/QaType/1")).StatusCode);

            // 唯讀成員看得到、不能新增／修改／刪除
            Assert.Equal(HttpStatusCode.OK, (await viewer.GetAsync("/api/v1/QaType")).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.PostAsJsonAsync("/api/v1/QaType", new { nameZh = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.PostAsJsonAsync("/api/v1/QaTypeItem", new { qaTypeID = 1, nameZh = "x" })).StatusCode);
            Assert.Equal(HttpStatusCode.Forbidden, (await viewer.DeleteAsync("/api/v1/QaType/1")).StatusCode);

            // 沒有被使用的可以刪
            var (typeId, itemId) = await CreateTypeAndItemAsync(one, "可刪的類別", "可刪的細項");
            Assert.Equal(HttpStatusCode.OK, (await one.DeleteAsync($"/api/v1/QaTypeItem/{itemId}")).StatusCode);
            Assert.Equal(HttpStatusCode.OK, (await one.DeleteAsync($"/api/v1/QaType/{typeId}")).StatusCode);
        }
    }
}
