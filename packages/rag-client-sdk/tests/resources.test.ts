import { describe, expect, it } from 'vitest';
import { MemoryTokenStore, RagClient, RagValidationError, type ChatStreamEvent } from '../src/index.js';
import { fakeServer, session } from './fakeServer.js';

async function signedIn(fetchImpl: typeof fetch) {
  const tokenStore = new MemoryTokenStore();
  await tokenStore.set({ userId: 1, accessToken: 'access-a', refreshToken: 'refresh-a' });
  return new RagClient({ baseUrl: 'https://rag.test', tokenStore, fetch: fetchImpl });
}

function sseFetch(chunks: Array<string | Uint8Array>, status = 200): typeof fetch {
  const encoder = new TextEncoder();
  return async () =>
    new Response(
      new ReadableStream({
        start(controller) {
          for (const chunk of chunks) controller.enqueue(typeof chunk === 'string' ? encoder.encode(chunk) : chunk);
          controller.close();
        },
      }),
      { status, headers: { 'content-type': status === 200 ? 'text/event-stream' : 'application/json' } },
    );
}

async function collect(iterable: AsyncIterable<ChatStreamEvent>) {
  let text = '';
  for await (const event of iterable) if (event.type === 'text') text += event.text;
  return text;
}

describe('chat.stream', () => {
  it('逐字 SSE 串接成完整答案，空 data 代表換行，且可跨 chunk 邊界', async () => {
    const client = await signedIn(sseFetch(['data: 你\n\ndata: 好\n\nda', 'ta: \n\n\ndata: !\n\n', 'data:  \n\n']));
    expect(await collect(client.chat.stream('hi'))).toBe('你好\n! ');
  });

  it('先送 chat 事件帶出聊天室編號，再送文字', async () => {
    const client = await signedIn(sseFetch(['event: chat\ndata: 42\n\n', 'data: 好\n\n']));
    const events: ChatStreamEvent[] = [];
    for await (const event of client.chat.stream('hi')) events.push(event);
    expect(events).toEqual([
      { type: 'chat', chatId: '42' },
      { type: 'text', text: '好' },
    ]);
  });

  it('同一事件的多個 data 行以換行串接（新伺服器格式），文字中的換行與結尾換行都保留', async () => {
    // 伺服器把 "第一行\n第二行\n" 這段文字送成 3 個 data 行（最後一行為空）
    const client = await signedIn(sseFetch(['data: 第一行\ndata: 第二行\ndata: \n\n', 'data: 繼續\n\n']));
    expect(await collect(client.chat.stream('hi'))).toBe('第一行\n第二行\n繼續');
  });

  it('只去掉 data: 後的一個空白：開頭的空白屬於內容', async () => {
    const client = await signedIn(sseFetch(['data:  兩個空白\n\n']));
    expect(await collect(client.chat.stream('hi'))).toBe(' 兩個空白');
  });

  it('網路在位元組中間切開（切在 emoji 的 UTF-8 序列中間）也能正確還原', async () => {
    const emoji = '👍🏽👨‍👩‍👧‍👦';
    const bytes = new TextEncoder().encode(`data: ${emoji}\n\ndata: 完\n\n`);
    // 每 3 個位元組切一次：多數 emoji 是 4 位元組，一定會切在字元中間
    const pieces: Uint8Array[] = [];
    for (let i = 0; i < bytes.length; i += 3) pieces.push(bytes.slice(i, i + 3));
    const client = await signedIn(sseFetch(pieces));
    expect(await collect(client.chat.stream('hi'))).toBe(emoji + '完');
  });

  it('非 2xx 以 RagError 拋出', async () => {
    const client = await signedIn(sseFetch(['{"error":"找不到相關內容"}'], 404));
    await expect(collect(client.chat.stream('hi'))).rejects.toMatchObject({ status: 404 });
  });

  it('帶 Authorization 與 Space hint，並可用 signal 中止', async () => {
    let seen: Record<string, string> = {};
    const fetchImpl: typeof fetch = async (_input, init) => {
      seen = Object.fromEntries(Object.entries((init?.headers ?? {}) as Record<string, string>).map(([k, v]) => [k.toLowerCase(), v]));
      return new Response('data: a\n\n', { status: 200 });
    };
    const client = await signedIn(fetchImpl);
    client.spaces.select(7);
    await collect(client.chat.stream('hi', { signal: new AbortController().signal }));
    expect(seen.authorization).toBe('Bearer access-a');
    expect(seen['x-space-id']).toBe('7');
    expect(seen.accept).toBe('text/event-stream');
  });
});

