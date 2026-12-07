import type { components } from './generated/schema.js';
import { RagApiError, RagUnauthorizedError, RagValidationError, toRagError } from './errors.js';
import { MemoryTokenStore, type StoredSession, type TokenStore } from './tokenStore.js';
import { QuestionQueryType, type MutationResult, type QaType, type QaTypeItem, type Question, type User } from './models.js';

type Schemas = components['schemas'];

export type LoginResult = Schemas['LoginVM'];
export type Space = Schemas['SpaceVM'];
export type CurrentSpace = Schemas['CurrentSpaceVM'];
export type EffectiveSkills = Schemas['EffectiveSkillVM'];
export type ChatAnswer = Schemas['ChatVM'];
export type ChatSummary = Schemas['GetChatHistoryVM'];
export type ChatLogEntry = Schemas['GetChatLogHistoryVM'];
export type SkillBundle = Schemas['SkillBundleVM'];
export type KnowledgeSearchResult = Schemas['KnowledgeSearchVM'];
export type KnowledgeItem = Schemas['KnowledgeItemVM'];

export type RegisterInput = Schemas['RegisterParam'];
export type RegistrationResult = Schemas['RegistrationResultVM'];
export type CreateUserInput = Schemas['CreateUserParam'];
export type UpdateUserInput = Schemas['UpdateUserParam'];
export type CreateQaTypeInput = Schemas['CreateQaTypeParam'];
export type UpdateQaTypeInput = Schemas['UpdateQaTypeParam'];
export type CreateQaTypeItemInput = Schemas['CreateQaTypeItemParam'];
export type UpdateQaTypeItemInput = Schemas['UpdateQaTypeItemParam'];
export type CreateQuestionInput = Schemas['CreateQuestionParam'];
export type UpdateQuestionInput = Schemas['UpdateQuestionParam'];
export type ApiToken = Schemas['ApiTokenVM'];
/** 建立權杖的回應：`token` 明文只會出現這一次 */
export type CreatedApiToken = Schemas['CreateApiTokenVM'];
export type CreateApiTokenInput = Schemas['CreateApiTokenParam'];
export type Draft = Schemas['DraftVM'];
export type UpsertDraftBySourceInput = Schemas['UpsertDraftBySourceParam'];
export type CreateDraftInput = Schemas['CreateDraftParam'];
export type UpdateDraftInput = Schemas['UpdateDraftParam'];
export type AcceptDraftInput = Schemas['AcceptDraftParam'];
export type Note = Schemas['NoteVM'];
export type NoteSummary = Schemas['NoteSummaryVM'];
export type CreateNoteInput = Schemas['CreateNoteParam'];
export type UpdateNoteInput = Schemas['UpdateNoteParam'];
export type StageNoteBySourceInput = Schemas['StageNoteBySourceParam'];
export type NoteRevision = Schemas['NoteRevisionVM'];
export type PendingNote = Schemas['PendingNoteVM'];
export type EditPendingInput = Schemas['EditPendingParam'];
export type RelatedNote = Schemas['RelatedNoteVM'];
export type NoteTag = Schemas['NoteTagVM'];
/** 跨空間檢索可挑選的種類：種類屬於各自的 Workspace，所以帶著它屬於哪個空間 */
export type ReadableQaType = Schemas['GetReadableQaTypeVM'];
export type UpdateNoteTagInput = Schemas['UpdateNoteTagParam'];
export type NoteFolder = Schemas['NoteFolderVM'];
export type CreateNoteFolderInput = Schemas['CreateNoteFolderParam'];
export type UpdateNoteFolderInput = Schemas['UpdateNoteFolderParam'];
export interface NoteListOptions {
  /** 同時有這些標籤（不分大小寫） */
  tags?: string[];
  /** 這個資料夾（預設連同所有子資料夾） */
  folderId?: number;
  /** 只看最上層、沒放進任何資料夾的 */
  unfiled?: boolean;
  /** false = 只看 folderId 這一層，不含子資料夾 */
  subfolders?: boolean;
}
export type CreateNoteDraftInput = Schemas['CreateNoteDraftParam'];
export type DraftStatus = 'Pending' | 'Accepted' | 'Rejected';
/** 檢索範圍：current = 只找目前的空間（預設）；all = 我所有可讀的空間。實際涵蓋哪些空間由伺服器依你的 membership 決定，client 不能指定空間編號 */
export type SearchScope = 'current' | 'all';
export type Webhook = Schemas['WebhookVM'];
/** 建立 webhook 的回應：`secret` 簽章密鑰只會出現這一次 */
export type CreatedWebhook = Schemas['CreateWebhookVM'];
export type SaveWebhookInput = Schemas['SaveWebhookParam'];
export type WebhookDelivery = Schemas['WebhookDeliveryVM'];
/** 可訂閱的事件 */
export type WebhookEvent = 'draft.created' | 'draft.accepted' | 'draft.rejected';

