using System.ComponentModel.DataAnnotations;

namespace RAG.Models.Params.Inbox
{
    public class CreateDraftParam
    {
        /// <summary>
        /// 問題
        /// </summary>
        [Required, StringLength(500, MinimumLength = 1)]
        public required string Question { get; set; }

        /// <summary>
        /// 解答（Markdown）
        /// </summary>
        [Required, StringLength(20000, MinimumLength = 1)]
        public required string Answer { get; set; }

        /// <summary>
        /// 建議的問題種類細項；之後審查時還能改
        /// </summary>
        public int? QaItemTypeID { get; set; }

        /// <summary>
        /// 來源端自己的識別（例如筆記編號或網址），方便對方對應回去
        /// </summary>
        [StringLength(500)]
        public string? SourceRef { get; set; }
    }

    /// <summary>
    /// 以固定識別（sourceRef）新增或更新暫存區的一題：自動更新（Hook）用
    /// </summary>
    public class UpsertDraftBySourceParam
    {
        /// <summary>
        /// 這一題在來源端的固定識別（例如「repo:OrderService.Submit:limit」）。同一把權杖用同一個識別再送，就是更新同一題
        /// </summary>
        [Required, StringLength(500, MinimumLength = 1)]
        public required string SourceRef { get; set; }

        [Required, StringLength(500, MinimumLength = 1)]
        public required string Question { get; set; }

        [Required, StringLength(20000, MinimumLength = 1)]
        public required string Answer { get; set; }

        public int? QaItemTypeID { get; set; }

        /// <summary>
        /// 這一題整理自哪一篇筆記（筆記的 sourceKey）；找不到那篇筆記回 404
        /// </summary>
        [StringLength(200)]
        public string? NoteSourceKey { get; set; }

        /// <summary>
        /// 這題已經存在時必填：你讀到的 version（GET /Inbox/by-source 或 /Inbox/mine）。使用者在網站上改過這題，version 就不同，
        /// 回 409，不覆蓋人工修改。這題還不存在（第一次建立）時不要帶
        /// </summary>
        [StringLength(64)]
        public string? BaseVersion { get; set; }
    }

    public class UpdateDraftParam
    {
        [Required, StringLength(500, MinimumLength = 1)]
        public required string Question { get; set; }

        [Required, StringLength(20000, MinimumLength = 1)]
        public required string Answer { get; set; }

        public int? QaItemTypeID { get; set; }

        /// <summary>
        /// 你讀到的版本（選填，舊的呼叫端可不帶）。有帶且與目前版本不同時回 409，避免蓋掉較新的修改
        /// </summary>
        [StringLength(32)]
        public string? Version { get; set; }
    }

    public class AcceptDraftParam
    {
        /// <summary>
        /// 寫入哪個問題種類細項；草稿沒有建議時必填
        /// </summary>
        public int? QaItemTypeID { get; set; }

        /// <summary>
        /// 知識狀態；不帶時為 Inferred（來自外部、經你審查接受，但不是你親手寫的）
        /// </summary>
        public string? Status { get; set; }
    }
}
