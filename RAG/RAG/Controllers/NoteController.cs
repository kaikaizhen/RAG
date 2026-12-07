using Asp.Versioning;
using Microsoft.AspNetCore.Authorization;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.RateLimiting;
using Library.Http;
using RAG.Authentication;
using RAG.Authentication.ApiTokens;
using RAG.Inbox;
using RAG.Models.Entities;
using RAG.Models.Params.Inbox;
using RAG.Models.Params.Note;
using RAG.Models.ViewModels;
using RAG.Models.ViewModels.Inbox;
using RAG.Models.ViewModels.Note;
using RAG.Notes;
using RAG.Spaces;
using System.Net;

namespace RAG.Controllers
{
    /// <summary>
    /// Workspace Markdown 筆記：存原文、可編輯，不會進向量資料庫。要成為知識，從筆記建立 Q&amp;A 草稿，
    /// 再由使用者在暫存區明確接受（接受才會建立向量）。
    /// </summary>
    [Route("api/v{version:apiVersion}/[controller]")]
    [ApiController]
    [ApiVersion("1.0")]
    [RequireSpaceContext]
    [Tags("筆記模組")]
    public class NoteController : ControllerBase
    {
        private readonly INoteService _notes;
        private readonly IInboxService _inbox;
        private readonly INoteMetaService _meta;
        private readonly INoteFolderService _folders;

        public NoteController(INoteService notes, IInboxService inbox, INoteMetaService meta, INoteFolderService folders)
        {
            _notes = notes;
            _inbox = inbox;
            _meta = meta;
            _folders = folders;
        }

        /// <summary>
        /// 列出目前 Space 的筆記（不含內文，最新修改在前）
        /// </summary>
        [HttpGet]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(List<NoteSummaryVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> List([FromQuery] string[]? tag, [FromQuery] int? folderId = null, [FromQuery] bool unfiled = false, [FromQuery] bool subfolders = true)
        {
            var notes = await _notes.ListAsync(HttpContext.RequestAborted);
            // 沒有讀取 Draft 的權限：只有 Draft、還沒有正式版的新筆記整篇看不到
            if (!CanSeeDrafts) notes = notes.Where(n => n.Revision > 0).ToList();
            var tags = await _meta.TagsForAsync(notes.Select(n => n.ID).ToList(), HttpContext.RequestAborted);

            // ?tag=後端&tag=重要：同時有這些標籤的筆記（不分大小寫）
            var wanted = (tag ?? Array.Empty<string>()).Where(t => !string.IsNullOrWhiteSpace(t)).Select(t => t.Trim()).ToList();
            var visible = wanted.Count == 0
                ? notes
                : notes.Where(n => wanted.All(w => tags.GetValueOrDefault(n.ID)?.Contains(w, StringComparer.OrdinalIgnoreCase) == true)).ToList();

            // ?folderId=3：這個資料夾（預設連同所有子資料夾，subfolders=false 只看這一層）；?unfiled=true：最上層、沒放進任何資料夾的
            if (unfiled)
            {
                visible = visible.Where(n => n.FolderID is null).ToList();
            }
            else if (folderId is int fid)
            {
                var scope = subfolders ? await _folders.SubtreeAsync(fid, HttpContext.RequestAborted) : new HashSet<int> { fid };
                visible = visible.Where(n => n.FolderID is int f && scope.Contains(f)).ToList();
            }

            var paths = await _folders.PathsAsync(HttpContext.RequestAborted);
            return Ok(visible.Select(n => HideDraft(ToSummary(n, tags.GetValueOrDefault(n.ID), paths))).ToList());
        }

        /// <summary>
        /// 取得一篇筆記（含 Markdown 原文與版本）
        /// </summary>
        [HttpGet("{id:int}")]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        public async Task<IActionResult> Get([FromRoute] int id) => Ok(await FullAsync(await VisibleAsync(await _notes.GetAsync(id, HttpContext.RequestAborted))));

        /// <summary>
        /// 用固定識別（sourceKey）找到同一篇筆記
        /// </summary>
        [HttpGet("by-source")]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        public async Task<IActionResult> GetBySource([FromQuery] string key) => Ok(await FullAsync(await VisibleAsync(await _notes.GetBySourceAsync(key, HttpContext.RequestAborted))));

        /// <summary>
        /// 建立筆記。帶 sourceKey 時，同一個識別重送相同內容回傳原本那篇（200），不會重複建立；識別相同但內容不同回 409
        /// </summary>
        [HttpPost]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status201Created)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Create([FromBody] CreateNoteParam request)
        {
            var (note, created) = await _notes.CreateAsync(request.Title, request.Content, request.SourceKey, HttpContext.RequestAborted);
            if (created && request.Tags is { Count: > 0 }) await _meta.SetTagsAsync(note.ID, request.Tags, HttpContext.RequestAborted);
            if (created) await PlaceAsync(note.ID, request.FolderID, request.FolderPath);
            var body = await FullAsync(note);
            return created ? StatusCode(StatusCodes.Status201Created, body) : Ok(body);
        }