/** ChatStream 事件：chat = 這次問答所屬的聊天室編號（先於文字送出）；text = 一段回答文字 */
export type ChatStreamEvent = { type: 'chat'; chatId: string } | { type: 'text'; text: string };

export const API_VERSION = 'v1';
export const SPACE_HINT_HEADER = 'X-Space-Id';

export interface RagClientOptions {
  /** .NET API 位址（例如 https://rag.example.com）；SDK 只會呼叫 /api/v1/* */
  baseUrl: string;
  tokenStore?: TokenStore;
  fetch?: typeof fetch;
}

export interface RagClientEvents {
  /** 登入、refresh 或登出後 session 改變（null = 已登出） */
  'session-changed': { userId: number } | null;
  /** refresh 失敗，本機 session 已清除，需要重新登入 */
  'session-expired': undefined;
  /** Space selection hint 改變；已清除所有 Space 相關快取 */
  'space-changed': { spaceId: number | null };
}

type Listener<T> = (payload: T) => void;

interface RequestOptions {
  body?: unknown;
  accept?: string;
  signal?: AbortSignal;
  /** 是否附加 Authorization / Space hint 並在 401 時嘗試 refresh */
  authenticated?: boolean;
}

/**
 * RAG API client。授權一律由伺服器決定：Space selection 只是 hint，SDK 不保存任何授權結果、
 * 不建構 RAG scope 或 capability 清單，也不直接連線 RAG Server / Qdrant。
 */
export class RagClient {
  private readonly baseUrl: string;
  private readonly tokenStore: TokenStore;
  private readonly fetchImpl: typeof fetch;
  private readonly listeners = new Map<keyof RagClientEvents, Set<Listener<never>>>();
  private readonly cache = new Map<string, Promise<unknown>>();
  private selectedSpaceId: number | null = null;
  private refreshing: Promise<boolean> | null = null;

  readonly auth = {
    login: (account: string, password: string) => this.login(account, password),
    /**
     * 自行註冊（不需登入）：帳號為信箱，伺服器寄出驗證信。不論信箱是否已註冊回應都相同；
     * 帳號在使用者點擊信中連結後才建立，並取得自己的個人 Space。伺服器未開放註冊時為 503。
     */
    register: (input: RegisterInput) =>
      this.request<RegistrationResult>('POST', '/Auth/Register', { body: input, authenticated: false }),
    /** 驗證信中連結附帶的 token；重複驗證同一個連結視為成功 */
    verifyEmail: (token: string) =>
      this.request<RegistrationResult>('POST', '/Auth/VerifyEmail', { body: { token }, authenticated: false }),
    refresh: () => this.refreshSession(),
    logout: () => this.logout(),
    session: () => this.tokenStore.get(),
  };

  readonly spaces = {
    /** 目前帳號可使用的 Space（伺服器依 membership 決定） */
    list: () => this.cached('spaces', () => this.request<Space[]>('GET', '/Space')),
    /** 建立新空間，你是它的擁有者（owner）；每人最多擁有 10 個。只接受登入。不會自動切換，需要的話再呼叫 select */
    create: async (name: string) => {
      const created = await this.request<Space>('POST', '/Space', { body: { name } });
      this.cache.delete('spaces');
      return created;
    },
    /** 重新命名空間（只有擁有者可以） */
    rename: async (spaceId: number, name: string) => {
      const renamed = await this.request<Space>('PUT', `/Space/${pathId(spaceId)}`, { body: { name } });
      this.cache.clear();
      return renamed;
    },
    /** 伺服器依 selection hint 解析出的 Space；未授權時拋出 RagForbiddenError */
    current: () => this.cached(`space:${this.selectedSpaceId ?? 'auto'}:current`, () => this.request<CurrentSpace>('GET', '/Space/current')),
    /** 設定 Space selection hint（null = 交由伺服器依預設規則選擇）；不代表已授權 */
    select: (spaceId: number | null) => this.selectSpace(spaceId),
    selected: () => this.selectedSpaceId,
  };

