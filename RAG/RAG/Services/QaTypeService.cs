using AutoMapper;
using Library.Http;
using RAG.Models.Dtos.QaType;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;
using RAG.Services.Interfaces;
using RAG.Context;
using RAG.SpaceRuntime;
using System.Net;

namespace RAG.Services
{
    public class QaTypeService:IQaTypeService
    {
        private readonly IMapper _mapper;

        private readonly IQaTypeRepo _qaTypeRepo;
        private readonly IQaTypeItemRepo _qaTypeItemRepo;
        private readonly IQuestionsRepo _questionsRepo;
        private readonly ISpaceContextAccessor _spaceContext;
        private readonly ISearchScopeResolver _scopeResolver;


        public QaTypeService(
            IMapper mapper, 
            IQaTypeRepo qaTypeRepo,
            IQaTypeItemRepo qaTypeItemRepo,
            IQuestionsRepo questionsRepo,
            ISpaceContextAccessor spaceContext,
            ISearchScopeResolver scopeResolver
        )
        {
            _spaceContext = spaceContext;
            _scopeResolver = scopeResolver;
            _mapper = mapper;
            _qaTypeRepo = qaTypeRepo;
            _qaTypeItemRepo= qaTypeItemRepo;
            _questionsRepo = questionsRepo;
        }

        public async Task<List<GetQaTypeDto>> GetAsync()
        {
            var space = Require(SpacePermissions.KnowledgeRead);
            var entities = await _qaTypeRepo.GetAsync(space.SpaceId);
            var dtos = _mapper.Map<List<GetQaTypeDto>>(entities);

            return dtos;
        }

        public async Task<List<GetReadableQaTypeDto>> GetReadableAsync()
        {
            Require(SpacePermissions.KnowledgeRead);
            var context = _spaceContext.Current;
            var searched = await _scopeResolver.ResolveAsync(context, SearchScopes.All);
            var types = await _qaTypeRepo.GetBySpacesAsync(searched.SpaceIds);
            var names = searched.Spaces.ToDictionary(s => s.SpaceId, s => s.SpaceName);
            var currentSpaceId = context.Space.SpaceId;

            return types
                .Select(t => new GetReadableQaTypeDto
                {
                    ID = t.ID,
                    NameZh = t.NameZh ?? string.Empty,
                    NameEn = t.NameEn ?? string.Empty,
                    NameOther = t.NameOther ?? string.Empty,
                    SpaceID = t.SpaceID,
                    SpaceName = names.GetValueOrDefault(t.SpaceID) ?? t.Space?.Name ?? string.Empty,
                    IsCurrentSpace = t.SpaceID == currentSpaceId
                })
                // 目前的空間排最前面，其餘依空間編號；同一個空間內依名稱
                .OrderBy(t => t.IsCurrentSpace ? 0 : 1).ThenBy(t => t.SpaceID).ThenBy(t => t.NameZh, StringComparer.CurrentCultureIgnoreCase)
                .ToList();
        }

        public async Task CreateAsync(CreateQaTypeDto dto)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var entity = _mapper.Map<QaType>(dto);
            entity.SpaceID = space.SpaceId;
            await _qaTypeRepo.AddAsync(entity);
        }

        public async Task UpdateAsync(UpdateQaTypeDto dto)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var qa = await _qaTypeRepo.GetByIdAsync(dto.ID, space.SpaceId) ?? throw new HttpException((HttpStatusCode)400,"查無問題種類");

            var entity = _mapper.Map<QaType>(dto);
            entity.SpaceID = qa.SpaceID; // 種類不能被搬到別的 Workspace
            await _qaTypeRepo.UpdateAsync(entity);
        }

        public async Task DeleteAsync(int Id)
        {
            var space = Require(SpacePermissions.KnowledgeWrite);
            var qa = await _qaTypeRepo.GetByIdAsync(Id, space.SpaceId) ?? throw new HttpException((HttpStatusCode)400, "查無問題種類");

            // 仍有問題使用時拒絕刪除，不連帶刪除問題與向量
            if (await _questionsRepo.AnyByQaItemTypeIdsAsync(qa.QaItemType.Select(i => i.ID)))
            {
                throw new HttpException(HttpStatusCode.Conflict, "仍有問題使用此問題種類，無法刪除");
            }

            await _qaTypeRepo.TransactionAsync();

            await _qaTypeItemRepo.DeleteRangeAsync(qa.QaItemType.ToList());
            await _qaTypeRepo.DeleteAsync(qa);

            await _qaTypeRepo.CommitAsync();
        }

        private SpaceContext Require(string permission)
        {
            var space = _spaceContext.Current.Space;
            if (!space.HasPermission(permission)) throw new HttpException(HttpStatusCode.Forbidden, "Forbidden");
            return space;
        }
    }
}
