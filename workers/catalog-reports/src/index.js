/**
 * ArchiveReader Catalog Sorting Report Worker
 *
 * Receives structured JSON reports from ArchiveReader desktop/Android clients
 * and aggregates them as deduplicated GitHub Issues labeled `catalog-sorting`.
 */

const MAX_BODY_BYTES = 16 * 1024;
const VALID_SERIES_ID_RE = /^[a-zA-Z0-9._:@/-]{1,160}$/;
const VALID_PACK_ID_RE = /^[a-z0-9_-]{1,48}$/;

function jsonResponse(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      'content-type': 'application/json; charset=utf-8',
      'cache-control': 'no-store',
    },
  });
}

function cleanString(val, maxLen) {
  if (typeof val !== 'string') return null;
  const trimmed = val.trim().replace(/\r\n/g, '\n');
  if (!trimmed) return null;
  return trimmed.length > maxLen ? trimmed.slice(0, maxLen) : trimmed;
}

function escapeMarkdownCell(text) {
  return String(text ?? '—')
    .replace(/\|/g, '\\|')
    .replace(/\n+/g, ' ')
    .trim() || '—';
}

function validatePayload(raw) {
  if (!raw || typeof raw !== 'object') {
    return { error: 'Expected JSON object body' };
  }

  const seriesId = cleanString(raw.seriesId, 160);
  if (!seriesId || !VALID_SERIES_ID_RE.test(seriesId)) {
    return { error: 'Valid seriesId is required' };
  }

  const seriesName = cleanString(raw.seriesName, 200) || seriesId;
  const reportedFromPack = cleanString(raw.reportedFromPack, 48);
  const suggestedPack = cleanString(raw.suggestedPack, 48);

  if (reportedFromPack && !VALID_PACK_ID_RE.test(reportedFromPack)) {
    return { error: 'Invalid reportedFromPack format' };
  }
  if (
    suggestedPack &&
    suggestedPack !== 'exclude' &&
    suggestedPack !== 'unsure' &&
    !VALID_PACK_ID_RE.test(suggestedPack)
  ) {
    return { error: 'Invalid suggestedPack format' };
  }

  return {
    data: {
      seriesId,
      seriesName,
      reportedFromPack,
      suggestedPack,
      currentContentType: cleanString(raw.currentContentType, 64),
      currentCategories: cleanString(raw.currentCategories, 240),
      currentTags: cleanString(raw.currentTags, 400),
      note: cleanString(raw.note, 500),
      appVersion: cleanString(raw.appVersion, 32),
      catalogVersion: cleanString(raw.catalogVersion, 64),
      reportedAt: new Date().toISOString(),
    },
  };
}

async function checkRateLimit(request, env) {
  const maxPerWindow = Number(env.MAX_REPORTS_PER_WINDOW || 30);
  const windowSec = Number(env.RATE_WINDOW_SECONDS || 600);
  const ip = request.headers.get('cf-connecting-ip') || 'unknown';
  const bucket = Math.floor(Date.now() / (windowSec * 1000));
  const keyUrl = `https://rate-limit.internal/${encodeURIComponent(ip)}/${bucket}`;
  const cache = caches.default;

  const existing = await cache.match(keyUrl);
  const count = existing ? Number(await existing.text()) || 0 : 0;
  if (count >= maxPerWindow) {
    return false;
  }

  await cache.put(
    keyUrl,
    new Response(String(count + 1), {
      headers: { 'cache-control': `max-age=${windowSec}` },
    })
  );
  return true;
}

async function githubRequest(env, path, options = {}) {
  const res = await fetch(`https://api.github.com${path}`, {
    ...options,
    headers: {
      authorization: `Bearer ${env.GITHUB_TOKEN}`,
      accept: 'application/vnd.github+json',
      'user-agent': 'ArchiveReader-Catalog-Reports-Worker/1.0',
      'x-github-api-version': '2022-11-28',
      ...(options.body ? { 'content-type': 'application/json' } : {}),
      ...(options.headers || {}),
    },
  });
  const text = await res.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = { message: text };
  }
  return { ok: res.ok, status: res.status, json };
}

function markerForSeries(seriesId) {
  return `<!-- catalog-report-series:${seriesId} -->`;
}

async function findExistingOpenIssue(env, seriesId) {
  const owner = env.GITHUB_OWNER;
  const repo = env.GITHUB_REPO;
  const label = env.REPORT_LABEL || 'catalog-sorting';
  const q = `repo:${owner}/${repo} is:issue is:open label:"${label}" "${seriesId}" in:title`;
  const search = await githubRequest(
    env,
    `/search/issues?q=${encodeURIComponent(q)}&per_page=10`
  );
  if (!search.ok || !Array.isArray(search.json?.items)) {
    return null;
  }
  const marker = markerForSeries(seriesId);
  return (
    search.json.items.find(
      (issue) => typeof issue.body === 'string' && issue.body.includes(marker)
    ) || null
  );
}