  readonly skills = {
    /** 目前 Space 的有效 Skill / Workflow metadata（不含內容） */
    effective: () => this.cached(`space:${this.selectedSpaceId ?? 'auto'}:skills`, () => this.request<EffectiveSkills>('GET', '/Skill/effective')),
    /** 目前 Space 的有效 Skill / Workflow 內容，受 token 預算限制（未指定時使用伺服器預設） */
    bundle: (tokenBudget?: number) => {
      if (tokenBudget !== undefined && !(Number.isInteger(tokenBudget) && tokenBudget > 0)) {
        return Promise.reject(new RagValidationError('tokenBudget must be a positive integer'));
      }
      const query = tokenBudget === undefined ? '' : `?tokenBudget=${tokenBudget}`;
      return this.cached(`space:${this.selectedSpaceId ?? 'auto'}:bundle:${tokenBudget ?? 'default'}`, () => this.request<SkillBundle>('GET', `/Skill/bundle${query}`));
    },
  };

  readonly knowledge = {
    /**
     * 在知識庫檢索（只檢索、不產生答案）；預設只找目前的 Space，scope: 'all' 則涵蓋你所有可讀的 Space（每筆結果標明所屬空間）。
     * status：grounded（有 Verified 證據）/ partial（僅 Stale、Inferred）/ insufficient（無證據）；similar 不可當作依據。
     */
    search: (query: string, options: { type?: string; scope?: SearchScope } = {}) =>
      this.request<KnowledgeSearchResult>('POST', '/Knowledge/search', { body: { query, type: options.type ?? null, scope: options.scope ?? null } }),
  };

  readonly chat = {
    send: (question: string, options: { chatId?: string; type?: string; scope?: SearchScope } = {}) =>
      this.request<ChatAnswer>('POST', '/Chat', { body: { question, chatID: options.chatId ?? null, type: options.type ?? null, scope: options.scope ?? null } }),
    history: () => this.request<ChatSummary[]>('GET', '/Chat'),
    logs: (chatId: string) => this.request<ChatLogEntry[]>('GET', `/Chat/${encodeURIComponent(chatId)}`),
    delete: (chatId: string) => this.request<string>('DELETE', `/Chat/${encodeURIComponent(chatId)}`),
    /**
     * 串流取得回答（POST /Chat/ChatStream，SSE）。先 yield 一次 `chat` 事件（聊天室編號，新對話時即剛建立的編號），
     * 之後 yield `text` 事件，串接即為完整答案。伺服器逐字送出 `data: <字元>`；空的 data 行代表換行字元。
     * 傳入 signal 可中止。
     */
    stream: (question: string, options: { chatId?: string; type?: string; scope?: SearchScope; signal?: AbortSignal } = {}) =>
      this.streamChat(question, options),
  };

  readonly qaTypes = {
    /** 目前 Workspace 的種類 */
    list: () => this.request<QaType[]>('GET', '/QaType'),
    /** 我所有可讀 Workspace 的種類（每個都標明所屬空間，目前的空間排最前面）。檢索時可用 `type: '12,15'` 一次指定多個種類編號 */
    listReadable: () => this.request<ReadableQaType[]>('GET', '/QaType/readable'),
    create: (input: CreateQaTypeInput) => this.request<MutationResult>('POST', '/QaType', { body: input }),
    update: (input: UpdateQaTypeInput) => this.request<MutationResult>('PUT', '/QaType', { body: input }),
    delete: (id: number) => this.request<MutationResult>('DELETE', `/QaType/${pathId(id)}`),
  };

  readonly qaTypeItems = {
    list: () => this.request<QaTypeItem[]>('GET', '/QaTypeItem'),
    create: (input: CreateQaTypeItemInput) => this.request<MutationResult>('POST', '/QaTypeItem', { body: input }),
    update: (input: UpdateQaTypeItemInput) => this.request<MutationResult>('PUT', '/QaTypeItem', { body: input }),
    delete: (id: number) => this.request<MutationResult>('DELETE', `/QaTypeItem/${pathId(id)}`),
  };

