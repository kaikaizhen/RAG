using Library.Http;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.Models.Params.Note;
using RAG.SpaceRuntime;
using System.Net;
using System.Security.Cryptography;
using System.Text;

namespace RAG.Notes
{
    public interface INoteService
    {
        Task<List<WorkspaceNote>> ListAsync(CancellationToken cancellationToken = default);

        Task<WorkspaceNote> GetAsync(int id, CancellationToken cancellationToken = default);

        Task<WorkspaceNote> GetBySourceAsync(string sourceKey, CancellationToken cancellationToken = default);

        /// <summary>建立；同一個 SourceKey（或同一份內容）重送回傳原本那篇，Created 為 false</summary>
        Task<(WorkspaceNote Note, bool Created)> CreateAsync(string title, string content, string? sourceKey, CancellationToken cancellationToken = default);

        Task<WorkspaceNote> UpdateAsync(int id, string title, string content, string version, CancellationToken cancellationToken = default);

        /// <summary>
        /// 自動更新（Hook）用：以固定識別寫入。還沒有筆記就建立（正式版號 1）；已經有，就只寫入那一份唯一的暫存版本
        /// （覆寫，不新增），不碰正式內容與正式版號，所以永遠不會與使用者的儲存衝突
        /// </summary>
        Task<(WorkspaceNote Note, NoteStageOutcome Outcome)> StageBySourceAsync(string sourceKey, string title, string content, string source, CancellationToken cancellationToken = default);

        /// <summary>
        /// 使用者直接編輯暫存版本（正式版與正式版號不變）。必須帶你讀到的暫存 sequence；
        /// 期間若被自動更新覆寫，sequence 已前進，會得到 409。編輯後來源記為 web，內容與正式版相同時暫存即清除
        /// </summary>
        Task<WorkspaceNote> EditPendingAsync(int id, string title, string content, int sequence, CancellationToken cancellationToken = default);

        /// <summary>把暫存版本套用為正式版：正式版號加 1，暫存清空。需要帶正式版的 version</summary>
        Task<WorkspaceNote> ApplyPendingAsync(int id, string version, CancellationToken cancellationToken = default);

        /// <summary>
        /// 自動更新（Hook）撤回「自己」寫入的暫存版本：只有暫存版本的來源就是這個來源（同一把權杖）才可以；
        /// 來源是別人（例如你在網頁編輯過、或另一把權杖）的回 409；沒有暫存時視為完成
        /// </summary>
        Task<WorkspaceNote> DiscardOwnPendingAsync(string sourceKey, string source, CancellationToken cancellationToken = default);

        /// <summary>捨棄暫存版本（沒有暫存時也視為成功）</summary>
        Task<WorkspaceNote> DiscardPendingAsync(int id, CancellationToken cancellationToken = default);

        Task DeleteAsync(int id, string? version, CancellationToken cancellationToken = default);
    }

    public enum NoteStageOutcome
    {
        /// <summary>這個識別還沒有筆記，已建立為正式版號 1</summary>
        Created,

        /// <summary>已寫入（或覆寫）暫存版本</summary>
        Staged,

        /// <summary>內容與目前的暫存版本或正式版相同，沒有任何變動</summary>
        Unchanged
    }

    /// <summary>
    /// Workspace 筆記：屬於 Space，有該 Space 權限的成員共用。讀取需要 knowledge.read，建立、更新、刪除需要 knowledge.write。
    /// 這裡完全不碰向量服務——筆記不是知識，只有使用者從筆記建立並接受的 Q&amp;A 才會進索引。
    /// </summary>
    public class NoteService : INoteService
    {
        public const int ListLimit = 500;

        private readonly WenDaHubContext _db;
        private readonly ISpaceContextAccessor _spaceContext;
        private readonly TimeProvider _time;
        private readonly INoteMetaService _meta;

        public NoteService(WenDaHubContext db, ISpaceContextAccessor spaceContext, TimeProvider time, INoteMetaService meta)
        {
            _meta = meta;
            _db = db;
            _spaceContext = spaceContext;
            _time = time;
        }

        public async Task<List<WorkspaceNote>> ListAsync(CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            return await _db.WorkspaceNote.AsNoTracking()
                .Where(n => n.SpaceID == space.SpaceId)
                .OrderByDescending(n => n.UpdateAt).ThenByDescending(n => n.ID)
                .Take(ListLimit)
                .ToListAsync(cancellationToken);
        }

        public async Task<WorkspaceNote> GetAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            return await FindAsync(id, space, asNoTracking: true, cancellationToken);
        }

        public async Task<WorkspaceNote> GetBySourceAsync(string sourceKey, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var key = NormalizeKey(sourceKey) ?? throw new HttpException(HttpStatusCode.BadRequest, "sourceKey 必填");
            return await _db.WorkspaceNote.AsNoTracking().FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == key, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
        }

