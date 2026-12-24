import { describe, expect, it } from 'vitest';
import {
  canGoNext,
  canGoPrev,
  computeNextPage,
  computePrevPage,
  computeVisiblePages,
  getDisplayOrderedPages,
  getPrefetchPages,
} from './readerMath';

describe('readerMath', () => {
  it('computes spread pages with and without cover offset', () => {
    expect(computeVisiblePages(10, 0, 'spread', true)).toEqual([0]);
    expect(computeVisiblePages(10, 1, 'spread', true)).toEqual([1, 2]);
    expect(computeVisiblePages(10, 2, 'spread', true)).toEqual([1, 2]);
    expect(computeVisiblePages(10, 0, 'spread', false)).toEqual([0, 1]);
    expect(computeVisiblePages(10, 1, 'spread', false)).toEqual([0, 1]);
    expect(computeVisiblePages(9, 8, 'spread', false)).toEqual([8]);
    expect(computeVisiblePages(0, 0, 'spread', true)).toEqual([]);
  });

  it('disables prev/next cleanly at spread boundaries', () => {
    // Without coverOffset, page 1 is already inside the first spread [0, 1].
    expect(canGoPrev(9, 1, 'spread', false)).toBe(false);
    expect(canGoPrev(9, 2, 'spread', false)).toBe(true);
    // With coverOffset, page 7 is inside the last spread [7, 8].
    expect(canGoNext(9, 7, 'spread', true)).toBe(false);
    expect(canGoNext(9, 6, 'spread', true)).toBe(true);
    expect(computeNextPage(9, 0, 'spread', true)).toBe(1);
    expect(computePrevPage(9, 1, 'spread', true)).toBe(0);
    expect(computePrevPage(9, 3, 'spread', true)).toBe(1);
  });

  it('reverses visual spread order for RTL reading', () => {
    expect(getDisplayOrderedPages([1, 2], 'ltr')).toEqual([1, 2]);
    expect(getDisplayOrderedPages([1, 2], 'rtl')).toEqual([2, 1]);
    expect(getDisplayOrderedPages([0], 'rtl')).toEqual([0]);
  });

  it('prefetches adjacent pages outside the active spread without duplicates', () => {
    // Even currentPage in coverOffset spread [1, 2] should prefetch 3, 4, and 0.
    expect(getPrefetchPages(10, [1, 2])).toEqual([3, 4, 0]);
    expect(getPrefetchPages(2, [0, 1])).toEqual([]);
  });
});
