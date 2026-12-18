import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { pruneDirToLimit } from './services/cache.js';

function createFileWithMtime(dir: string, name: string, size: number, mtimeMs: number): string {
  const filePath = path.join(dir, name);
  fs.writeFileSync(filePath, Buffer.alloc(size, 0x61));
  const t = new Date(mtimeMs);
  fs.utimesSync(filePath, t, t);
  return filePath;
}

test('pruneDirToLimit leaves files intact when under limit', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ar-cache-test-'));
  try {
    createFileWithMtime(dir, 'a.jpg', 100, 1_000_000);
    createFileWithMtime(dir, 'b.jpg', 150, 2_000_000);

    const res = pruneDirToLimit(dir, 300);
    assert.deepEqual(res, { deletedFiles: 0, freedBytes: 0 });
    assert.equal(fs.readdirSync(dir).length, 2);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('pruneDirToLimit evicts oldest mtime files first until within limit', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ar-cache-test-'));
  try {
    createFileWithMtime(dir, 'oldest.jpg', 100, 1_000_000);
    createFileWithMtime(dir, 'middle.jpg', 100, 2_000_000);
    createFileWithMtime(dir, 'newest.jpg', 100, 3_000_000);

    const res = pruneDirToLimit(dir, 200);
    assert.deepEqual(res, { deletedFiles: 1, freedBytes: 100 });
    assert.deepEqual(fs.readdirSync(dir).sort(), ['middle.jpg', 'newest.jpg']);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('pruneDirToLimit deletes all files when maxBytes is 0', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ar-cache-test-'));
  try {
    createFileWithMtime(dir, 'a.jpg', 100, 1_000_000);
    createFileWithMtime(dir, 'b.jpg', 200, 2_000_000);

    const res = pruneDirToLimit(dir, 0);
    assert.deepEqual(res, { deletedFiles: 2, freedBytes: 300 });
    assert.equal(fs.readdirSync(dir).length, 0);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
