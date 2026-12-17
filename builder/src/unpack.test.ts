import assert from 'node:assert/strict';
import test from 'node:test';
import { parseIAItem } from './parser.js';
import { extractSubBooksFromFiles } from './unpack.js';

test('extractSubBooksFromFiles extracts deduplicated sub-books and cleans titles', () => {
  const files = [
    { name: 'OMNI197908_meta.xml', format: 'Metadata' },
    { name: 'Best_of_OMNI_1_1980_jp2.zip', format: 'Single Page Processed JP2 ZIP' },
    { name: 'Best_of_OMNI_1_1980.pdf', format: 'Text PDF' },
    { name: 'OMNI_1979_08_jp2.zip', format: 'Single Page Processed JP2 ZIP' },
    { name: 'OMNI_1979_08_jp2.zip', format: 'Single Page Processed JP2 ZIP' },
    { name: '1980/OMNI_Jan_jp2.zip' },
  ];

  const extracted = extractSubBooksFromFiles(files);
  assert.deepEqual(extracted, [
    { subPrefix: 'Best_of_OMNI_1_1980', title: 'Best of OMNI 1 1980' },
    { subPrefix: 'OMNI_1979_08', title: 'OMNI 1979 08' },
    { subPrefix: '1980/OMNI_Jan', title: 'OMNI Jan 1980' },
  ]);
});

test('unpacked sub-books parse into their proper magazine series and dates', () => {
  const parsed = parseIAItem({
    identifier: 'OMNI197908/OMNI_1979_08',
    title: 'OMNI 1979 08',
    collection: [],
    downloads: 100,
  });

  assert.equal(parsed.seriesSlug, 'omni');
  assert.equal(parsed.seriesName, 'OMNI');
  assert.equal(parsed.pubYear, 1979);
  assert.equal(parsed.pubMonth, 8);
});
