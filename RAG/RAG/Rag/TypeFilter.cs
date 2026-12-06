using Library.Http;
using System.Net;

namespace RAG.Rag
{
    /// <summary>
    /// 檢索的「種類」篩選。種類屬於 Workspace（各空間編號不同），所以跨空間檢索時可以一次指定多個種類：
    /// 用逗號分隔的種類編號（例如 <c>"12,15,20"</c>），符合其中任何一個即可；只有一個編號時與過去完全相同。
    /// </summary>
    public static class TypeFilter
    {
        public const int MaxTypes = 50;

        /// <summary>整理成「去重、純數字、逗號分隔」的字串；沒有指定回傳 null；格式不對回 400</summary>
        public static string? Normalize(string? type)
        {
            if (string.IsNullOrWhiteSpace(type)) return null;

            var ids = new List<string>();
            foreach (var part in type.Split(',', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries))
            {
                if (!int.TryParse(part, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var id) || id <= 0)
                {
                    throw new HttpException(HttpStatusCode.BadRequest, "種類必須是種類編號，多個以逗號分隔");
                }
                var normalized = id.ToString(System.Globalization.CultureInfo.InvariantCulture);
                if (!ids.Contains(normalized)) ids.Add(normalized);
            }

            if (ids.Count > MaxTypes) throw new HttpException(HttpStatusCode.BadRequest, $"一次最多指定 {MaxTypes} 個種類");
            return ids.Count == 0 ? null : string.Join(',', ids);
        }
    }
}
