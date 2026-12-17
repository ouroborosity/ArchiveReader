import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { parseIAItem, pickSpecificCollection } from './parser.js';

describe('parseIAItem', () => {
  it('filters umbrella collections including cinemamagazinesmisc', () => {
    const col = pickSpecificCollection([
      'magazine_rack',
      'texts',
      'cinemamagazinesmisc',
      'byte-magazine',
      'fav-user123',
    ]);
    assert.equal(col, 'byte-magazine');
  });

  it('extracts Star Trek: The Magazine out of cinemamagazinesmisc instead of using the bucket', () => {
    const a = parseIAItem({
      identifier: 'star-trek-mag-v01i04',
      title: 'Star Trek: The Magazine - Volume 1 Issue 04 (August 1999)',
      date: '1999-08-01',
      collection: ['cinemamagazinesmisc', 'magazine_rack'],
    });
    const b = parseIAItem({
      identifier: 'star-trek-mag-v02i01',
      title: 'Star Trek - The Magazine Vol 2 No 1 May 2000',
      collection: ['cinemamagazinesmisc', 'magazine_rack'],
    });
    assert.equal(a.seriesSlug, 'star-trek-the-magazine');
    assert.equal(b.seriesSlug, 'star-trek-the-magazine');
    assert.equal(a.pubYear, 1999);
    assert.equal(a.pubMonth, 8);
    assert.equal(a.volume, 1);
    assert.equal(a.issueNumber, 4);
  });

  it('extracts Fangoria out of cinemamagazinesmisc', () => {
    const parsed = parseIAItem({
      identifier: 'fangoria-042',
      title: 'Fangoria #042 (1985-02) [Scan]',
      collection: ['cinemamagazinesmisc', 'magazine_rack'],
    });
    assert.equal(parsed.seriesSlug, 'fangoria');
    assert.equal(parsed.seriesName, 'Fangoria');
    assert.equal(parsed.issueNumber, 42);
    assert.equal(parsed.pubYear, 1985);
    assert.equal(parsed.pubMonth, 2);
  });

  it('merges Byte Magazine Volume 00 Number 01 - Subtitle and BYTE Vol. 9 No. 5', () => {
    const a = parseIAItem({
      identifier: 'byte-magazine-1975-09',
      title: 'Byte Magazine Volume 00 Number 01 - The Worlds Greatest Toy',
      date: '1975-09-01',
      collection: ['magazine_rack', 'byte-magazine'],
    });
    const b = parseIAItem({
      identifier: 'byte-magazine-1984-05',
      title: 'BYTE Vol. 9 No. 5 (May 1984)',
      date: '1984-05-01',
      collection: ['magazine_rack', 'byte-magazine'],
      downloads: 4200,
    });
    assert.equal(a.seriesSlug, 'byte');
    assert.equal(b.seriesSlug, 'byte');
    assert.equal(b.pubYear, 1984);
    assert.equal(b.pubMonth, 5);
    assert.equal(b.volume, 9);
    assert.equal(b.issueNumber, 5);
  });

  it('parses Nintendo Power with issue subtitle stripped', () => {
    const parsed = parseIAItem({
      identifier: 'nintendo-power-045',
      title: 'Nintendo Power Issue 045 (February 1993) - Addams Family',
      collection: ['magazine_rack'],
    });
    assert.equal(parsed.seriesSlug, 'nintendo-power');
    assert.equal(parsed.seriesName, 'Nintendo Power');
    assert.equal(parsed.issueNumber, 45);
    assert.equal(parsed.pubYear, 1993);
    assert.equal(parsed.pubMonth, 2);
  });

  it('parses combined months like Jul/Aug 1985', () => {
    const parsed = parseIAItem({
      identifier: 'compute-1985-07',
      title: 'Compute! Magazine Issue 62 - Jul/Aug 1985',
      date: '1985-01-01',
      collection: ['magazine_rack', 'compute-magazine'],
    });
    assert.equal(parsed.seriesSlug, 'compute');
    assert.equal(parsed.pubYear, 1985);
    assert.equal(parsed.pubMonth, 7);
    assert.equal(parsed.pubMonthEnd, 8);
    assert.equal(parsed.issueNumber, 62);
  });

  it('detects specials and restricted items', () => {
    const parsed = parseIAItem({
      identifier: 'pc-mag-buyers-guide-1992',
      title: "PC Magazine Buyer's Guide 1992",
      collection: ['magazine_rack', 'inlibrary'],
      'access-restricted-item': 'true',
    });
    assert.equal(parsed.isSpecial, true);
    assert.equal(parsed.specialLabel, "Buyer's Guide");
    assert.equal(parsed.accessRestricted, true);
    assert.equal(parsed.pubYear, 1992);
  });

  it('handles n18n01, n18n04&n05, underscores, and Science & Fiction variants', () => {
    const a = parseIAItem({
      identifier: 'asimovs-n18n01',
      title: "Asimov's n18n01",
      date: '1994-01-01',
    });
    assert.equal(a.seriesSlug, 'asimovs');
    assert.equal(a.volume, 18);
    assert.equal(a.issueNumber, 1);

    const b = parseIAItem({
      identifier: 'asimovs-n18n04-n05',
      title: "Asimov's n18n04&n05",
      date: '1994-04-01',
    });
    assert.equal(b.seriesSlug, 'asimovs');
    assert.equal(b.volume, 18);
    assert.equal(b.issueNumber, 4);
    assert.equal(b.issueNumberEnd, 5);

    const c = parseIAItem({
      identifier: 'asimovs-n18n12-n13',
      title: "Asimov's n18n12&n13",
    });
    assert.equal(c.seriesSlug, 'asimovs');
    assert.equal(c.issueNumber, 12);
    assert.equal(c.issueNumberEnd, 13);

    const d = parseIAItem({
      identifier: 'asimovs-sf-1995',
      title: "Asimov's Science & Fiction 1995",
    });
    assert.equal(d.seriesSlug, 'asimovs-science-fiction');

    const e = parseIAItem({
      identifier: 'asimovs-underscore',
      title: 'Asimovs_v18i02_1994_02',
    });
    assert.equal(e.seriesSlug, 'asimovs');
    assert.equal(e.volume, 18);
    assert.equal(e.issueNumber, 2);
    assert.equal(e.pubYear, 1994);
    assert.equal(e.pubMonth, 2);
  });

  it('handles 8-digit compact dates, international markers, CamelCase, zero-padded, and trailing bare numbers', () => {
    const bo = parseIAItem({
      identifier: 'boletin-19190422',
      title: 'Boletín Oficial Tarragona 19190422',
    });
    assert.equal(bo.seriesSlug, 'boletin-oficial-tarragona');
    assert.equal(bo.pubYear, 1919);
    assert.equal(bo.pubMonth, 4);
    assert.equal(bo.pubDay, 22);

    const sci = parseIAItem({
      identifier: 'le-scienze-129',
      title: 'Le Scienze, n. 129',
    });
    assert.equal(sci.seriesSlug, 'le-scienze');
    assert.equal(sci.issueNumber, 129);

    const diari = parseIAItem({
      identifier: 'diari-98',
      title: 'Diari di cineclub n.98 - Ottobre',
    });
    assert.equal(diari.seriesSlug, 'diari-di-cineclub');
    assert.equal(diari.issueNumber, 98);
    assert.equal(diari.pubMonth, 10);

    const det = parseIAItem({
      identifier: 'det-251',
      title: 'Detective Weekly n251',
    });
    assert.equal(det.seriesSlug, 'detective-weekly');
    assert.equal(det.issueNumber, 251);

    const zut = parseIAItem({
      identifier: 'zutik-286',
      title: 'Zutik Número: 286 [11 Noviembre',
    });
    assert.equal(zut.seriesSlug, 'zutik');
    assert.equal(zut.issueNumber, 286);
    assert.equal(zut.pubMonth, 11);

    const ind = parseIAItem({
      identifier: 'ind-v8',
      title: 'Industrial Arts Magazine V.8',
    });
    assert.equal(ind.seriesSlug, 'industrial-arts');
    assert.equal(ind.volume, 8);

    const husk = parseIAItem({
      identifier: 'huskers-v01-12',
      title: 'Huskers Illustrated V01.12',
    });
    assert.equal(husk.seriesSlug, 'huskers-illustrated');
    assert.equal(husk.volume, 1);
    assert.equal(husk.issueNumber, 12);

    const sa = parseIAItem({
      identifier: 'sci-am-1878',
      title: 'ScientificAmerican1878v038n14',
    });
    assert.equal(sa.seriesSlug, 'scientific-american');
    assert.equal(sa.pubYear, 1878);
    assert.equal(sa.volume, 38);
    assert.equal(sa.issueNumber, 14);

    const st = parseIAItem({
      identifier: 'st-starships-062',
      title: 'Star Trek: The Official Starships Collection 062 VOTH RESEARCH',
    });
    assert.equal(st.seriesSlug, 'star-trek-the-official-starships-collection');
    assert.equal(st.issueNumber, 62);

    const plat = parseIAItem({
      identifier: 'platypus-89',
      title: 'Platypus 89',
    });
    assert.equal(plat.seriesSlug, 'platypus');
    assert.equal(plat.issueNumber, 89);

    const wnw = parseIAItem({
      identifier: 'wnw-116',
      title: 'wild n wooly 116',
    });
    assert.equal(wnw.seriesSlug, 'wild-n-wooly');
    assert.equal(wnw.issueNumber, 116);

    const fant = parseIAItem({
      identifier: 'Fantastic_v12n01_1963-01_Shank-oak',
      title: 'Fantastic v12n01 (1963 01) (Shank oak)',
      language: 'eng',
      publisher: 'Ziff-Davis',
      subject: 'Science fiction; Pulp',
      collection: ['magazine_rack', 'pulp_magazine_archive'],
    });
    assert.equal(fant.seriesSlug, 'fantastic');
    assert.equal(fant.pubYear, 1963);
    assert.equal(fant.pubMonth, 1);
    assert.equal(fant.volume, 12);
    assert.equal(fant.issueNumber, 1);
    assert.equal(fant.language, 'English');
    assert.equal(fant.publisher, 'Ziff-Davis');
    assert.deepEqual(fant.topics, ['Pulp Fiction', 'Science fiction', 'Pulp']);
  });
});
