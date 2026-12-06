namespace RAG.Models.ViewModels.Inbox
{
    public class DraftVM
    {
        public int ID { get; set; }

        public int SpaceID { get; set; }

        public string Question { get; set; } = string.Empty;

        public string Answer { get; set; } = string.Empty;

        public int? QaItemTypeID { get; set; }

        /// <summary>
        /// 來源：權杖名稱，或 web
        /// </summary>
        public string Source { get; set; } = string.Empty;

        public string? SourceRef { get; set; }

        /// <summary>
        /// Pending / Accepted / Rejected
        /// </summary>
        public string Status { get; set; } = string.Empty;

        /// <summary>
        /// 接受後建立的正式問題編號
        /// </summary>
        public int? AcceptedQuestionID { get; set; }

        /// <summary>
        /// 來源筆記；筆記被刪除後為 null
        /// </summary>
        public int? NoteID { get; set; }

        /// <summary>
        /// 修改時帶回來的版本；版本不同代表草稿已被改過，會得到 409
        /// </summary>
        public string Version { get; set; } = string.Empty;

        public DateTime CreateAt { get; set; }

        public DateTime? ReviewedAt { get; set; }
    }
}
