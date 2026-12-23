using RAG.Tests.Infrastructure;
using System.Net;
using System.Net.Http.Json;

namespace RAG.Tests.Authentication
{
    /// <summary>
    /// User A 以猜測的 ID 存取 User B 的資源：一律 404（與不存在相同），且不得執行 mutation
    /// </summary>
    public class OwnershipIsolationTests : IClassFixture<RagApiFactory>, IAsyncLifetime
    {
        private readonly RagApiFactory _factory;
        private readonly HttpClient _clientA;

        public OwnershipIsolationTests(RagApiFactory factory)
        {
            _factory = factory;
            _clientA = factory.CreateClientWithToken(TestTokens.Create(factory.SecretKey, subject: SeedData.UserA.ToString()));
        }

        public Task InitializeAsync() => SeedData.ResetAsync(_factory);

        public Task DisposeAsync() => Task.CompletedTask;

        // ---------- User ----------

        [Fact]
        public async Task Cannot_read_other_user()
        {
            var response = await _clientA.GetAsync($"/api/v1/User/{SeedData.UserB}");

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
        }

        [Fact]
        public async Task Cannot_update_other_user()
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/User", new
            {
                ID = SeedData.UserB, Account = "hacked", Password = "hacked", NameZh = "hacked", Manage = "admin"
            });

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            var userB = await SeedData.GetUserAsync(_factory, SeedData.UserB);
            Assert.Equal("userB", userB!.Account);
            Assert.Equal("passB", userB.Password);
        }

        [Fact]
        public async Task Cannot_delete_other_user()
        {
            var response = await _clientA.DeleteAsync($"/api/v1/User/{SeedData.UserB}");

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            Assert.NotNull(await SeedData.GetUserAsync(_factory, SeedData.UserB));
        }

        [Fact]
        public async Task Can_update_self_but_not_escalate_privilege_fields()
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/User", new
            {
                ID = SeedData.UserA, Account = SeedData.UserAAccount, CurrentPassword = SeedData.UserAPassword, Password = "newpass", NameZh = "A2", Manage = "admin", IsActive = false
            });

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var userA = await SeedData.GetUserAsync(_factory, SeedData.UserA);
            // 密碼以雜湊儲存（不可是明文），且能以新密碼驗證
            Assert.NotEqual("newpass", userA!.Password);
            Assert.True(new RAG.Authentication.Pbkdf2PasswordHasher().Verify("newpass", userA.Password, out _));
            Assert.Equal("free", userA.Manage);
            Assert.True(userA.IsActive);
        }

        /// <summary>
        /// 當前密碼不對、或改密碼卻沒附當前密碼：一律 400，而且名稱和密碼都不能被改
        /// </summary>
        [Theory]
        [InlineData("wrong", "newpass")]
        [InlineData("wrong", "wrong")]
        [InlineData(null, "newpass")]
        [InlineData("", "newpass")]
        public async Task Cannot_update_self_without_correct_current_password(string? currentPassword, string password)
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/User", new
            {
                ID = SeedData.UserA, Account = SeedData.UserAAccount, CurrentPassword = currentPassword, Password = password, NameZh = "A2", Manage = "free"
            });

            Assert.Equal(HttpStatusCode.BadRequest, response.StatusCode);
            Assert.Contains("當前密碼不正確", await response.Content.ReadAsStringAsync());
            var userA = await SeedData.GetUserAsync(_factory, SeedData.UserA);
            Assert.Equal("A", userA!.NameZh);
            Assert.True(new RAG.Authentication.Pbkdf2PasswordHasher().Verify(SeedData.UserAPassword, userA.Password, out _));
        }

        /// <summary>
        /// 超過 128 字的密碼登入時一定驗證失敗，所以不能讓使用者換成這種密碼
        /// </summary>
        [Fact]
        public async Task Cannot_change_password_to_one_that_can_never_log_in()
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/User", new
            {
                ID = SeedData.UserA, Account = SeedData.UserAAccount, CurrentPassword = SeedData.UserAPassword, Password = new string('x', 129), NameZh = "A2", Manage = "free"
            });

            Assert.Equal(HttpStatusCode.BadRequest, response.StatusCode);
            var userA = await SeedData.GetUserAsync(_factory, SeedData.UserA);
            Assert.True(new RAG.Authentication.Pbkdf2PasswordHasher().Verify(SeedData.UserAPassword, userA!.Password, out _));
        }

        /// <summary>
        /// 只改名稱：密碼維持不變。沒有 CurrentPassword 的舊版前端把當前密碼放在 Password，也要能用
        /// </summary>
        [Theory]
        [InlineData(SeedData.UserAPassword)]
        [InlineData(null)]
        public async Task Can_rename_self_and_keep_password(string? currentPassword)
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/User", new
            {
                ID = SeedData.UserA, Account = SeedData.UserAAccount, CurrentPassword = currentPassword, Password = SeedData.UserAPassword, NameZh = "A2", Manage = "free"
            });

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var userA = await SeedData.GetUserAsync(_factory, SeedData.UserA);
            Assert.Equal("A2", userA!.NameZh);
            Assert.True(new RAG.Authentication.Pbkdf2PasswordHasher().Verify(SeedData.UserAPassword, userA.Password, out _));
        }

        // ---------- Chat / ChatLog ----------

        [Fact]
        public async Task Chat_history_is_scoped_to_caller_and_ignores_query_UserID()
        {
            var response = await _clientA.GetAsync($"/api/v1/Chat?UserID={SeedData.UserB}");

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var chats = await response.Content.ReadFromJsonAsync<List<ChatItem>>();
            Assert.Equal(new[] { SeedData.ChatA.ToString() }, chats!.Select(c => c.ID));
        }

        [Fact]
        public async Task Cannot_read_other_users_chat_log()
        {
            var response = await _clientA.GetAsync($"/api/v1/Chat/{SeedData.ChatB}");

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
        }

        [Fact]
        public async Task Can_read_own_chat_log()
        {
            var response = await _clientA.GetAsync($"/api/v1/Chat/{SeedData.ChatA}");

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var logs = await response.Content.ReadFromJsonAsync<List<Dictionary<string, object>>>();
            Assert.Single(logs!);
        }

        [Fact]
        public async Task Cannot_append_to_other_users_chat()
        {
            // 擁有權檢查在呼叫 RAG Server 之前，因此測試環境無 RAG Server 仍應得到 404 而非 500
            var response = await _clientA.PostAsJsonAsync("/api/v1/Chat", new { Question = "q", ChatID = SeedData.ChatB.ToString(), UserID = SeedData.UserB });

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            Assert.Equal(1, await SeedData.ChatLogCountAsync(_factory, SeedData.ChatB));
        }

        [Fact]
        public async Task Cannot_stream_into_other_users_chat()
        {
            var response = await _clientA.PostAsJsonAsync("/api/v1/Chat/ChatStream", new { Question = "q", ChatID = SeedData.ChatB.ToString() });

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            Assert.Equal(1, await SeedData.ChatLogCountAsync(_factory, SeedData.ChatB));
        }

        [Fact]
        public async Task Cannot_delete_other_users_chat()
        {
            var response = await _clientA.DeleteAsync($"/api/v1/Chat/{SeedData.ChatB}");

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            Assert.True(await SeedData.ChatExistsAsync(_factory, SeedData.ChatB));
            Assert.Equal(1, await SeedData.ChatLogCountAsync(_factory, SeedData.ChatB));
        }

        [Fact]
        public async Task Can_delete_own_chat_with_logs()
        {
            var response = await _clientA.DeleteAsync($"/api/v1/Chat/{SeedData.ChatA}");

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            Assert.False(await SeedData.ChatExistsAsync(_factory, SeedData.ChatA));
            Assert.Equal(0, await SeedData.ChatLogCountAsync(_factory, SeedData.ChatA));
        }

        // ---------- Question ----------

        [Theory]
        [InlineData("/api/v1/Question?Type=0&UserID=2")]
        [InlineData("/api/v1/Question?Type=1&Id=1&UserID=2")]
        public async Task Question_list_is_scoped_to_caller_and_ignores_query_UserID(string url)
        {
            var response = await _clientA.GetAsync(url);

            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var questions = await response.Content.ReadFromJsonAsync<List<QuestionItem>>();
            Assert.Equal(new[] { SeedData.QuestionA }, questions!.Select(q => q.ID));
        }

        [Fact]
        public async Task Cannot_update_other_users_question()
        {
            var response = await _clientA.PutAsJsonAsync("/api/v1/Question", new
            {
                ID = SeedData.QuestionB, QaItemTypeID = SeedData.QaItemType, UserID = SeedData.UserB, Question = "hacked", Answer = "hacked"
            });

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            var question = await SeedData.GetQuestionAsync(_factory, SeedData.QuestionB);
            Assert.Equal("question-b", question!.Question);
            Assert.Equal(SeedData.UserB, question.UserID);
        }

        [Fact]
        public async Task Cannot_delete_other_users_question()
        {
            var response = await _clientA.DeleteAsync($"/api/v1/Question/{SeedData.QuestionB}");

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
            Assert.NotNull(await SeedData.GetQuestionAsync(_factory, SeedData.QuestionB));
        }

        // ---------- 一致的安全語意：非本人 = 不存在 ----------

        [Theory]
        [InlineData("GET", "/api/v1/User/999")]
        [InlineData("DELETE", "/api/v1/User/999")]
        [InlineData("GET", "/api/v1/Chat/999")]
        [InlineData("DELETE", "/api/v1/Chat/999")]
        [InlineData("DELETE", "/api/v1/Question/999")]
        public async Task Nonexistent_resource_returns_same_404_as_foreign_resource(string method, string url)
        {
            var response = await _clientA.SendAsync(new HttpRequestMessage(new HttpMethod(method), url));

            Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
        }

        private sealed record ChatItem(string ID, string Name);

        private sealed record QuestionItem(int ID, int UserID);
    }
}