  /** 目前 Space 的問答知識庫；範圍由伺服器依 Space 決定，不需（也不能）帶 UserID */
  readonly questions = {
    /** 不帶參數 = 全部；帶 qaTypeId = 依種類查詢 */
    list: (options: { qaTypeId?: number } = {}) => {
      const query = options.qaTypeId === undefined ? `?Type=${QuestionQueryType.All}` : `?Type=${QuestionQueryType.Type}&Id=${pathId(options.qaTypeId)}`;
      return this.request<Question[]>('GET', `/Question${query}`);
    },
    create: (input: CreateQuestionInput) => this.request<MutationResult>('POST', '/Question', { body: input }),
    update: (input: UpdateQuestionInput) => this.request<MutationResult>('PUT', '/Question', { body: input }),
    delete: (id: number) => this.request<MutationResult>('DELETE', `/Question/${pathId(id)}`),
  };

  /** 應用程式權杖：給你自己的 AI / 外部服務用。權杖只能搜尋與放進暫存區，不能直接寫入知識庫；管理權杖本身需要登入 */
  readonly apiTokens = {
    list: () => this.request<ApiToken[]>('GET', '/ApiToken'),
    create: (input: CreateApiTokenInput) => this.request<CreatedApiToken>('POST', '/ApiToken', { body: input }),
    revoke: (id: number) => this.request<MutationResult>('DELETE', `/ApiToken/${pathId(id)}`),
  };

  /** 筆記標籤：屬於目前的 Workspace（Space），別的空間看不到；不同空間可有同名但互相獨立的標籤 */
  readonly noteTags = {
    list: () => this.request<NoteTag[]>('GET', '/NoteTag'),
    /** 自己建立標籤；同名（不分大小寫）已存在時回傳原本那個 */
    create: (input: UpdateNoteTagInput) => this.request<NoteTag>('POST', '/NoteTag', { body: input }),
    update: (id: number, input: UpdateNoteTagInput) => this.request<NoteTag>('PUT', `/NoteTag/${pathId(id)}`, { body: input }),
    delete: (id: number) => this.request<void>('DELETE', `/NoteTag/${pathId(id)}`),
  };

  /** 筆記資料夾：屬於目前的 Workspace，資料夾裡可以再有資料夾（最多 8 層）。list 回傳平面清單，用 parentID 組成樹 */
  readonly noteFolders = {
    list: () => this.request<NoteFolder[]>('GET', '/NoteFolder'),
    create: (input: CreateNoteFolderInput) => this.request<NoteFolder>('POST', '/NoteFolder', { body: input }),
    /** 改名並/或搬移（parentID 為 null = 最上層） */
    update: (id: number, input: UpdateNoteFolderInput) => this.request<NoteFolder>('PUT', `/NoteFolder/${pathId(id)}`, { body: input }),
    /** 刪除資料夾：裡面的子資料夾與筆記移到上一層，不會被刪除 */
    delete: (id: number) => this.request<void>('DELETE', `/NoteFolder/${pathId(id)}`),
  };