function formatIssueBody(report) {
  const lines = [
    markerForSeries(report.seriesId),
    `### Catalog Misclassification Report`,
    '',
    '| Field | Value |',
    '| --- | --- |',
    `| Series | **${escapeMarkdownCell(report.seriesName)}** (\`${escapeMarkdownCell(report.seriesId)}\`) |`,
    `| Seen in catalog | \`${escapeMarkdownCell(report.reportedFromPack || 'unknown')}\` |`,
    `| Suggested catalog | \`${escapeMarkdownCell(report.suggestedPack || 'unsure')}\` |`,
    `| Current content_type | \`${escapeMarkdownCell(report.currentContentType || 'unknown')}\` |`,
    `| Current categories | ${escapeMarkdownCell(report.currentCategories)} |`,
    `| Current tags | ${escapeMarkdownCell(report.currentTags)} |`,
    `| App / Catalog | ${escapeMarkdownCell(report.appVersion)} / ${escapeMarkdownCell(report.catalogVersion)} |`,
  ];

  if (report.note) {
    lines.push('', '**Reporter note:**', `> ${report.note.replace(/\n/g, '\n> ')}`);
  }

  lines.push(
    '',
    '```json catalog-report',
    JSON.stringify(report, null, 2),
    '```'
  );
  return lines.join('\n');
}

function formatCommentBody(report) {
  const lines = [
    `Additional report received for \`${report.seriesId}\`:`,
    `- **Seen in:** \`${report.reportedFromPack || 'unknown'}\``,
    `- **Suggested:** \`${report.suggestedPack || 'unsure'}\``,
  ];
  if (report.note) {
    lines.push(`- **Note:** ${report.note.replace(/\n+/g, ' ')}`);
  }
  lines.push(
    '',
    '```json catalog-report',
    JSON.stringify(report, null, 2),
    '```'
  );
  return lines.join('\n');
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

    if (request.method === 'GET' && url.pathname === '/health') {
      return jsonResponse({ ok: true });
    }

    if (request.method !== 'POST' || (url.pathname !== '/report' && url.pathname !== '/')) {
      return jsonResponse({ error: 'Not found' }, 404);
    }

    if (!env.GITHUB_TOKEN || !env.GITHUB_OWNER || !env.GITHUB_REPO) {
      return jsonResponse({ error: 'Worker is not configured' }, 503);
    }

    if (env.REPORT_API_KEY) {
      const provided = request.headers.get('x-report-key') || '';
      if (provided !== env.REPORT_API_KEY) {
        return jsonResponse({ error: 'Unauthorized' }, 401);
      }
    }

    const allowed = await checkRateLimit(request, env);
    if (!allowed) {
      return jsonResponse({ error: 'Rate limit exceeded, please try again later' }, 429);
    }

    const contentLen = Number(request.headers.get('content-length') || 0);
    if (contentLen > MAX_BODY_BYTES) {
      return jsonResponse({ error: 'Payload too large' }, 413);
    }

    let raw;
    try {
      const text = await request.text();
      if (text.length > MAX_BODY_BYTES) {
        return jsonResponse({ error: 'Payload too large' }, 413);
      }
      raw = JSON.parse(text);
    } catch {
      return jsonResponse({ error: 'Invalid JSON payload' }, 400);
    }

    const validated = validatePayload(raw);
    if (validated.error) {
      return jsonResponse({ error: validated.error }, 400);
    }
    const report = validated.data;

    const owner = env.GITHUB_OWNER;
    const repo = env.GITHUB_REPO;
    const label = env.REPORT_LABEL || 'catalog-sorting';

    const existing = await findExistingOpenIssue(env, report.seriesId);
    if (existing) {
      const commentRes = await githubRequest(
        env,
        `/repos/${owner}/${repo}/issues/${existing.number}/comments`,
        {
          method: 'POST',
          body: JSON.stringify({ body: formatCommentBody(report) }),
        }
      );
      if (!commentRes.ok) {
        return jsonResponse(
          { error: commentRes.json?.message || 'Failed to append report comment' },
          502
        );
      }
      return jsonResponse({
        ok: true,
        deduplicated: true,
        issueNumber: existing.number,
        issueUrl: existing.html_url,
      });
    }

    const title = `[Catalog Sort] ${report.seriesName} (${report.seriesId})`.slice(0, 240);
    const createRes = await githubRequest(env, `/repos/${owner}/${repo}/issues`, {
      method: 'POST',
      body: JSON.stringify({
        title,
        body: formatIssueBody(report),
        labels: [label],
      }),
    });

    if (!createRes.ok) {
      return jsonResponse(
        { error: createRes.json?.message || 'Failed to create GitHub issue' },
        502
      );
    }

    return jsonResponse(
      {
        ok: true,
        deduplicated: false,
        issueNumber: createRes.json.number,
        issueUrl: createRes.json.html_url,
      },
      201
    );
  },
};