        public async Task<(WorkspaceNote Note, bool Created)> CreateAsync(string title, string content, string? sourceKey, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            title = NormalizeTitle(title);
            var key = NormalizeKey(sourceKey);
            var hash = HashContent(title, content);

            var existing = await FindDuplicateAsync(space, key, hash, cancellationToken);
            if (existing is not null) return (ResolveDuplicate(existing, key, hash), false);

            if (await _db.WorkspaceNote.CountAsync(n => n.SpaceID == space.SpaceId, cancellationToken) >= NoteLimits.MaxPerSpace)
            {
                throw new HttpException((HttpStatusCode)429, $"這個空間已有 {NoteLimits.MaxPerSpace} 篇筆記，請先刪除一些");
            }

            var now = _time.GetUtcNow().UtcDateTime;
            var note = new WorkspaceNote
            {
                SpaceID = space.SpaceId,
                UserID = space.UserId,
                Title = title,
                Content = content,
                SourceKey = key,
                ContentHash = hash,
                CreateAt = now,
                UpdateAt = now,
                Revision = 1,
                Version = NewVersion()
            };
            _db.WorkspaceNote.Add(note);
            try
            {
                await _db.SaveChangesAsync(cancellationToken);
            }
            catch (DbUpdateException)
            {
                // 兩個相同請求同時進來：另一個先寫入了（ux_note_space_source），改回傳它
                _db.Entry(note).State = EntityState.Detached;
                var winner = await FindDuplicateAsync(space, key, hash, cancellationToken);
                if (winner is null) throw;
                return (ResolveDuplicate(winner, key, hash), false);
            }
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return (note, true);
        }

        public async Task<WorkspaceNote> UpdateAsync(int id, string title, string content, string version, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            title = NormalizeTitle(title);
            var hash = HashContent(title, content);

            // 同樣的內容重送（例如第一次的回應遺失後重試）：視為已完成，不因版本已前進而報錯
            if (hash == note.ContentHash && title == note.Title) return note;
            if (version != note.Version) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記已被修改過，請重新讀取最新版本後再更新");

            Promote(note, title, content, hash);
            await SaveGuardedAsync(cancellationToken);
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return note;
        }

