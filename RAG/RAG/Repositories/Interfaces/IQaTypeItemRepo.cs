using Library.Repo.Interfaces;
using RAG.Models.Entities;

namespace RAG.Repositories.Interfaces
{
    public interface IQaTypeItemRepo:IRagRepo<QaItemType>
    {
        /// <summary>
        /// 查詢問題種類細項列表
        /// </summary>
        /// <returns></returns>
        Task<List<QaItemType>> GetList(int spaceId);

        /// <summary>
        /// 查詢問題種類細項
        /// </summary>
        /// <param name="Id"></param>
        /// <returns></returns>
        /// <summary>只在這個 Workspace 內找（經由所屬種類界定）；別的空間的細項視為不存在</summary>
        Task<QaItemType?> GetByIdAsync(int Id, int spaceId);
    }
}
