using Library.Http;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.SpaceRuntime;
using System.Net;

namespace RAG.Notes
{
    public sealed record NoteFolderInfo(int Id, int? ParentId, string Name, int NoteCount, int ChildCount);

    public interface INoteFolderService
    {
        /// <summary>整棵資料夾樹（平面清單，由前端依 ParentId 組成樹）；NoteCount 只算直接放在這一層的筆記</summary>
        Task<List<NoteFolderInfo>> ListAsync(CancellationToken cancellationToken = default);

        Task<NoteFolderInfo> CreateAsync(string name, int? parentId, CancellationToken cancellationToken = default);

        /// <summary>依路徑（例如「後端/資料庫」）找出資料夾，沒有的逐層建立；回傳最深那一層的編號</summary>
        Task<int?> EnsurePathAsync(string? path, CancellationToken cancellationToken = default);

        /// <summary>改名與搬移（parentId 為 null 表示移到最上層）；不能搬進自己的子孫底下</summary>
        Task<NoteFolderInfo> UpdateAsync(int id, string name, int? parentId, CancellationToken cancellationToken = default);

        /// <summary>刪除資料夾：它的子資料夾與筆記移到上一層，不會被刪除</summary>
        Task DeleteAsync(int id, CancellationToken cancellationToken = default);

        Task SetNoteFolderAsync(int noteId, int? folderId, CancellationToken cancellationToken = default);

        /// <summary>這個資料夾與它所有子孫資料夾的編號</summary>
        Task<HashSet<int>> SubtreeAsync(int folderId, CancellationToken cancellationToken = default);

        /// <summary>每個資料夾的完整路徑（「後端 / 資料庫」），給列表與麵包屑顯示</summary>
        Task<Dictionary<int, string>> PathsAsync(CancellationToken cancellationToken = default);
    }

    /// <summary>
    /// 筆記資料夾（像書籤：一篇筆記放在一個資料夾裡，資料夾裡可以再有資料夾）。
    /// 讀取需要 knowledge.read，變更需要 knowledge.write；全部限定在目前的 Space。整理用的資料，不改變筆記內容與版號。
    /// </summary>
    public class NoteFolderService : INoteFolderService
    {
        public const int MaxDepth = 8;
        public const int MaxFoldersPerSpace = 500;
        public const int MaxNameLength = 100;

        private readonly WenDaHubContext _db;
        private readonly ISpaceContextAccessor _spaceContext;
        private readonly TimeProvider _time;

        public NoteFolderService(WenDaHubContext db, ISpaceContextAccessor spaceContext, TimeProvider time)
        {
            _db = db;
            _spaceContext = spaceContext;
            _time = time;
        }

        public async Task<List<NoteFolderInfo>> ListAsync(CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var folders = await LoadAsync(space, tracked: false, cancellationToken);
            var noteCounts = await _db.WorkspaceNote.AsNoTracking()
                .Where(n => n.SpaceID == space.SpaceId && n.FolderID != null)
                .GroupBy(n => n.FolderID!.Value)
                .Select(g => new { g.Key, Count = g.Count() })
                .ToDictionaryAsync(x => x.Key, x => x.Count, cancellationToken);
            return folders
                .OrderBy(f => f.Name, StringComparer.CurrentCultureIgnoreCase)
                .Select(f => new NoteFolderInfo(f.ID, f.ParentID, f.Name, noteCounts.GetValueOrDefault(f.ID), folders.Count(c => c.ParentID == f.ID)))
                .ToList();
        }

        public async Task<NoteFolderInfo> CreateAsync(string name, int? parentId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var folders = await LoadAsync(space, tracked: true, cancellationToken);
            var folder = await AddAsync(space, folders, Normalize(name), parentId, cancellationToken);
            return new NoteFolderInfo(folder.ID, folder.ParentID, folder.Name, 0, 0);
        }

        public async Task<int?> EnsurePathAsync(string? path, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var parts = (path ?? string.Empty).Split('/', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length == 0) return null;

            var folders = await LoadAsync(space, tracked: true, cancellationToken);
            int? current = null;
            foreach (var part in parts)
            {
                var name = Normalize(part);
                var existing = folders.FirstOrDefault(f => f.ParentID == current && string.Equals(f.Name, name, StringComparison.OrdinalIgnoreCase));
                current = existing?.ID ?? (await AddAsync(space, folders, name, current, cancellationToken)).ID;
            }
            return current;
        }

