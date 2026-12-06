using Asp.Versioning;
using Microsoft.AspNetCore.Authorization;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.RateLimiting;
using RAG.Authentication.ApiTokens;
using RAG.Inbox;
using RAG.Models.Params.Note;
using RAG.Models.ViewModels;
using RAG.Models.ViewModels.Note;
using RAG.Notes;
using RAG.Spaces;

namespace RAG.Controllers
{
    /// <summary>
    /// 筆記標籤：像 Notion 的多選屬性，<b>屬於 Workspace（Space）</b>——只有這個空間的成員看得到，
    /// 不同空間可以有同名但互相獨立的標籤。可以直接建立，也可以在設定筆記標籤時打字建立；這裡負責建立、列出、改名、換色、刪除
    /// </summary>
    [Route("api/v{version:apiVersion}/[controller]")]
    [ApiController]
    [ApiVersion("1.0")]
    [RequireSpaceContext]
    [Tags("筆記模組")]
    public class NoteTagController : ControllerBase
    {
        private readonly INoteMetaService _meta;

        public NoteTagController(INoteMetaService meta) => _meta = meta;

        /// <summary>
        /// 列出目前 Space 的標籤與各自的筆記數
        /// </summary>
        [HttpGet]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(List<NoteTagVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> List()
        {
            var tags = await _meta.ListTagsAsync(HttpContext.RequestAborted);
            return Ok(tags.Select(ToVM).ToList());
        }

        /// <summary>
        /// 自己建立標籤（只屬於目前的 Space，其他空間看不到）；同名（不分大小寫）已存在時回傳原本那個（200）
        /// </summary>
        [HttpPost]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteTagVM), StatusCodes.Status201Created)]
        [ProducesResponseType(typeof(NoteTagVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> Create([FromBody] UpdateNoteTagParam request)
        {
            var (tag, created) = await _meta.CreateTagAsync(request.Name, request.Color, HttpContext.RequestAborted);
            return created ? StatusCode(StatusCodes.Status201Created, ToVM(tag)) : Ok(ToVM(tag));
        }

        /// <summary>
        /// 改名或換色（顏色可用預設色票名稱或自訂 #RRGGBB；只接受登入的使用者）；名稱與同 Space 的其他標籤重複（不分大小寫）回 409
        /// </summary>
        [HttpPut("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteTagVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Update([FromRoute] int id, [FromBody] UpdateNoteTagParam request)
            => Ok(ToVM(await _meta.UpdateTagAsync(id, request.Name, request.Color, HttpContext.RequestAborted)));

        /// <summary>
        /// 刪除標籤（只接受登入的使用者）：從所有筆記移除，筆記本身不受影響
        /// </summary>
        [HttpDelete("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(StatusCodes.Status204NoContent)]
        public async Task<IActionResult> Delete([FromRoute] int id)
        {
            await _meta.DeleteTagAsync(id, HttpContext.RequestAborted);
            return NoContent();
        }

        private static NoteTagVM ToVM(NoteTagInfo t) => new() { ID = t.Id, Name = t.Name, Color = t.Color, NoteCount = t.NoteCount };
    }
}
