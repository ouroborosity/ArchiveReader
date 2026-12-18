import assert from 'node:assert/strict';
import test from 'node:test';
import { normalizeLanguage } from './services/language.js';

test('normalizeLanguage maps 3-letter MARC/ISO codes to full language names', () => {
  assert.equal(normalizeLanguage('Tam'), 'Tamil');
  assert.equal(normalizeLanguage('tur'), 'Turkish');
  assert.equal(normalizeLanguage('Scr'), 'Croatian');
  assert.equal(normalizeLanguage('Scc'), 'Serbian');
  assert.equal(normalizeLanguage('Hun'), 'Hungarian');
  assert.equal(normalizeLanguage('Fin'), 'Finnish');
  assert.equal(normalizeLanguage('Cze'), 'Czech');
  assert.equal(normalizeLanguage('Rum'), 'Romanian');
  assert.equal(normalizeLanguage('Gre'), 'Greek');
  assert.equal(normalizeLanguage('Urd'), 'Urdu');
  assert.equal(normalizeLanguage('Heb'), 'Hebrew');
  assert.equal(normalizeLanguage('Ara'), 'Arabic');
});

test('normalizeLanguage strips suffixes, filters undetermined codes, and falls back to Intl', () => {
  assert.equal(normalizeLanguage('English-handwritten'), 'English');
  assert.equal(normalizeLanguage('french (ocr)'), 'French');
  assert.equal(normalizeLanguage('und'), null);
  assert.equal(normalizeLanguage('zxx'), null);
  assert.equal(normalizeLanguage('mul'), null);
  assert.equal(normalizeLanguage(''), null);
  assert.equal(normalizeLanguage('ces'), 'Czech');
});