  /** 暫存區（目前 Space、只有自己的草稿）：審查並接受後才會寫入知識庫與向量資料庫 */
  readonly inbox = {
    list: (status: DraftStatus = 'Pending') => this.request<Draft[]>('GET', `/Inbox?status=${status}`),
    create: (input: CreateDraftInput) => this.request<Draft>('POST', '/Inbox', { body: input }),
    update: (id: number, input: UpdateDraftInput) => this.request<Draft>('PUT', `/Inbox/${pathId(id)}`, { body: input }),
    /** 接受：此時才寫入知識庫（預設狀態 Inferred）。需要該 Space 的 knowledge.write */
    accept: (id: number, input: AcceptDraftInput = {}) => this.request<Draft>('POST', `/Inbox/${pathId(id)}/accept`, { body: input }),
    reject: (id: number) => this.request<Draft>('POST', `/Inbox/${pathId(id)}/reject`, { body: {} }),
    /**
     * 以固定識別（sourceRef）新增或更新暫存區的一題（自動更新用）：只會動到自動更新放進來（來源不是 web）、仍待審的那一題，不綁權杖名稱（換電腦、換權杖都能接著更新）；
     * 已被接受或拒絕的回 409，不再更新。
     * 題目已存在時必須帶 baseVersion（讀到的 version）；網站上已被人工修改（version 不同）或已被刪除回 409，不會覆蓋。
     */
    upsertBySource: (input: UpsertDraftBySourceInput) => this.request<Draft>('PUT', '/Inbox/by-source', { body: input }),
    getBySource: (sourceRef: string) => this.request<Draft>('GET', `/Inbox/by-source?ref=${encodeURIComponent(sourceRef)}`),
    /** 撤回自動更新放進來、仍待審的那一題（不綁權杖名稱）；本來就沒有也成功。帶 version 時，網站上已被修改過（version 不同）會得到 409 */
    deleteBySource: (sourceRef: string, version?: string) =>
      this.request<void>('DELETE', `/Inbox/by-source?ref=${encodeURIComponent(sourceRef)}${version ? `&version=${encodeURIComponent(version)}` : ''}`),
    /** 列出自動更新放進來、仍待審的題目與目前的 version（不綁權杖名稱）：更新前先讀最新狀態，更新時把 version 當 baseVersion 帶回來 */
    listMine: () => this.request<Draft[]>('GET', '/Inbox/mine'),
    /** 刪除草稿（只動暫存區，已接受草稿產生的知識與向量不受影響）；帶 version 時，版本不同會得到 409 */
    delete: (id: number, version?: string) =>
      this.request<void>('DELETE', `/Inbox/${pathId(id)}${version ? `?version=${encodeURIComponent(version)}` : ''}`),
  };

  /**
   * Workspace Markdown 筆記（目前 Space）：存原文，不進向量資料庫。更新必須帶你讀到的 version，
   * 版本過期會得到 409（RagApiError.status === 409），避免蓋掉別人較新的修改。
   * 正式版號 `revision` 只在使用者儲存或套用暫存時加 1；自動更新只覆寫單一暫存版本 `pending`。
   * 要成為知識：createDraft 建立 Q&A 草稿，再用 `inbox.accept` 明確加入向量索引。
   */
  readonly notes = {
    list: (options: NoteListOptions = {}) => {
      const query = new URLSearchParams();
      for (const tag of options.tags ?? []) query.append('tag', tag);
      if (options.folderId !== undefined) query.set('folderId', String(options.folderId));
      if (options.unfiled) query.set('unfiled', 'true');
      if (options.subfolders === false) query.set('subfolders', 'false');
      const qs = query.toString();
      return this.request<NoteSummary[]>('GET', `/Note${qs ? `?${qs}` : ''}`);
    },
    get: (id: number) => this.request<Note>('GET', `/Note/${pathId(id)}`),
    /** 以固定識別找到同一篇筆記（沒有時 404） */
    getBySource: (sourceKey: string) => this.request<Note>('GET', `/Note/by-source?key=${encodeURIComponent(sourceKey)}`),
    /** 帶 sourceKey 時，重送相同內容會回傳原本那篇，不會重複建立 */
    create: (input: CreateNoteInput) => this.request<Note>('POST', '/Note', { body: input }),
    update: (id: number, input: UpdateNoteInput) => this.request<Note>('PUT', `/Note/${pathId(id)}`, { body: input }),
    /** 版本歷史（像 Git log）：每次成為正式版的紀錄，由新到舊，不含內文；Draft 不在裡面 */
    revisions: (id: number) => this.request<NoteRevision[]>('GET', `/Note/${pathId(id)}/revisions`),
    /** 讀某一個歷史版本（含內文）；超過保留數量而被清掉的回 404 */
    getRevision: (id: number, revision: number) => this.request<NoteRevision>('GET', `/Note/${pathId(id)}/revisions/${revision}`),
    /** 還原成某個歷史版本：用舊內容產生新的正式版（歷史不被改寫）；version 過期回 409，目前的 Draft 會隨之失效 */
    restoreRevision: (id: number, revision: number, version: string) =>
      this.request<Note>('POST', `/Note/${pathId(id)}/revisions/${revision}/restore`, { body: { version } }),
    /**
     * 自動更新（Hook）用：沒有這個 sourceKey 就建立（正式版號 1）；已經有，就只寫入那篇唯一的暫存版本（覆寫，不新增），
     * 正式內容與版號不變，也不會與使用者的儲存衝突。
     * 版本一致性：筆記已存在時必須帶 baseRevision（讀到的 revision）；網站上的正式版較新、筆記已被刪除、或暫存已被使用者在網站編輯過，都回 409，不覆蓋人工修改
     */
    stageBySource: (input: StageNoteBySourceInput) => this.request<Note>('PUT', '/Note/by-source', { body: input }),
    /**
     * 使用者直接編輯暫存版本（正式版與版號不變）。sequence 是你讀到的暫存 sequence；期間被自動更新覆寫會得到 409。
     * 只有登入的使用者可用
     */
    editPending: (id: number, input: EditPendingInput) => this.request<Note>('PUT', `/Note/${pathId(id)}/pending`, { body: input }),
    /** 撤回「自己」（同一把權杖）寫入的暫存版本；別人寫的、或使用者編輯過的回 409。權杖也可使用 */
    discardOwnPending: (sourceKey: string) => this.request<Note>('DELETE', `/Note/by-source/pending?key=${encodeURIComponent(sourceKey)}`),
    /** 把暫存版本套用為正式版（正式版號 +1）；version 是你讀到的正式版 version。只有登入的使用者可用 */
    applyPending: (id: number, version: string) => this.request<Note>('POST', `/Note/${pathId(id)}/pending/apply`, { body: { version } }),
    /** 捨棄暫存版本，正式版不變。只有登入的使用者可用 */
    discardPending: (id: number) => this.request<Note>('DELETE', `/Note/${pathId(id)}/pending`),
    delete: (id: number, version?: string) =>
      this.request<void>('DELETE', `/Note/${pathId(id)}${version ? `?version=${encodeURIComponent(version)}` : ''}`),
    /** 設定這篇筆記完整的標籤集合（取代原本的；打字即建立，標籤屬於目前的 Workspace） */
    setTags: (id: number, tags: string[]) => this.request<Note>('PUT', `/Note/${pathId(id)}/tags`, { body: { tags } }),
    /** 移到某個資料夾；null = 最上層 */
    setFolder: (id: number, folderId: number | null) => this.request<Note>('PUT', `/Note/${pathId(id)}/folder`, { body: { folderID: folderId } }),
    /** 雙向關聯：兩篇筆記各自都看得到對方，重複關聯不會產生第二筆 */
    addRelated: (id: number, otherId: number) => this.request<Note>('PUT', `/Note/${pathId(id)}/related/${pathId(otherId)}`),
    removeRelated: (id: number, otherId: number) => this.request<Note>('DELETE', `/Note/${pathId(id)}/related/${pathId(otherId)}`),
    createDraft: (id: number, input: CreateNoteDraftInput) => this.request<Draft>('POST', `/Note/${pathId(id)}/drafts`, { body: input }),
    drafts: (id: number, status: DraftStatus = 'Pending') => this.request<Draft[]>('GET', `/Note/${pathId(id)}/drafts?status=${status}`),
  };

