using Asp.Versioning;
using Library.Http;
using Microsoft.AspNetCore.Authorization;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.RateLimiting;
using RAG.Authentication.ApiTokens;
using RAG.Inbox;
using RAG.Notes;
using RAG.Models.Entities;
using RAG.Models.Params.Inbox;
using RAG.Models.ViewModels;
using RAG.Models.ViewModels.Inbox;
using RAG.Spaces;
using System.Net;

namespace RAG.Controllers
{
    /// <summary>
    /// 暫存區：外部服務與使用者自己的 AI 只能把問答放到這裡；本人審查接受後才會寫入知識庫與向量資料庫
    /// </summary>
    [Route("api/v{version:apiVersion}/[controller]")]
    [ApiController]
    [ApiVersion("1.0")]
    [RequireSpaceContext]
    [Tags("暫存區模組")]
    public class InboxController : ControllerBase
    {
        private readonly IInboxService _inbox;
        private readonly INoteService _notes;

        public InboxController(IInboxService inbox, INoteService notes)
        {
            _inbox = inbox;
            _notes = notes;
        }

        /// <summary>
        /// 放一筆問答到暫存區（登入或應用程式權杖皆可；權杖需要 inbox.write）。同一份內容重送會回傳原本那筆
        /// </summary>
        [HttpPost]
        [Authorize(Policy = ApiPolicies.InboxWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status400BadRequest)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status403Forbidden)]
        public async Task<IActionResult> Create([FromBody] CreateDraftParam request)
        {
            var source = User.FindFirst(ApiTokenClaims.TokenName)?.Value ?? "web";
            var draft = await _inbox.CreateAsync(source, request.Question, request.Answer, request.QaItemTypeID, request.SourceRef, noteId: null, cancellationToken: HttpContext.RequestAborted);
            return Ok(ToVM(draft));
        }

