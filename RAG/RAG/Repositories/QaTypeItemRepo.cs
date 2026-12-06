using Library.Repo;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;

namespace RAG.Repositories
{
    public class QaTypeItemRepo : RagRepo<QaItemType>, IQaTypeItemRepo
    {
        public QaTypeItemRepo(WenDaHubContext context) : base(context) { }

        public async Task<List<QaItemType>> GetList(int spaceId)
        {
            var query = Query(
                filter: q => q.IsActive == true && q.QaType.SpaceID == spaceId
            );

            return await query.ToListAsync();
        }

        public async Task<QaItemType?> GetByIdAsync(int Id, int spaceId)
        {
            var query = Query(
                filter: q => q.ID == Id && q.QaType.SpaceID == spaceId,
                includes:q=>q.Include(x=>x.Questions)
            );

            return await query.FirstOrDefaultAsync();
        }
    }
}
