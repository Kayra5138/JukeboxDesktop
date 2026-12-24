// Runs one part of Discover's export alone (see the end of scripts/export-phone.mjs), writing
// only its own files: `node --no-warnings scripts/discover/run.mjs <part> [path to the Android
// repo, ../jukebox by default]`.

import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const [part, repo] = process.argv.slice(2);
if (!part) throw new Error('which part? (the name of a script in scripts/discover/, without .mjs)');
const android = resolve(here, repo ?? '../jukebox');

function write(name, value, folder = 'theme', compact = false) {
  mkdirSync(resolve(here, folder), { recursive: true });
  writeFileSync(resolve(here, folder, name), JSON.stringify(value, null, compact ? 0 : 2) + '\n');
  console.log(`${folder}/${name}`);
}

const made = await import(resolve(here, 'scripts/discover', `${part}.mjs`));
await made.default(android, write);
