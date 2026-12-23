using AutoMapper;
using Library.Http;
using RAG.Authentication;
using RAG.Rag;
using RAG.Models.Dtos.User;
using RAG.Models.Entities;
using RAG.Repositories.Interfaces;
using RAG.Services.Interfaces;
using RAG.SpaceRuntime;
using System.Net;

namespace RAG.Services
{
    public class UserService : IUserService
    {
        private readonly IMapper _mapper;
        private readonly IRagScopeFactory _ragScopeFactory;
        private readonly IRagGateway _ragGateway;

        private readonly IUserCacheRepo _userCacheRepo;
        private readonly IQuestionsRepo _questionsRepo;
        private readonly ICurrentUserAccessor _currentUser;

        private readonly IPasswordHasher _passwordHasher;

        public UserService(
            IMapper mapper,
            IRagScopeFactory ragScopeFactory,
            IRagGateway ragGateway,
            IUserCacheRepo userCacheRepo,
            IQuestionsRepo questionsRepo,
            ICurrentUserAccessor currentUser,
            IPasswordHasher passwordHasher
        )
        {
            _mapper = mapper;
            _ragScopeFactory = ragScopeFactory;
            _ragGateway = ragGateway;
            _userCacheRepo = userCacheRepo;
            _questionsRepo = questionsRepo;
            _currentUser = currentUser;
            _passwordHasher = passwordHasher;
        }

        public async Task<GetUserDto> GetAsyc(int Id)
        {
            var user = await GetSelfAsync(Id);

            return _mapper.Map<GetUserDto>(user);
        }

        public async Task CreateAsync(CreateUserDto dto)
        {
            if (await _userCacheRepo.IncludeAccountAsync(dto.Account)) throw new HttpException((HttpStatusCode)400, "使用者帳號已經存在，請使用其他帳號註冊");

            var entity = _mapper.Map<UserCache>(dto);

            entity.Password = _passwordHasher.Hash(dto.Password);

            await _userCacheRepo.AddAsync(entity);
        }

        public async Task UpdateAsync(UpdateUserDto dto)
        {
            var user = await GetSelfAsync(dto.ID);

            // 先確認當前密碼，不對就什麼都不改。用 400 而不是 401，前端才不會當成登入過期而登出
            var currentPassword = string.IsNullOrEmpty(dto.CurrentPassword) ? dto.Password : dto.CurrentPassword;
            if (!_passwordHasher.Verify(currentPassword, user.Password, out var needsUpgrade))
                throw new HttpException(HttpStatusCode.BadRequest, "當前密碼不正確");

            // 超過上限的密碼存得進去，但登入時一律驗證失敗，等於把自己鎖在外面
            if (dto.Password.Length > Pbkdf2PasswordHasher.MaxPasswordLength)
                throw new HttpException(HttpStatusCode.BadRequest, $"密碼長度不可超過 {Pbkdf2PasswordHasher.MaxPasswordLength} 個字元");

            var entity = _mapper.Map<UserCache>(dto);

            // 權限相關欄位由伺服器端保留，不接受使用者自行變更
            entity.Manage = user.Manage;
            entity.IsActive = user.IsActive;

            // 帳號（自行註冊者即已驗證的信箱）不可經由更新變更
            entity.Account = user.Account;
            // 沒有換密碼就沿用原本的雜湊；舊版明文或過時的雜湊則趁這次重算
            entity.Password = dto.Password == currentPassword && !needsUpgrade ? user.Password : _passwordHasher.Hash(dto.Password);

            await _userCacheRepo.UpdateAsync(entity);
        }

        public async Task DeleteAsync(int Id)
        {
            var user = await GetSelfAsync(Id);

            // 先刪本人各 Space 的向量（不存在視為成功，可重試），再於交易內刪除 MySQL 資料
            foreach (var item in user.Questions.Where(q => !string.IsNullOrEmpty(q.VectorID)))
            {
                await _ragGateway.DeleteQuestionAsync(_ragScopeFactory.ForVerifiedRecord(item.SpaceID), item.VectorID!);
            }

            await _userCacheRepo.TransactionAsync();

            await _questionsRepo.DeleteRangeAsync(user.Questions.ToList());
            await _userCacheRepo.DeleteAsync(user);

            await _userCacheRepo.CommitAsync();
        }

        #region Private Methods
        /// <summary>
        /// 僅允許存取本人帳號；非本人與不存在一律回 404，避免洩漏其他帳號是否存在
        /// </summary>
        private async Task<UserCache> GetSelfAsync(int Id)
        {
            if (Id != _currentUser.UserId) throw new HttpException(HttpStatusCode.NotFound, "查無使用者");

            return await _userCacheRepo.GetByIdAsync(Id) ?? throw new HttpException(HttpStatusCode.NotFound, "查無使用者");
        }
        #endregion
    }
}