  /**
   * Webhook：事件發生時，伺服器以簽章的 HTTPS 請求通知你的網址（一律 https、必須是公開網路上的位址）。
   * 驗證方式：`X-RAG-Signature` = `sha256=` + HMAC-SHA256(secret, `<X-RAG-Timestamp>.<body>`)，並檢查時間戳避免重放；
   * 用 payload 的 `id` 去重（重送與重試都是同一個 id）。失敗會自動重試，用完標記 Dead，可手動重送。
   */
  readonly webhooks = {
    list: () => this.request<Webhook[]>('GET', '/Webhook'),
    create: (input: SaveWebhookInput) => this.request<CreatedWebhook>('POST', '/Webhook', { body: input }),
    update: (id: number, input: SaveWebhookInput) => this.request<Webhook>('PUT', `/Webhook/${pathId(id)}`, { body: input }),
    delete: (id: number) => this.request<MutationResult>('DELETE', `/Webhook/${pathId(id)}`),
    /** 送出測試事件（ping）並立刻回報結果 */
    test: (id: number) => this.request<WebhookDelivery>('POST', `/Webhook/${pathId(id)}/test`, { body: {} }),
    deliveries: (id: number) => this.request<WebhookDelivery[]>('GET', `/Webhook/${pathId(id)}/deliveries`),
    /** 手動重送一筆通知（重試次數歸零、立刻送出） */
    redeliver: (id: number, deliveryId: number) =>
      this.request<WebhookDelivery>('POST', `/Webhook/${pathId(id)}/deliveries/${pathId(deliveryId)}/redeliver`, { body: {} }),
  };

