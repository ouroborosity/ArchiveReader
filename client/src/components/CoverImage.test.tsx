import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  acquireCachedCover,
  clearCoverCacheForTest,
  getCoverCacheSizeForTest,
  releaseCachedCover,
  storeAndAcquireCachedCover,
} from './CoverImage';

describe('CoverImage LRU cache', () => {
  afterEach(() => {
    clearCoverCacheForTest();
    vi.restoreAllMocks();
  });

  it('deduplicates, ref-counts, and evicts released entries past LRU cap', () => {
    const origCreate = URL.createObjectURL;
    const origRevoke = URL.revokeObjectURL;
    const revokeSpy = vi.fn();
    URL.createObjectURL = origCreate;
    URL.revokeObjectURL = revokeSpy;

    try {
      const url = storeAndAcquireCachedCover('/api/img/a', 'blob:a');
      expect(url).toBe('blob:a');
      expect(acquireCachedCover('/api/img/a')).toBe('blob:a');
      releaseCachedCover('/api/img/a');
      releaseCachedCover('/api/img/a');

      // Fill past 200 entries with released entries.
      for (let i = 0; i < 205; i++) {
        storeAndAcquireCachedCover(`/api/img/item-${i}`, `blob:${i}`);
        releaseCachedCover(`/api/img/item-${i}`);
      }
      expect(getCoverCacheSizeForTest()).toBeLessThanOrEqual(200);
      expect(revokeSpy).toHaveBeenCalled();
    } finally {
      URL.revokeObjectURL = origRevoke;
    }
  });
});
