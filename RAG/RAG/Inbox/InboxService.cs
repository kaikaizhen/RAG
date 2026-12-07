using Library.Http;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Dtos.Question;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;
using RAG.Services.Interfaces;
using RAG.Webhooks;
using RAG.SpaceRuntime;
using System.Net;
using System.Security.Cryptography;
using System.Text;

namespace RAG.Inbox
{
    public interface IInboxService
    {
        Task<KnowledgeDraft> CreateAsync(string source, string question, string answer, int? qaItemTypeId, string? sourceRef, int? noteId = null, CancellationToken cancellationToken = default);

        Task<List<KnowledgeDraft>> ListAsync(string status, int? noteId = null, CancellationToken cancellationToken = default);

        /// <summary>
        /// 以 sourceRef 新增或更新「待審」的草稿。任何有效的權杖都可以（不綁權杖名稱，換電腦、換權杖都能接著更新），
        /// 但只會動到自動更新放進來的（來源不是 web）；使用者自己在網站建立的不動。
        /// 已經被接受或拒絕的不再更新（回 409，避免使用者拒絕之後又被同樣的內容打擾）
        /// </summary>
        Task<(KnowledgeDraft Draft, bool Created)> UpsertBySourceAsync(string source, string sourceRef, string question, string answer, int? qaItemTypeId, int? noteId, string? baseVersion = null, CancellationToken cancellationToken = default);

        Task<KnowledgeDraft?> FindBySourceAsync(string sourceRef, CancellationToken cancellationToken = default);

        /// <summary>撤回自動更新放進來、仍待審的草稿；本來就沒有時視為完成（回 false）；已審查過的回 409</summary>
        Task<bool> DeleteBySourceAsync(string sourceRef, string? baseVersion = null, CancellationToken cancellationToken = default);

        /// <summary>修改待審草稿；有帶 version 且與目前不同時回 409。只改暫存區，不會動到已索引的知識</summary>
        Task<KnowledgeDraft> UpdateAsync(int id, string question, string answer, int? qaItemTypeId, string? version = null, CancellationToken cancellationToken = default);

        /// <summary>刪除草稿（不論待審、已接受或已拒絕；處理中除外）。已接受草稿產生的正式知識與向量不受影響</summary>
        Task DeleteAsync(int id, string? version = null, CancellationToken cancellationToken = default);

        /// <summary>接受草稿：此時才成為正式知識（寫入資料庫並產生向量）</summary>
        Task<KnowledgeDraft> AcceptAsync(int id, int? qaItemTypeId, string? status, CancellationToken cancellationToken = default);

        Task<KnowledgeDraft> RejectAsync(int id, CancellationToken cancellationToken = default);
    }

    /// <summary>
    /// 暫存區：草稿屬於建立者與其 Space，只有本人能看、能審查。建立草稿也需要該 Space 的 knowledge.write，
    /// 這樣唯讀成員不能拿它灌東西；接受時再由 QuestionService 檢查一次並真正寫入。
    /// </summary>
    public class InboxService : IInboxService
    {
        public const int MaxPendingPerSpace = 200;
        public const int ListLimit = 200;
        public const string DefaultAcceptedStatus = KnowledgeStatus.Inferred;

        /// <summary>處理中（Accepting）超過這段時間視為卡住（例如行程中斷），允許重新認領</summary>
        private static readonly TimeSpan ClaimTimeout = TimeSpan.FromMinutes(2);

        private readonly WenDaHubContext _db;
        private readonly ISpaceContextAccessor _spaceContext;
        private readonly IQuestionService _questions;
        private readonly IWebhookPublisher _webhooks;
        private readonly TimeProvider _time;

        public InboxService(WenDaHubContext db, ISpaceContextAccessor spaceContext, IQuestionService questions, IWebhookPublisher webhooks, TimeProvider time)
        {
            _webhooks = webhooks;
            _db = db;
            _spaceContext = spaceContext;
            _questions = questions;
            _time = time;
        }

