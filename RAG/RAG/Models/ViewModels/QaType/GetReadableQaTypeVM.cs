namespace RAG.Models.ViewModels.QaType
{
    /// <summary>
    /// 跨空間檢索可以挑選的種類：種類屬於各自的 Workspace，所以一定帶著它屬於哪個空間
    /// </summary>
    public class GetReadableQaTypeVM
    {
        public int ID { get; set; }

        public string NameZh { get; set; } = string.Empty;

        public string NameEn { get; set; } = string.Empty;

        public string NameOther { get; set; } = string.Empty;

        /// <summary>
        /// 這個種類屬於哪個空間
        /// </summary>
        public int SpaceID { get; set; }

        public string SpaceName { get; set; } = string.Empty;

        /// <summary>
        /// 是否屬於目前選著的空間
        /// </summary>
        public bool IsCurrentSpace { get; set; }
    }
}
