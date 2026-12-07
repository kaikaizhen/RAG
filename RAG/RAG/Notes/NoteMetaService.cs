using Library.Http;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.SpaceRuntime;
using System.Net;

namespace RAG.Notes
{
    public sealed record NoteTagInfo(int Id, string Name, string? Color, int NoteCount);

    public sealed record RelatedNoteInfo(int Id, string Title, int Revision);

    public interface INoteMetaService
    {
        Task<List<NoteTagInfo>> ListTagsAsync(CancellationToken cancellationToken = default);

        /// <summary>一次取得多篇筆記的標籤名稱（依字母排序）</summary>
        Task<Dictionary<int, List<string>>> TagsForAsync(IReadOnlyCollection<int> noteIds, CancellationToken cancellationToken = default);

        /// <summary>取代這篇筆記的標籤集合：不存在的標籤會建立；與目前相同時不做事</summary>
        Task SetTagsAsync(int noteId, IEnumerable<string> names, CancellationToken cancellationToken = default);

        /// <summary>自己建立標籤（不必先掛在筆記上）：同名（不分大小寫）已存在時回傳原本那個，Created 為 false</summary>
        Task<(NoteTagInfo Tag, bool Created)> CreateTagAsync(string name, string? color, CancellationToken cancellationToken = default);

        Task<NoteTagInfo> UpdateTagAsync(int tagId, string name, string? color, CancellationToken cancellationToken = default);

        Task DeleteTagAsync(int tagId, CancellationToken cancellationToken = default);

        Task<List<RelatedNoteInfo>> RelatedAsync(int noteId, CancellationToken cancellationToken = default);

        /// <summary>雙向關聯：加上之後，兩篇筆記各自都看得到對方；重複加上不會產生第二筆</summary>
        Task AddRelationAsync(int noteId, int otherId, CancellationToken cancellationToken = default);

        Task RemoveRelationAsync(int noteId, int otherId, CancellationToken cancellationToken = default);

        /// <summary>依正式內文重新計算這篇筆記引用了誰（[[#12|文字]]、[[標題]]）；程式碼區塊裡的不算，找不到的、自己引用自己的忽略</summary>
        Task SyncReferencesAsync(int noteId, string content, CancellationToken cancellationToken = default);

        /// <summary>這篇筆記引用了哪些筆記、又被哪些筆記引用（反向連結）</summary>
        Task<(List<RelatedNoteInfo> References, List<RelatedNoteInfo> Backlinks)> ReferencesAsync(int noteId, CancellationToken cancellationToken = default);

        /// <summary>刪除筆記時一併清掉它的標籤連結、關聯與引用（不依賴資料庫的連鎖刪除）</summary>
        Task ForgetNoteAsync(int noteId, CancellationToken cancellationToken = default);
    }

    /// <summary>
    /// 筆記的分類與關聯（參考 Notion：標籤是多選屬性、輸入即建立；Relation 是雙向的）。
    /// 讀取需要 knowledge.read，變更需要 knowledge.write；全部限定在目前的 Space。
    /// 這些是整理用的資料，不改變筆記內容，所以不會增加正式版號，也不會與內容的儲存互相衝突。
    /// </summary>
    public class NoteMetaService : INoteMetaService
    {
        public const int MaxTagsPerNote = 20;
        public const int MaxTagsPerSpace = 200;
        public const int MaxRelationsPerNote = 50;
        public const int MaxTagNameLength = 50;