describe('CRUD resources', () => {
  it('questions.list 依種類查詢帶 Type=1&Id；全部查詢帶 Type=0；不帶 UserID', async () => {
    const urls: string[] = [];
    const fetchImpl: typeof fetch = async (input) => {
      urls.push(String(input));
      return new Response('[]', { status: 200, headers: { 'content-type': 'application/json' } });
    };
    const client = await signedIn(fetchImpl);
    await client.questions.list();
    await client.questions.list({ qaTypeId: 3 });
    expect(urls).toEqual(['https://rag.test/api/v1/Question?Type=0', 'https://rag.test/api/v1/Question?Type=1&Id=3']);
    expect(urls.join()).not.toMatch(/UserID/i);
  });

  it('寫入端點走對的 method / path / body', async () => {
    const ok = () => ({ status: 200, body: { state: 'Success', message: 'ok' } });
    const server = fakeServer({
      'POST /api/v1/Question': ok,
      'PUT /api/v1/Question': ok,
      'DELETE /api/v1/Question/5': ok,
      'DELETE /api/v1/QaTypeItem/2': ok,
      'POST /api/v1/User': ok,
    });
    const client = await signedIn(server.fetch);
    await client.questions.create({ qaItemTypeID: 1, question: 'q', answer: 'a' });
    await client.questions.update({ id: 5, qaItemTypeID: 1, question: 'q', answer: 'a2', status: 'Stale' });
    await client.questions.delete(5);
    await client.qaTypeItems.delete(2);
    await client.users.create({ account: 'x', password: 'y' });
    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual([
      'POST /api/v1/Question',
      'PUT /api/v1/Question',
      'DELETE /api/v1/Question/5',
      'DELETE /api/v1/QaTypeItem/2',
      'POST /api/v1/User',
    ]);
    expect(server.requests[1]!.body).toMatchObject({ id: 5, status: 'Stale' });
    // 建立帳號需要登入
    expect(server.requests[4]!.headers.authorization).toBe('Bearer access-a');
  });

  it('apiTokens 與 inbox 走對的 method / path / body（權杖明文由建立的回應取得）', async () => {
    const draft = { id: 7, spaceID: 1, question: 'q', answer: 'a', status: 'Pending', source: 'web', createAt: '2026-11-08T00:00:00Z' };
    const server = fakeServer({
      'GET /api/v1/ApiToken': () => ({ status: 200, body: [] }),
      'POST /api/v1/ApiToken': () => ({ status: 200, body: { id: 1, name: 'n', token: 'rag_pat_x', tokenPrefix: 'rag_pat_x', scopes: [], spaceIDs: [], createAt: '2026-11-08T00:00:00Z' } }),
      'DELETE /api/v1/ApiToken/1': () => ({ status: 200, body: { state: 'Success', message: 'ok' } }),
      'GET /api/v1/Inbox': () => ({ status: 200, body: [draft] }),
      'POST /api/v1/Inbox': () => ({ status: 200, body: draft }),
      'PUT /api/v1/Inbox/7': () => ({ status: 200, body: draft }),
      'POST /api/v1/Inbox/7/accept': () => ({ status: 200, body: { ...draft, status: 'Accepted' } }),
      'POST /api/v1/Inbox/7/reject': () => ({ status: 200, body: { ...draft, status: 'Rejected' } }),
    });
    const client = await signedIn(server.fetch);

    await client.apiTokens.list();
    const created = await client.apiTokens.create({ name: 'n', scopes: ['inbox.write'], expiresInDays: 30 });
    await client.apiTokens.revoke(1);
    await client.inbox.list();
    await client.inbox.create({ question: 'q', answer: 'a' });
    await client.inbox.update(7, { question: 'q2', answer: 'a2' });
    await client.inbox.accept(7, { qaItemTypeID: 3 });
    await client.inbox.reject(7);

    expect(created.token).toBe('rag_pat_x');
    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual([
      'GET /api/v1/ApiToken',
      'POST /api/v1/ApiToken',
      'DELETE /api/v1/ApiToken/1',
      'GET /api/v1/Inbox',
      'POST /api/v1/Inbox',
      'PUT /api/v1/Inbox/7',
      'POST /api/v1/Inbox/7/accept',
      'POST /api/v1/Inbox/7/reject',
    ]);
    expect(server.requests[1]!.body).toMatchObject({ scopes: ['inbox.write'], expiresInDays: 30 });
    expect(server.requests[6]!.body).toEqual({ qaItemTypeID: 3 });
  });

  it('inbox 的自動更新帶基準 version、能讀自己的清單、撤回可帶 version', async () => {
    const draft = { id: 8, spaceID: 1, question: 'q', answer: 'a', status: 'Pending', source: 'hook', sourceRef: 'r 1', version: 'd1', createAt: '2026-11-09T00:00:00Z' };
    const server = fakeServer({
      'PUT /api/v1/Inbox/by-source': () => ({ status: 200, body: draft }),
      'GET /api/v1/Inbox/mine': () => ({ status: 200, body: [draft] }),
      'DELETE /api/v1/Inbox/by-source': () => ({ status: 204, body: undefined }),
    });
    const client = await signedIn(server.fetch);

    await client.inbox.upsertBySource({ sourceRef: 'r 1', question: 'q', answer: 'a', baseVersion: 'd1' });
    expect((await client.inbox.listMine())[0]!.version).toBe('d1');
    await client.inbox.deleteBySource('r 1', 'd1');

    expect(server.requests[0]!.body).toEqual({ sourceRef: 'r 1', question: 'q', answer: 'a', baseVersion: 'd1' });
    expect(server.requests[2]!.path).toBe('/api/v1/Inbox/by-source');
  });

  it('notes 與 inbox.delete 走對的 method / path / body（刪除回 204 沒有內容）', async () => {
    const note = { id: 4, spaceID: 1, title: 't', content: '# c', version: 'v1', contentLength: 3, createAt: '2026-11-09T00:00:00Z', updateAt: '2026-11-09T00:00:00Z' };
    const draft = { id: 8, spaceID: 1, question: 'q', answer: 'a', status: 'Pending', source: 'web', noteID: 4, version: 'd1', createAt: '2026-11-09T00:00:00Z' };
    const server = fakeServer({
      'GET /api/v1/Note': () => ({ status: 200, body: [note] }),
      'GET /api/v1/Note/4': () => ({ status: 200, body: note }),
      'GET /api/v1/Note/by-source': () => ({ status: 200, body: note }),
      'POST /api/v1/Note': () => ({ status: 201, body: note }),
      'PUT /api/v1/Note/4': () => ({ status: 200, body: note }),
      'PUT /api/v1/Note/by-source': () => ({ status: 200, body: note }),
      'POST /api/v1/Note/4/pending/apply': () => ({ status: 200, body: note }),
      'DELETE /api/v1/Note/4/pending': () => ({ status: 200, body: note }),
      'DELETE /api/v1/Note/4': () => ({ status: 204, body: undefined }),
      'POST /api/v1/Note/4/drafts': () => ({ status: 200, body: draft }),
      'GET /api/v1/Note/4/drafts': () => ({ status: 200, body: [draft] }),
      'DELETE /api/v1/Inbox/8': () => ({ status: 204, body: undefined }),
    });
    const client = await signedIn(server.fetch);

    await client.notes.list();
    await client.notes.get(4);
    await client.notes.getBySource('skill/a b.md');
    await client.notes.create({ title: 't', content: '# c', sourceKey: 'k' });
    await client.notes.update(4, { title: 't', content: '# c', version: 'v1' });
    await client.notes.stageBySource({ sourceKey: 'k', title: 't', content: '# c', baseRevision: 2 });
    await client.notes.applyPending(4, 'v1');
    await client.notes.discardPending(4);
    await client.notes.createDraft(4, { question: 'q', answer: 'a' });
    await client.notes.drafts(4);
    await client.notes.delete(4, 'v 1');
    await client.inbox.delete(8, 'd1');

    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual([
      'GET /api/v1/Note',
      'GET /api/v1/Note/4',
      'GET /api/v1/Note/by-source',
      'POST /api/v1/Note',
      'PUT /api/v1/Note/4',
      'PUT /api/v1/Note/by-source',
      'POST /api/v1/Note/4/pending/apply',
      'DELETE /api/v1/Note/4/pending',
      'POST /api/v1/Note/4/drafts',
      'GET /api/v1/Note/4/drafts',
      'DELETE /api/v1/Note/4',
      'DELETE /api/v1/Inbox/8',
    ]);
    expect(server.requests[4]!.body).toEqual({ title: 't', content: '# c', version: 'v1' });
  });

  it('qaTypes.listReadable 走 /QaType/readable', async () => {
    const server = fakeServer({
      'GET /api/v1/QaType/readable': () => ({ status: 200, body: [{ id: 3, nameZh: '技術', spaceID: 2, spaceName: '團隊', isCurrentSpace: false }] }),
    });
    const client = await signedIn(server.fetch);

    const types = await client.qaTypes.listReadable();

    expect(types[0]).toMatchObject({ id: 3, spaceID: 2, spaceName: '團隊' });
    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual(['GET /api/v1/QaType/readable']);
  });

  it('webhooks 走對的 method / path / body', async () => {
    const hook = { id: 3, name: 'h', url: 'https://example.com/h', events: ['draft.created'], isActive: true, consecutiveFailures: 0, createAt: '2026-11-08T00:00:00Z' };
    const delivery = { id: 9, webhookID: 3, eventID: 'e', event: 'ping', status: 'Succeeded', attempts: 1, createAt: '2026-11-08T00:00:00Z' };
    const server = fakeServer({
      'GET /api/v1/Webhook': () => ({ status: 200, body: [hook] }),
      'POST /api/v1/Webhook': () => ({ status: 200, body: { ...hook, secret: 'whsec_x' } }),
      'PUT /api/v1/Webhook/3': () => ({ status: 200, body: hook }),
      'DELETE /api/v1/Webhook/3': () => ({ status: 200, body: { state: 'Success', message: 'ok' } }),
      'POST /api/v1/Webhook/3/test': () => ({ status: 200, body: delivery }),
      'GET /api/v1/Webhook/3/deliveries': () => ({ status: 200, body: [delivery] }),
      'POST /api/v1/Webhook/3/deliveries/9/redeliver': () => ({ status: 200, body: delivery }),
    });
    const client = await signedIn(server.fetch);
    const input = { name: 'h', url: 'https://example.com/h', events: ['draft.created'] };

    await client.webhooks.list();
    const created = await client.webhooks.create(input);
    await client.webhooks.update(3, { ...input, isActive: false });
    await client.webhooks.delete(3);
    await client.webhooks.test(3);
    await client.webhooks.deliveries(3);
    await client.webhooks.redeliver(3, 9);

    expect(created.secret).toBe('whsec_x');
    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual([
      'GET /api/v1/Webhook',
      'POST /api/v1/Webhook',
      'PUT /api/v1/Webhook/3',
      'DELETE /api/v1/Webhook/3',
      'POST /api/v1/Webhook/3/test',
      'GET /api/v1/Webhook/3/deliveries',
      'POST /api/v1/Webhook/3/deliveries/9/redeliver',
    ]);
    expect(server.requests[2]!.body).toMatchObject({ isActive: false });
  });

  it('scope 一併送給 chat 與 knowledge.search；沒指定時送 null（伺服器預設只找目前空間）', async () => {
    const server = fakeServer({
      'POST /api/v1/Chat': () => ({ status: 200, body: { answer: 'a', related: [], chatID: '1' } }),
      'POST /api/v1/Knowledge/search': () => ({ status: 200, body: { status: 'insufficient', evidence: [], similar: [] } }),
    });
    const client = await signedIn(server.fetch);

    await client.chat.send('q', { scope: 'all' });
    await client.chat.send('q');
    await client.knowledge.search('q', { scope: 'all' });

    expect(server.requests[0]!.body).toMatchObject({ question: 'q', scope: 'all' });
    expect(server.requests[1]!.body).toMatchObject({ scope: null });
    expect(server.requests[2]!.body).toMatchObject({ query: 'q', scope: 'all' });
  });

  it('spaces.create / rename 走對的 method / path / body，並讓空間清單重新載入', async () => {
    const space = { spaceID: 5, key: 't-abc', name: '研究', role: 'owner', isDefault: false };
    let listed = 0;
    const server = fakeServer({
      'GET /api/v1/Space': () => ({ status: 200, body: (listed++, [space]) }),
      'POST /api/v1/Space': () => ({ status: 200, body: space }),
      'PUT /api/v1/Space/5': () => ({ status: 200, body: { ...space, name: '新名' } }),
    });
    const client = await signedIn(server.fetch);

    await client.spaces.list();
    await client.spaces.list(); // 快取：只打一次
    expect(listed).toBe(1);
    const created = await client.spaces.create('研究');
    await client.spaces.list(); // 建立後快取失效：重新載入
    expect(listed).toBe(2);
    await client.spaces.rename(5, '新名');

    expect(created.spaceID).toBe(5);
    expect(server.requests.filter((r) => r.method !== 'GET').map((r) => `${r.method} ${r.path}`)).toEqual(['POST /api/v1/Space', 'PUT /api/v1/Space/5']);
    expect(server.requests.find((r) => r.method === 'POST')!.body).toEqual({ name: '研究' });
  });

  it('register / verifyEmail 不需登入，不帶 Authorization', async () => {
    const ok = () => ({ status: 200, body: { status: 'pending', message: 'ok' } });
    const server = fakeServer({ 'POST /api/v1/Auth/Register': ok, 'POST /api/v1/Auth/VerifyEmail': ok });
    const client = new RagClient({ baseUrl: 'https://rag.test', fetch: server.fetch });

    await client.auth.register({ account: 'a@example.com', password: 'long-enough-pw', nameZh: '甲' });
    await client.auth.verifyEmail('abc');

    expect(server.requests.map((r) => `${r.method} ${r.path}`)).toEqual(['POST /api/v1/Auth/Register', 'POST /api/v1/Auth/VerifyEmail']);
    expect(server.requests.every((r) => r.headers.authorization === undefined)).toBe(true);
    expect(server.requests[1]!.body).toEqual({ token: 'abc' });
  });

  it('拒絕非正整數 id，避免組出非預期路徑', () => {
    const client = new RagClient({ baseUrl: 'https://rag.test', fetch: async () => new Response('{}') });
    expect(() => client.questions.delete(0)).toThrow(RagValidationError);
    expect(() => client.users.get(1.5)).toThrow(RagValidationError);
    expect(session(1, 'a').userID).toBe(1);
  });
});
