using Library.Repo;
using Microsoft.EntityFrameworkCore;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;

namespace RAG.Repositories
{
    public class QaTypeRepo : RagRepo<QaType>, IQaTypeRepo
    {
        public QaTypeRepo(WenDaHubContext context) : base(context) { }

        public async Task<QaType?> GetByIdAsync(int Id, int spaceId)
        {
            var query = Query(
                filter: q => q.ID == Id && q.SpaceID == spaceId,
                includes:q=>q.Include(x=>x.QaItemType)
                             .ThenInclude(x=>x.Questions)
            );

            return await query.FirstOrDefaultAsync();
        }

        public async Task<List<QaType>> GetBySpacesAsync(IReadOnlyCollection<int> spaceIds)
        {
            var query = Query(
                filter: q => q.IsActive == true && spaceIds.Contains(q.SpaceID),
                includes: q => q.Include(x => x.Space)
            );

            return await query.ToListAsync();
        }

        public async Task<List<QaType>> GetAsync(int spaceId)
        {
            var query = Query(
                filter:q=>q.IsActive ==true && q.SpaceID == spaceId
            );

            return await query.ToListAsync();
        }
    }
}
