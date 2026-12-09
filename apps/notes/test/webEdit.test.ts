import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp } from '../src/app.js';
import type { Database } from '../src/db.js';
import { createNotes } from '../src/notes.js';
import { createUsers, type Users } from '../src/users.js';
import { createTestDatabase, createTestUser } from './helpers.js';

// 網站上編輯、刪除學習筆記：只動自己的、寫完要標記同步、不能新增。
const TOKEN = 'test-token-test-token-test-token-1234';
const API_TOKEN = 'read-token-read-token-read-token-1234';

let db: Database;
let users: Users;
let ownerId: number;
let otherId: number;
let app: ReturnType<typeof createApp>;
const markDirty = vi.fn();

beforeAll(async () => {
  db = await createTestDatabase();
  users = createUsers(db);
  ownerId = await users.originalUserId();
  otherId = await createTestUser(db, '別人');
  app = createApp({ db, users, worker: { markDirty, tick: async () => {} }, mcpToken: TOKEN, apiToken: API_TOKEN });
});

afterAll(async () => {
  await db.close();
});

beforeEach(() => markDirty.mockClear());

const call = (method: string, path: string, body?: unknown, userId = ownerId) =>
  app.request(path, {
    method,
    headers: { authorization: `Bearer ${API_TOKEN}`, 'x-notes-user': String(userId), 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

describe('改動紀錄', () => {
  let id: number;
  beforeAll(async () => {
    ({ id } = await createNotes(db, ownerId).addEntry({ project: '專案', module: '模組', title: '原標題', what_changed: 'a', why: 'b' }));
  });

  it('只改有送的欄位，並標記同步', async () => {
    const res = await call('PATCH', `/api/entries/${id}`, { title: '新標題', logic_notes: '邏輯' });
    expect(await res.json()).toMatchObject({ id, title: '新標題', updated_fields: ['title', 'logic_notes'] });
    expect(markDirty).toHaveBeenCalledWith(ownerId);
    const { entries } = await createNotes(db, ownerId).searchEntries({ id });
    expect(entries[0]).toMatchObject({ title: '新標題', why: 'b', logic_notes: '邏輯' });
  });

  it('必填欄位不能清空', async () => {
    const res = await call('PATCH', `/api/entries/${id}`, { why: '  ' });
    expect(res.status).toBe(400);
  });

  it('別人改不到也刪不到', async () => {
    expect((await call('PATCH', `/api/entries/${id}`, { title: 'x' }, otherId)).status).toBe(400);
    expect((await call('DELETE', `/api/entries/${id}`, undefined, otherId)).status).toBe(400);
    expect(markDirty).not.toHaveBeenCalled();
  });

  it('刪除', async () => {
    expect(await (await call('DELETE', `/api/entries/${id}`)).json()).toMatchObject({ deleted: { id } });
    expect(markDirty).toHaveBeenCalledWith(ownerId);
  });
});

describe('觀念卡', () => {
  let id: number;
  beforeAll(async () => {
    const notes = createNotes(db, ownerId);
    ({ id } = await notes.saveConcept({ term: 'BOM', plain_explanation: '物料清單', confidence: 'general_definition', example: '舊例子' }));
    await notes.saveConcept({ term: '料號', plain_explanation: '零件編號', confidence: 'general_definition' });
  });

  const form = { term: 'BOM 表', plain_explanation: '產品要用哪些料', confidence: 'code_inferred' as const };

  it('可以改名，沒填的選填欄位會清空', async () => {
    const res = await call('PATCH', `/api/concepts/${id}`, { ...form, why_needed: '算成本' });
    expect(await res.json()).toEqual({ id, term: 'BOM 表' });
    const { concepts } = await createNotes(db, ownerId).searchConcepts({ id });
    expect(concepts[0]).toMatchObject({ term: 'BOM 表', why_needed: '算成本', example: null });
  });

  it('改成已經有的名詞會拒絕', async () => {
    const res = await call('PATCH', `/api/concepts/${id}`, { ...form, term: '料號' });
    expect(res.status).toBe(400);
    expect(((await res.json()) as { error: string }).error).toContain('已經有名詞');
  });

  it('已向同事確認要填確認者', async () => {
    const res = await call('PATCH', `/api/concepts/${id}`, { ...form, confidence: 'colleague_confirmed' });
    expect(res.status).toBe(400);
  });

  it('疑似機密內容不寫入', async () => {
    const res = await call('PATCH', `/api/concepts/${id}`, { ...form, example: 'password=SuperSecret123!' });
    expect(res.status).toBe(400);
  });

  it('用 id 刪除', async () => {
    expect(await (await call('DELETE', `/api/concepts/${id}`)).json()).toMatchObject({ deleted: { id, term: 'BOM 表' } });
  });
});

describe('一般筆記', () => {
  let id: number;
  beforeAll(async () => {
    const notes = createNotes(db, ownerId);
    ({ id } = await notes.saveArticle({ project: '專案', title: '原標題', body: '內文', confidence: 'general_definition' }));
    await notes.saveArticle({ project: '專案', title: '另一篇', body: '內文', confidence: 'general_definition' });
  });

  const form = { title: '新標題', body: '新內文', confidence: 'general_definition' as const };

  it('可以改標題和內文', async () => {
    expect(await (await call('PATCH', `/api/articles/${id}`, form)).json()).toEqual({ id, title: '新標題' });
    const { articles } = await createNotes(db, ownerId).searchArticles({ id });
    expect(articles[0]).toMatchObject({ title: '新標題', body: '新內文', project: '專案' });
  });

  it('同專案標題重複會拒絕', async () => {
    const res = await call('PATCH', `/api/articles/${id}`, { ...form, title: '另一篇' });
    expect(((await res.json()) as { error: string }).error).toContain('已經有標題');
  });

  it('別人改不到', async () => {
    expect((await call('PATCH', `/api/articles/${id}`, form, otherId)).status).toBe(400);
  });

  it('刪除', async () => {
    expect(await (await call('DELETE', `/api/articles/${id}`)).json()).toMatchObject({ deleted: { id } });
  });
});
