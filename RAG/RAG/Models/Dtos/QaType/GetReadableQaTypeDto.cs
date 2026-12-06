namespace RAG.Models.Dtos.QaType
{
    public class GetReadableQaTypeDto
    {
        public int ID { get; set; }

        public string NameZh { get; set; } = string.Empty;

        public string NameEn { get; set; } = string.Empty;

        public string NameOther { get; set; } = string.Empty;

        public int SpaceID { get; set; }

        public string SpaceName { get; set; } = string.Empty;

        public bool IsCurrentSpace { get; set; }
    }
}
