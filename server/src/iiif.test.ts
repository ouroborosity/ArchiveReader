import assert from 'node:assert/strict';
import test from 'node:test';
import { Hono } from 'hono';
import { encodeIIIFIdentifier } from './services/iiif.js';

test('encodeIIIFIdentifier encodes slash in composite pack identifiers as %2F', () => {
  assert.equal(
    encodeIIIFIdentifier('OMNI197908/Best_of_OMNI_1_1980'),
    'OMNI197908%2FBest_of_OMNI_1_1980'
  );
  assert.equal(encodeIIIFIdentifier('byte-1984-05'), 'byte-1984-05');
});

test('Hono route decodes %2F composite identifier parameter', async () => {
  const app = new Hono();
  app.get('/api/reader/:identifier/manifest', (c) => {
    return c.json({ identifier: decodeURIComponent(c.req.param('identifier')) });
  });

  const res = await app.request('/api/reader/OMNI197908%2FBest_of_OMNI_1_1980/manifest');
  assert.equal(res.status, 200);
  const json = (await res.json()) as { identifier: string };
  assert.equal(json.identifier, 'OMNI197908/Best_of_OMNI_1_1980');
});