  readonly users = {
    get: (id: number) => this.request<User>('GET', `/User/${pathId(id)}`),
    /** 建立帳號；後端要求已登入（不開放匿名自行註冊），新帳號的 manage 一律為 free */
    create: (input: CreateUserInput) => this.request<MutationResult>('POST', '/User', { body: input }),
    update: (input: UpdateUserInput) => this.request<MutationResult>('PUT', '/User', { body: input }),
    delete: (id: number) => this.request<MutationResult>('DELETE', `/User/${pathId(id)}`),
  };

  constructor(options: RagClientOptions) {
    if (!options.baseUrl) throw new Error('baseUrl is required');
    this.baseUrl = options.baseUrl.replace(/\/+$/, '');
    this.tokenStore = options.tokenStore ?? new MemoryTokenStore();
    const fetchImpl = options.fetch ?? globalThis.fetch;
    if (!fetchImpl) throw new Error('fetch is not available; pass options.fetch');
    this.fetchImpl = fetchImpl.bind(globalThis);
  }

  on<K extends keyof RagClientEvents>(event: K, listener: Listener<RagClientEvents[K]>): () => void {
    let set = this.listeners.get(event);
    if (!set) {
      set = new Set();
      this.listeners.set(event, set);
    }
    set.add(listener as Listener<never>);
    return () => set!.delete(listener as Listener<never>);
  }

  private emit<K extends keyof RagClientEvents>(event: K, payload: RagClientEvents[K]): void {
    for (const listener of this.listeners.get(event) ?? []) (listener as Listener<RagClientEvents[K]>)(payload);
  }

  // ---------- session ----------

  private async login(account: string, password: string): Promise<LoginResult> {
    const result = await this.request<LoginResult>('POST', '/Auth/Login', { body: { account, password }, authenticated: false });
    await this.storeSession(result);
    return result;
  }

  private async refreshSession(): Promise<boolean> {
    // 同一時間只發出一次 refresh，其餘請求共用結果
    this.refreshing ??= (async () => {
      const current = await this.tokenStore.get();
      if (!current?.refreshToken) return false;
      try {
        const result = await this.request<LoginResult>('POST', '/Auth/Refresh', { body: { refreshToken: current.refreshToken }, authenticated: false });
        await this.storeSession(result);
        return true;
      } catch (error) {
        if (error instanceof RagApiError && error.status === 401) return false;
        throw error;
      }
    })().finally(() => {
      this.refreshing = null;
    });
    return this.refreshing;
  }

  private async logout(): Promise<void> {
    await this.clearLocalState();
    this.emit('session-changed', null);
  }

  private async storeSession(result: LoginResult): Promise<void> {
    if (typeof result.userID !== 'number' || !result.accessToken || !result.refreshToken) {
      throw new RagApiError(500, 'Invalid session response', result);
    }
    const session: StoredSession = { userId: result.userID, accessToken: result.accessToken, refreshToken: result.refreshToken };
    const previous = await this.tokenStore.get();
    await this.tokenStore.set(session);
    if (previous?.userId !== session.userId) {
      this.selectedSpaceId = null;
      this.cache.clear();
    }
    this.emit('session-changed', { userId: session.userId });
  }

  private async expireSession(): Promise<void> {
    await this.clearLocalState();
    this.emit('session-expired', undefined);
  }

  private async clearLocalState(): Promise<void> {
    await this.tokenStore.clear();
    this.cache.clear();
    this.selectedSpaceId = null;
  }

  // ---------- space ----------

  private selectSpace(spaceId: number | null): void {
    if (spaceId !== null && !(Number.isInteger(spaceId) && spaceId > 0)) {
      throw new RagValidationError('spaceId must be a positive integer or null');
    }
    if (spaceId === this.selectedSpaceId) return;
    this.selectedSpaceId = spaceId;
    this.cache.clear();
    this.emit('space-changed', { spaceId });
  }

  private cached<T>(key: string, load: () => Promise<T>): Promise<T> {
    const existing = this.cache.get(key);
    if (existing) return existing as Promise<T>;
    const pending = load().catch((error: unknown) => {
      this.cache.delete(key);
      throw error;
    });
    this.cache.set(key, pending);
    return pending;
  }

