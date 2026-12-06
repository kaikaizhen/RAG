using Library.Repo.Interfaces;
using RAG.Models.Entities;

namespace RAG.Repositories.Interfaces
{
    public interface IQaTypeRepo:IRagRepo<QaType>
    {
        /// <summary>
        /// 查詢問題種類
        /// </summary>
        /// <param name="Id"></param>
        /// <returns></returns>
        /// <summary>只在這個 Workspace 內找；別的空間的種類視為不存在</summary>
        Task<QaType?> GetByIdAsync(int Id, int spaceId);

        /// <summary>
        /// 查詢問題種類列表
        /// </summary>
        /// <returns></returns>
        Task<List<QaType>> GetAsync(int spaceId);

        /// <summary>多個 Workspace 的啟用中種類（含所屬空間），給「跨空間檢索」挑種類用</summary>
        Task<List<QaType>> GetBySpacesAsync(IReadOnlyCollection<int> spaceIds);
    }
}
