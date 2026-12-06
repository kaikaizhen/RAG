using AutoMapper;
using Library.Http;
using RAG.Models.Dtos.QaTypeItem;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;
using RAG.Services.Interfaces;
using RAG.SpaceRuntime;
using System.Net;

namespace RAG.Services
{
    public class QaTypeItemService : IQaTypeItemService
    {
        private readonly IMapper _mapper;
        private readonly IQaTypeItemRepo _qaTypeItemRepo;
        private readonly IQuestionsRepo _questionsRepo;
        private readonly IQaTypeRepo _qaTypeRepo;
        private readonly ISpaceContextAccessor _spaceContext;

        public QaTypeItemService(
            IMapper mapper,
            IQaTypeItemRepo qaTypeItemRepo,
            IQuestionsRepo questionsRepo,
            IQaTypeRepo qaTypeRepo,
            ISpaceContextAccessor spaceContext
        )
        {
            _qaTypeRepo = qaTypeRepo;
            _spaceContext = spaceContext;
            _mapper = mapper;
            _qaTypeItemRepo = qaTypeItemRepo;
            _questionsRepo = questionsRepo;
        }

        public async Task<List<GetQaTypeItemDto>> Get()
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var entities = await _qaTypeItemRepo.GetList(space.SpaceId);
            var dtos = _mapper.Map<List<GetQaTypeItemDto>>(entities);

            return dtos;
        }

        public async Task CreateAsync(CreateQaTypeItemDto dto)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            await EnsureTypeInSpaceAsync(dto.QaTypeID, space);
            var entity = _mapper.Map<QaItemType>(dto);
            await _qaTypeItemRepo.AddAsync(entity);
        }

        public async Task UpdateAsync(UpdateQaTypeItemDto dto)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var qaItem = await _qaTypeItemRepo.GetByIdAsync(dto.ID, space.SpaceId) ?? throw new HttpException((HttpStatusCode)400,"查無此問題種類細項");
            await EnsureTypeInSpaceAsync(dto.QaTypeID, space);

            var entity = _mapper.Map<QaItemType>(dto);
            await _qaTypeItemRepo.UpdateAsync(entity);
        }

        public async Task DeleteAsync(int Id)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var qaItem = await _qaTypeItemRepo.GetByIdAsync(Id, space.SpaceId) ?? throw new HttpException((HttpStatusCode)400, "查無此問題種類細項");

            // 仍有問題使用時拒絕刪除，不連帶刪除問題與向量
            if (await _questionsRepo.AnyByQaItemTypeIdsAsync(new[] { qaItem.ID }))
            {
                throw new HttpException(HttpStatusCode.Conflict, "仍有問題使用此問題種類細項，無法刪除");
            }

            await _qaTypeItemRepo.DeleteAsync(qaItem);
        }

        /// <summary>細項只能放在這個 Workspace 自己的種類底下</summary>
        private async Task EnsureTypeInSpaceAsync(int qaTypeId, SpaceContext space)
        {
            _ = await _qaTypeRepo.GetByIdAsync(qaTypeId, space.SpaceId) ?? throw new HttpException((HttpStatusCode)400, "查無問題種類");
        }

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }
    }
}
