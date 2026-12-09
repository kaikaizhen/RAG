import type { Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { serve } from '@hono/node-server';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createApp } from '../src/app.js';
import type { Database } from '../src/db.js';
import { WORKSPACE_NOT_LINKED } from '../src/mcp.js';
import { createUsers, type Users } from '../src/users.js';
import { createTestDatabase } from './helpers.js';

// Workspace 筆記：MCP 透過使用者允許時建立的問答權杖讀寫問答後端。問答後端用假的 fetch 代替，記下收到的請求。
const TOKEN = 'test-token-test-token-test-token-1234';
const API_TOKEN = 'read-token-read-token-read-token-1234';
const SYNC_KEY = 'sync-key-sync-key-sync-key-sync-key-1234';
const RAG_TOKEN = 'rag_api_token_for_workspace_notes_0001';

interface Seen {
  method: string;
  path: string;
  space: string | null;
  auth: string | null;
  body: unknown;
}

let db: Database;
let users: Users;
let ownerId: number;
let server: Server;
let baseUrl: string;
let seen: Seen[];
/** 下一個 PUT /Note/by-source 要回的狀態碼 */
let stageStatus: number;

const NOTE = {
  id: 7,
  title: '部署流程',
  folderPath: '部署',
  tags: ['伺服器'],
  revision: 3,
  sourceKey: 'claude/deploy',
  hasPending: false,
  updateAt: '2026-12-01T00:00:00Z',
};

const fakeRag: typeof fetch = async (input, init) => {
  const url = new URL(String(input));
  const headers = new Headers(init?.headers);
  const path = url.pathname.replace('/api/v1', '') + url.search;
  seen.push({
    method: init?.method ?? 'GET',
    path,
    space: headers.get('x-space-id'),
    auth: headers.get('authorization'),
    body: init?.body ? JSON.parse(String(init.body)) : undefined,
  });
  if (headers.get('authorization') !== `Bearer ${RAG_TOKEN}`) return new Response('unauthorized', { status: 401 });
  const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
  if (path === '/Space') return json([{ spaceID: 1, name: '個人', isDefault: true }, { spaceID: 2, name: '團隊', isDefault: false }]);
  if (path.startsWith('/Note?') || path === '/Note') return json([NOTE, { ...NOTE, id: 8, title: '請假規則', folderPath: '人事', tags: [], sourceKey: null }]);
  if (path === '/Note/7') return json({ ...NOTE, content: '# 部署', pending: { title: '部署流程', content: '# 新版', stale: false } });
  if (path === '/Note/by-source') {
    if (stageStatus === 409) return new Response('revision conflict', { status: 409 });
    return json({ ...NOTE, hasPending: true }, stageStatus);
  }
  return new Response('not found', { status: 404 });
};

