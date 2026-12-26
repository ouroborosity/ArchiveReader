import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { api, type CatalogStatus, type HomeSort, type SearchFilters } from '../api';
import { HomePage } from './HomePage';

const techPack = {
  id: 'tech',
  label: 'Tech, Gaming & Science',
  description: 'Tech magazines',
  defaultInstalled: true,
  categories: ['Computers & Tech', 'Video Games'],
  version: '2.0.0',
  builtAt: 1700000000,
  issueCount: 1000,
  seriesCount: 3396,
  dbSizeBytes: 1024,
};

const singlePackStatus: CatalogStatus = {
  available: true,
  version: '2.0.0',
  builtAt: 1700000000,
  issueCount: 1000,
  seriesCount: 100,
  seriesCountOver5: 50,
  dbSizeBytes: 1024,
  manifestUrl: 'https://example.com/manifest.json',
  installedPacks: [techPack],
};

const multiPackStatus: CatalogStatus = {
  ...singlePackStatus,
  installedPacks: [
    techPack,
    {
      id: 'scifi',
      label: 'Sci-Fi & Pulp',
      description: 'Sci-Fi magazines',
      defaultInstalled: false,
      categories: ['Science Fiction'],
      version: '2.0.0',
      builtAt: 1700000000,
      issueCount: 500,
      seriesCount: 412,
      dbSizeBytes: 512,
    },
  ],
};

function renderHomePage(overrides?: {
  searchQuery?: string;
  catalogStatus?: CatalogStatus;
  sort?: HomeSort;
  activePack?: string | null;
  filters?: SearchFilters;
  onSortChange?: (s: HomeSort) => void;
  onActivePackChange?: (p: string | null) => void;
  onFiltersChange?: (f: SearchFilters) => void;
}) {
  const onSortChange = overrides?.onSortChange ?? vi.fn();
  const onActivePackChange = overrides?.onActivePackChange ?? vi.fn();
  const onFiltersChange = overrides?.onFiltersChange ?? vi.fn();

  const view = render(
    <HomePage
      searchQuery={overrides?.searchQuery ?? ''}
      refreshTrigger={0}
      catalogStatus={overrides?.catalogStatus ?? singlePackStatus}
      prefsLoaded={true}
      sort={overrides?.sort ?? 'popular'}
      onSortChange={onSortChange}
      activePack={overrides && 'activePack' in overrides ? overrides.activePack : 'tech'}
      onActivePackChange={onActivePackChange}
      filters={overrides?.filters ?? {}}
      onFiltersChange={onFiltersChange}
      onOpenSeries={vi.fn()}
      onOpenReader={vi.fn()}
    />
  );

  return { ...view, onSortChange, onActivePackChange, onFiltersChange };
}