        public async Task<NoteFolderInfo> UpdateAsync(int id, string name, int? parentId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var folders = await LoadAsync(space, tracked: true, cancellationToken);
            var folder = folders.FirstOrDefault(f => f.ID == id) ?? throw new HttpException(HttpStatusCode.NotFound, "查無此資料夾");
            var normalized = Normalize(name);

            if (parentId is int p)
            {
                if (folders.All(f => f.ID != p)) throw new HttpException(HttpStatusCode.NotFound, "查無上層資料夾");
                if (Subtree(folders, id).Contains(p)) throw new HttpException(HttpStatusCode.BadRequest, "不能把資料夾搬進它自己或它的子資料夾底下");
            }

            // 搬完之後，整棵子樹最深不能超過上限
            var newDepth = Depth(folders, parentId) + 1;
            if (newDepth + Height(folders, id) - 1 > MaxDepth) throw new HttpException(HttpStatusCode.BadRequest, $"資料夾最多 {MaxDepth} 層");
            EnsureNoSiblingClash(folders, parentId, normalized, ignoreId: id);

            folder.Name = normalized;
            folder.ParentID = parentId;
            await _db.SaveChangesAsync(cancellationToken);

            var noteCount = await _db.WorkspaceNote.CountAsync(n => n.SpaceID == space.SpaceId && n.FolderID == id, cancellationToken);
            return new NoteFolderInfo(folder.ID, folder.ParentID, folder.Name, noteCount, folders.Count(c => c.ParentID == id));
        }

        public async Task DeleteAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var folders = await LoadAsync(space, tracked: true, cancellationToken);
            var folder = folders.FirstOrDefault(f => f.ID == id) ?? throw new HttpException(HttpStatusCode.NotFound, "查無此資料夾");

            // 子資料夾上移後，不能與上一層既有的資料夾同名
            var children = folders.Where(f => f.ParentID == id).ToList();
            foreach (var child in children)
            {
                if (folders.Any(f => f.ID != id && f.ParentID == folder.ParentID && string.Equals(f.Name, child.Name, StringComparison.OrdinalIgnoreCase)))
                {
                    throw new HttpException(HttpStatusCode.Conflict, $"上一層已經有名為「{child.Name}」的資料夾，請先改名再刪除");
                }
            }