        public async Task<KnowledgeDraft> CreateAsync(string source, string question, string answer, int? qaItemTypeId, string? sourceRef, int? noteId = null, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            question = question.Trim();
            answer = answer.Trim();
            if (question.Length == 0 || answer.Length == 0) throw new HttpException(HttpStatusCode.BadRequest, "問題與答案都必填");
            await EnsureQaItemTypeAsync(qaItemTypeId, cancellationToken);

            var hash = HashContent(question, answer);
            var existing = await _db.KnowledgeDraft.FirstOrDefaultAsync(d =>
                d.SpaceID == space.SpaceId && d.UserID == space.UserId && d.ContentHash == hash && d.Status == DraftStatus.Pending, cancellationToken);
            if (existing is not null) return existing; // 同一份內容重送：回傳原本那筆，不重複堆積

            var pending = await _db.KnowledgeDraft.CountAsync(d => d.SpaceID == space.SpaceId && d.UserID == space.UserId && d.Status == DraftStatus.Pending, cancellationToken);
            if (pending >= MaxPendingPerSpace)
            {
                throw new HttpException((HttpStatusCode)429, $"暫存區已有 {MaxPendingPerSpace} 筆待審，請先審查或拒絕一些再送");
            }

            var draft = new KnowledgeDraft
            {
                SpaceID = space.SpaceId,
                UserID = space.UserId,
                Question = question,
                Answer = answer,
                QaItemTypeID = qaItemTypeId,
                Source = source,
                SourceRef = string.IsNullOrWhiteSpace(sourceRef) ? null : sourceRef.Trim(),
                NoteID = noteId,
                ContentHash = hash,
                Status = DraftStatus.Pending,
                CreateAt = _time.GetUtcNow().UtcDateTime
            };
            _db.KnowledgeDraft.Add(draft);
            await _db.SaveChangesAsync(cancellationToken);
            await _webhooks.PublishAsync(space.UserId, space.SpaceId, WebhookEvents.DraftCreated, DraftEventData(draft), cancellationToken);
            return draft;
        }

        public async Task<(KnowledgeDraft Draft, bool Created)> UpsertBySourceAsync(string source, string sourceRef, string question, string answer, int? qaItemTypeId, int? noteId, string? baseVersion = null, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            sourceRef = NormalizeRef(sourceRef);
            question = question.Trim();
            answer = answer.Trim();
            if (question.Length == 0 || answer.Length == 0) throw new HttpException(HttpStatusCode.BadRequest, "問題與答案都必填");
            await EnsureQaItemTypeAsync(qaItemTypeId, cancellationToken);

            var existing = await FindLatestAsync(space, sourceRef, tracked: true, cancellationToken);
            if (existing is null)
            {
                // 帶了基準 version 卻找不到：這題在你讀取之後被使用者刪除了，不悄悄重建
                if (baseVersion is not null) throw new HttpException(HttpStatusCode.Conflict, "這題已在網站上被刪除或處理掉，不會重新建立；請重新讀取後再決定");
                var created = await CreateAsync(source, question, answer, qaItemTypeId, sourceRef, noteId, cancellationToken);
                return (created, true);
            }
            if (existing.Status == DraftStatus.Accepting) throw new HttpException(HttpStatusCode.Conflict, "這題正在處理中，請稍後");
            if (existing.Status != DraftStatus.Pending) throw new HttpException(HttpStatusCode.Conflict, "這題已經被審查過了，不再更新");
            var hash = HashContent(question, answer);
            // 內容完全相同的重送（例如回應遺失後重試）視為已完成，不需要基準版本，也沒有任何覆蓋
            if (existing.ContentHash == hash && (qaItemTypeId is null || existing.QaItemTypeID == qaItemTypeId) && (noteId is null || existing.NoteID == noteId)) return (existing, false);

            // 版本一致性：使用者在網站上改過這題（version 已換新）就不能用舊基準覆蓋
            if (baseVersion is null) throw new HttpException(HttpStatusCode.BadRequest, "更新既有的暫存問題必須帶 baseVersion（先讀取最新的 version）");
            if (baseVersion != existing.Version) throw new HttpException(HttpStatusCode.Conflict, "這題在網站上已被修改過，不覆蓋；請重新讀取最新內容，合併後再送");

            existing.Question = question;
            existing.Answer = answer;
            existing.ContentHash = hash;
            if (qaItemTypeId is not null) existing.QaItemTypeID = qaItemTypeId;
            if (noteId is not null) existing.NoteID = noteId;
            existing.Version = NewVersion();
            await SaveGuardedAsync(cancellationToken);
            return (existing, false);
        }

