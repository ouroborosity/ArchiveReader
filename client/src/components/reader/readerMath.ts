import type { ReaderViewMode, ReadingDirection } from '../../api';

export function computeVisiblePages(
  pageCount: number,
  currentPage: number,
  viewMode: ReaderViewMode,
  coverOffset: boolean
): number[] {
  if (pageCount <= 0) return [];
  const safePage = Math.max(0, Math.min(currentPage, pageCount - 1));
  if (viewMode === 'single') {
    return [safePage];
  }
  if (viewMode === 'spread') {
    if (coverOffset && safePage === 0) {
      return [0];
    }
    const left = coverOffset
      ? safePage % 2 === 1
        ? safePage
        : safePage - 1
      : safePage % 2 === 0
        ? safePage
        : safePage - 1;
    const safeLeft = Math.max(0, left);
    const right = safeLeft + 1;
    return right < pageCount ? [safeLeft, right] : [safeLeft];
  }
  return [safePage];
}

export function getDisplayOrderedPages(
  visiblePages: number[],
  readingDirection: ReadingDirection
): number[] {
  if (readingDirection === 'rtl' && visiblePages.length > 1) {
    return [...visiblePages].reverse();
  }
  return visiblePages;
}

export function computePrevPage(
  pageCount: number,
  currentPage: number,
  viewMode: ReaderViewMode,
  coverOffset: boolean
): number {
  if (pageCount <= 0) return 0;
  if (viewMode === 'spread') {
    const visible = computeVisiblePages(pageCount, currentPage, viewMode, coverOffset);
    const first = visible[0] ?? 0;
    if (first <= 0) return 0;
    if (coverOffset && first === 1) return 0;
    return Math.max(0, first - 2);
  }
  return Math.max(0, currentPage - 1);
}

export function computeNextPage(
  pageCount: number,
  currentPage: number,
  viewMode: ReaderViewMode,
  coverOffset: boolean
): number {
  if (pageCount <= 0) return 0;
  const max = pageCount - 1;
  if (viewMode === 'spread') {
    const visible = computeVisiblePages(pageCount, currentPage, viewMode, coverOffset);
    const last = visible[visible.length - 1] ?? 0;
    if (last >= max) return currentPage;
    return Math.min(max, last + 1);
  }
  return Math.min(max, currentPage + 1);
}

export function canGoPrev(
  pageCount: number,
  currentPage: number,
  viewMode: ReaderViewMode,
  coverOffset: boolean
): boolean {
  if (pageCount <= 0) return false;
  if (viewMode === 'spread') {
    const visible = computeVisiblePages(pageCount, currentPage, viewMode, coverOffset);
    return (visible[0] ?? 0) > 0;
  }
  return currentPage > 0;
}

export function canGoNext(
  pageCount: number,
  currentPage: number,
  viewMode: ReaderViewMode,
  coverOffset: boolean
): boolean {
  if (pageCount <= 0) return false;
  const max = pageCount - 1;
  if (viewMode === 'spread') {
    const visible = computeVisiblePages(pageCount, currentPage, viewMode, coverOffset);
    return (visible[visible.length - 1] ?? 0) < max;
  }
  return currentPage < max;
}

export function getPrefetchPages(
  pageCount: number,
  visiblePages: number[]
): number[] {
  if (pageCount <= 0 || visiblePages.length === 0) return [];
  const first = visiblePages[0] ?? 0;
  const last = visiblePages[visiblePages.length - 1] ?? first;
  const candidates = [last + 1, last + 2, first - 1];
  const seen = new Set(visiblePages);
  const out: number[] = [];
  for (const p of candidates) {
    if (p >= 0 && p < pageCount && !seen.has(p)) {
      seen.add(p);
      out.push(p);
    }
  }
  return out;
}
