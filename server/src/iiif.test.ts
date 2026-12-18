import assert from 'node:assert/strict';
import test from 'node:test';
import { Hono } from 'hono';
import {
  buildBookReaderPageUrl,
  buildSubBookServiceId,
  encodeIIIFIdentifier,
  parseScandataPages,
  pickBookReaderScale,
} from './services/iiif.js';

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

test('buildSubBookServiceId builds encoded IIIF Image v3 URLs for composite identifiers', () => {
  assert.equal(
    buildSubBookServiceId('omni-archive/OMNI_1978_10', 0),
    'https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0000.jp2'
  );
  assert.equal(
    buildSubBookServiceId('CUAmiga022Dec91/CUAmiga/CUAmiga001-Mar90', 12),
    'https://iiif.archive.org/image/iiif/3/CUAmiga022Dec91%2FCUAmiga%2FCUAmiga001-Mar90_jp2.zip%2FCUAmiga001-Mar90_jp2%2FCUAmiga001-Mar90_0012.jp2'
  );
  assert.equal(
    buildSubBookServiceId('0-skagboys-irvine-welsh/Serie Mark Renton/1-Trainspotting - Irvine Welsh', 3),
    'https://iiif.archive.org/image/iiif/3/0-skagboys-irvine-welsh%2FSerie%20Mark%20Renton%2F1-Trainspotting%20-%20Irvine%20Welsh_jp2.zip%2F1-Trainspotting%20-%20Irvine%20Welsh_jp2%2F1-Trainspotting%20-%20Irvine%20Welsh_0003.jp2'
  );
});

test('parseScandataPages extracts dimensions, labels, and handles addToAccessFormats', () => {
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<book>
  <pageData>
    <page leafNum="0">
      <addToAccessFormats>true</addToAccessFormats>
      <origWidth>1262</origWidth>
      <origHeight>1618</origHeight>
      <cropBox><x>0</x><y>0</y><w>1200</w><h>1600</h></cropBox>
    </page>
    <page leafNum="1">
      <addToAccessFormats>false</addToAccessFormats>
      <origWidth>1000</origWidth>
      <origHeight>1400</origHeight>
    </page>
    <page leafNum="2">
      <origWidth>1100</origWidth>
      <origHeight>1500</origHeight>
      <pageNumber>3</pageNumber>
    </page>
  </pageData>
</book>`;

  const pages = parseScandataPages(xml, 'omni-archive/OMNI_1978_10');
  assert.equal(pages.length, 2);
  assert.deepEqual(pages[0], {
    index: 0,
    width: 1200,
    height: 1600,
    label: 'Page 1',
    serviceId:
      'https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0000.jp2',
  });
  assert.deepEqual(pages[1], {
    index: 1,
    width: 1100,
    height: 1500,
    label: '3',
    serviceId:
      'https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0002.jp2',
  });

  const allFalseXml = `<book><pageData>
    <page leafNum="0"><addToAccessFormats>false</addToAccessFormats><origWidth>800</origWidth><origHeight>1000</origHeight></page>
    <page leafNum="1"><addToAccessFormats>false</addToAccessFormats><origWidth>820</origWidth><origHeight>1020</origHeight></page>
  </pageData></book>`;
  const fallbackPages = parseScandataPages(allFalseXml, 'omni-archive/OMNI_1978_10');
  assert.equal(fallbackPages.length, 2);
  assert.equal(fallbackPages[0].width, 800);
  assert.equal(fallbackPages[1].height, 1020);
});

test('buildBookReaderPageUrl encodes # and / and pads leaf numbers to 4 digits', () => {
  const url = buildBookReaderPageUrl({
    server: 'ia800508.us.archive.org',
    dir: '/19/items/dragon-magazine-220',
    rootId: 'dragon-magazine-220',
    subPrefix: 'DragonMagazine#220',
    leafNum: 7,
  });
  assert.equal(
    url,
    'https://ia800508.us.archive.org/BookReader/BookReaderImages.php?zip=%2F19%2Fitems%2Fdragon-magazine-220%2FDragonMagazine%23220_jp2.zip&file=DragonMagazine%23220_jp2%2FDragonMagazine%23220_0007.jp2&id=dragon-magazine-220&rotate=0'
  );
});

test('pickBookReaderScale selects appropriate power-of-two scale', () => {
  assert.equal(pickBookReaderScale(2400, 2000), 1);
  assert.equal(pickBookReaderScale(2400, 1200), 2);
  assert.equal(pickBookReaderScale(2400, 600), 4);
  assert.equal(pickBookReaderScale(4800, 600), 8);
});