        /// <summary>
        /// 以固定識別（sourceRef）新增或更新暫存區的一題（自動更新用；登入或權杖皆可，權杖需要 inbox.write）。
        /// 只會更新自動更新放進來（來源不是 web）、仍待審的那一題，不綁權杖名稱；沒有就建立（201），有就更新（200）；
        /// 已經被接受或拒絕的回 409，不再更新。noteSourceKey 可指定整理自哪一篇筆記
        /// </summary>
        [HttpPut("by-source")]
        [Authorize(Policy = ApiPolicies.InboxWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status201Created)]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status400BadRequest)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> UpsertBySource([FromBody] UpsertDraftBySourceParam request)
        {
            var source = User.FindFirst(ApiTokenClaims.TokenName)?.Value ?? "web";
            int? noteId = string.IsNullOrWhiteSpace(request.NoteSourceKey)
                ? null
                : (await _notes.GetBySourceAsync(request.NoteSourceKey, HttpContext.RequestAborted)).ID;
            var (draft, created) = await _inbox.UpsertBySourceAsync(source, request.SourceRef, request.Question, request.Answer, request.QaItemTypeID, noteId, request.BaseVersion, HttpContext.RequestAborted);
            return created ? StatusCode(StatusCodes.Status201Created, ToVM(draft)) : Ok(ToVM(draft));
        }

        /// <summary>
        /// 用固定識別找回自動更新放進來的那一題（任何有效的權杖都可以，不綁權杖名稱）；沒有回 404
        /// </summary>
        [HttpGet("by-source")]
        [Authorize(Policy = ApiPolicies.InboxRead)]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        public async Task<IActionResult> GetBySource([FromQuery(Name = "ref")] string sourceRef)
        {
            var draft = await _inbox.FindBySourceAsync(sourceRef, HttpContext.RequestAborted);
            return Ok(ToVM(draft ?? throw new HttpException(HttpStatusCode.NotFound, "查無此草稿")));
        }

        /// <summary>
        /// 撤回自動更新放進來、仍待審的那一題（任何有效的權杖都可以）；本來就沒有也回 204（重送安全）；已經被審查過、或帶的 version 已過時的回 409
        /// </summary>
        [HttpDelete("by-source")]
        [Authorize(Policy = ApiPolicies.InboxWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(StatusCodes.Status204NoContent)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> DeleteBySource([FromQuery(Name = "ref")] string sourceRef, [FromQuery] string? version = null)
        {
            await _inbox.DeleteBySourceAsync(sourceRef, version, HttpContext.RequestAborted);
            return NoContent();
        }

        /// <summary>
        /// 列出自動更新放進來、仍待審的題目，含每題目前的 version（讀取最新狀態用；權杖需要 inbox.read 或 inbox.write）。
        /// 不綁權杖名稱（換電腦、換權杖都能接著更新）；使用者自己在網站建立的看不到、也不會被自動更新動到
        /// </summary>
        [HttpGet("mine")]
        [Authorize(Policy = ApiPolicies.InboxRead)]
        [ProducesResponseType(typeof(List<DraftVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> Mine()
        {
            var drafts = await _inbox.ListAsync(DraftStatus.Pending, noteId: null, cancellationToken: HttpContext.RequestAborted);
            return Ok(drafts.Where(d => d.Source != InboxService.HumanSource && d.SourceRef != null).Select(ToVM).ToList());
        }

        /// <summary>
        /// 查詢我在目前 Space 的草稿（預設為待審）
        /// </summary>
        [HttpGet]
        [Authorize]
        [ProducesResponseType(typeof(List<DraftVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> Get([FromQuery] string status = DraftStatus.Pending)
        {
            var drafts = await _inbox.ListAsync(status, noteId: null, cancellationToken: HttpContext.RequestAborted);
            return Ok(drafts.Select(ToVM).ToList());
        }

        /// <summary>
        /// 修改待審草稿的內容
        /// </summary>
        [HttpPut("{id}")]
        [Authorize]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> Update([FromRoute] int id, [FromBody] UpdateDraftParam request)
        {
            var draft = await _inbox.UpdateAsync(id, request.Question, request.Answer, request.QaItemTypeID, request.Version, HttpContext.RequestAborted);
            return Ok(ToVM(draft));
        }

        /// <summary>
        /// 刪除草稿（只動暫存區；已接受草稿產生的知識與向量不受影響）。帶 version 時，版本不同回 409
        /// </summary>
        [HttpDelete("{id}")]
        [Authorize]
        [ProducesResponseType(StatusCodes.Status204NoContent)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status404NotFound)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Delete([FromRoute] int id, [FromQuery] string? version = null)
        {
            await _inbox.DeleteAsync(id, version, HttpContext.RequestAborted);
            return NoContent();
        }

        /// <summary>
        /// 接受草稿：此時才寫入知識庫並產生向量（需要該 Space 的 knowledge.write）
        /// </summary>
        [HttpPost("{id}/accept")]
        [Authorize]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Accept([FromRoute] int id, [FromBody] AcceptDraftParam request)
        {
            var draft = await _inbox.AcceptAsync(id, request.QaItemTypeID, request.Status, HttpContext.RequestAborted);
            return Ok(ToVM(draft));
        }

        /// <summary>
        /// 拒絕草稿（保留紀錄，不會進知識庫）
        /// </summary>
        [HttpPost("{id}/reject")]
        [Authorize]
        [ProducesResponseType(typeof(DraftVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> Reject([FromRoute] int id)
        {
            var draft = await _inbox.RejectAsync(id, HttpContext.RequestAborted);
            return Ok(ToVM(draft));
        }

        private static DraftVM ToVM(KnowledgeDraft draft) => new()
        {
            ID = draft.ID,
            SpaceID = draft.SpaceID,
            Question = draft.Question,
            Answer = draft.Answer,
            QaItemTypeID = draft.QaItemTypeID,
            Source = draft.Source,
            SourceRef = draft.SourceRef,
            Status = draft.Status,
            AcceptedQuestionID = draft.AcceptedQuestionID,
            NoteID = draft.NoteID,
            Version = draft.Version,
            CreateAt = draft.CreateAt,
            ReviewedAt = draft.ReviewedAt
        };
    }
}