describe('HomePage streamlined header and filters', () => {
  beforeEach(() => {
    vi.spyOn(api, 'getSmartShelves').mockResolvedValue({ shelves: [] });
    vi.spyOn(api, 'getCatalogReports').mockResolvedValue({
      endpoint: '',
      endpointConfigured: false,
      reports: [],
      reportedSeriesIds: [],
      pendingCount: 0,
      sentCount: 0,
    });
    vi.spyOn(api, 'getFilters').mockResolvedValue({
      categories: ['Computers & Tech', 'Video Games'],
      tags: ['retro', 'short stories'],
      countries: ['USA'],
      languages: ['English'],
      publishers: ['Ziff Davis'],
    });
    vi.spyOn(api, 'getFeatured').mockResolvedValue({ featured: [] });
    vi.spyOn(api, 'getRecentReading').mockResolvedValue({ recent: [], totalCount: 0 });
    vi.spyOn(api, 'getSeriesList').mockResolvedValue({
      series: [
        {
          id: 'byte',
          name: 'BYTE',
          sort_name: 'byte',
          ia_collection: null,
          description: null,
          cover_identifier: null,
          issue_count: 100,
          first_year: 1975,
          last_year: 1998,
          cadence: 'monthly',
          timeline_mode: 'calendar',
          wiki_title: null,
          wiki_summary: null,
          wiki_url: null,
          wiki_thumbnail: null,
          wiki_wikidata_id: null,
          wiki_facts_json: null,
          wiki_status: 'pending',
        },
      ],
      totalCount: 3396,
      hasMore: true,
      issues: [],
    });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('removes "Showing X of Y" text from header and pagination', async () => {
    renderHomePage();
    await waitFor(() => expect(screen.getByText('BYTE')).toBeTruthy());
    expect(screen.queryByText(/Showing\s+\d+/i)).toBeNull();
    expect(screen.getByRole('button', { name: 'Load More Series' })).toBeTruthy();
  });

  it('uses topic picker popover instead of horizontal pills or duplicate All Categories dropdown', async () => {
    const { onFiltersChange, unmount } = renderHomePage();
    await waitFor(() => expect(screen.getByRole('button', { name: 'All Topics' })).toBeTruthy());

    // Topic pills are gone at rest
    expect(screen.queryByRole('button', { name: 'Video Games' })).toBeNull();

    // Open Topic picker and select Video Games
    fireEvent.click(screen.getByRole('button', { name: 'All Topics' }));
    expect(screen.getByRole('region', { name: 'Catalog topics' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Video Games' }));
    expect(onFiltersChange).toHaveBeenCalledWith({ category: 'Video Games' });
    expect(screen.queryByRole('region', { name: 'Catalog topics' })).toBeNull();

    // No duplicate All Categories dropdown in Filters popover
    fireEvent.click(screen.getByRole('button', { name: /Filters/i }));
    expect(screen.queryByLabelText('Filter by category')).toBeNull();
    expect(screen.queryByRole('option', { name: 'All Categories' })).toBeNull();
    unmount();

    // Active topic displays on trigger and can be cleared via "All Topics"
    const clearFn = vi.fn();
    renderHomePage({ filters: { category: 'Video Games' }, onFiltersChange: clearFn });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Video Games' })).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: 'Video Games' }));
    fireEvent.click(screen.getByRole('button', { name: 'All Topics' }));
    expect(clearFn).toHaveBeenCalledWith({ category: undefined });
  });

  it('groups topics by pack in All Installed view with search and scopes pack + topic on select', async () => {
    vi.spyOn(api, 'getFilters').mockResolvedValue({
      categories: ['Computers & Tech', 'Video Games', 'Science Fiction'],
      tags: ['retro'],
      countries: ['USA'],
      languages: ['English'],
      publishers: ['Ziff Davis'],
    });
    const onActivePackChange = vi.fn();
    const onFiltersChange = vi.fn();

    renderHomePage({
      catalogStatus: multiPackStatus,
      activePack: null,
      onActivePackChange,
      onFiltersChange,
    });
    await waitFor(() => expect(screen.getByRole('button', { name: 'All Topics' })).toBeTruthy());

    fireEvent.click(screen.getByRole('button', { name: 'All Topics' }));
    const topicRegion = screen.getByRole('region', { name: 'Catalog topics' });
    expect(topicRegion).toBeTruthy();
    expect(screen.getByText('Tech, Gaming & Science')).toBeTruthy();
    expect(screen.getByText('Sci-Fi & Pulp')).toBeTruthy();

    const searchInput = screen.getByLabelText('Search topics');
    fireEvent.change(searchInput, { target: { value: 'Fiction' } });
    expect(screen.queryByRole('button', { name: 'Video Games' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Science Fiction' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Science Fiction' }));
    expect(onActivePackChange).toHaveBeenCalledWith('scifi');
    expect(onFiltersChange).toHaveBeenCalledWith({ category: 'Science Fiction' });
    expect(screen.queryByRole('region', { name: 'Catalog topics' })).toBeNull();
  });

  it('merges multi-pack switcher into title dropdown, hides it for single pack, and enforces mutual exclusion', async () => {
    const single = renderHomePage({ catalogStatus: singlePackStatus });
    await waitFor(() => expect(screen.getByText('BYTE')).toBeTruthy());
    expect(screen.queryByRole('button', { name: /Tech, Gaming & Science/i })).toBeNull();
    single.unmount();

    const onActivePackChange = vi.fn();
    renderHomePage({ catalogStatus: multiPackStatus, activePack: 'tech', onActivePackChange });
    await waitFor(() => expect(screen.getByRole('button', { name: /Tech, Gaming & Science/i })).toBeTruthy());

    // Open Pack menu, then open Topic menu -> Pack menu closes
    fireEvent.click(screen.getByRole('button', { name: /Tech, Gaming & Science/i }));
    expect(screen.getByRole('menu', { name: 'Catalog packs' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'All Topics' }));
    expect(screen.queryByRole('menu', { name: 'Catalog packs' })).toBeNull();
    expect(screen.getByRole('region', { name: 'Catalog topics' })).toBeTruthy();

    // Reopen Pack menu and select another pack
    fireEvent.click(screen.getByRole('button', { name: /Tech, Gaming & Science/i }));
    expect(screen.queryByRole('region', { name: 'Catalog topics' })).toBeNull();
    fireEvent.click(screen.getByRole('menuitemradio', { name: /Sci-Fi & Pulp/i }));
    expect(onActivePackChange).toHaveBeenCalledWith('scifi');
    expect(screen.queryByRole('menu', { name: 'Catalog packs' })).toBeNull();
  });

  it('toggles floating Filters popover, closes on Escape, and shows active chips', async () => {
    const { onFiltersChange } = renderHomePage({
      filters: { decade: '1980', openOnly: true },
    });
    await waitFor(() => expect(screen.getByText('BYTE')).toBeTruthy());

    // Popover closed at rest, badge count & active chips visible
    expect(screen.queryByRole('region', { name: 'Catalog filters' })).toBeNull();
    expect(screen.getByText('1980s')).toBeTruthy();
    expect(screen.getByText('Open Access')).toBeTruthy();

    const filtersBtn = screen.getByRole('button', { name: /Filters/i });
    expect(filtersBtn.textContent).toContain('2');

    // Open popover
    fireEvent.click(filtersBtn);
    expect(screen.getByRole('region', { name: 'Catalog filters' })).toBeTruthy();
    expect(screen.getByLabelText('Filter by era')).toBeTruthy();
    expect(screen.getByLabelText('Filter by minimum issue count')).toBeTruthy();
    expect(screen.getByLabelText('Filter by language')).toBeTruthy();
    expect(screen.getByLabelText('Filter by country')).toBeTruthy();
    expect(screen.getByLabelText('Filter by publisher')).toBeTruthy();
    expect(screen.getByLabelText('Filter by tag')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Open Access Only/i })).toBeTruthy();

    // Close on Escape
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('region', { name: 'Catalog filters' })).toBeNull();

    // Remove active chip
    fireEvent.click(screen.getByRole('button', { name: 'Remove 1980s filter' }));
    expect(onFiltersChange).toHaveBeenCalledWith({ decade: undefined, openOnly: true });
  });

  it('keeps both segmented sort buttons and compact sort select wired to onSortChange', async () => {
    const { onSortChange } = renderHomePage({ sort: 'popular' });
    await waitFor(() => expect(screen.getByText('BYTE')).toBeTruthy());

    fireEvent.click(screen.getByRole('button', { name: 'Most Issues' }));
    expect(onSortChange).toHaveBeenCalledWith('issues');

    fireEvent.change(screen.getByRole('combobox', { name: 'Sort magazines' }), {
      target: { value: 'year' },
    });
    expect(onSortChange).toHaveBeenCalledWith('year');
  });
});
