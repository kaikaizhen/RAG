import { NotesError } from './errors.js';

/**
 * Workspace 筆記（存在問答後端、跟著 Space）的讀寫，給 MCP 用。
 * 用的是使用者在網站上允許時建立的應用程式權杖（space.read、note.read、note.write）：
 * 只能讀筆記、寫 Draft，不能直接改正式版、刪除或還原，正式版一律由使用者在網站上套用。
 */

export interface WorkspaceSpace {
  id: number;
  name: string;
  is_default: boolean;
}

export interface WorkspaceNoteSummary {
  id: number;
  title: string;
  folder: string;
  tags: string[];
  revision: number;
  source_key: string | null;
  has_draft: boolean;
  updated_at: string | null;
}

export interface WorkspaceNote extends WorkspaceNoteSummary {
  content: string;
  draft: { title: string; content: string; stale: boolean } | null;
}

export interface StageInput {
  source_key: string;
  title: string;
  content: string;
  base_revision?: number;
  tags?: string[];
  folder_path?: string;
}

export interface Workspace {
  listSpaces(): Promise<WorkspaceSpace[]>;
  listNotes(input: { space_id?: number; query?: string; tag?: string }): Promise<{ space: WorkspaceSpace; notes: WorkspaceNoteSummary[] }>;
  readNote(input: { id: number; space_id?: number }): Promise<WorkspaceNote>;
  stageNote(input: StageInput & { space_id?: number }): Promise<{ space: WorkspaceSpace; note: WorkspaceNoteSummary; created: boolean }>;
}

type RawNote = {
  id?: number;
  title?: string;
  folderPath?: string;
  tags?: string[];
  revision?: number;
  sourceKey?: string | null;
  hasPending?: boolean;
  updateAt?: string;
  content?: string;
  pending?: { title?: string; content?: string; stale?: boolean } | null;
};

function summary(note: RawNote): WorkspaceNoteSummary {
  return {
    id: note.id ?? 0,
    title: note.title ?? '',
    folder: note.folderPath ?? '',
    tags: note.tags ?? [],
    revision: note.revision ?? 0,
    source_key: note.sourceKey ?? null,
    has_draft: note.hasPending ?? false,
    updated_at: note.updateAt ?? null,
  };
}

/** 問答後端的錯誤轉成 Claude 看得懂、使用者可以處理的說明；其他錯誤照常拋出（只記 log） */
function explain(status: number, text: string): Error {
  if (status === 401) return new NotesError('Workspace 筆記的授權已失效或被撤銷，請到筆記網站的「連接 Claude」重新允許。');
  if (status === 403) return new NotesError('這把授權不能存取這個空間或這個動作（只能讀筆記、寫 Draft）。');
  if (status === 404) return new NotesError('找不到這篇 Workspace 筆記，或它不在這個空間。');
  if (status === 409) return new NotesError(`沒有寫入：網站上的版本比較新、筆記已被刪除，或 Draft 已被使用者在網站上改過。請先用 read_workspace_note 讀最新內容再決定。（${text.slice(0, 200)}）`);
  if (status === 400) return new NotesError(`問答後端拒絕這筆資料：${text.slice(0, 300)}`);
  return new Error(`問答後端回應 ${status}：${text.slice(0, 300)}`);
}

export function createWorkspace(options: { baseUrl: string; token: string; fetch?: typeof fetch }): Workspace {
  const base = `${options.baseUrl.replace(/\/+$/, '')}/api/v1`;
  const fetchImpl = options.fetch ?? fetch;

  async function call<T>(method: string, path: string, spaceId?: number, body?: unknown): Promise<{ status: number; data: T }> {
    const headers: Record<string, string> = { Authorization: `Bearer ${options.token}`, Accept: 'application/json' };
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    if (spaceId !== undefined) headers['X-Space-Id'] = String(spaceId);
    const res = await fetchImpl(`${base}${path}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body), signal: AbortSignal.timeout(20_000) });
    const text = await res.text();
    if (!res.ok) throw explain(res.status, text);
    return { status: res.status, data: (text ? JSON.parse(text) : null) as T };
  }

  async function listSpaces(): Promise<WorkspaceSpace[]> {
    const { data } = await call<Array<{ spaceID?: number; name?: string; isDefault?: boolean }>>('GET', '/Space');
    return data.map((s) => ({ id: s.spaceID ?? 0, name: s.name ?? '', is_default: s.isDefault ?? false }));
  }

  /** 沒指定空間時用預設的；指定了就要是這把授權看得到的空間，避免寫到別的地方 */
  async function resolveSpace(spaceId?: number): Promise<WorkspaceSpace> {
    const spaces = await listSpaces();
    const space = spaceId === undefined ? (spaces.find((s) => s.is_default) ?? (spaces.length === 1 ? spaces[0] : undefined)) : spaces.find((s) => s.id === spaceId);
    if (!space) {
      const names = spaces.map((s) => `${s.id} ${s.name}`).join('、') || '（沒有可用的空間）';
      throw new NotesError(spaceId === undefined ? `請用 space_id 指定空間。可用的空間：${names}` : `這把授權看不到空間 ${spaceId}。可用的空間：${names}`);
    }
    return space;
  }

  return {
    listSpaces,

    async listNotes({ space_id, query, tag }) {
      const space = await resolveSpace(space_id);
      const qs = tag ? `?tag=${encodeURIComponent(tag)}` : '';
      const { data } = await call<RawNote[]>('GET', `/Note${qs}`, space.id);
      const terms = (query ?? '').toLowerCase().split(/\s+/).filter(Boolean);
      const notes = data
        .map(summary)
        .filter((n) => terms.every((t) => [n.title, n.folder, ...n.tags].join('\n').toLowerCase().includes(t)));
      return { space, notes };
    },

    async readNote({ id, space_id }) {
      const space = await resolveSpace(space_id);
      const { data } = await call<RawNote>('GET', `/Note/${id}`, space.id);
      return {
        ...summary(data),
        content: data.content ?? '',
        draft: data.pending ? { title: data.pending.title ?? '', content: data.pending.content ?? '', stale: data.pending.stale ?? false } : null,
      };
    },

    async stageNote({ space_id, source_key, title, content, base_revision, tags, folder_path }) {
      const space = await resolveSpace(space_id);
      const { status, data } = await call<RawNote>('PUT', '/Note/by-source', space.id, {
        sourceKey: source_key,
        title,
        content,
        baseRevision: base_revision ?? null,
        tags: tags ?? null,
        folderPath: folder_path ?? null,
      });
      return { space, note: summary(data), created: status === 201 };
    },
  };
}