        public async Task<KnowledgeDraft?> FindBySourceAsync(string sourceRef, CancellationToken cancellationToken = default)
        {
            var space = RequireRead();
            return await FindLatestAsync(space, NormalizeRef(sourceRef), tracked: false, cancellationToken);
        }

        public async Task<bool> DeleteBySourceAsync(string sourceRef, string? baseVersion = null, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            var existing = await FindLatestAsync(space, NormalizeRef(sourceRef), tracked: true, cancellationToken);
            if (existing is null) return false;
            if (existing.Status == DraftStatus.Accepting) throw new HttpException(HttpStatusCode.Conflict, "這題正在處理中，請稍後");
            if (existing.Status != DraftStatus.Pending) throw new HttpException(HttpStatusCode.Conflict, "這題已經被審查過了，不能撤回");
            if (baseVersion is not null && baseVersion != existing.Version) throw new HttpException(HttpStatusCode.Conflict, "這題在網站上已被修改過，不撤回；請重新讀取後再決定");

            _db.KnowledgeDraft.Remove(existing);
            await SaveGuardedAsync(cancellationToken);
            return true;
        }

        /// <summary>使用者自己在網站建立的草稿，來源記為 web；自動更新不動它們</summary>
        public const string HumanSource = "web";

        private async Task<KnowledgeDraft?> FindLatestAsync(SpaceContext space, string sourceRef, bool tracked, CancellationToken cancellationToken)
        {
            var query = tracked ? _db.KnowledgeDraft : _db.KnowledgeDraft.AsNoTracking();
            return await query
                .Where(d => d.SpaceID == space.SpaceId && d.UserID == space.UserId && d.Source != HumanSource && d.SourceRef == sourceRef)
                .OrderByDescending(d => d.ID)
                .FirstOrDefaultAsync(cancellationToken);
        }

        private static string NormalizeRef(string sourceRef)
        {
            var value = (sourceRef ?? string.Empty).Trim();
            if (value.Length == 0 || value.Length > 500) throw new HttpException(HttpStatusCode.BadRequest, "sourceRef 必須是 1~500 字");
            return value;
        }

        public async Task<List<KnowledgeDraft>> ListAsync(string status, int? noteId = null, CancellationToken cancellationToken = default)
        {
            var space = RequireRead();
            if (!DraftStatus.All.Contains(status)) throw new HttpException(HttpStatusCode.BadRequest, "不支援的草稿狀態");

            return await _db.KnowledgeDraft.AsNoTracking()
                .Where(d => d.SpaceID == space.SpaceId && d.UserID == space.UserId && d.Status == status
                    && (noteId == null || d.NoteID == noteId))
                .OrderByDescending(d => d.CreateAt).ThenByDescending(d => d.ID)
                .Take(ListLimit)
                .ToListAsync(cancellationToken);
        }

        public async Task<KnowledgeDraft> UpdateAsync(int id, string question, string answer, int? qaItemTypeId, string? version = null, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            var draft = await GetPendingAsync(id, space, cancellationToken);
            RequireVersion(draft, version);
            question = question.Trim();
            answer = answer.Trim();
            if (question.Length == 0 || answer.Length == 0) throw new HttpException(HttpStatusCode.BadRequest, "問題與答案都必填");
            await EnsureQaItemTypeAsync(qaItemTypeId, cancellationToken);

            draft.Question = question;
            draft.Answer = answer;
            draft.QaItemTypeID = qaItemTypeId;
            draft.ContentHash = HashContent(question, answer);
            draft.Version = NewVersion();
            await SaveGuardedAsync(cancellationToken);
            return draft;
        }

