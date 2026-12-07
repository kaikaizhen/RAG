namespace RAG.Authentication.ApiTokens
{
    /// <summary>
    /// 應用程式權杖能做的事。刻意沒有任何「寫入知識庫」的範圍：權杖只能把內容放進暫存區，
    /// 要不要成為正式知識由使用者本人（登入後）審查決定。
    /// </summary>
    public static class ApiTokenScopes
    {
        /// <summary>檢索知識庫（只讀）</summary>
        public const string KnowledgeSearch = "knowledge.search";

        /// <summary>把問答放進暫存區、更新或撤回自己放進去的待審題目（不會進向量資料庫）。也包含讀取暫存問答（更新前要先讀到最新的 version）</summary>
        public const string InboxWrite = "inbox.write";

        /// <summary>只讀暫存區（Draft）的問答：看得到自動更新放進來、仍待審的題目與 version，但不能新增、更新或撤回</summary>
        public const string InboxRead = "inbox.read";

        /// <summary>只讀正式的 Q&amp;A（知識庫裡的問答清單）；要新增、修改、刪除只有登入的使用者能做</summary>
        public const string QuestionRead = "question.read";

        /// <summary>查詢可使用的 Space</summary>
        public const string SpaceRead = "space.read";

        /// <summary>讀取 Workspace Markdown 筆記的「正式版」：清單、內容、版本歷史、資料夾與標籤；看不到 Draft（暫存版本）</summary>
        public const string NoteRead = "note.read";

        /// <summary>另外讀取筆記的 Draft（尚未套用的暫存版本，包含只有 Draft 的新筆記）；需搭配 note.read。有 note.write 的權杖本來就能讀 Draft</summary>
        public const string NoteDraftRead = "note.draft.read";

        /// <summary>寫入筆記的 Draft（新筆記先成為 Draft、更新或撤回 Draft）並整理資料夾與標籤；不會直接改正式版（筆記不是知識庫，不會被向量化）。也包含讀取 Draft</summary>
        public const string NoteWrite = "note.write";

        public static readonly IReadOnlyList<string> All = new[] { KnowledgeSearch, QuestionRead, InboxRead, InboxWrite, SpaceRead, NoteRead, NoteDraftRead, NoteWrite };

        public static bool IsValid(string? scope) => scope is not null && All.Contains(scope);
    }

    /// <summary>
    /// 可以同時接受登入 token 與應用程式權杖的 endpoint 所用的 policy 名稱；
    /// 沒有掛這些 policy 的 endpoint 一律只接受登入 token（權杖會被當成未登入）。
    /// </summary>
    public static class ApiPolicies
    {
        public const string KnowledgeSearch = "ApiKnowledgeSearch";
        public const string InboxWrite = "ApiInboxWrite";
        public const string InboxRead = "ApiInboxRead";
        public const string QuestionRead = "ApiQuestionRead";
        public const string SpaceRead = "ApiSpaceRead";
        public const string NoteRead = "ApiNoteRead";
        public const string NoteWrite = "ApiNoteWrite";
    }

    public static class ApiTokenClaims
    {
        public const string TokenUse = "token_use";
        public const string PersonalAccessToken = "pat";
        public const string Scope = "scope";
        public const string AllowedSpace = "pat_space";
        public const string TokenId = "pat_id";
        public const string TokenName = "pat_name";
    }
}