        public static readonly IReadOnlyList<string> Colors = new[] { "gray", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink" };

        /// <summary>顏色可以是預設色票的名稱，或自訂的 #RRGGBB；null 表示沒指定（前端會依名稱自動配色）</summary>
        public static bool IsValidColor(string? color) =>
            color is null || Colors.Contains(color) || (color.Length == 7 && color[0] == '#' && color.Skip(1).All(Uri.IsHexDigit));

        private static string? NormalizeColor(string? color)
        {
            if (string.IsNullOrWhiteSpace(color)) return null;
            var value = color.Trim();
            if (!IsValidColor(value)) throw new HttpException(HttpStatusCode.BadRequest, $"不支援的顏色：請用 #RRGGBB，或 {string.Join(", ", Colors)}");
            return value.StartsWith('#') ? value.ToUpperInvariant() : value;
        }

        private readonly WenDaHubContext _db;
        private readonly ISpaceContextAccessor _spaceContext;
        private readonly TimeProvider _time;

        public NoteMetaService(WenDaHubContext db, ISpaceContextAccessor spaceContext, TimeProvider time)
        {
            _db = db;
            _spaceContext = spaceContext;
            _time = time;
        }

        public async Task<List<NoteTagInfo>> ListTagsAsync(CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var tags = await _db.NoteTag.AsNoTracking().Where(t => t.SpaceID == space.SpaceId).OrderBy(t => t.Name).ToListAsync(cancellationToken);
            var counts = await _db.NoteTagLink.AsNoTracking()
                .Where(l => tags.Select(t => t.ID).Contains(l.TagID))
                .GroupBy(l => l.TagID)
                .Select(g => new { g.Key, Count = g.Count() })
                .ToDictionaryAsync(x => x.Key, x => x.Count, cancellationToken);
            return tags.Select(t => new NoteTagInfo(t.ID, t.Name, t.Color, counts.GetValueOrDefault(t.ID))).ToList();
        }

        public async Task<Dictionary<int, List<string>>> TagsForAsync(IReadOnlyCollection<int> noteIds, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            if (noteIds.Count == 0) return new();
            var rows = await _db.NoteTagLink.AsNoTracking()
                .Where(l => noteIds.Contains(l.NoteID) && l.Tag.SpaceID == space.SpaceId)
                .Select(l => new { l.NoteID, l.Tag.Name })
                .ToListAsync(cancellationToken);
            return rows.GroupBy(r => r.NoteID).ToDictionary(g => g.Key, g => g.Select(r => r.Name).OrderBy(n => n, StringComparer.CurrentCultureIgnoreCase).ToList());
        }

        public async Task SetTagsAsync(int noteId, IEnumerable<string> names, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            await EnsureNoteAsync(noteId, space, cancellationToken);

            var wanted = new List<string>();
            foreach (var raw in names ?? Enumerable.Empty<string>())
            {
                var name = NormalizeTagName(raw);
                if (name is not null && !wanted.Contains(name, StringComparer.OrdinalIgnoreCase)) wanted.Add(name);
            }
            if (wanted.Count > MaxTagsPerNote) throw new HttpException(HttpStatusCode.BadRequest, $"一篇筆記最多 {MaxTagsPerNote} 個標籤");

            var existing = await _db.NoteTag.Where(t => t.SpaceID == space.SpaceId).ToListAsync(cancellationToken);
            var byName = existing.ToDictionary(t => t.Name, StringComparer.OrdinalIgnoreCase);
            var created = wanted.Count(n => !byName.ContainsKey(n));
            if (existing.Count + created > MaxTagsPerSpace) throw new HttpException((HttpStatusCode)429, $"這個空間最多 {MaxTagsPerSpace} 個標籤，請先刪除用不到的");

            var now = _time.GetUtcNow().UtcDateTime;
            foreach (var name in wanted.Where(n => !byName.ContainsKey(n)).ToList())
            {
                var tag = new NoteTag { SpaceID = space.SpaceId, Name = name, CreateAt = now };
                _db.NoteTag.Add(tag);
                byName[name] = tag;
            }
            await _db.SaveChangesAsync(cancellationToken);

            var wantedIds = wanted.Select(n => byName[n].ID).ToHashSet();
            var links = await _db.NoteTagLink.Where(l => l.NoteID == noteId).ToListAsync(cancellationToken);
            _db.NoteTagLink.RemoveRange(links.Where(l => !wantedIds.Contains(l.TagID)));
            foreach (var id in wantedIds.Where(id => links.All(l => l.TagID != id)))
            {
                _db.NoteTagLink.Add(new NoteTagLink { NoteID = noteId, TagID = id });
            }
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task<(NoteTagInfo Tag, bool Created)> CreateTagAsync(string name, string? color, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var normalized = NormalizeTagName(name) ?? throw new HttpException(HttpStatusCode.BadRequest, "標籤名稱必填");
            color = NormalizeColor(color);

            var lowered = normalized.ToLower();
            var existing = await _db.NoteTag.FirstOrDefaultAsync(t => t.SpaceID == space.SpaceId && t.Name.ToLower() == lowered, cancellationToken);
            if (existing is not null)
            {
                var used = await _db.NoteTagLink.CountAsync(l => l.TagID == existing.ID, cancellationToken);
                return (new NoteTagInfo(existing.ID, existing.Name, existing.Color, used), false);
            }

            if (await _db.NoteTag.CountAsync(t => t.SpaceID == space.SpaceId, cancellationToken) >= MaxTagsPerSpace)
            {
                throw new HttpException((HttpStatusCode)429, $"這個空間最多 {MaxTagsPerSpace} 個標籤，請先刪除用不到的");
            }

            var tag = new NoteTag { SpaceID = space.SpaceId, Name = normalized, Color = color, CreateAt = _time.GetUtcNow().UtcDateTime };
            _db.NoteTag.Add(tag);
            await _db.SaveChangesAsync(cancellationToken);
            return (new NoteTagInfo(tag.ID, tag.Name, tag.Color, 0), true);
        }

        public async Task<NoteTagInfo> UpdateTagAsync(int tagId, string name, string? color, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var tag = await _db.NoteTag.FirstOrDefaultAsync(t => t.ID == tagId && t.SpaceID == space.SpaceId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此標籤");
            var normalized = NormalizeTagName(name) ?? throw new HttpException(HttpStatusCode.BadRequest, "標籤名稱必填");
            color = NormalizeColor(color);

            // 不分大小寫比較：資料庫的校對規則（MariaDB 的 *_ci）本來就不分，這裡不依賴它
            var lowered = normalized.ToLower();
            var clash = await _db.NoteTag.AnyAsync(t => t.SpaceID == space.SpaceId && t.ID != tagId && t.Name.ToLower() == lowered, cancellationToken);
            if (clash) throw new HttpException(HttpStatusCode.Conflict, "已經有同名的標籤");

            tag.Name = normalized;
            tag.Color = color;
            await _db.SaveChangesAsync(cancellationToken);
            var count = await _db.NoteTagLink.CountAsync(l => l.TagID == tagId, cancellationToken);
            return new NoteTagInfo(tag.ID, tag.Name, tag.Color, count);
        }

        public async Task DeleteTagAsync(int tagId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var tag = await _db.NoteTag.FirstOrDefaultAsync(t => t.ID == tagId && t.SpaceID == space.SpaceId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此標籤");
            _db.NoteTagLink.RemoveRange(await _db.NoteTagLink.Where(l => l.TagID == tagId).ToListAsync(cancellationToken));
            _db.NoteTag.Remove(tag);
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task<List<RelatedNoteInfo>> RelatedAsync(int noteId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            await EnsureNoteAsync(noteId, space, cancellationToken);
            var otherIds = await _db.NoteRelation.AsNoTracking()
                .Where(r => r.NoteLowID == noteId || r.NoteHighID == noteId)
                .Select(r => r.NoteLowID == noteId ? r.NoteHighID : r.NoteLowID)
                .ToListAsync(cancellationToken);
            return await _db.WorkspaceNote.AsNoTracking()
                .Where(n => n.SpaceID == space.SpaceId && otherIds.Contains(n.ID))
                .OrderBy(n => n.Title)
                .Select(n => new RelatedNoteInfo(n.ID, n.Title, n.Revision))
                .ToListAsync(cancellationToken);
        }

        public async Task AddRelationAsync(int noteId, int otherId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            if (noteId == otherId) throw new HttpException(HttpStatusCode.BadRequest, "不能關聯自己");
            await EnsureNoteAsync(noteId, space, cancellationToken);
            await EnsureNoteAsync(otherId, space, cancellationToken);

            var (low, high) = noteId < otherId ? (noteId, otherId) : (otherId, noteId);
            if (await _db.NoteRelation.AnyAsync(r => r.NoteLowID == low && r.NoteHighID == high, cancellationToken)) return;

            foreach (var id in new[] { noteId, otherId })
            {
                if (await _db.NoteRelation.CountAsync(r => r.NoteLowID == id || r.NoteHighID == id, cancellationToken) >= MaxRelationsPerNote)
                {
                    throw new HttpException((HttpStatusCode)429, $"一篇筆記最多關聯 {MaxRelationsPerNote} 篇");
                }
            }

            _db.NoteRelation.Add(new NoteRelation { NoteLowID = low, NoteHighID = high, CreateAt = _time.GetUtcNow().UtcDateTime });
            try
            {
                await _db.SaveChangesAsync(cancellationToken);
            }
            catch (DbUpdateException)
            {
                // 兩個相同請求同時進來：另一個先寫入了，視為完成；否則是別的錯誤
                _db.ChangeTracker.Clear();
                if (!await _db.NoteRelation.AsNoTracking().AnyAsync(r => r.NoteLowID == low && r.NoteHighID == high, cancellationToken)) throw;
            }
        }

        public async Task RemoveRelationAsync(int noteId, int otherId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            await EnsureNoteAsync(noteId, space, cancellationToken);
            var (low, high) = noteId < otherId ? (noteId, otherId) : (otherId, noteId);
            var row = await _db.NoteRelation.FirstOrDefaultAsync(r => r.NoteLowID == low && r.NoteHighID == high, cancellationToken);
            if (row is null) return;
            _db.NoteRelation.Remove(row);
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task SyncReferencesAsync(int noteId, string content, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var parsed = NoteLinkParser.Parse(content);

            var targets = new HashSet<int>();
            if (parsed.Count > 0)
            {
                var notes = await _db.WorkspaceNote.AsNoTracking()
                    .Where(n => n.SpaceID == space.SpaceId && n.Revision > 0) // 還沒有正式版的暫存筆記不能被引用
                    .Select(n => new { n.ID, n.Title })
                    .ToListAsync(cancellationToken);
                var ids = notes.Select(n => n.ID).ToHashSet();
                // 標題相同的多篇：取編號最小的，結果才穩定
                var byTitle = notes.OrderBy(n => n.ID).GroupBy(n => n.Title.ToLowerInvariant()).ToDictionary(g => g.Key, g => g.First().ID);

                foreach (var reference in parsed)
                {
                    int? target = reference.Id is int id
                        ? (ids.Contains(id) ? id : null)
                        : byTitle.TryGetValue(reference.Title!.ToLowerInvariant(), out var found) ? found : null;
                    if (target is int t && t != noteId) targets.Add(t);
                }
            }

            var existing = await _db.NoteLink.Where(l => l.SourceNoteID == noteId).ToListAsync(cancellationToken);
            _db.NoteLink.RemoveRange(existing.Where(l => !targets.Contains(l.TargetNoteID)));
            var now = _time.GetUtcNow().UtcDateTime;
            foreach (var t in targets.Where(t => existing.All(l => l.TargetNoteID != t)))
            {
                _db.NoteLink.Add(new NoteLink { SourceNoteID = noteId, TargetNoteID = t, CreateAt = now });
            }
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task<(List<RelatedNoteInfo> References, List<RelatedNoteInfo> Backlinks)> ReferencesAsync(int noteId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            await EnsureNoteAsync(noteId, space, cancellationToken);
            var outIds = await _db.NoteLink.AsNoTracking().Where(l => l.SourceNoteID == noteId).Select(l => l.TargetNoteID).ToListAsync(cancellationToken);
            var inIds = await _db.NoteLink.AsNoTracking().Where(l => l.TargetNoteID == noteId).Select(l => l.SourceNoteID).ToListAsync(cancellationToken);
            var all = outIds.Concat(inIds).Distinct().ToList();
            var notes = await _db.WorkspaceNote.AsNoTracking()
                .Where(n => n.SpaceID == space.SpaceId && all.Contains(n.ID))
                .Select(n => new RelatedNoteInfo(n.ID, n.Title, n.Revision))
                .ToListAsync(cancellationToken);
            var byId = notes.ToDictionary(n => n.Id);
            List<RelatedNoteInfo> Pick(List<int> ids) => ids.Where(byId.ContainsKey).Select(i => byId[i]).OrderBy(n => n.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
            return (Pick(outIds), Pick(inIds));
        }

        public async Task ForgetNoteAsync(int noteId, CancellationToken cancellationToken = default)
        {
            _db.NoteLink.RemoveRange(await _db.NoteLink.Where(l => l.SourceNoteID == noteId || l.TargetNoteID == noteId).ToListAsync(cancellationToken));
            _db.NoteTagLink.RemoveRange(await _db.NoteTagLink.Where(l => l.NoteID == noteId).ToListAsync(cancellationToken));
            _db.NoteRelation.RemoveRange(await _db.NoteRelation.Where(r => r.NoteLowID == noteId || r.NoteHighID == noteId).ToListAsync(cancellationToken));
            await Task.CompletedTask;
        }

        private async Task EnsureNoteAsync(int noteId, SpaceContext space, CancellationToken cancellationToken)
        {
            if (!await _db.WorkspaceNote.AnyAsync(n => n.ID == noteId && n.SpaceID == space.SpaceId, cancellationToken))
            {
                throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
            }
        }

        private static string? NormalizeTagName(string? raw)
        {
            if (string.IsNullOrWhiteSpace(raw)) return null;
            var name = raw.Trim();
            if (name.StartsWith('#')) name = name[1..].Trim();
            if (name.Length == 0) return null;
            if (name.Length > MaxTagNameLength || name.Any(char.IsControl) || name.Contains(',')) throw new HttpException(HttpStatusCode.BadRequest, $"標籤最長 {MaxTagNameLength} 字，且不可含逗號或控制字元");
            return name;
        }

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }
    }
}