beforeAll(async () => {
  db = await createTestDatabase();
  users = createUsers(db, undefined, SYNC_KEY);
  ownerId = await users.originalUserId();
  const app = createApp({ db, users, mcpToken: TOKEN, apiToken: API_TOKEN, ragApiUrl: 'http://rag.test', ragFetch: fakeRag });
  await new Promise<void>((resolve) => {
    server = serve({ fetch: app.fetch, port: 0, hostname: '127.0.0.1' }, () => resolve()) as Server;
  });
  baseUrl = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

afterAll(async () => {
  await new Promise((resolve) => server.close(resolve));
  await db.close();
});

beforeEach(() => {
  seen = [];
  stageStatus = 200;
});

const api = (method: string, body?: unknown) =>
  fetch(`${baseUrl}/api/workspace-link`, {
    method,
    headers: { authorization: `Bearer ${API_TOKEN}`, 'x-notes-user': String(ownerId), 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

async function callTool(name: string, args: Record<string, unknown>) {
  const client = new Client({ name: 'test', version: '1.0.0' });
  await client.connect(new StreamableHTTPClientTransport(new URL(`${baseUrl}/mcp`), { requestInit: { headers: { Authorization: `Bearer ${TOKEN}` } } }));
  try {
    const result = await client.callTool({ name, arguments: args });
    const text = (result.content as Array<{ text: string }>)[0]!.text;
    return { isError: Boolean(result.isError), text, json: result.isError ? null : (JSON.parse(text) as Record<string, any>) };
  } finally {
    await client.close();
  }
}

describe('還沒允許時', () => {
  it('工具說明要去網站允許，不會呼叫問答後端', async () => {
    const result = await callTool('list_workspace_notes', {});
    expect(result.isError).toBe(true);
    expect(result.text).toBe(WORKSPACE_NOT_LINKED);
    expect(seen).toEqual([]);
  });

  it('狀態是沒有連結', async () => {
    expect(await (await api('GET')).json()).toEqual({ linked: false, token_id: null, available: true });
  });
});

describe('連結', () => {
  it('權杖不能用就不保存', async () => {
    const res = await api('PUT', { token: 'wrong_token_wrong_token', token_id: 3 });
    expect(res.status).toBe(400);
    expect(await (await api('GET')).json()).toMatchObject({ linked: false });
  });

  it('保存時加密，API 不回傳權杖本身', async () => {
    const res = await api('PUT', { token: RAG_TOKEN, token_id: 42 });
    expect(await res.json()).toEqual({ linked: true, token_id: 42 });
    const { rows } = await db.query<{ rag_api_token_enc: string }>('SELECT rag_api_token_enc FROM users WHERE id = $1', [ownerId]);
    expect(rows[0]!.rag_api_token_enc).not.toContain(RAG_TOKEN);
  });
});

describe('連結之後', () => {
  beforeAll(async () => {
    await api('PUT', { token: RAG_TOKEN, token_id: 42 });
  });

  it('列出筆記和空間，關鍵字比對標題、資料夾、標籤', async () => {
    const { json } = await callTool('list_workspace_notes', { query: '伺服器' });
    expect(json!.space).toEqual({ id: 1, name: '個人', is_default: true });
    expect(json!.spaces).toHaveLength(2);
    expect(json!.notes.map((n: { id: number }) => n.id)).toEqual([7]);
    expect(seen.every((s) => s.auth === `Bearer ${RAG_TOKEN}`)).toBe(true);
  });

  it('指定空間就把請求送到那個空間；看不到的空間會拒絕', async () => {
    await callTool('list_workspace_notes', { space_id: 2 });
    expect(seen.find((s) => s.path.startsWith('/Note'))!.space).toBe('2');
    const denied = await callTool('list_workspace_notes', { space_id: 99 });
    expect(denied.isError).toBe(true);
    expect(denied.text).toContain('看不到空間 99');
  });

  it('讀一篇時一併回傳 Draft', async () => {
    const { json } = await callTool('read_workspace_note', { id: 7 });
    expect(json).toMatchObject({ id: 7, revision: 3, content: '# 部署', draft: { content: '# 新版' } });
  });

  it('寫 Draft 用 by-source，帶上 base_revision', async () => {
    stageStatus = 201;
    const { json } = await callTool('save_workspace_note_draft', { source_key: 'claude/deploy', title: '部署流程', content: '# 新版', base_revision: 3 });
    expect(json).toMatchObject({ created: true, note: { id: 7, has_draft: true } });
    const put = seen.find((s) => s.method === 'PUT')!;
    expect(put.path).toBe('/Note/by-source');
    expect(put.body).toMatchObject({ sourceKey: 'claude/deploy', baseRevision: 3, content: '# 新版' });
  });

  it('版本衝突時告訴 Claude 先讀最新內容', async () => {
    stageStatus = 409;
    const result = await callTool('save_workspace_note_draft', { source_key: 'claude/deploy', title: '部署流程', content: '# 新版', base_revision: 1 });
    expect(result.isError).toBe(true);
    expect(result.text).toContain('read_workspace_note');
  });

  it('疑似機密的內容不送出', async () => {
    const result = await callTool('save_workspace_note_draft', {
      source_key: 'claude/secret',
      title: '連線',
      content: 'password=SuperSecret123!',
    });
    expect(result.isError).toBe(true);
    expect(seen.some((s) => s.method === 'PUT')).toBe(false);
  });

  it('取消連結回傳權杖編號，之後工具又會說明要去允許', async () => {
    expect(await (await api('DELETE')).json()).toEqual({ token_id: 42 });
    expect(await (await api('GET')).json()).toMatchObject({ linked: false, token_id: null });
    expect((await callTool('read_workspace_note', { id: 7 })).text).toBe(WORKSPACE_NOT_LINKED);
  });
});
