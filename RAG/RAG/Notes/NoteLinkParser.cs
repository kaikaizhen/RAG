using System.Text.RegularExpressions;

namespace RAG.Notes
{
    /// <summary>筆記內文裡的一個引用：用編號（<c>[[#12]]</c>）或標題（<c>[[資料表設計]]</c>）指向另一篇筆記</summary>
    public sealed record NoteReference(int? Id, string? Title);

    /// <summary>
    /// 解析 Markdown 內文裡的筆記引用（像 Notion 的提及 / wiki 連結）：
    /// <c>[[#12]]</c>、<c>[[#12|顯示文字]]</c>、<c>[[標題]]</c>、<c>[[標題|顯示文字]]</c>。
    /// 程式碼區塊與行內程式碼裡的不算引用。用編號最穩定（筆記改標題後仍指向同一篇）。
    /// </summary>
    public static partial class NoteLinkParser
    {
        public const int MaxReferences = 100;

        [GeneratedRegex(@"\[\[(?<target>[^\[\]\r\n|]{1,200})(?:\|[^\[\]\r\n]{0,200})?\]\]")]
        private static partial Regex ReferenceRegex();

        [GeneratedRegex(@"(^|\n)[ \t]{0,3}(?<fence>`{3,}|~{3,})[^\n]*\n.*?(\n[ \t]{0,3}\k<fence>[`~]*[ \t]*(?=\n|$)|$)", RegexOptions.Singleline)]
        private static partial Regex FencedCodeRegex();

        [GeneratedRegex(@"(?<ticks>`+)(?!`).+?(?<!`)\k<ticks>(?!`)", RegexOptions.Singleline)]
        private static partial Regex InlineCodeRegex();

        public static IReadOnlyList<NoteReference> Parse(string? content)
        {
            if (string.IsNullOrEmpty(content) || !content.Contains("[[", StringComparison.Ordinal)) return Array.Empty<NoteReference>();

            var text = content.Replace("\r\n", "\n").Replace('\r', '\n');
            text = FencedCodeRegex().Replace(text, "\n");
            text = InlineCodeRegex().Replace(text, " ");

            var result = new List<NoteReference>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (Match match in ReferenceRegex().Matches(text))
            {
                var target = match.Groups["target"].Value.Trim();
                if (target.Length == 0) continue;

                // 以 # 開頭一律是「編號」寫法：編號不合法（0、負數、非數字）就忽略，不能退而當成標題
                NoteReference reference;
                if (target.StartsWith('#'))
                {
                    if (!int.TryParse(target.AsSpan(1), out var id) || id <= 0) continue;
                    reference = new NoteReference(id, null);
                }
                else
                {
                    reference = new NoteReference(null, target);
                }
                if (seen.Add(reference.Id is int i ? $"#{i}" : reference.Title!)) result.Add(reference);
                if (result.Count >= MaxReferences) break;
            }
            return result;
        }
    }
}