        public async Task<(WorkspaceNote Note, NoteStageOutcome Outcome)> StageBySourceAsync(string sourceKey, string title, string content, string source, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var key = NormalizeKey(sourceKey) ?? throw new HttpException(HttpStatusCode.BadRequest, "sourceKey 必填");
            title = NormalizeTitle(title);

            // 暫存版本的寫入不改變正式版的 Version，所以只會在極少數情況（同一瞬間別人改了這一列）重試
            for (var attempt = 0; ; attempt++)
            {
                var note = await _db.WorkspaceNote.FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == key, cancellationToken);
                if (note is null)
                {
                    var (created, wasCreated) = await CreateAsync(title, content, key, cancellationToken);
                    return (created, wasCreated ? NoteStageOutcome.Created : NoteStageOutcome.Unchanged);
                }

                var hash = HashContent(title, content);
                if (hash == note.ContentHash && title == note.Title)
                {
                    // 與正式版相同：不需要暫存；之前殘留的暫存版本已經過時，一併清掉
                    if (note.PendingContent is null) return (note, NoteStageOutcome.Unchanged);
                    ClearPending(note);
                }
                else if (note.PendingContent is not null && note.PendingTitle == title && note.PendingContent == content)
                {
                    return (note, NoteStageOutcome.Unchanged);
                }
                else
                {
                    note.PendingTitle = title;
                    note.PendingContent = content;
                    note.PendingSource = source.Length > 100 ? source[..100] : source;
                    note.PendingBaseRevision = note.Revision;
                    note.PendingSequence++;
                    note.PendingUpdateAt = _time.GetUtcNow().UtcDateTime;
                }

                try
                {
                    await _db.SaveChangesAsync(cancellationToken);
                    return (note, note.PendingContent is null ? NoteStageOutcome.Unchanged : NoteStageOutcome.Staged);
                }
                catch (DbUpdateConcurrencyException) when (attempt < 2)
                {
                    _db.Entry(note).State = EntityState.Detached;
                }
                catch (DbUpdateConcurrencyException)
                {
                    throw new HttpException(HttpStatusCode.Conflict, "這篇筆記正在被頻繁修改，請稍後再試");
                }
            }
        }

        public async Task<WorkspaceNote> EditPendingAsync(int id, string title, string content, int sequence, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            if (note.PendingContent is null) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記目前沒有暫存版本（可能剛被套用或捨棄），請重新讀取");
            if (sequence != note.PendingSequence) throw new HttpException(HttpStatusCode.Conflict, "暫存版本剛被自動更新覆寫了，請重新讀取最新的暫存版本再編輯");

            title = NormalizeTitle(title);
            if (HashContent(title, content) == note.ContentHash && title == note.Title)
            {
                // 改到與正式版完全一樣：不再需要暫存
                ClearPending(note);
            }
            else if (note.PendingTitle == title && note.PendingContent == content)
            {
                return note;
            }
            else
            {
                note.PendingTitle = title;
                note.PendingContent = content;
                note.PendingSource = "web";
                note.PendingSequence++;
                note.PendingUpdateAt = _time.GetUtcNow().UtcDateTime;
            }

            await SaveGuardedAsync(cancellationToken);
            return note;
        }

        public async Task<WorkspaceNote> ApplyPendingAsync(int id, string version, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            if (note.PendingContent is null || note.PendingTitle is null) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記目前沒有暫存版本");
            if (version != note.Version) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記已被修改過，請重新讀取最新版本後再套用");

            Promote(note, note.PendingTitle, note.PendingContent, HashContent(note.PendingTitle, note.PendingContent));
            await SaveGuardedAsync(cancellationToken);
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return note;
        }

        public async Task<WorkspaceNote> DiscardOwnPendingAsync(string sourceKey, string source, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var key = NormalizeKey(sourceKey) ?? throw new HttpException(HttpStatusCode.BadRequest, "sourceKey 必填");
            var note = await _db.WorkspaceNote.FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == key, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
            if (note.PendingContent is null) return note;
            if (!string.Equals(note.PendingSource, source, StringComparison.Ordinal))
            {
                throw new HttpException(HttpStatusCode.Conflict, "這份暫存版本不是你寫入的（或已被使用者編輯過），不能由自動更新撤回");
            }

            ClearPending(note);
            await _db.SaveChangesAsync(cancellationToken);
            return note;
        }

        public async Task<WorkspaceNote> DiscardPendingAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            if (note.PendingContent is null) return note;

            ClearPending(note);
            await _db.SaveChangesAsync(cancellationToken);
            return note;
        }

        public async Task DeleteAsync(int id, string? version, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            if (version is not null && version != note.Version)
            {
                throw new HttpException(HttpStatusCode.Conflict, "這篇筆記已被修改過，請重新整理後再刪除");
            }

            // 從這篇筆記建立的草稿保留（只是不再指向筆記）；已索引的問答本來就與筆記無關
            var drafts = await _db.KnowledgeDraft.Where(d => d.NoteID == id).ToListAsync(cancellationToken);
            foreach (var draft in drafts) draft.NoteID = null;
            await _meta.ForgetNoteAsync(id, cancellationToken);
            _db.WorkspaceNote.Remove(note);
            await SaveGuardedAsync(cancellationToken);
        }

        /// <summary>成為新的正式版：正式版號加 1、換新的並行版本，暫存版本隨之失效</summary>
        private void Promote(WorkspaceNote note, string title, string content, string hash)
        {
            note.Title = title;
            note.Content = content;
            note.ContentHash = hash;
            note.UpdateAt = _time.GetUtcNow().UtcDateTime;
            note.Revision++;
            note.Version = NewVersion();
            ClearPending(note);
        }

        private static void ClearPending(WorkspaceNote note)
        {
            note.PendingTitle = null;
            note.PendingContent = null;
            note.PendingSource = null;
            note.PendingBaseRevision = null;
            note.PendingSequence = 0;
            note.PendingUpdateAt = null;
        }

        private async Task<WorkspaceNote?> FindDuplicateAsync(SpaceContext space, string? key, string hash, CancellationToken cancellationToken)
        {
            if (key is not null)
            {
                return await _db.WorkspaceNote.AsNoTracking().FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == key, cancellationToken);
            }
            return await _db.WorkspaceNote.AsNoTracking().FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == null && n.ContentHash == hash, cancellationToken);
        }

        /// <summary>同一個 SourceKey 已存在：內容相同就是重送；內容不同不能默默覆蓋，要走更新</summary>
        private static WorkspaceNote ResolveDuplicate(WorkspaceNote existing, string? key, string hash)
        {
            if (key is not null && existing.ContentHash != hash)
            {
                throw new HttpException(HttpStatusCode.Conflict, $"sourceKey 已存在（筆記 {existing.ID}），請改用更新並帶上版本");
            }
            return existing;
        }

        private async Task<WorkspaceNote> FindAsync(int id, SpaceContext space, bool asNoTracking, CancellationToken cancellationToken)
        {
            var query = asNoTracking ? _db.WorkspaceNote.AsNoTracking() : _db.WorkspaceNote;
            return await query.FirstOrDefaultAsync(n => n.ID == id && n.SpaceID == space.SpaceId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
        }

        private async Task SaveGuardedAsync(CancellationToken cancellationToken)
        {
            try
            {
                await _db.SaveChangesAsync(cancellationToken);
            }
            catch (DbUpdateConcurrencyException)
            {
                throw new HttpException(HttpStatusCode.Conflict, "這篇筆記剛被另一個請求修改了，請重新讀取");
            }
        }

        private static string NormalizeTitle(string title)
        {
            title = title.Trim();
            if (title.Length == 0) throw new HttpException(HttpStatusCode.BadRequest, "標題必填");
            return title;
        }

        private static string? NormalizeKey(string? sourceKey)
        {
            if (string.IsNullOrWhiteSpace(sourceKey)) return null;
            var key = sourceKey.Trim();
            if (key.Length > 200 || key.Any(char.IsControl)) throw new HttpException(HttpStatusCode.BadRequest, "sourceKey 最長 200 字，且不可含控制字元");
            return key;
        }

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }

        private static string NewVersion() => Guid.NewGuid().ToString("N");

        private static string HashContent(string title, string content) =>
            Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(title + "\n" + content)));
    }
}