        public async Task DeleteAsync(int id, string? version = null, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            var draft = await _db.KnowledgeDraft.FirstOrDefaultAsync(d => d.ID == id && d.SpaceID == space.SpaceId && d.UserID == space.UserId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此草稿");
            if (draft.Status == DraftStatus.Accepting) throw new HttpException(HttpStatusCode.Conflict, "這筆草稿正在處理中，請稍後");
            RequireVersion(draft, version);

            // 只刪草稿這一列。接受時已把內容複製成獨立的問答與向量，兩者之間沒有外鍵
            _db.KnowledgeDraft.Remove(draft);
            await SaveGuardedAsync(cancellationToken);
        }

        public async Task<KnowledgeDraft> AcceptAsync(int id, int? qaItemTypeId, string? status, CancellationToken cancellationToken = default)
        {
            var space = RequireWrite();
            var draft = await GetClaimableAsync(id, space, cancellationToken);

            var typeId = qaItemTypeId ?? draft.QaItemTypeID
                ?? throw new HttpException(HttpStatusCode.BadRequest, "請選擇要寫入的問題種類細項");

            // 先「認領」：把狀態改成 Accepting 並換新版本。連點或重複送出的第二個請求會在這一步失敗（409），
            // 不會走到下面寫入知識庫的步驟，所以同一筆草稿不可能產生兩筆知識。
            await ClaimAsync(draft, cancellationToken);

            int questionId;
            try
            {
                questionId = await _questions.CreateAsync(new CreateQuestionDto
                {
                    QaItemTypeID = typeId,
                    Question = draft.Question,
                    Answer = draft.Answer,
                    Status = status ?? DefaultAcceptedStatus
                });
            }
            catch
            {
                // 寫入失敗：放回待審，使用者可以重試（QuestionService 已自行補償向量與資料列）
                await ReleaseAsync(draft);
                throw;
            }

            draft.Status = DraftStatus.Accepted;
            draft.QaItemTypeID = typeId;
            draft.AcceptedQuestionID = questionId;
            draft.ReviewedAt = _time.GetUtcNow().UtcDateTime;
            draft.Version = NewVersion();
            await _db.SaveChangesAsync(cancellationToken);
            await _webhooks.PublishAsync(space.UserId, space.SpaceId, WebhookEvents.DraftAccepted, DraftEventData(draft), cancellationToken);
            return draft;
        }

        public async Task<KnowledgeDraft> RejectAsync(int id, CancellationToken cancellationToken = default)
        {
            var space = RequireRead();
            var draft = await GetPendingAsync(id, space, cancellationToken);

            draft.Status = DraftStatus.Rejected;
            draft.ReviewedAt = _time.GetUtcNow().UtcDateTime;
            draft.Version = NewVersion();
            await SaveGuardedAsync(cancellationToken);
            await _webhooks.PublishAsync(space.UserId, space.SpaceId, WebhookEvents.DraftRejected, DraftEventData(draft), cancellationToken);
            return draft;
        }

        /// <summary>通知內容只放編號與來源資訊，不放問答本文；對方需要內容時用自己送出的原件對應 sourceRef</summary>
        private static object DraftEventData(KnowledgeDraft draft) => new
        {
            draftID = draft.ID,
            status = draft.Status,
            source = draft.Source,
            sourceRef = draft.SourceRef,
            questionID = draft.AcceptedQuestionID
        };

        private async Task<KnowledgeDraft> GetPendingAsync(int id, SpaceContext space, CancellationToken cancellationToken)
        {
            var draft = await _db.KnowledgeDraft.FirstOrDefaultAsync(d => d.ID == id && d.SpaceID == space.SpaceId && d.UserID == space.UserId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此草稿");
            if (draft.Status == DraftStatus.Accepting) throw new HttpException(HttpStatusCode.Conflict, "這筆草稿正在處理中，請稍後");
            if (draft.Status != DraftStatus.Pending) throw new HttpException(HttpStatusCode.Conflict, "這筆草稿已經審查過了");
            return draft;
        }

        /// <summary>接受用：待審，或「處理中但已逾時」（前一個請求中斷）的草稿</summary>
        private async Task<KnowledgeDraft> GetClaimableAsync(int id, SpaceContext space, CancellationToken cancellationToken)
        {
            var draft = await _db.KnowledgeDraft.FirstOrDefaultAsync(d => d.ID == id && d.SpaceID == space.SpaceId && d.UserID == space.UserId, cancellationToken)
                ?? throw new HttpException(HttpStatusCode.NotFound, "查無此草稿");

            var stale = draft.Status == DraftStatus.Accepting && draft.ReviewedAt is DateTime claimedAt && _time.GetUtcNow().UtcDateTime - claimedAt > ClaimTimeout;
            if (draft.Status == DraftStatus.Accepting && !stale) throw new HttpException(HttpStatusCode.Conflict, "這筆草稿正在處理中，請稍後");
            if (draft.Status != DraftStatus.Pending && !stale) throw new HttpException(HttpStatusCode.Conflict, "這筆草稿已經審查過了");
            return draft;
        }

        private async Task ClaimAsync(KnowledgeDraft draft, CancellationToken cancellationToken)
        {
            draft.Status = DraftStatus.Accepting;
            draft.ReviewedAt = _time.GetUtcNow().UtcDateTime; // 在 Accepting 時代表認領時間
            draft.Version = NewVersion();
            await SaveGuardedAsync(cancellationToken);
        }

        private async Task ReleaseAsync(KnowledgeDraft draft)
        {
            try
            {
                draft.Status = DraftStatus.Pending;
                draft.ReviewedAt = null;
                draft.Version = NewVersion();
                await _db.SaveChangesAsync();
            }
            catch (DbUpdateException)
            {
                // 放回待審失敗：草稿會停在處理中，逾時後可再次接受
            }
        }

        /// <summary>兩個請求同時改同一筆草稿時，後到的拿到 409，而不是各做一次</summary>
        private async Task SaveGuardedAsync(CancellationToken cancellationToken)
        {
            try
            {
                await _db.SaveChangesAsync(cancellationToken);
            }
            catch (DbUpdateConcurrencyException)
            {
                throw new HttpException(HttpStatusCode.Conflict, "這筆草稿剛被另一個請求處理了，請重新整理");
            }
        }

        private static void RequireVersion(KnowledgeDraft draft, string? version)
        {
            if (version is not null && version != draft.Version)
            {
                throw new HttpException(HttpStatusCode.Conflict, "這筆草稿已被修改過，請重新整理後再改");
            }
        }

        private static string NewVersion() => Guid.NewGuid().ToString("N");

        private async Task EnsureQaItemTypeAsync(int? qaItemTypeId, CancellationToken cancellationToken)
        {
            // 種類屬於 Workspace：只接受目前這個空間自己的細項
            var spaceId = _spaceContext.Current.Space.SpaceId;
            if (qaItemTypeId is int typeId && !await _db.QaItemType.AnyAsync(i => i.ID == typeId && i.QaType.SpaceID == spaceId, cancellationToken))
            {
                throw new HttpException(HttpStatusCode.BadRequest, "查無此問題種類細項");
            }
        }

        private SpaceContext RequireRead() => Require(SpacePermissions.KnowledgeRead);

        private SpaceContext RequireWrite() => Require(SpacePermissions.KnowledgeWrite);

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }

        private static string HashContent(string question, string answer) =>
            Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(question + "\n" + answer)));
    }
}
