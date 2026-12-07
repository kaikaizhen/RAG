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

        /// <summary>版本歷史（像 Git log）：由新到舊，不含內文</summary>
        Task<List<NoteRevisionInfo>> ListRevisionsAsync(int id, CancellationToken cancellationToken = default);

        /// <summary>讀某一個歷史版本（含內文）</summary>
        Task<WorkspaceNoteRevision> GetRevisionAsync(int id, int revision, CancellationToken cancellationToken = default);

        /// <summary>
        /// 還原成某個歷史版本（像 git revert：不改寫歷史，而是用舊內容產生一個新的正式版）。需要帶正式版的 version；
        /// 目前的 Draft 會隨之失效。內容已經與目前相同時什麼都不做
        /// </summary>
        Task<WorkspaceNote> RestoreRevisionAsync(int id, int revision, string version, CancellationToken cancellationToken = default);

        /// <summary>
        /// 自動更新（Hook）用：以固定識別寫入。還沒有筆記就建立（正式版號 1）；已經有，就只寫入那一份唯一的暫存版本
        /// （覆寫，不新增），不碰正式內容與正式版號，所以永遠不會與使用者的儲存衝突
        /// </summary>
        Task<(WorkspaceNote Note, NoteStageOutcome Outcome)> StageBySourceAsync(string sourceKey, string title, string content, string source, int? baseRevision = null, CancellationToken cancellationToken = default);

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
        Task<WorkspaceNote> DiscardAutomaticPendingAsync(string sourceKey, CancellationToken cancellationToken = default);

        /// <summary>捨棄暫存版本（沒有暫存時也視為成功）</summary>
        Task<WorkspaceNote> DiscardPendingAsync(int id, CancellationToken cancellationToken = default);

        Task DeleteAsync(int id, string? version, CancellationToken cancellationToken = default);
    }

    /// <summary>版本歷史的一列（不含內文）</summary>
    public sealed record NoteRevisionInfo(int Revision, string Title, string Source, string Kind, DateTime CreateAt, int ContentLength);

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
            _db.WorkspaceNoteRevision.Add(Snapshot(note, "create", "web"));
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

            Promote(note, title, content, hash, "edit", "web");
            await PruneRevisionsAsync(note, cancellationToken);
            await SaveGuardedAsync(cancellationToken);
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return note;
        }

        /// <summary>使用者自己在網站編輯暫存時，來源記為 web；自動更新不覆蓋這份</summary>
        private const string HumanSource = "web";

        public async Task<(WorkspaceNote Note, NoteStageOutcome Outcome)> StageBySourceAsync(string sourceKey, string title, string content, string source, int? baseRevision = null, CancellationToken cancellationToken = default)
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
                    // 帶了基準版號卻找不到：筆記在你讀取之後被刪除了，不悄悄重建使用者刪掉的東西
                    if (baseRevision is not null) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記已在網站上被刪除，不會重新建立；請重新讀取後再決定");
                    // 沒有這篇筆記：先放進暫存區（還不是正式筆記，版號 0），使用者套用後才成為正式版第 1 版
                    var staged = await CreateStagedAsync(space, key, title, content, source, cancellationToken);
                    if (staged is null) continue; // 同一瞬間另一個請求先建立了：重來一次，走更新暫存的路徑
                    return (staged, NoteStageOutcome.Created);
                }

                // 與目前暫存完全相同：視為已完成（例如回應遺失後重試），不需要基準版號
                if (note.PendingContent is not null && note.PendingTitle == title && note.PendingContent == content)
                {
                    return (note, NoteStageOutcome.Unchanged);
                }

                // 版本一致性：修改必須基於目前的正式版。基準缺少或過舊（網站上已被人工更新）一律拒絕，由呼叫端重新讀取後自行合併
                if (baseRevision is null) throw new HttpException(HttpStatusCode.BadRequest, "更新既有筆記必須帶 baseRevision（先讀取最新版本，用它的 revision 當基準）");
                if (baseRevision != note.Revision)
                {
                    throw new HttpException(HttpStatusCode.Conflict, $"網站上的正式版已經是第 {note.Revision} 版（你的修改基於第 {baseRevision} 版）；請重新讀取最新版本，合併後再送，不會覆蓋人工修改");
                }

                var hash = HashContent(title, content);
                // 暫存版本已被使用者在網站編輯過：不覆蓋人工修改。不綁權杖名稱：不同名稱的權杖（換電腦、換權杖）寫的暫存可以接著更新
                if (note.PendingContent is not null && note.PendingSource == HumanSource)
                {
                    throw new HttpException(HttpStatusCode.Conflict, "暫存版本已被使用者在網站編輯過，不覆蓋；請重新讀取暫存版本，等使用者套用或捨棄後再送");
                }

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

        /// <summary>建立「尚未有正式版」的筆記：版號 0、只有暫存版本；使用者套用後才成為正式版第 1 版。同一瞬間已有人建立時回傳 null</summary>
        private async Task<WorkspaceNote?> CreateStagedAsync(SpaceContext space, string key, string title, string content, string source, CancellationToken cancellationToken)
        {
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
                Content = string.Empty,
                SourceKey = key,
                ContentHash = string.Empty,
                CreateAt = now,
                UpdateAt = now,
                Revision = 0,
                Version = NewVersion(),
                PendingTitle = title,
                PendingContent = content,
                PendingSource = source.Length > 100 ? source[..100] : source,
                PendingBaseRevision = 0,
                PendingSequence = 1,
                PendingUpdateAt = now
            };
            _db.WorkspaceNote.Add(note);
            try
            {
                await _db.SaveChangesAsync(cancellationToken);
                return note;
            }
            catch (DbUpdateException)
            {
                _db.Entry(note).State = EntityState.Detached; // ux_note_space_source：另一個請求先建立了
                return null;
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
                note.PendingSource = HumanSource;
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
            // 暫存版本是基於舊的正式版寫的：不能套用，否則會蓋掉之後的人工修改（正常情況下正式版一更新就已清掉暫存，這裡是最後一道防線）
            if (note.PendingBaseRevision is int baseRev && baseRev != note.Revision) throw new HttpException(HttpStatusCode.Conflict, "這份暫存版本是基於舊版本寫的，不能直接套用；請捨棄後重新產生");

            var draftSource = string.IsNullOrEmpty(note.PendingSource) ? "web" : note.PendingSource;
            Promote(note, note.PendingTitle, note.PendingContent, HashContent(note.PendingTitle, note.PendingContent), "apply", draftSource);
            await PruneRevisionsAsync(note, cancellationToken);
            await SaveGuardedAsync(cancellationToken);
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return note;
        }

        public async Task<WorkspaceNote> DiscardAutomaticPendingAsync(string sourceKey, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var key = NormalizeKey(sourceKey) ?? throw new HttpException(HttpStatusCode.BadRequest, "sourceKey 必填");
            var note = await _db.WorkspaceNote.FirstOrDefaultAsync(n => n.SpaceID == space.SpaceId && n.SourceKey == key, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記");
            if (note.PendingContent is null) return note;
            if (note.PendingSource == HumanSource)
            {
                throw new HttpException(HttpStatusCode.Conflict, "這份暫存版本已被使用者在網站編輯過，不能由自動更新撤回");
            }

            ClearPending(note);
            if (note.Revision == 0)
            {
                await RemoveAsync(note, cancellationToken); // 從來沒有正式版：撤回就是整篇不存在
                return note;
            }
            await _db.SaveChangesAsync(cancellationToken);
            return note;
        }

        public async Task<WorkspaceNote> DiscardPendingAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            if (note.PendingContent is null) return note;

            ClearPending(note);
            if (note.Revision == 0)
            {
                await RemoveAsync(note, cancellationToken); // 從來沒有正式版：捨棄暫存就是整篇不存在
                return note;
            }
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

            await RemoveAsync(note, cancellationToken);
        }

        private async Task RemoveAsync(WorkspaceNote note, CancellationToken cancellationToken)
        {
            // 從這篇筆記建立的草稿保留（只是不再指向筆記）；已索引的問答本來就與筆記無關
            var drafts = await _db.KnowledgeDraft.Where(d => d.NoteID == note.ID).ToListAsync(cancellationToken);
            foreach (var draft in drafts) draft.NoteID = null;
            await _meta.ForgetNoteAsync(note.ID, cancellationToken);
            _db.WorkspaceNoteRevision.RemoveRange(await _db.WorkspaceNoteRevision.Where(r => r.NoteID == note.ID).ToListAsync(cancellationToken));
            _db.WorkspaceNote.Remove(note);
            await SaveGuardedAsync(cancellationToken);
        }

        /// <summary>每篇筆記保留的歷史版本數（超過的最舊版本會被清掉）</summary>
        public const int MaxRevisions = 100;

        /// <summary>成為新的正式版：正式版號加 1、換新的並行版本，暫存版本隨之失效，並留下這一版的歷史快照</summary>
        private void Promote(WorkspaceNote note, string title, string content, string hash, string kind, string source)
        {
            note.Title = title;
            note.Content = content;
            note.ContentHash = hash;
            note.UpdateAt = _time.GetUtcNow().UtcDateTime;
            note.Revision++;
            note.Version = NewVersion();
            ClearPending(note);
            _db.WorkspaceNoteRevision.Add(Snapshot(note, kind, source));
        }

        private static WorkspaceNoteRevision Snapshot(WorkspaceNote note, string kind, string source) => new()
        {
            Note = note,
            SpaceID = note.SpaceID,
            Revision = note.Revision,
            Title = note.Title,
            Content = note.Content,
            Source = source.Length > 100 ? source[..100] : source,
            Kind = kind,
            CreateAt = note.UpdateAt
        };

        private async Task PruneRevisionsAsync(WorkspaceNote note, CancellationToken cancellationToken)
        {
            var cutoff = note.Revision - MaxRevisions;
            if (cutoff <= 0 || note.ID == 0) return;
            var old = await _db.WorkspaceNoteRevision.Where(r => r.NoteID == note.ID && r.Revision <= cutoff).ToListAsync(cancellationToken);
            _db.WorkspaceNoteRevision.RemoveRange(old);
        }

        public async Task<List<NoteRevisionInfo>> ListRevisionsAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            await FindAsync(id, space, asNoTracking: true, cancellationToken);
            return await _db.WorkspaceNoteRevision.AsNoTracking()
                .Where(r => r.NoteID == id && r.SpaceID == space.SpaceId)
                .OrderByDescending(r => r.Revision)
                .Select(r => new NoteRevisionInfo(r.Revision, r.Title, r.Source, r.Kind, r.CreateAt, r.Content.Length))
                .ToListAsync(cancellationToken);
        }

        public async Task<WorkspaceNoteRevision> GetRevisionAsync(int id, int revision, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            await FindAsync(id, space, asNoTracking: true, cancellationToken);
            return await _db.WorkspaceNoteRevision.AsNoTracking().FirstOrDefaultAsync(r => r.NoteID == id && r.SpaceID == space.SpaceId && r.Revision == revision, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無這個版本（可能超過保留數量而被清掉）");
        }

        public async Task<WorkspaceNote> RestoreRevisionAsync(int id, int revision, string version, CancellationToken cancellationToken = default)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var note = await FindAsync(id, space, asNoTracking: false, cancellationToken);
            var target = await _db.WorkspaceNoteRevision.AsNoTracking().FirstOrDefaultAsync(r => r.NoteID == id && r.SpaceID == space.SpaceId && r.Revision == revision, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無這個版本（可能超過保留數量而被清掉）");
            if (version != note.Version) throw new HttpException(HttpStatusCode.Conflict, "這篇筆記已被修改過，請重新讀取最新版本後再還原");

            var hash = HashContent(target.Title, target.Content);
            if (hash == note.ContentHash && target.Title == note.Title) return note; // 已經是這個內容

            Promote(note, target.Title, target.Content, hash, "restore", "web");
            await PruneRevisionsAsync(note, cancellationToken);
            await SaveGuardedAsync(cancellationToken);
            await _meta.SyncReferencesAsync(note.ID, note.Content, cancellationToken);
            return note;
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