            foreach (var child in children) child.ParentID = folder.ParentID;
            foreach (var note in await _db.WorkspaceNote.Where(n => n.SpaceID == space.SpaceId && n.FolderID == id).ToListAsync(cancellationToken))
            {
                note.FolderID = folder.ParentID;
            }
            _db.NoteFolder.Remove(folder);
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task SetNoteFolderAsync(int noteId, int? folderId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await _db.WorkspaceNote.FirstOrDefaultAsync(n => n.ID == noteId && n.SpaceID == space.SpaceId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
            if (folderId is int f && !await _db.NoteFolder.AnyAsync(x => x.ID == f && x.SpaceID == space.SpaceId, cancellationToken))
            {
                throw new HttpException(HttpStatusCode.NotFound, "查無此資料夾");
            }
            if (note.FolderID == folderId) return;

            // 只改整理用的欄位：不碰內容、版號與 Version，所以不會與使用者的儲存互相衝突
            _db.Entry(note).Property(n => n.FolderID).CurrentValue = folderId;
            _db.Entry(note).Property(n => n.Version).IsModified = false;
            await _db.SaveChangesAsync(cancellationToken);
        }

        public async Task<HashSet<int>> SubtreeAsync(int folderId, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var folders = await LoadAsync(space, tracked: false, cancellationToken);
            if (folders.All(f => f.ID != folderId)) throw new HttpException(HttpStatusCode.NotFound, "查無此資料夾");
            return Subtree(folders, folderId);
        }

        public async Task<Dictionary<int, string>> PathsAsync(CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var folders = await LoadAsync(space, tracked: false, cancellationToken);
            var byId = folders.ToDictionary(f => f.ID);
            var result = new Dictionary<int, string>();
            foreach (var folder in folders)
            {
                var names = new List<string>();
                for (var cursor = folder; cursor is not null && names.Count <= MaxDepth; cursor = cursor.ParentID is int p ? byId.GetValueOrDefault(p) : null)
                {
                    names.Insert(0, cursor.Name);
                }
                result[folder.ID] = string.Join(" / ", names);
            }
            return result;
        }

        private async Task<NoteFolder> AddAsync(SpaceContext space, List<NoteFolder> folders, string name, int? parentId, CancellationToken cancellationToken)
        {
            if (parentId is int p && folders.All(f => f.ID != p)) throw new HttpException(HttpStatusCode.NotFound, "查無上層資料夾");
            if (Depth(folders, parentId) + 1 > MaxDepth) throw new HttpException(HttpStatusCode.BadRequest, $"資料夾最多 {MaxDepth} 層");
            if (folders.Count >= MaxFoldersPerSpace) throw new HttpException((HttpStatusCode)429, $"這個空間最多 {MaxFoldersPerSpace} 個資料夾");
            EnsureNoSiblingClash(folders, parentId, name, ignoreId: null);

            var folder = new NoteFolder { SpaceID = space.SpaceId, ParentID = parentId, Name = name, CreateAt = _time.GetUtcNow().UtcDateTime };
            _db.NoteFolder.Add(folder);
            await _db.SaveChangesAsync(cancellationToken);
            folders.Add(folder);
            return folder;
        }

        private static void EnsureNoSiblingClash(List<NoteFolder> folders, int? parentId, string name, int? ignoreId)
        {
            if (folders.Any(f => f.ID != ignoreId && f.ParentID == parentId && string.Equals(f.Name, name, StringComparison.OrdinalIgnoreCase)))
            {
                throw new HttpException(HttpStatusCode.Conflict, "這個位置已經有同名的資料夾");
            }
        }

        /// <summary>某資料夾所在的層數（最上層的資料夾是 1；parentId 為 null 時是 0）</summary>
        private static int Depth(List<NoteFolder> folders, int? folderId)
        {
            var depth = 0;
            for (var cursor = folderId; cursor is int id && depth <= MaxDepth + 1; depth++)
            {
                cursor = folders.FirstOrDefault(f => f.ID == id)?.ParentID;
            }
            return depth;
        }

        /// <summary>以某資料夾為根的子樹有幾層（只有它自己 = 1）</summary>
        private static int Height(List<NoteFolder> folders, int folderId, int guard = 0)
        {
            if (guard > MaxDepth + 2) return 0;
            var children = folders.Where(f => f.ParentID == folderId).ToList();
            return 1 + (children.Count == 0 ? 0 : children.Max(c => Height(folders, c.ID, guard + 1)));
        }

        private static HashSet<int> Subtree(List<NoteFolder> folders, int rootId)
        {
            var result = new HashSet<int> { rootId };
            var queue = new Queue<int>();
            queue.Enqueue(rootId);
            while (queue.Count > 0)
            {
                var current = queue.Dequeue();
                foreach (var child in folders.Where(f => f.ParentID == current))
                {
                    if (result.Add(child.ID)) queue.Enqueue(child.ID);
                }
            }
            return result;
        }

        private static string Normalize(string? raw)
        {
            var name = (raw ?? string.Empty).Trim();
            if (name.Length == 0) throw new HttpException(HttpStatusCode.BadRequest, "資料夾名稱必填");
            if (name.Length > MaxNameLength || name.Contains('/') || name.Any(char.IsControl)) throw new HttpException(HttpStatusCode.BadRequest, $"資料夾名稱最長 {MaxNameLength} 字，且不可含斜線或控制字元");
            return name;
        }

        private async Task<List<NoteFolder>> LoadAsync(SpaceContext space, bool tracked, CancellationToken cancellationToken)
        {
            var query = tracked ? _db.NoteFolder : _db.NoteFolder.AsNoTracking();
            return await query.Where(f => f.SpaceID == space.SpaceId).ToListAsync(cancellationToken);
        }

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }
    }
}