        /// <summary>
        /// 使用者儲存：更新正式標題與內文（同一個 ID），正式版號加 1，並清掉暫存版本。必須帶你讀到的 version；
        /// 筆記已被改過回 409。只接受登入的使用者，應用程式權杖（自動更新）不能直接改正式版
        /// </summary>
        [HttpPut("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Update([FromRoute] int id, [FromBody] UpdateNoteParam request)
            => Ok(await FullAsync(await _notes.UpdateAsync(id, request.Title, request.Content, request.Version, HttpContext.RequestAborted)));

        /// <summary>
        /// 自動更新（Hook）用：以固定識別寫入。沒有這個識別的筆記時，先建立成「尚未有正式版」的暫存筆記（201，revision 為 0、isNew 為 true，主清單不顯示，使用者在暫存區套用後才成為正式版第 1 版）；已經有，就只寫入那篇唯一的
        /// 暫存版本（200，覆寫而不是新增），正式內容、正式版號與 version 都不變，所以不需要帶版本、也不會與使用者的儲存衝突。
        /// 內容與正式版或目前暫存相同時不做任何事。
        /// 版本一致性：既有筆記必須帶 baseRevision（讀到的正式版號），網站上的正式版比它新、筆記已被刪除、或暫存版本已被使用者在網站編輯過，一律回 409，不覆蓋人工修改
        /// </summary>
        [HttpPut("by-source")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status201Created)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status400BadRequest)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Stage([FromBody] StageNoteBySourceParam request)
        {
            var source = User.FindFirst(ApiTokenClaims.TokenName)?.Value ?? "web";
            var (note, outcome) = await _notes.StageBySourceAsync(request.SourceKey, request.Title, request.Content, source, request.BaseRevision, HttpContext.RequestAborted);
            // 標籤是使用者的整理結果：只在這次是「建立」時採用，之後的自動更新不改動
            if (outcome == NoteStageOutcome.Created && request.Tags is { Count: > 0 }) await _meta.SetTagsAsync(note.ID, request.Tags, HttpContext.RequestAborted);
            if (outcome == NoteStageOutcome.Created) await PlaceAsync(note.ID, null, request.FolderPath);
            var body = await FullAsync(note);
            return outcome == NoteStageOutcome.Created ? StatusCode(StatusCodes.Status201Created, body) : Ok(body);
        }

        /// <summary>
        /// 使用者編輯暫存版本（只接受登入的使用者）：正式版與正式版號不變，來源改記為 web。必須帶你讀到的暫存 sequence，
        /// 期間被自動更新覆寫會得到 409；注意自動更新之後再寫入，仍會覆寫這份暫存
        /// </summary>
        [HttpPut("{id:int}/pending")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> EditPending([FromRoute] int id, [FromBody] EditPendingParam request)
            => Ok(await FullAsync(await _notes.EditPendingAsync(id, request.Title, request.Content, request.Sequence, HttpContext.RequestAborted)));

        /// <summary>
        /// 把暫存版本套用為正式版（正式版號加 1，暫存清空）。必須帶正式版的 version
        /// </summary>
        [HttpPost("{id:int}/pending/apply")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> ApplyPending([FromRoute] int id, [FromBody] ApplyPendingParam request)
            => Ok(await FullAsync(await _notes.ApplyPendingAsync(id, request.Version, HttpContext.RequestAborted)));

        /// <summary>
        /// 版本歷史（像 Git log）：這篇筆記每一次成為正式版的紀錄，由新到舊，不含內文。Draft 不在歷史裡
        /// </summary>
        [HttpGet("{id:int}/revisions")]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(List<NoteRevisionVM>), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        public async Task<IActionResult> Revisions([FromRoute] int id)
        {
            var note = await VisibleAsync(await _notes.GetAsync(id, HttpContext.RequestAborted));
            var rows = await _notes.ListRevisionsAsync(id, HttpContext.RequestAborted);
            return Ok(rows.Select(r => new NoteRevisionVM { Revision = r.Revision, Title = r.Title, Source = r.Source, Kind = r.Kind, CreateAt = r.CreateAt, ContentLength = r.ContentLength, IsCurrent = r.Revision == note.Revision }).ToList());
        }

        /// <summary>
        /// 讀某一個歷史版本（含 Markdown 原文）
        /// </summary>
        [HttpGet("{id:int}/revisions/{revision:int}")]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(NoteRevisionVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        public async Task<IActionResult> GetRevision([FromRoute] int id, [FromRoute] int revision)
        {
            var note = await VisibleAsync(await _notes.GetAsync(id, HttpContext.RequestAborted));
            var r = await _notes.GetRevisionAsync(id, revision, HttpContext.RequestAborted);
            return Ok(new NoteRevisionVM { Revision = r.Revision, Title = r.Title, Source = r.Source, Kind = r.Kind, CreateAt = r.CreateAt, ContentLength = r.Content.Length, IsCurrent = r.Revision == note.Revision, Content = r.Content });
        }

        /// <summary>
        /// 還原成某個歷史版本（只接受登入的使用者）：像 git revert，不改寫歷史，而是用舊內容產生一個新的正式版（版號加 1）。
        /// 必須帶你讀到的目前正式版 version；目前的 Draft 會隨之失效。內容已與目前相同時什麼都不做
        /// </summary>
        [HttpPost("{id:int}/revisions/{revision:int}/restore")]
        [Authorize]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> RestoreRevision([FromRoute] int id, [FromRoute] int revision, [FromBody] RestoreNoteRevisionParam request)
            => Ok(await FullAsync(await _notes.RestoreRevisionAsync(id, revision, request.Version, HttpContext.RequestAborted)));

        /// <summary>
        /// 自動更新（Hook）撤回暫存版本（任何有效的權杖都可以，不綁權杖名稱；正式版不變；從來沒有正式版的暫存筆記，撤回就是整篇移除）。暫存版本已被使用者在網頁編輯過的回 409；沒有暫存回 200
        /// </summary>
        [HttpDelete("by-source/pending")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> DiscardOwnPending([FromQuery(Name = "key")] string sourceKey)
        {
            return Ok(await AfterDiscardAsync(await _notes.DiscardAutomaticPendingAsync(sourceKey, HttpContext.RequestAborted)));
        }

        /// <summary>
        /// 捨棄暫存版本，正式版不變（沒有暫存時也回 200）
        /// </summary>
        [HttpDelete("{id:int}/pending")]
        [Authorize]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> DiscardPending([FromRoute] int id)
            => Ok(await AfterDiscardAsync(await _notes.DiscardPendingAsync(id, HttpContext.RequestAborted)));

        /// <summary>從來沒有正式版（revision 0）的筆記，捨棄暫存就是整篇移除：回傳移除前的樣子（isNew、沒有暫存），不再讀資料庫</summary>
        private async Task<NoteVM> AfterDiscardAsync(WorkspaceNote note) => note.Revision == 0 ? ToVM(note) : await FullAsync(note);

        /// <summary>
        /// 設定這篇筆記的標籤（完整取代原本的集合；打字即建立，不分大小寫視為同一個）。不改變內容與版號
        /// </summary>
        [HttpPut("{id:int}/tags")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> SetTags([FromRoute] int id, [FromBody] SetNoteTagsParam request)
        {
            await _meta.SetTagsAsync(id, request.Tags, HttpContext.RequestAborted);
            return Ok(await FullAsync(await _notes.GetAsync(id, HttpContext.RequestAborted)));
        }

        /// <summary>
        /// 把筆記移到某個資料夾（folderID 為 null = 移到最上層）。不改變內容與版號
        /// </summary>
        [HttpPut("{id:int}/folder")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> SetFolder([FromRoute] int id, [FromBody] SetNoteFolderParam request)
        {
            await _folders.SetNoteFolderAsync(id, request.FolderID, HttpContext.RequestAborted);
            return Ok(await FullAsync(await _notes.GetAsync(id, HttpContext.RequestAborted)));
        }

        /// <summary>
        /// 關聯另一篇筆記（雙向：對方的關聯清單也會出現這一篇；重複關聯不會產生第二筆）
        /// </summary>
        [HttpPut("{id:int}/related/{otherId:int}")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> AddRelation([FromRoute] int id, [FromRoute] int otherId)
        {
            await _meta.AddRelationAsync(id, otherId, HttpContext.RequestAborted);
            return Ok(await FullAsync(await _notes.GetAsync(id, HttpContext.RequestAborted)));
        }

        /// <summary>
        /// 取消關聯（兩邊都會消失；本來就沒有關聯時也回 200）
        /// </summary>
        [HttpDelete("{id:int}/related/{otherId:int}")]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> RemoveRelation([FromRoute] int id, [FromRoute] int otherId)
        {
            await _meta.RemoveRelationAsync(id, otherId, HttpContext.RequestAborted);
            return Ok(await FullAsync(await _notes.GetAsync(id, HttpContext.RequestAborted)));
        }

        /// <summary>
        /// 刪除筆記（只接受登入的使用者）。帶 version 時，版本不同回 409。從它建立的草稿保留（不再指向筆記），已索引的問答不受影響
        /// </summary>
        [HttpDelete("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(StatusCodes.Status204NoContent)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Delete([FromRoute] int id, [FromQuery] string? version = null)
        {
            await _notes.DeleteAsync(id, version, HttpContext.RequestAborted);
            return NoContent();
        }

        /// <summary>
        /// 從這篇筆記建立一組 Q&amp;A 草稿（進暫存區，不觸發索引）
        /// </summary>
        [HttpPost("{id:int}/drafts")]
        [Authorize(Policy = ApiPolicies.InboxWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> CreateDraft([FromRoute] int id, [FromBody] CreateNoteDraftParam request)
        {
            var note = await _notes.GetAsync(id, HttpContext.RequestAborted);
            var source = User.FindFirst(ApiTokenClaims.TokenName)?.Value ?? "web";
            var draft = await _inbox.CreateAsync(source, request.Question, request.Answer, request.QaItemTypeID, note.SourceKey ?? $"note:{note.ID}", note.ID, HttpContext.RequestAborted);
            return Ok(ToDraft(draft));
        }

        /// <summary>
        /// 列出我從這篇筆記建立的草稿（預設待審；也可查 Accepted / Rejected）
        /// </summary>
        [HttpGet("{id:int}/drafts")]
        [Authorize]
        [ProducesResponseType(typeof(List<DraftVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> ListDrafts([FromRoute] int id, [FromQuery] string status = DraftStatus.Pending)
        {
            await _notes.GetAsync(id, HttpContext.RequestAborted);
            var drafts = await _inbox.ListAsync(status, id, HttpContext.RequestAborted);
            return Ok(drafts.Select(ToDraft).ToList());
        }

        private async Task PlaceAsync(int noteId, int? folderId, string? folderPath)
        {
            var target = folderId ?? await _folders.EnsurePathAsync(folderPath, HttpContext.RequestAborted);
            if (target is not null) await _folders.SetNoteFolderAsync(noteId, target, HttpContext.RequestAborted);
        }

        /// <summary>
        /// 能不能看到 Draft：登入的使用者可以；應用程式權杖要有 note.draft.read，或 note.write（寫 Draft 的人一定要能讀到自己寫的）
        /// </summary>
        private bool CanSeeDrafts =>
            User.HasClaim(ApiTokenClaims.TokenUse, JwtOptions.AccessTokenUse)
            || User.HasClaim(ApiTokenClaims.Scope, ApiTokenScopes.NoteDraftRead)
            || User.HasClaim(ApiTokenClaims.Scope, ApiTokenScopes.NoteWrite);

        /// <summary>只有 Draft、還沒有正式版的筆記，對沒有 Draft 讀取權限的人就是「不存在」</summary>
        private Task<WorkspaceNote> VisibleAsync(WorkspaceNote note)
            => !CanSeeDrafts && note.Revision == 0 ? throw new HttpException(HttpStatusCode.NotFound, "查無此筆記") : Task.FromResult(note);

        private T HideDraft<T>(T vm) where T : NoteSummaryVM
        {
            if (CanSeeDrafts) return vm;
            vm.HasPending = false;
            vm.PendingUpdateAt = null;
            if (vm is NoteVM full) full.Pending = null;
            return vm;
        }

        private async Task<NoteVM> FullAsync(WorkspaceNote n)
        {
            var tags = await _meta.TagsForAsync(new[] { n.ID }, HttpContext.RequestAborted);
            var related = await _meta.RelatedAsync(n.ID, HttpContext.RequestAborted);
            var vm = ToVM(n);
            var paths = await _folders.PathsAsync(HttpContext.RequestAborted);
            // 資料夾剛被設定時，n 還是舊的；以資料庫為準
            var current = await _notes.GetAsync(n.ID, HttpContext.RequestAborted);
            vm.FolderID = current.FolderID;
            vm.FolderPath = current.FolderID is int fid ? paths.GetValueOrDefault(fid) ?? string.Empty : string.Empty;
            vm.Tags = tags.GetValueOrDefault(n.ID) ?? new List<string>();
            vm.Related = related.Select(r => new RelatedNoteVM { ID = r.Id, Title = r.Title, Revision = r.Revision }).ToList();
            var (references, backlinks) = await _meta.ReferencesAsync(n.ID, HttpContext.RequestAborted);
            vm.References = references.Select(r => new RelatedNoteVM { ID = r.Id, Title = r.Title, Revision = r.Revision }).ToList();
            vm.Backlinks = backlinks.Select(r => new RelatedNoteVM { ID = r.Id, Title = r.Title, Revision = r.Revision }).ToList();
            return HideDraft(vm);
        }

        private static NoteSummaryVM ToSummary(WorkspaceNote n, List<string>? tags, Dictionary<int, string> paths) => new()
        {
            ID = n.ID,
            SpaceID = n.SpaceID,
            Title = n.Title,
            SourceKey = n.SourceKey,
            Revision = n.Revision,
            Version = n.Version,
            HasPending = n.PendingContent is not null,
            IsNew = n.Revision == 0,
            PendingUpdateAt = n.PendingUpdateAt,
            ContentLength = n.Content.Length,
            CreateAt = n.CreateAt,
            UpdateAt = n.UpdateAt,
            Tags = tags ?? new List<string>(),
            FolderID = n.FolderID,
            FolderPath = n.FolderID is int f ? paths.GetValueOrDefault(f) ?? string.Empty : string.Empty
        };

        private static NoteVM ToVM(WorkspaceNote n) => new()
        {
            ID = n.ID,
            SpaceID = n.SpaceID,
            Title = n.Title,
            SourceKey = n.SourceKey,
            Revision = n.Revision,
            Version = n.Version,
            HasPending = n.PendingContent is not null,
            IsNew = n.Revision == 0,
            PendingUpdateAt = n.PendingUpdateAt,
            ContentLength = n.Content.Length,
            CreateAt = n.CreateAt,
            UpdateAt = n.UpdateAt,
            Content = n.Content,
            Pending = n.PendingContent is null ? null : new PendingNoteVM
            {
                Title = n.PendingTitle ?? n.Title,
                Content = n.PendingContent,
                Source = n.PendingSource,
                BaseRevision = n.PendingBaseRevision ?? n.Revision,
                Stale = (n.PendingBaseRevision ?? n.Revision) < n.Revision,
                Sequence = n.PendingSequence,
                UpdateAt = n.PendingUpdateAt ?? n.UpdateAt
            }
        };

        private static DraftVM ToDraft(KnowledgeDraft d) => new()
        {
            ID = d.ID,
            SpaceID = d.SpaceID,
            Question = d.Question,
            Answer = d.Answer,
            QaItemTypeID = d.QaItemTypeID,
            Source = d.Source,
            SourceRef = d.SourceRef,
            Status = d.Status,
            AcceptedQuestionID = d.AcceptedQuestionID,
            NoteID = d.NoteID,
            Version = d.Version,
            CreateAt = d.CreateAt,
            ReviewedAt = d.ReviewedAt
        };
    }
}