  // ---------- transport ----------

  private async request<T>(method: string, path: string, options: RequestOptions = {}): Promise<T> {
    const response = await this.send(method, path, options);
    const body = await readBody(response);
    if (!response.ok) throw toRagError(response.status, body, response.statusText || `HTTP ${response.status}`);
    return body as T;
  }

  /** 送出請求並處理 401 refresh；回傳尚未讀取 body 的 Response（非 401 的錯誤狀態由呼叫端處理） */
  private async send(method: string, path: string, options: RequestOptions = {}, isRetry = false): Promise<Response> {
    const authenticated = options.authenticated ?? true;
    const headers: Record<string, string> = { Accept: options.accept ?? 'application/json' };
    if (options.body !== undefined) headers['Content-Type'] = 'application/json';

    if (authenticated) {
      const session = await this.tokenStore.get();
      if (!session) throw new RagUnauthorizedError('Not signed in');
      headers.Authorization = `Bearer ${session.accessToken}`;
      if (this.selectedSpaceId !== null) headers[SPACE_HINT_HEADER] = String(this.selectedSpaceId);
    }

    const response = await this.fetchImpl(`${this.baseUrl}/api/${API_VERSION}${path}`, {
      method,
      headers,
      body: options.body === undefined ? undefined : JSON.stringify(options.body),
      signal: options.signal,
    });

    if (response.status === 401 && authenticated) {
      if (!isRetry && (await this.refreshSession())) return this.send(method, path, options, true);
      await this.expireSession();
      throw toRagError(401, await readBody(response), 'Unauthorized');
    }
    return response;
  }

  private async *streamChat(question: string, options: { chatId?: string; type?: string; scope?: SearchScope; signal?: AbortSignal }): AsyncGenerator<ChatStreamEvent, void, void> {
    const response = await this.send('POST', '/Chat/ChatStream', {
      body: { question, chatID: options.chatId ?? null, type: options.type ?? null, scope: options.scope ?? null },
      accept: 'text/event-stream',
      signal: options.signal,
    });
    if (!response.ok) {
      const body = await readBody(response);
      throw toRagError(response.status, body, response.statusText || `HTTP ${response.status}`);
    }
    if (!response.body) return;

    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let boundary: number;
        // 事件以空行分隔；空 data 事件的前後會多出 \n，統一在事件之間略過
        while ((boundary = buffer.indexOf('\n\n')) !== -1) {
          const block = buffer.slice(0, boundary);
          buffer = buffer.slice(boundary + 2);
          const event = parseSseEvent(block);
          if (event) yield event;
        }
        buffer = buffer.replace(/^\n+/, '');
      }
      const tail = parseSseEvent(buffer);
      if (tail) yield tail;
    } finally {
      reader.releaseLock();
    }
  }
}

function pathId(id: number): number {
  if (!Number.isInteger(id) || id <= 0) throw new RagValidationError('id must be a positive integer');
  return id;
}

/**
 * 解析一個 SSE 區塊。依規格，同一事件的多個 data 行以 \n 串接（伺服器把文字中的換行拆成多個 data 行）；
 * 只去掉 `data:` 後面的一個空白。
 * 相容舊格式：舊伺服器逐字送出，換行字元會變成「單一個空的 data 行」，這種情況視為一個換行。
 */
function parseSseEvent(block: string): ChatStreamEvent | null {
  const lines = block.replace(/^\n+/, '').split('\n');
  let name = 'message';
  const dataLines: string[] = [];
  for (const line of lines) {
    if (line.startsWith('event:')) name = line.slice('event:'.length).trim();
    else if (line.startsWith('data:')) dataLines.push(line.slice('data:'.length).replace(/^ /, ''));
  }
  if (dataLines.length === 0) return null;
  const data = dataLines.length === 1 && dataLines[0] === '' ? '\n' : dataLines.join('\n');
  if (name === 'chat') return { type: 'chat', chatId: data.trim() };
  return { type: 'text', text: data };
}

async function readBody(response: Response): Promise<unknown> {
  const text = await response.text();
  if (!text) return undefined;
  const contentType = response.headers.get('content-type') ?? '';
  if (contentType.includes('json')) {
    try {
      return JSON.parse(text) as unknown;
    } catch {
      return text;
    }
  }
  return text;
}
