import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, apiJson } from './api';

describe('apiJson', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('omits Content-Type on bodyless GET and attaches X-ArchiveReader-Client on mutations', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () =>
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      })
    );

    await apiJson('/api/health');
    const getHeaders = new Headers(fetchMock.mock.calls[0]?.[1]?.headers);
    expect(getHeaders.has('Content-Type')).toBe(false);
    expect(getHeaders.has('X-ArchiveReader-Client')).toBe(false);

    await api.clearReadingHistory();
    const delHeaders = new Headers(fetchMock.mock.calls[1]?.[1]?.headers);
    expect(delHeaders.get('X-ArchiveReader-Client')).toBe('1');
    expect(delHeaders.has('Content-Type')).toBe(false);

    await api.clearCache('covers');
    const postHeaders = new Headers(fetchMock.mock.calls[2]?.[1]?.headers);
    expect(postHeaders.get('X-ArchiveReader-Client')).toBe('1');
    expect(postHeaders.get('Content-Type')).toBe('application/json');
  });

  it('forwards AbortSignal to fetch', async () => {
    const controller = new AbortController();
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ series: [], totalCount: 0, hasMore: false, issues: [] }), {
        status: 200,
      })
    );
    await api.getSeriesList('byte', 'popular', undefined, {
      limit: 60,
      offset: 0,
      signal: controller.signal,
    });
    expect(fetchMock.mock.calls[0]?.[1]?.signal).toBe(controller.signal);
    const calledUrl = String(fetchMock.mock.calls[0]?.[0]);
    expect(calledUrl).toContain('limit=60');
    expect(calledUrl).toContain('offset=0');
  });
});
