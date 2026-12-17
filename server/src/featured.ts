export interface FeaturedMagazine {
  id: string;
  name: string;
  tagline: string;
  yearsHint: string;
}

export const FEATURED_MAGAZINES: FeaturedMagazine[] = [
  {
    id: 'byte',
    name: 'BYTE Magazine',
    tagline: 'The seminal microcomputer & personal computing magazine (1975–1998)',
    yearsHint: '1975–1998',
  },
  {
    id: 'compute',
    name: 'Compute!',
    tagline: 'Home computing, BASIC type-in listings, Commodore & Atari coverage',
    yearsHint: '1979–1994',
  },
  {
    id: 'creative-computing',
    name: 'Creative Computing',
    tagline: 'David Ahl’s pioneering personal computer & hobbyist magazine',
    yearsHint: '1974–1985',
  },
  {
    id: 'nintendo-power',
    name: 'Nintendo Power',
    tagline: 'Classic strategy guides, previews, and 90s gaming culture',
    yearsHint: '1988–2012',
  },
  {
    id: 'omni',
    name: 'OMNI Magazine',
    tagline: 'Science fact, futurism, and speculative fiction',
    yearsHint: '1978–1995',
  },
  {
    id: 'electronic-gaming-monthly',
    name: 'Electronic Gaming Monthly',
    tagline: 'Multi-platform console reviews and gaming journalism',
    yearsHint: '1989–2009',
  },
  {
    id: 'dragon',
    name: 'Dragon Magazine',
    tagline: 'Tabletop RPGs, Dungeons & Dragons lore, and fantasy fiction',
    yearsHint: '1976–2007',
  },
  {
    id: 'popular-mechanics',
    name: 'Popular Mechanics',
    tagline: 'Science, technology, automotive, and DIY engineering',
    yearsHint: '1902–present',
  },
];
