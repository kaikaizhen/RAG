using System.ComponentModel.DataAnnotations;

namespace RAG.Models.Params.Note
{
    public class CreateNoteParam
    {
        /// <summary>
        /// 標題
        /// </summary>
        [Required, StringLength(200, MinimumLength = 1)]
        public required string Title { get; set; }

        /// <summary>
        /// Markdown 原文（保留換行與縮排，不會被修剪）
        /// </summary>
        [StringLength(NoteLimits.MaxContent)]
        public required string Content { get; set; }

        /// <summary>
        /// 呼叫端自訂的固定識別（同一個 Space 內唯一）。同一個識別重送相同內容會回傳原本那篇，不會重複建立
        /// </summary>
        [StringLength(200)]
        public string? SourceKey { get; set; }

        /// <summary>
        /// 建立時一併設定的標籤名稱（不存在的會建立）
        /// </summary>
        public List<string>? Tags { get; set; }

        /// <summary>
        /// 建立時放進哪個資料夾（編號）；不帶表示最上層
        /// </summary>
        public int? FolderID { get; set; }

        /// <summary>
        /// 以路徑指定資料夾，例如「後端/資料庫」，沒有的逐層建立；有帶 FolderID 時以 FolderID 為準
        /// </summary>
        [StringLength(500)]
        public string? FolderPath { get; set; }
    }

    public class UpdateNoteParam
    {
        [Required, StringLength(200, MinimumLength = 1)]
        public required string Title { get; set; }

        [StringLength(NoteLimits.MaxContent)]
        public required string Content { get; set; }

        /// <summary>
        /// 你讀到的版本；筆記已被別人改過（版本不同）會得到 409，避免蓋掉別人的修改
        /// </summary>
        [Required, StringLength(32, MinimumLength = 1)]
        public required string Version { get; set; }
    }

    public class StageNoteBySourceParam
    {
        /// <summary>
        /// 固定識別（同一個 Space 內唯一）。沒有這個識別的筆記就先建立成暫存筆記（尚未有正式版，使用者套用後才成為正式版）；已經有，就寫入那篇的暫存版本
        /// </summary>
        [Required, StringLength(200, MinimumLength = 1)]
        public required string SourceKey { get; set; }

        [Required, StringLength(200, MinimumLength = 1)]
        public required string Title { get; set; }

        [StringLength(NoteLimits.MaxContent)]
        public required string Content { get; set; }

        /// <summary>
        /// 只在「這個 sourceKey 還沒有筆記、因此建立」時採用的標籤；已經有筆記時標籤由使用者管理，不被自動更新改動
        /// </summary>
        public List<string>? Tags { get; set; }

        /// <summary>
        /// 同上，只在建立時採用：資料夾路徑，例如「後端/資料庫」（沒有的逐層建立）。已有筆記時位置由使用者決定，不被自動更新改動
        /// </summary>
        [StringLength(500)]
        public string? FolderPath { get; set; }

        /// <summary>
        /// 這份內容是依據哪一個正式版號修改的（先用 GET /Note/by-source 讀到的 revision）。筆記已經存在時必填：
        /// 網站上的正式版已經比它新（使用者儲存或套用過）回 409，不會用舊基準覆蓋；筆記已被刪除也回 409，不會悄悄重建。
        /// 筆記不存在（第一次建立）時不要帶
        /// </summary>
        public int? BaseRevision { get; set; }
    }

    public class SetNoteTagsParam
    {
        /// <summary>
        /// 這篇筆記完整的標籤集合（取代原本的）；打字即建立，同名（不分大小寫）視為同一個
        /// </summary>
        public required List<string> Tags { get; set; }
    }

    public class SetNoteFolderParam
    {
        /// <summary>
        /// 目標資料夾編號；null 表示移到最上層
        /// </summary>
        public int? FolderID { get; set; }
    }

    public class CreateNoteFolderParam
    {
        [Required, StringLength(100, MinimumLength = 1)]
        public required string Name { get; set; }

        /// <summary>
        /// 上層資料夾；不帶表示建立在最上層
        /// </summary>
        public int? ParentID { get; set; }
    }

    public class UpdateNoteFolderParam
    {
        [Required, StringLength(100, MinimumLength = 1)]
        public required string Name { get; set; }

        /// <summary>
        /// 搬到哪個資料夾底下；null 表示最上層（這是完整取代，不帶就是移到最上層）
        /// </summary>
        public int? ParentID { get; set; }
    }

    public class UpdateNoteTagParam
    {
        [Required, StringLength(50, MinimumLength = 1)]
        public required string Name { get; set; }

        /// <summary>
        /// 預設色票（gray / red / orange / yellow / green / teal / blue / purple / pink）或自訂的 #RRGGBB；不帶 = 沒指定，前端依名稱自動配色
        /// </summary>
        [StringLength(20)]
        public string? Color { get; set; }
    }

    public class EditPendingParam
    {
        [Required, StringLength(200, MinimumLength = 1)]
        public required string Title { get; set; }

        [StringLength(NoteLimits.MaxContent)]
        public required string Content { get; set; }

        /// <summary>
        /// 你讀到的暫存 sequence；暫存在你編輯時被自動更新覆寫（sequence 前進）會得到 409
        /// </summary>
        public int Sequence { get; set; }
    }

    public class RestoreNoteRevisionParam
    {
        /// <summary>
        /// 你讀到的目前正式版 version；過期會得到 409
        /// </summary>
        [Required, StringLength(32, MinimumLength = 1)]
        public required string Version { get; set; }
    }

    public class ApplyPendingParam
    {
        /// <summary>
        /// 你讀到的正式版 version；過期會得到 409
        /// </summary>
        [Required, StringLength(32, MinimumLength = 1)]
        public required string Version { get; set; }
    }

    public class CreateNoteDraftParam
    {
        [Required, StringLength(500, MinimumLength = 1)]
        public required string Question { get; set; }

        [Required, StringLength(20000, MinimumLength = 1)]
        public required string Answer { get; set; }

        public int? QaItemTypeID { get; set; }
    }

    public static class NoteLimits
    {
        public const int MaxContent = 200_000;
        public const int MaxPerSpace = 2000;
    }
}
