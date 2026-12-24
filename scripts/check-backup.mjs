// Reads a backup the way the phone's import does, with the phone's own code (src/lib/backup, read
// as it is with Node's type stripping): parseBackup, then matchTracks against a library, then
// remapTables and remapPlaces; and prints what came of it as JSON. The desktop's tests run it
// over backups the desktop wrote (src/backup/export_tests.rs, with --ignored), to see that the
// phone takes them as the desktop's port of the same code does.
//
//   node --no-warnings scripts/check-backup.mjs <Android repo> <backup document .json> <library .json> <artwork home>
//
// The library is the phone's LocalTracks: [{ id, filename, folder, title, artist, durationSec }].

import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';

const [android, documentFile, libraryFile, home] = process.argv.slice(2);
if (!home) throw new Error('usage: check-backup.mjs <Android repo> <document> <library> <artwork home>');

// format.ts says a refusal in the app's words, which need nothing here: it is not asked to refuse.
registerHooks({
  resolve(specifier, context, next) {
    return specifier.endsWith('i18n/languages.ts')
      ? { url: 'data:text/javascript,export const strings = () => ({ backup: {} });', shortCircuit: true }
      : next(specifier, context);
  },
});
const { parseBackup } = await import(`${android}/src/lib/backup/format.ts`);
const { matchTracks } = await import(`${android}/src/lib/backup/match.ts`);
const { remapTables, remapPlaces } = await import(`${android}/src/lib/backup/apply.ts`);

const backup = parseBackup(readFileSync(documentFile, 'utf8'));
const matched = matchTracks(backup.tracks, JSON.parse(readFileSync(libraryFile, 'utf8')));
const remapped = remapTables(backup.tables, matched, backup.tracks, home);
console.log(JSON.stringify({
  format: backup.format,
  app: backup.app,
  exportedAt: backup.exportedAt,
  tracks: backup.tracks,
  settings: backup.settings,
  sound: backup.sound,
  tapes: backup.tapes ?? null,
  tables: backup.tables,
  matched: Object.fromEntries(matched),
  remapped: remapped.tables,
  dropped: remapped.dropped,
  tapePlaces: remapPlaces(backup.tapes?.places ?? {}, matched),
}));
