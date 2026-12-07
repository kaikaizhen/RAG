namespace RAG.Models.ViewModels.Note
{
    public class NoteSummaryVM
    {
        public int ID { get; set; }

        public int SpaceID { get; set; }

        public string Title { get; set; } = string.Empty;

        public string? SourceKey { get; set; }

        /// <summary>
        /// 正式版號：只有使用者儲存或套用暫存版本時才加 1（建立時為 1）
        /// </summary>
        public int Revision { get; set; }

        /// <summary>
        /// 使用者儲存、刪除、套用暫存時帶回來的版本（並行控制用，與 revision 不同）
        /// </summary>
        public string Version { get; set; } = string.Empty;

        /// <summary>
        /// 有沒有等待使用者處理的暫存版本
        /// </summary>
        public bool HasPending { get; set; }

        /// <summary>
        /// 尚未成為正式筆記：自動更新放進來的新筆記，使用者套用之前只有暫存版本（revision 為 0，主筆記清單不顯示）
        /// </summary>
        public bool IsNew { get; set; }

        public DateTime? PendingUpdateAt { get; set; }

        /// <summary>
        /// 標籤名稱（分類）
        /// </summary>
        public List<string> Tags { get; set; } = new();

        /// <summary>
        /// 所在資料夾；null 表示最上層
        /// </summary>
        public int? FolderID { get; set; }

        /// <summary>
        /// 資料夾完整路徑，例如「後端 / 資料庫」；在最上層為空字串
        /// </summary>
        public string FolderPath { get; set; } = string.Empty;

        public int ContentLength { get; set; }

        public DateTime CreateAt { get; set; }

        public DateTime UpdateAt { get; set; }
    }

    /// <summary>
    /// 版本歷史的一個版本（像 Git 的一個 commit）。列表不含內文；讀單一版本才有 content
    /// </summary>
    public class NoteRevisionVM
    {
        /// <summary>
        /// 當時的正式版號
        /// </summary>
        public int Revision { get; set; }

        public string Title { get; set; } = string.Empty;

        /// <summary>
        /// 誰讓它成為正式版：web（使用者自己），或套用的 Draft 來自哪個來源（權杖名稱）
        /// </summary>
        public string Source { get; set; } = string.Empty;

        /// <summary>
        /// create 建立 · edit 使用者儲存 · apply 套用 Draft · restore 還原舊版 · baseline 升級前就存在的版本
        /// </summary>
        public string Kind { get; set; } = string.Empty;

        public DateTime CreateAt { get; set; }

        public int ContentLength { get; set; }

        /// <summary>
        /// 是不是目前的正式版（HEAD）
        /// </summary>
        public bool IsCurrent { get; set; }

        /// <summary>
        /// Markdown 原文；只有讀單一版本時才有
        /// </summary>
        public string? Content { get; set; }
    }

    public class NoteVM : NoteSummaryVM
    {
        /// <summary>
        /// Markdown 原文
        /// </summary>
        public string Content { get; set; } = string.Empty;

        /// <summary>
        /// 自動更新留下的暫存版本（每篇最多一份）；沒有時為 null
        /// </summary>
        public PendingNoteVM? Pending { get; set; }

        /// <summary>
        /// 雙向關聯的筆記（對方的關聯清單裡也會有這一篇）
        /// </summary>
        public List<RelatedNoteVM> Related { get; set; } = new();

        /// <summary>
        /// 內文裡用 [[#編號|文字]] 或 [[標題]] 引用的筆記（儲存正式內容時計算）
        /// </summary>
        public List<RelatedNoteVM> References { get; set; } = new();

        /// <summary>
        /// 反向連結：哪些筆記的內文引用了這一篇
        /// </summary>
        public List<RelatedNoteVM> Backlinks { get; set; } = new();
    }

    public class RelatedNoteVM
    {
        public int ID { get; set; }

        public string Title { get; set; } = string.Empty;

        public int Revision { get; set; }
    }

    public class NoteFolderVM
    {
        public int ID { get; set; }

        /// <summary>
        /// 上層資料夾；null 表示在最上層
        /// </summary>
        public int? ParentID { get; set; }

        public string Name { get; set; } = string.Empty;

        /// <summary>
        /// 直接放在這一層的筆記數（不含子資料夾）
        /// </summary>
        public int NoteCount { get; set; }

        public int ChildCount { get; set; }
    }

    public class NoteTagVM
    {
        public int ID { get; set; }

        public string Name { get; set; } = string.Empty;

        public string? Color { get; set; }

        /// <summary>
        /// 使用這個標籤的筆記數
        /// </summary>
        public int NoteCount { get; set; }
    }

    public class PendingNoteVM
    {
        public string Title { get; set; } = string.Empty;

        public string Content { get; set; } = string.Empty;

        /// <summary>
        /// 寫入者：權杖名稱，或 web
        /// </summary>
        public string? Source { get; set; }

        /// <summary>
        /// 寫入時的正式版號
        /// </summary>
        public int BaseRevision { get; set; }

        /// <summary>
        /// 寫入後正式版是否已被使用者更新過（暫存版本是根據舊的正式版產生的）
        /// </summary>
        public bool Stale { get; set; }

        /// <summary>
        /// 這份暫存版本被覆寫的次數
        /// </summary>
        public int Sequence { get; set; }

        public DateTime UpdateAt { get; set; }
    }
}
