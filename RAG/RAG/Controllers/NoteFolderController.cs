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
    /// 筆記資料夾：屬於 Workspace（Space）的一棵樹，資料夾裡可以再有資料夾（最多 8 層），一篇筆記放在一個資料夾裡
    /// </summary>
    [Route("api/v{version:apiVersion}/[controller]")]
    [ApiController]
    [ApiVersion("1.0")]
    [RequireSpaceContext]
    [Tags("筆記模組")]
    public class NoteFolderController : ControllerBase
    {
        private readonly INoteFolderService _folders;

        public NoteFolderController(INoteFolderService folders) => _folders = folders;

        /// <summary>
        /// 目前 Space 的整棵資料夾樹（平面清單，用 parentID 組成樹；noteCount 只算直接放在該層的筆記）
        /// </summary>
        [HttpGet]
        [Authorize(Policy = ApiPolicies.NoteRead)]
        [ProducesResponseType(typeof(List<NoteFolderVM>), StatusCodes.Status200OK)]
        public async Task<IActionResult> List()
            => Ok((await _folders.ListAsync(HttpContext.RequestAborted)).Select(ToVM).ToList());

        /// <summary>
        /// 建立資料夾（parentID 不帶 = 最上層）；同一個上層底下同名（不分大小寫）回 409，超過 8 層回 400
        /// </summary>
        [HttpPost]
        [Authorize(Policy = ApiPolicies.NoteWrite)]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteFolderVM), StatusCodes.Status200OK)]
        [ProducesResponseType(typeof(ErrorVM), StatusCodes.Status409Conflict)]
        public async Task<IActionResult> Create([FromBody] CreateNoteFolderParam request)
            => Ok(ToVM(await _folders.CreateAsync(request.Name, request.ParentID, HttpContext.RequestAborted)));

        /// <summary>
        /// 改名並/或搬移（只接受登入的使用者）。不能搬進自己或自己的子資料夾底下
        /// </summary>
        [HttpPut("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(typeof(NoteFolderVM), StatusCodes.Status200OK)]
        public async Task<IActionResult> Update([FromRoute] int id, [FromBody] UpdateNoteFolderParam request)
            => Ok(ToVM(await _folders.UpdateAsync(id, request.Name, request.ParentID, HttpContext.RequestAborted)));

        /// <summary>
        /// 刪除資料夾（只接受登入的使用者）：裡面的子資料夾與筆記移到上一層，不會被刪除
        /// </summary>
        [HttpDelete("{id:int}")]
        [Authorize]
        [EnableRateLimiting(InboxRateLimits.Write)]
        [ProducesResponseType(StatusCodes.Status204NoContent)]
        public async Task<IActionResult> Delete([FromRoute] int id)
        {
            await _folders.DeleteAsync(id, HttpContext.RequestAborted);
            return NoContent();
        }

        private static NoteFolderVM ToVM(NoteFolderInfo f) => new() { ID = f.Id, ParentID = f.ParentId, Name = f.Name, NoteCount = f.NoteCount, ChildCount = f.ChildCount };
    }
}
