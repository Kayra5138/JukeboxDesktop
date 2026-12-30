// Writes what the desktop shares with the Android app, from the app's own TypeScript read as it
// is with Node's type stripping (nothing there is changed), so that the two draw from one
// source: its measures and themes into theme/, its icons, photographs and grain into ui/, its
// database's tables into data/schema.json, its words in each of its languages into data/words/,
// and its own answers for the desktop's ports to be held to into data/.
//
//   node --no-warnings scripts/export-phone.mjs [path to the Android repo, ../jukebox by default]

import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { DatabaseSync } from 'node:sqlite';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(dirname(fileURLToPath(import.meta.url)));
const android = resolve(here, process.argv[2] ?? '../jukebox');
const from = (file) => import(`${android}/src/lib/theme/${file}`);

const measures = await from('measures.ts');
const registry = await from('registry.ts');
const effects = await from('effects.ts');
const { withPlainSky } = await from('plainSky.ts');

// Every measure that is a value, as it is named there; the functions worked out for what the
// desktop needs from them: the corners at each step of roundness and a line's height at each size.
const values = Object.fromEntries(
  Object.entries(measures).filter(([, value]) => typeof value !== 'function'),
);
const radii = Object.fromEntries(measures.ROUNDNESS.map((step) => [step, measures.radiiAt(step)]));
const lines = Object.fromEntries(Object.entries(measures.TYPE).map(([name, size]) => [name, measures.lineFor(size)]));
write('measures.json', { ...values, radii, lines });

// Every theme with its palette, and what its glass is made of where it has glass. The themes
// worked out from what is around them (the cover, the phone's palette, the custom one) are
// written as they are with nothing around: the desktop works them out itself when it needs to.
const themes = registry.THEMES.map((theme) => {
  const colours = theme.colours;
  return {
    id: theme.id,
    // Its name, by its place in the strings' themes (data/words).
    nameKey: theme.nameKey,
    group: theme.group,
    base: theme.base,
    floats: theme.floats === true,
    dynamic: theme.dynamic !== undefined,
    colours: { ...colours },
    glass: {
      tint: effects.glassTintOf(colours),
      barWash: effects.barWashOf(colours),
      frostedWash: effects.frostedWashOf(colours),
      magnify: effects.magnifyOf(colours) ?? null,
      // The light of a pane of glass as the phone draws it (paneFinishOf, PaneLight): CSS
      // layers over the pane, the first on top, its blurred inset shadows already turned into
      // light from the edges (softened), and the inset shadows left as they are.
      finish: paneFinish(colours),
      // The light of the chosen one's mark as the phone draws it on a pane (markGlowOf), in the
      // same form as the pane's.
      mark: layered(effects.markGlowOf(colours, 0)),
      // The light of a card in the theme (finishOf), in the same form: a theme's tile shows it.
      card: layered(effects.finishOf(colours, 0)),
      // How thick the page's colour is over the cover drawn out of focus behind the player
      // (CoverPage, Effects.coverWash), null where the player has no cover behind it.
      coverWash: effects.effectsOf(colours)?.coverWash ?? null,
      // How far out of focus the app is behind the player of a glass theme (Effects.veil).
      veil: effects.effectsOf(colours)?.veil ?? null,
      // How strongly the fine noise is laid over glass (grainOf), null for none.
      grain: effects.grainOf(colours),
    },
    // What is drawn behind the pages, as CSS layers, the first on top: a glass theme's
    // picture made plain (withPlainSky: its lights placed and toned to keep writing readable)
    // until the desktop carries the pictures; null for a page of one colour.
    sky: effects.effectsOf(withPlainSky(theme).colours)?.backdrop ?? null,
    // The theme's photograph (ui/backdrops/<name>.jpg) and where an upright window cuts it
    // across (Pages.tsx), with what is laid over it (its backdrop): null for none.
    picture: effects.effectsOf(colours)?.picture
      ? {
          name: effects.effectsOf(colours).picture.name,
          upright: effects.effectsOf(colours).picture.upright ?? null,
          // The colour of its foot as it is seen, for the foot of the window to fade to (FootFade).
          foot: effects.effectsOf(colours).picture.foot ?? null,
          over: effects.effectsOf(colours).backdrop ?? [],
        }
      : null,
    // The theme's page as its tile shows it (page()): its colour with its backdrop over it, the
    // photograph's layers for a theme with one, as CSS layers, the first on top.
    page: effects.effectsOf(colours)?.backdrop ?? [],
    effects: effects.effectsOf(colours) ?? null,
  };
});
const groups = registry.THEME_GROUPS.map((id) => ({ id }));
write('themes.json', { groups, themes });

// A window lit warm (warmth.ts, Effects.warmth): the phone's gains at the temperatures of its
// table, between them and past its ends, and at each theme's own, for src/warmth.rs.
const { warmthGains } = await from('warmth.ts');
const kelvins = [1500, 2000, 2250, 2700, 3000, 3333, 4100, 5000, 5800, 6500, 7000, ...themes.flatMap((theme) => theme.effects?.warmth ?? [])];
write('warmth.json', { gains: kelvins.map((kelvin) => ({ kelvin, gains: warmthGains(kelvin) })) }, 'data');

// Cover glass's sky (coverGlass.ts): a few covers' families of colour, the sky made of each by
// day and by night, and the same drawn plain under the palette's writing, for src/cover_sky.rs.
const coverGlass = await from('coverGlass.ts');
const COVERS = [
  [],
  [{ hue: 250, chroma: 0.07, weight: 0.6 }, { hue: 320, chroma: 0.06, weight: 0.4 }],
  [{ hue: 28.4, chroma: 0.19, weight: 1 }],
  [{ hue: 140.2, chroma: 0.02, weight: 0.7 }, { hue: 60.5, chroma: 0.15, weight: 0.2 }, { hue: 300.9, chroma: 0.08, weight: 0.1 }],
  [{ hue: 10, chroma: 0.12, weight: 0.4 }, { hue: 95, chroma: 0.05, weight: 0.3 }, { hue: 200, chroma: 0.2, weight: 0.2 }, { hue: 280, chroma: 0.1, weight: 0.1 }],
];
const INK = ['text', 'textSecondary', 'textMuted', 'textFaint', 'accent'];
const skies = COVERS.flatMap((hues) => [true, false].map((day) => {
  const palette = coverGlass.coverGlassColours(day);
  return {
    hues,
    day,
    sky: coverGlass.coverSkyOf(hues, day),
    plain: coverGlass.plainSkyOf(hues, day).backdrop,
    palette: { bg: palette.bg, ink: INK.map((ink) => palette[ink]) },
  };
}));
write('cover-sky.json', { skies }, 'data');

// The themes worked out from what is around them as the desktop draws them (src/look/worked.rs):
// Cover flat, dark and light, under a few covers' stops (coverAccent.ts: the record's colour on
// the default palette), and System colours from a phone's ramps by day and by night
// (material.ts), each as much of a theme's entry in themes.json as can change.
const workedEntry = (theme) => ({
  base: theme.base,
  colours: { ...theme.colours },
  barWash: effects.barWashOf(theme.colours),
  frostedWash: effects.frostedWashOf(theme.colours),
  page: effects.effectsOf(theme.colours)?.backdrop ?? [],
  finish: paneFinish(theme.colours),
  mark: layered(effects.markGlowOf(theme.colours, 0)),
  card: layered(effects.finishOf(theme.colours, 0)),
});
const STOPS = [
  null,
  ['#3a3a3a', '#6b6b6b', '#b0b0b0'],
  ['#0d1b3d', '#1e3a7a', '#6d8fd6'],
  ['#4a0f3c', '#a3207f', '#f070c8'],
  ['#5c3a00', '#c98a12', '#f5d27a'],
  ['#12321a', '#2f7a45', '#a8e0b4'],
  ['#3d0a0a', '#8a1c1c', '#e07a5f'],
  ['#1a2b2b', '#3e6b6a', '#2f7a45'],
  ['#f2ecd8', '#e9e2c4', '#fffaf0'],
  ['#202040', '#ff00ff', '#00ffff'],
];
// A Pixel's ramps from a blue wallpaper (material.test.ts' PIXEL), the same upside down, and all
// one grey (its FLAT): the last two a maker's mistakes, for the mending to show.
const PIXEL = {
  accent1: ['#ffffff', '#fefbff', '#f1f0ff', '#dce1ff', '#b5c4ff', '#8fa8ff', '#6a8cf5', '#4f72d9', '#3459be', '#1541a5', '#002a78', '#00174b', '#000000'],
  accent2: ['#ffffff', '#fefbff', '#f1f0ff', '#dde1f9', '#c1c5dc', '#a6aac1', '#8b90a5', '#71768a', '#595d72', '#414659', '#2b3042', '#161b2c', '#000000'],
  neutral1: ['#ffffff', '#fefbff', '#f2f0f4', '#e4e2e6', '#c7c6ca', '#acabaf', '#919094', '#77767a', '#5e5e62', '#46464a', '#303034', '#1b1b1f', '#000000'],
  neutral2: ['#ffffff', '#fefbff', '#f1f0f7', '#e2e1ec', '#c6c5d0', '#abaab4', '#90909a', '#767680', '#5d5e67', '#45464f', '#2f3038', '#1a1b23', '#000000'],
};
const UPSIDE_DOWN = Object.fromEntries(Object.entries(PIXEL).map(([name, ramp]) => [name, [...ramp].reverse()]));
const FLAT = { accent1: PIXEL.accent1.map(() => '#808080'), accent2: PIXEL.accent1.map(() => '#808080'), neutral1: PIXEL.accent1.map(() => '#7a7a7a'), neutral2: PIXEL.accent1.map(() => '#868686') };
const NOTHING_AROUND = { cover: null, coverHues: null, system: null, custom: null };
write('worked-themes.json', {
  covers: STOPS.flatMap((stops) => ['cover', 'coverLight'].map((id) => ({
    id,
    stops,
    theme: workedEntry(registry.resolveTheme(id, 'dark', { ...NOTHING_AROUND, cover: stops })),
  }))),
  systems: [PIXEL, UPSIDE_DOWN, FLAT, null].flatMap((system) => ['light', 'dark'].map((scheme) => ({
    system,
    scheme,
    theme: workedEntry(registry.resolveTheme('material', scheme, { ...NOTHING_AROUND, system })),
  }))),
}, 'data');

// The app's own icons, drawn for it (assets/icons), white strokes for the app to colour.
const icons = resolve(android, 'assets/icons');
mkdirSync(resolve(here, 'ui/icons'), { recursive: true });
for (const name of readdirSync(icons).filter((name) => name.endsWith('.svg'))) {
  copyFileSync(resolve(icons, name), resolve(here, 'ui/icons', name));
}
console.log('ui/icons/');

// The themes' photographs are the desktop's own, from the originals at full size and cut for a
// window lying on its side (ui/backdrops, 3840 × 2160 or the original's own size): the phone's are
// cut small and upright for its screen, and copied here they took the place of those.
// Only a photograph the desktop has none of yet is brought, to be made again from its original;
// who made each comes as before (credits.ts), and the desktop's tests hold every one to a credit.
mkdirSync(resolve(here, 'ui/backdrops'), { recursive: true });
const backdrops = resolve(android, 'assets/backdrops');
for (const name of readdirSync(backdrops).filter((name) => name.endsWith('.jpg'))) {
  if (!existsSync(resolve(here, 'ui/backdrops', name))) {
    copyFileSync(resolve(backdrops, name), resolve(here, 'ui/backdrops', name));
    console.log(`ui/backdrops/${name}: the phone's, to be made again from its original`);
  }
}
const { CREDITS, LICENCE_URLS } = await import(`${android}/src/lib/about/credits.ts`);
write('credits.json', { credits: CREDITS, licences: LICENCE_URLS });

// The words the desktop says, in each of the app's ten languages (src/lib/i18n): every part of
// this export that has words gives a maker of them from a language's table [t], under its name
// in WORDS_OF, and at the end each language's words are written to data/words/<id>.json, where
// src/words reads them. Each word is named by its place in the phone's strings; a place that is
// not a word there stops this. A line made from something (a name, a time) is the phone's own
// function given `{slot}`s for what goes in; a line made from a count is the phone's function at
// the counts that tell its forms apart (counted), for the desktop to choose between with the
// language's own chooser.
const { en } = await import(`${android}/src/lib/i18n/en/index.ts`);
const { LANGUAGES } = await import(`${android}/src/lib/i18n/languages.ts`);
const WORDS_OF = {};
const sayIn = (t) => (place) => {
  const word = place.split('.').reduce((at, part) => at?.[part], t);
  if (typeof word !== 'string') throw new Error(`${place} is not a word in the phone's strings`);
  return word;
};
const said = sayIn(en);
// The counts a counted line is asked at: nought, one and the ones after it, and those that end as
// one does or as a few do in a language that goes by the last digits (Russian), and a large one.
const COUNTS = [0, 1, 2, 3, 4, 5, 7, 11, 12, 14, 20, 21, 22, 25, 100, 101, 102, 111, 1234567];
// A second count, beside the first in a line that has two (a book's parts and how many of them
// are new): kept apart from the first's, so that each figure is found where it went.
const OTHERS = [0, 1, 2, 5, 21, 3000];
// [word] at each count, `{n}` where its figure went (as the language writes a number); with
// [others], at each pair, `{m}` where the second went. Keyed by the counts, `"2"` or `"2 5"`.
const countedIn = (t) => (word, others) => {
  const slot = (text, figures) => {
    // The longer figure first, so that 1 is not found inside 21. A figure as the language
    // writes a number is `{n}`; one written as JavaScript writes it, without its thousands
    // marked (Stats' `1234h`), `{n#}`; one padded to two places (French's `2 h 05`), `{nn}`.
    const order = figures
      .flatMap((n, at) => {
        const name = at === 0 ? 'n' : 'm';
        const written = t.format.number(n);
        const raw = String(n);
        const padded = raw.padStart(2, '0');
        return [
          [written, `{${name}}`],
          ...(raw !== written ? [[raw, `{${name}#}`]] : []),
          ...(padded !== raw ? [[padded, `{${name}${name}}`]] : []),
        ];
      })
      .sort((a, b) => b[0].length - a[0].length);
    let out = text;
    for (const [figure, name] of order) {
      if (out.split(figure).length > 2 && figures.length > 1) throw new Error(`${text}: ${figure} is in it twice`);
      out = out.replaceAll(figure, name);
    }
    return out;
  };
  if (!others) return Object.fromEntries(COUNTS.map((n) => [n, slot(word(n), [n])]));
  const pairs = COUNTS.slice(0, 13).flatMap((n) => others.filter((m) => m !== n).map((m) => [n, m]));
  const asked = Object.fromEntries(pairs.map(([n, m]) => [`${n} ${m}`, slot(word(n, m), [n, m])]));
  // The same count twice (`1 of 1 song`), where the figures cannot tell which is which: put in
  // the order they stand in at two counts apart, where they can.
  const order = asked['2 5'] ?? Object.values(asked)[0];
  const nFirst = order.indexOf('{n') < order.indexOf('{m');
  for (const n of [0, 1, 2, 5, 21].filter((n) => others.includes(n) || others.length === 0)) {
    const text = word(n, n);
    const figure = t.format.number(n);
    const parts = text.split(figure);
    if (parts.length !== 3) continue;
    const [first, second] = nFirst ? ['{n}', '{m}'] : ['{m}', '{n}'];
    asked[`${n} ${n}`] = `${parts[0]}${first}${parts[1]}${second}${parts[2]}`;
  }
  return asked;
};

// Settings as the phone's tab has it: each page, the page it is opened from and its
// name (PAGES in the phone's scripts/settings-index.mjs, which its search is made from), and the
// words its rows say.
const { PAGES } = await import(`${android}/scripts/settings-index.mjs`);
const WORDS = {
  search: 'settings.search.open',
  language: 'settings.language.title',
  languageNote: 'settings.language.note',
  translated: 'welcome.language.made',
  look: 'settings.groups.look',
  listening: 'settings.groups.listening',
  other: 'settings.groups.other',
  theme: 'settings.theme.title',
  layout: 'settings.sections.layout',
  rows: 'settings.sections.rows',
  motion: 'settings.sections.motion',
  sound: 'settings.sections.sound',
  player: 'settings.sections.player',
  miniPlayer: 'settings.sections.miniPlayer',
  queue: 'settings.sections.queue',
  tapes: 'settings.sections.tapes',
  library: 'settings.sections.library',
  lists: 'settings.sections.lists',
  storage: 'settings.sections.storage',
  downloads: 'settings.sections.downloads',
  data: 'settings.sections.data',
  about: 'settings.sections.about',
  credits: 'settings.sections.credits',
  version: 'settings.version',
  corners: 'settings.theme.corners.title',
  cornersNote: 'settings.theme.corners.note',
  coverCorners: 'settings.theme.coverCorners.title',
  coverCornersNote: 'settings.theme.coverCorners.note',
  libraryFolder: 'nav.libraryFolder',
  foldersNote: 'library.folders.note',
  creditsNote: 'settings.credits.note',
  edited: 'settings.credits.edited',
  friend: 'settings.credits.friend',
};
write('settings.json', { pages: PAGES.map(({ page, parent, title }) => ({ page, parent, title })) }, 'data');
WORDS_OF.settings = (t) => {
  const said = sayIn(t);
  return {
    ...Object.fromEntries(Object.entries(WORDS).map(([name, place]) => [name, said(place)])),
    // Each page's name, by the place in the strings the phone's index names it by.
    pages: Object.fromEntries(PAGES.map(({ title }) => [title, said(title)])),
    // What the search says when it finds nothing, with `{query}` where what was typed goes.
    nothing: t.settings.search.none('{query}'),
    cornerSteps: measures.ROUNDNESS.map((step) => said(`settings.theme.corners.steps.${step}`)),
    uses: t.settings.credits.uses,
    licences: t.settings.credits.licences,
  };
};

// The grain laid over glass, a small picture repeated (Grain in Frosted.tsx).
mkdirSync(resolve(here, 'ui/textures'), { recursive: true });
copyFileSync(resolve(android, 'assets/textures/grain.png'), resolve(here, 'ui/textures/grain.png'));
console.log('ui/textures/grain.png');

function paneFinish(colours) {
  return layered(effects.paneFinishOf(colours));
}

/** A finish (paneFinishOf, markGlowOf) as its CSS layers and inset shadows, null for none. */
function layered(finish) {
  if (!finish) return null;
  return {
    layers: splitLayers(finish.experimental_backgroundImage ?? ''),
    insets: splitLayers(finish.boxShadow ?? ''),
  };
}

/** A CSS list split at its top-level commas: `a(1, 2), b` is `a(1, 2)` and `b`. */
function splitLayers(css) {
  const out = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < css.length; i++) {
    if (css[i] === '(') depth++;
    else if (css[i] === ')') depth--;
    else if (css[i] === ',' && depth === 0) {
      out.push(css.slice(from, i).trim());
      from = i + 1;
    }
  }
  if (css.slice(from).trim()) out.push(css.slice(from).trim());
  return out;
}

// The database's tables as the phone makes them (src/lib/db/migrations.ts): its base schema and
// its migrations, for the desktop to make the same database the same way (src/db.rs), and the
// tables they come to, made here by the phone's own migrate() in Node's SQLite, for the
// desktop's tests to hold its database to.
const { MIGRATIONS, migrate, schemaMark } = await import(`${android}/src/lib/db/migrations.ts`);
const made = new DatabaseSync(':memory:');
const version = migrate({
  execSync: (sql) => made.exec(sql),
  getFirstSync: (sql) => made.prepare(sql).get() ?? null,
});
// The base schema is not exported there: read from the source as written, a template with
// nothing put into it, and held to the mark the phone's migrate() just put in the database, so
// that it is that text to the letter or nothing.
const source = readFileSync(`${android}/src/lib/db/migrations.ts`, 'utf8');
const BASE_SCHEMA = source.match(/const BASE_SCHEMA = `([^`]*)`;/)?.[1];
const mark = made.prepare('PRAGMA application_id').get().application_id;
if (BASE_SCHEMA == null || BASE_SCHEMA.includes('${') || schemaMark(BASE_SCHEMA) !== mark) {
  throw new Error('the base schema read from migrations.ts is not the one the phone migrates with');
}
const tables = made
  .prepare(`SELECT type, name, tbl_name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY type, name`)
  .all()
  .map((row) => ({ ...row }));
write('schema.json', {
  base: BASE_SCHEMA,
  migrations: MIGRATIONS,
  version,
  mark: schemaMark(BASE_SCHEMA),
  tables,
}, 'data');

// The library's order (src/lib/media/sort.ts): names that try it, as the phone sorts them by
// name and by when they came, for the desktop's tests to hold its order to (src/order.rs).
const { sortTracks } = await import(`${android}/src/lib/media/sort.ts`);
const NAMES = [
  ['Şımarık', 'Tarkan'], ['Sj', null], ['Si', null], ['ısı', null], ['ılık', 'Ilık'], ['İstanbul', null],
  ['istanbul', 'İ'], ['Istanbul', null], ['Beyoncé', null], ['Beyonce', 'B'], ['Öz', null], ['oz', null],
  ['Zeytin', null], ['123', null], ['!Hey', null], ['東京', null], ['Ωmega', null], ['émile', null],
  ['Ça', null], ['Kar', null], ['Karanlık', null], ['ğ', null], ['Ğ', null], ['  Spaced ', null],
  ['Q', null], ['w', null], ['x', null], ['Ünlü', null], ['UNLU', null], ['Çay', 'Çaykovski'],
  ['Same', 'B'], ['Same', 'A'], ['Same', 'A'], ['', null],
];
const tracks = NAMES.map(([title, artist], at) => ({ id: `t${at}`, title, artist, addedAt: at % 5 === 0 ? null : 1000 + ((at * 7) % 13) }));
write('order.json', {
  tracks,
  byName: sortTracks(tracks, 'name', new Map()).map((t) => t.id),
  byAdded: sortTracks(tracks, 'added', new Map()).map((t) => t.id),
}, 'data');

// How search folds what it compares (foldForMatch, src/lib/metadata/text.ts), over text that
// tries it, for the desktop's tests to hold its fold to (src/text.rs).
const { foldForMatch } = await import(`${android}/src/lib/metadata/text.ts`);
const FOLDS = [
  'Şımarık', 'IŞIK ığdır', 'Çay Öğüt Ünlü', 'Sigur Rós', 'Røyksopp', 'Łona', 'Straße', 'Œuvre æther',
  'Þór Đorđe ðá', 'Kyuusei Άργυρóϛ', '東京 — Tokyo!!', 'Beyoncé  (Live)', '  rock/pop  ', 'AC/DC', '1,2,3 GO',
  'Ñandú', 'ПРИВЕТ мир', "Don't Stop", 'ﬁne ﬂow', '', '...', 'İstanbul', 'Zoë & Chloé',
];
write('fold.json', FOLDS.map((text) => [text, foldForMatch(text)]), 'data');

// The Lists tab (src/lib/lists): made-up lists put in each of its orders by orderLists, and
// made-up smart lists' rules read back by readSmartRules and asked of a made-up library by
// smartListIds, for the desktop's tests to hold its lists to (src/lists). The shuffle's coin is
// one the desktop can toss the same: MINSTD from a seed, exact in a double.
const { LIST_ORDERS, nextListOrder, orderLists } = await import(`${android}/src/lib/lists/order.ts`);
const { readSmartRules, smartListIds, smartListMatches, DAY_MS, SMART_FIELDS, newRule, withField, ruleProblem, writeSmartRules, LIMIT_START } =
  await import(`${android}/src/lib/lists/smart.ts`);
const LISTS = [
  { id: 1, name: 'Road trip', createdAt: 300, position: 2, songs: 40, seconds: 9000 },
  { id: 2, name: 'chill', createdAt: 100, position: null, songs: 12, seconds: null },
  { id: 3, name: 'Çalışırken', createdAt: 200, position: 0, songs: 40, seconds: 12000 },
  { id: 4, name: 'Akşam', createdAt: 400, position: null, songs: 5, seconds: 900 },
  { id: 5, name: 'İstanbul', createdAt: 400, position: 1, songs: 5, seconds: 900 },
  { id: 6, name: 'istanbul', createdAt: 50, position: 1, songs: 0, seconds: null },
  { id: 7, name: '  zz top ', createdAt: 50, position: null, songs: 0, seconds: 0 },
  { id: 8, name: 'Ünlü', createdAt: 999, position: 7, songs: 3, seconds: 600 },
];
const NOW = Date.UTC(2026, 9, 29, 12);
const smartSong = (id, extra = {}) => ({
  id, title: `Song ${id}`, artist: null, album: null, albumArtist: null, genre: null, year: null, tags: [], addedAt: null, durationSec: 200, ...extra,
});
const SMART_LIBRARY = [
  smartSong('1', { title: 'Alpha', artist: 'Barış Manço', album: 'Sözüm Meclisten Dışarı', genre: 'Anadolu Rock', year: 1981, tags: ['anadolu rock', 'Turkish'], addedAt: NOW - 2 * DAY_MS, durationSec: 250 }),
  smartSong('2', { title: 'bravo', artist: 'Cem Karaca', albumArtist: 'Various Artists', year: 1975, tags: ['ANADOLU ROCK'], addedAt: NOW - 40 * DAY_MS, durationSec: 420 }),
  smartSong('3', { title: 'Charlie', artist: 'Nirvana', album: 'Nevermind', genre: 'Grunge', year: 1991, tags: ['grunge'], addedAt: NOW - 400 * DAY_MS, durationSec: 150 }),
  smartSong('4', { title: 'Delta', artist: 'Nirvana feat. Someone', year: 1993, durationSec: 0 }),
  smartSong('5', { title: 'Şımarık', artist: 'Tarkan', album: 'Ölürüm Sana', genre: 'Pop', year: 1997, tags: ['pop', 'İstanbul'], addedAt: NOW - 10 * DAY_MS, durationSec: 239 }),
  smartSong('6', { title: 'ılık', artist: 'İz', genre: 'pop', year: 2020, addedAt: NOW - 1, durationSec: 60 }),
  smartSong('7', { title: 'Alpha', artist: 'Another', year: 1981, tags: ['turkish'], addedAt: NOW - 30 * DAY_MS, durationSec: 299.5 }),
];
const SMART_STATS = {
  plays: [['1', 12], ['2', 3], ['3', 7], ['5', 7], ['7', 1]],
  lastPlayed: [['1', NOW - DAY_MS], ['2', NOW - 100 * DAY_MS], ['3', NOW - 10 * DAY_MS], ['5', NOW - 30 * DAY_MS], ['7', NOW - 31 * DAY_MS]],
  skips: [['3', 4], ['2', 1], ['6', 2]],
};
const asked = (rules, rest = {}) => JSON.stringify({ v: 1, match: 'all', rules, limit: null, order: 'title', ...rest });
const rule = (field, op, value = 0, to) =>
  typeof value === 'string' ? { field, op, text: value, value: 0, to: 0 } : { field, op, text: '', value, to: to ?? value };
const SMART_RULES = [
  null, 'not json', '[1, 2]', '"text"', '{}',
  asked([]),
  asked([rule('tag', 'is', 'Anadolu Rock')]), asked([rule('tag', 'isNot', 'anadolu rock')]), asked([rule('tag', 'is', 'istanbul')]),
  asked([rule('artist', 'is', 'baris manco')]), asked([rule('artist', 'contains', 'nirvana')]), asked([rule('artist', 'notContains', 'nirvana')]),
  asked([rule('artist', 'isNot', 'iz')]), asked([rule('album', 'contains', 'MECLİS')]), asked([rule('genre', 'isNot', 'grunge')]),
  asked([rule('albumArtist', 'is', 'various artists')]), asked([rule('albumArtist', 'notContains', 'various')]), asked([rule('title', 'is', 'ILIK')]),
  asked([rule('year', 'less', 1980)]), asked([rule('year', 'more', 1990)]), asked([rule('year', 'between', 1981, 1991)]),
  asked([rule('added', 'within', 30)]), asked([rule('added', 'before', 30)]),
  asked([rule('plays', 'more', 5)]), asked([rule('plays', 'less', 5)]), asked([rule('skips', 'more', 1)]), asked([rule('plays', 'between', 3, 7)]),
  asked([rule('lastPlayed', 'within', 7)]), asked([rule('lastPlayed', 'before', 30)]), asked([rule('lastPlayed', 'never', 0)]),
  asked([rule('length', 'more', 5)]), asked([rule('length', 'less', 3)]), asked([rule('length', 'between', 3, 4)]),
  asked([rule('tag', 'is', 'anadolu rock'), rule('plays', 'more', 5)]),
  asked([rule('tag', 'is', 'anadolu rock'), rule('plays', 'more', 5)], { match: 'any' }),
  asked([rule('artist', 'is', '  '), rule('plays', 'more', 5)]), asked([rule('year', 'between', 1990, 1980)]),
  asked([], { order: 'mostPlayed' }), asked([], { order: 'leastPlayed' }), asked([], { order: 'newest' }), asked([], { order: 'oldest' }),
  asked([], { order: 'mostPlayed', limit: 2 }), asked([], { order: 'random' }), asked([], { order: 'random', limit: 3 }),
  asked([rule('plays', 'more', 0)], { limit: 1 }),
  JSON.stringify({ match: 'sometimes', limit: -4, order: 'loudest', rules: [{ field: 'mood', op: 'is', text: 'happy' }, { field: 'plays', op: 'more' }, { field: 'genre', op: 'is', text: 'jazz' }, null, 'x'] }),
  JSON.stringify({ match: 'any', limit: 2.5, rules: [{ field: 'lastPlayed', op: 'never' }, { field: 'year', op: 'between', value: 1990 }, { field: 'plays', op: 'less', value: 0 }, { field: 'added', op: 'within', value: 1.5 }, { field: 'artist', op: 'is', text: '!!' }, { field: 'artist', op: 'more', text: 'x' }] }),
  JSON.stringify({ rules: [{ field: 'plays', op: 'more', value: 5, to: 'x' }, { field: 'title', op: 'contains', text: 7 }], limit: 10000, order: 'oldest' }),
];
const smartStats = {
  plays: new Map(SMART_STATS.plays),
  lastPlayed: new Map(SMART_STATS.lastPlayed),
  skips: new Map(SMART_STATS.skips),
};
const SEED = 20261204;
const minstd = (seed) => {
  let state = seed;
  return () => {
    state = (state * 48271) % 2147483647;
    return state / 2147483647;
  };
};
// The editor of a smart list's rules (smart-list.tsx): a rule as each field starts one, one
// changed to ask about each other field (what was typed kept where it can be), why a rule
// cannot be asked yet, and the rules as they are written into `playlists.rules`.
const EDITED = [
  rule('artist', 'contains', '  Barış '), rule('year', 'between', 1990, 1980), rule('plays', 'less', 0), rule('length', 'between', 3, 4),
  rule('added', 'within', 0), rule('lastPlayed', 'never', 0), rule('tag', 'is', '!!'), rule('title', 'is', '?'),
  rule('year', 'more', 1990.5), rule('skips', 'more', 100001), rule('genre', 'more', 'x'), { ...rule('plays', 'between', 2, 9), text: 'kept' },
];
const WRITTEN = [
  { match: 'all', rules: [], limit: null, order: 'title' },
  { match: 'any', rules: EDITED.slice(0, 4), limit: 50, order: 'random' },
  { match: 'all', rules: [rule('tag', 'is', ' Çok güzel "şarkı" \\ '), rule('lastPlayed', 'never', 0)], limit: 10000, order: 'mostPlayed' },
];
write('lists.json', {
  editor: {
    limitStart: LIMIT_START,
    fresh: SMART_FIELDS.map((field) => newRule(field)),
    changed: EDITED.flatMap((was) => SMART_FIELDS.map((field) => [was, field, withField(was, field)])),
    problems: [...EDITED, ...SMART_FIELDS.map((field) => newRule(field))].map((each) => [each, ruleProblem(each)]),
    written: WRITTEN.map((rules) => [rules, writeSmartRules(rules)]),
  },
  lists: LISTS,
  orders: Object.fromEntries(LIST_ORDERS.map((order) => [order, orderLists(LISTS, order, (l) => l.songs, (l) => l.seconds).map((l) => l.id)])),
  next: Object.fromEntries(LIST_ORDERS.map((order) => [order, nextListOrder(order)])),
  smart: {
    now: NOW,
    library: SMART_LIBRARY,
    stats: SMART_STATS,
    seed: SEED,
    asked: SMART_RULES.map((json) => {
      const read = readSmartRules(json);
      return {
        json,
        read,
        ids: smartListIds(SMART_LIBRARY, read, smartStats, NOW, minstd(SEED)),
        matches: smartListMatches(SMART_LIBRARY, read, smartStats, NOW),
      };
    }),
  },
}, 'data');

// Bringing a backup in (src/lib/backup): a made-up backup and a library that try every rule,
// read, matched, re-addressed and merged into made-up tables by the phone's own code, for the
// desktop's tests to hold its import to (src/backup). Nothing in it is anybody's history.
const backupLib = `${android}/src/lib/backup`;
const { parseBackup } = await import(`${backupLib}/format.ts`);
const { matchTracks } = await import(`${backupLib}/match.ts`);
const { remapTables, mergeTables, summarise, hash, remapPlaces } = await import(`${backupLib}/apply.ts`);
const song = (id, filename, folder, title, artist, durationSec) => ({ id, filename, folder, title, artist, durationSec });
const LIBRARY = [
  song('desktop:1', '01 - Intro.mp3', 'Music/Jukebox/Kid A/', 'Intro', 'Radiohead', 62),
  song('desktop:2', '01 - Intro.mp3', 'Music/Jukebox/Low/', 'Intro', 'Bowie', 95),
  song('desktop:3', 'Şımarık.mp3', 'Music/Jukebox/', 'Şımarık', 'Tarkan', 240),
  song('desktop:4', 'track01.mp3', 'Music/Jukebox/Blue/', 'Blue', 'Joni Mitchell', 181),
  song('desktop:5', 'untagged.mp3', 'Music/Jukebox/', 'untagged', null, 100),
  song('desktop:6', 'ﬁne.flac', 'Music/Jukebox/', 'ＦＵＬＬ', 'İz', 200),
  song('desktop:7', 'zero.mp3', 'Music/Jukebox/', 'Zero', 'X', 0),
  song('desktop:8', 'tape.mp3', 'Music/Jukebox/Tapes/', 'Tape', 'Voice', 3600),
  song('desktop:9', 'same.mp3', 'Music/Jukebox/A/', 'Same', 'S', 120),
  song('desktop:10', 'same.mp3', 'Music/Jukebox/B/', 'Same', 'S', 300),
];
const play = (track_id, started_at, title, extra = {}) =>
  ({ track_id, title, artist: 'Somebody', filename: null, started_at, seconds_played: 120, completed: 1, ...extra });
const PHONE_HOME = 'file:///data/user/0/app/files/album-artwork/';
const DOCUMENT = {
  format: 1,
  app: '1.0.0',
  exportedAt: 1_760_000_000_000,
  tracks: [
    song('desktop:3', 'Şımarık.mp3', 'Music/Jukebox/', 'Şımarık', 'Tarkan', 240),
    song('101', '01 - Intro.mp3', 'Music/Jukebox/Kid A/', 'Intro', 'Radiohead', 62),
    song('102', '01 - Intro.mp3', 'Music/Low/', 'Intro', 'Bowie', 95),
    song('103', 'joni - blue.mp3', 'Music/', ' BLUE ', 'JONI MITCHELL', 180),
    song('104', 'Şımarık.mp3', null, 'Şımarık (Remaster)', 'Tarkan', null),
    song('105', 'untagged.mp3', null, 'untagged', null, null),
    song('106', 'fine.flac', 'Music/Jukebox/', 'full', 'İZ', 201),
    song('107', 'zero.mp3', 'Other/', 'Zero', 'X', 50),
    song('108', 'same.mp3', 'Music/Jukebox/C/', 'same', 'S', null),
    song('109', 'same.mp3', 'Music/Jukebox/A/', 'Same', 'S', 121),
    song('110', 'gone.mp3', null, 'Gone', 'Nobody', 200),
    song('111', 'gone.mp3', null, 'Gone', 'Other', null),
    song('absent:0badf00d', 'x.mp3', null, 'X', null, null),
    song('112', 'tape.mp3', 'Music/Tapes/', 'Tape', 'Voice', 3600.5),
    { id: 42, filename: 7, title: 'A number for a name' },
    { filename: 'no id.mp3' },
    'junk',
  ],
  settings: {
    'player:repeat': 'all', 'library:root': 'Music/There', 'youtube:playlist-imports:v1': '[]',
    'listenbrainz:token': 'not-a-real-one', 'backup:folder': 'x', 'stats:period': 'year', 'not:text': 5,
  },
  sound: {},
  // Where tapes were left: one whose song is here, two that are one song here, one whose song is
  // not here, and some that are not places at all; and the switches, one of them not a switch.
  tapes: {
    places: {
      112: { positionSec: 600.5, durationSec: 3600.5, at: 1_760_000_000_500, finished: false },
      108: { positionSec: 30, durationSec: 120, at: 70, finished: true },
      109: { positionSec: 40, durationSec: 121, at: 50 },
      110: { positionSec: 1, durationSec: 200, at: 5 },
      101: { positionSec: -1, durationSec: 62, at: 5 },
      102: { positionSec: '5', durationSec: 95, at: 5 },
      103: 'junk',
    },
    smartRewind: false,
    flags: { skipSilence: true, voiceClarity: 'yes', skipSponsors: false },
  },
  tables: {
    plays: [
      play('101', 1000, 'Intro'), play('101', 1000, 'Intro'), play('102', 1000, 'Intro'),
      play('110', 2000, 'Gone', { filename: 'gone.mp3' }), play('111', 2500, 'Gone', { artist: 'Other' }),
      play('absent:0badf00d', 3000, 'X'), play('104', 3500, 'ŞIMARIK', { seconds_played: 12.5 }),
      play('999', 4000, 'Never described', { filename: 'never.mp3' }), play('998', 4100, 'Never described', { filename: 'never.mp3' }),
      play('109', 10.9, 'Same', { completed: 0, source: 'apple' }),
      { track_id: '101', title: 'no clock' }, null, 'junk',
    ],
    skips: [
      { track_id: '111', title: 'Gone', artist: 'Other', started_at: 2600, seconds_played: 4.5, duration_sec: 200 },
      { track_id: '103', title: 'Blue', artist: null, started_at: 2700, seconds_played: 3, duration_sec: 180 },
    ],
    track_metadata: [
      { track_id: '101', status: 'matched', title: 'Intro', fetched_at: 5, year: 2000.7, artwork_url: `${PHONE_HOME}abc123.jpg` },
      { track_id: '102', status: 'not_found', fetched_at: 9, artwork_url: 'file:///x/album-artwork/../../databases/jukebox.db' },
      { track_id: '109', status: 'manual', fetched_at: 1, artwork_url: 'https://example.test/c.jpg' },
      { track_id: '6', status: 'matched', fetched_at: 1 },
      { track_id: '110', status: 'manual', fetched_at: 1 },
      { track_id: '103', status: 'matched', fetched_at: 2, artwork_url: 'http://example.test/c.jpg', cover_searched_at: 3 },
    ],
    track_tags: [
      { track_id: '101', tag: 'rock', position: 0, source: 'lookup' }, { track_id: '101', tag: 'live', position: 1, source: 'manual' },
      { track_id: '102', tag: 'rock', position: 0, source: 'lookup' }, { track_id: '103', tag: 'jazz', position: 4, source: 'lookup' },
      { track_id: '103', tag: 'folk', position: 3, source: 'lookup' }, { track_id: '110', tag: 'x', position: 0, source: 'lookup' },
      { track_id: '109', tag: 'pop', position: 0, source: 'lookup' }, { track_id: '108', tag: 'pop', position: 0, source: 'lookup' },
    ],
    track_lyrics: [
      { track_id: '101', plain: 'la la', synced: null, fetched_at: 7, source: 'lookup' },
      { track_id: '102', plain: null, synced: '[00:01.00]la', fetched_at: 8, source: 'manual', offset_ms: -250 },
      { track_id: '110', plain: 'gone', fetched_at: 1 },
    ],
    lyric_translations: [{ track_id: '101', target: 'en', source: 'tr', lines: '["x"]', translated_at: 8 }],
    playlists: [
      { id: 1, name: 'Favorites', kind: 'favorites', created_at: 1, updated_at: 50 },
      { id: 2, name: 'Road', created_at: 1, updated_at: 10, used_at: 70, pinned_at: 300, origin: 'import', position: 2 },
      { id: 3, name: 'rock', tag: 'rock', created_at: 1, updated_at: 1 },
      { id: 4, name: 'Loud', kind: 'smart', rules: '{"v":1}', created_at: 1, updated_at: 1 },
      { id: 5, name: 'Mix', cover_track_id: '101', created_at: 1, updated_at: 1 },
      { id: 6, name: ' mix ', cover_uri: `${PHONE_HOME}mix.jpg`, cover_track_id: '110', created_at: 1, updated_at: 1 },
      { id: 7, name: 'Theirs', created_at: 1, updated_at: 1 },
    ],
    playlist_tracks: [
      { playlist_id: 1, track_id: '101', position: 0, added_at: 5 }, { playlist_id: 1, track_id: '110', position: 1, added_at: 5 },
      { playlist_id: 1, track_id: '104', position: 2, added_at: 5 }, { playlist_id: 2, track_id: '109', position: 1, added_at: 5 },
      { playlist_id: 2, track_id: '102', position: 0, added_at: 5 }, { playlist_id: 5, track_id: '103', position: 0, added_at: 5 },
      { playlist_id: 6, track_id: '105', position: 0, added_at: 5 }, { playlist_id: 99, track_id: '101', position: 0, added_at: 5 },
      { playlist_id: 7, track_id: '101', position: 3, added_at: 5 }, { playlist_id: 7, track_id: 'desktop:3', position: 3, added_at: 6 },
    ],
    podcasts: [{ feed_url: 'https://feed', title: 'A show', subscribed_at: 1 }, { feed_url: 'https://other', title: 'Other', subscribed_at: 2, keep: 1 }],
    tape_marks: [
      { track_id: '112', position_sec: 61.5, note: 'there', created_at: 9 }, { track_id: '112', position_sec: 300.0004, created_at: 9 },
      { track_id: '110', position_sec: 1, created_at: 9 },
    ],
    set_aside: [
      { kind: 'track', key: '101', added_at: 1 }, { kind: 'track', key: '110', added_at: 1 },
      { kind: 'list', key: '2', added_at: 1 }, { kind: 'list', key: '7', added_at: 1 }, { kind: 'artist', key: 'tarkan', added_at: 1 },
    ],
    discover_exclusions: [
      { id: 'r1', song_key: 'a|b', title: 'B', artist: 'A', reason: 'blocked', until_at: null, created_at: 1 },
      { id: 'r2', song_key: 'c|d', title: 'D', artist: 'C', reason: 'later', until_at: 500 },
      { id: 'r3', song_key: 'e|f', title: 'F', artist: 'E', reason: 'later', until_at: 100 },
    ],
    a_table_from_the_future: [{ anything: true }],
  },
};
// What is here already, in the desktop's ids.
const HERE = {
  format: 1,
  tables: {
    plays: [play('desktop:1', 1000, 'intro'), play('desktop:3', 500, 'Şımarık'), play('desktop:1', 1000, 'Intro ')],
    skips: [{ track_id: 'desktop:4', title: 'Blue', artist: null, started_at: 2700, seconds_played: 3, duration_sec: 181 }],
    track_metadata: [{ track_id: 'desktop:1', status: 'manual', title: 'Mine', fetched_at: 1 }, { track_id: 'desktop:2', status: 'matched', fetched_at: 9 }],
    track_tags: [{ track_id: 'desktop:1', tag: 'live', position: 0, source: 'manual' }, { track_id: 'desktop:1', tag: 'indie', position: 1, source: 'manual' }],
    track_lyrics: [{ track_id: 'desktop:2', plain: 'mine', fetched_at: 1, source: 'lookup' }],
    lyric_translations: [{ track_id: 'desktop:1', target: 'en', source: 'tr', lines: '["old"]', translated_at: 9 }],
    playlists: [
      { id: 1, name: 'Favoriler', kind: 'favorites', created_at: 1, updated_at: 100 },
      { id: 3, name: 'road', created_at: 1, updated_at: 20, pinned_at: null },
      { id: 4, name: 'loud', kind: 'smart', rules: '{"here":1}', created_at: 1, updated_at: 1 },
      { id: 8, name: 'Rock', created_at: 1, updated_at: 1 },
      { id: 9, name: 'MIX', created_at: 1, updated_at: 1, cover_uri: 'https://example.test/mine.jpg' },
    ],
    playlist_tracks: [{ playlist_id: 1, track_id: 'desktop:3', position: 0, added_at: 1 }, { playlist_id: 3, track_id: 'desktop:2', position: 5, added_at: 1 }],
    podcasts: [{ feed_url: 'https://feed', title: 'A show', subscribed_at: 1, keep: 5 }],
    tape_marks: [{ track_id: 'desktop:8', position_sec: 61.5, note: 'mine', created_at: 1 }],
    set_aside: [{ kind: 'list', key: '3', added_at: 4 }],
    discover_exclusions: [
      { id: 'r2', song_key: 'c|d', title: 'D', artist: 'C', reason: 'later', until_at: null },
      { id: 'r3', song_key: 'e|f', title: 'F', artist: 'E', reason: 'later', until_at: 300 },
    ],
  },
};
const DESKTOP_HOME = 'file:///home/someone/.local/share/jukebox/album-artwork/';
const read = parseBackup(JSON.stringify(DOCUMENT));
const matched = matchTracks(read.tracks, LIBRARY);
const remapped = remapTables(read.tables, matched, read.tracks, DESKTOP_HOME);
const HASHED = ['', 'a', '𝄞', 'şarkı', 'x.mp3\u0000x\u0000somebody\u00002\u00000', 'İz ﬁne'];
write('backup.json', {
  document: DOCUMENT,
  here: HERE,
  library: LIBRARY,
  home: DESKTOP_HOME,
  hashes: HASHED.map((text) => [text, hash(text)]),
  tracks: read.tracks,
  settings: read.settings,
  matched: Object.fromEntries([...matched].sort(([a], [b]) => (a < b ? -1 : 1))),
  summary: summarise(read.tables, matched),
  remapped: remapped.tables,
  dropped: remapped.dropped,
  merged: mergeTables(parseBackup(JSON.stringify(HERE)).tables, remapped.tables),
  tapes: read.tapes,
  tapePlaces: remapPlaces(read.tapes.places, matched),
}, 'data');

// Taking a backup out (gather and exportBackup in src/lib/backup/index.ts), run as it is: the
// phone's database made by its own migrate() in Node's SQLite and filled with made-up rows under
// the desktop's ids, its library and its player answering with made-up settings, for the
// desktop's export to be held to (src/backup/export.rs); and the backup so made read, matched
// and re-addressed by the phone's own import against a made-up phone library, which is what the
// phone does with a backup the desktop wrote. Nothing in it is anybody's history.
{
  const { registerHooks: hooks } = await import('node:module');
  // What index.ts asks of the phone, answered from here; only for index.ts, so that nothing
  // imported later is given these.
  const STUBS = {
    'package.json': "export const version = '9.9.9';",
    'modules/jukebox-audio': 'export default globalThis.__backupAudio;',
    'db/index.ts': 'export const db = () => globalThis.__backupDb; export const forgetSettings = () => {};',
    'media/library.ts': 'export const scanEverything = async () => globalThis.__backupLibrary;',
    'tapes/settings.ts':
      'export const smartRewind = () => globalThis.__backupTapes.smartRewind;' +
      'export const tapeFlag = (name) => globalThis.__backupTapes.flags[name];' +
      'export const setSmartRewind = () => {}; export const setTapeFlag = () => {};',
  };
  hooks({
    resolve(specifier, context, next) {
      if (context.parentURL?.endsWith('/src/lib/backup/index.ts')) {
        const stub = Object.entries(STUBS).find(([end]) => specifier.endsWith(end));
        if (stub) return { url: `data:text/javascript,${encodeURIComponent(stub[1])}`, shortCircuit: true };
      }
      return next(specifier, context);
    },
  });

  const DESKTOP_ART = 'file:///home/someone/.local/share/jukebox/album-artwork/';
  // The library here, as the desktop reads it (library::Track): a song deleted since (desktop:7,
  // desktop:8), one only set aside (desktop:9), one only a list's cover (desktop:4) and a tape
  // with only a place (desktop:6) are left out of it, to be described as the phone describes them.
  const HERE_LIBRARY = [
    song('desktop:1', 'a.mp3', 'Music/Jukebox/Kid A/', 'Airbag', 'Radiohead', 284),
    song('desktop:2', 'b.flac', 'Music/Jukebox/', 'Şımarık', 'Tarkan', 240),
    song('desktop:3', 'Part 1.mp3', 'Music/Jukebox/Tapes/Book/', 'Part One', 'Reader', 3600),
    song('desktop:4', 'untagged.mp3', 'Music/Jukebox/', 'untagged', null, 100),
    song('desktop:5', 'unheard.mp3', 'Music/Jukebox/', 'Unheard', 'Nobody', 90),
  ];
  const heard = (track_id, started_at, title, artist, filename, extra = {}) =>
    ({ track_id, title, artist, filename, started_at, seconds_played: 120, completed: 1, source: null, ...extra });
  const TABLES_HERE = {
    discover_exclusions: [{ id: 'r1', song_key: 'a|b', title: 'B', artist: 'A', reason: 'blocked', until_at: null, created_at: 1 }],
    plays: [
      heard('desktop:1', 1000, 'Airbag', 'Radiohead', 'a.mp3'),
      heard('desktop:7', 1500, 'Gone (old name)', 'X', 'gone.mp3'),
      heard('desktop:1', 2000, 'Airbag', 'Radiohead', 'a.mp3'),
      heard('desktop:7', 2500, 'Gone', 'Nobody', 'gone.mp3'),
      heard('absent:0badf00d', 3000, 'Elsewhere', null, null),
      heard('desktop:2', 3500, 'Şımarık', 'Tarkan', 'b.flac', { seconds_played: 12.5, completed: 0, source: 'lastfm' }),
    ],
    skips: [
      { track_id: 'desktop:7', title: 'Gone', artist: 'Nobody', started_at: 2600, seconds_played: 4.5, duration_sec: 201.5 },
      { track_id: 'desktop:8', title: 'Skipped once', artist: null, started_at: 2700, seconds_played: 3, duration_sec: 0 },
      { track_id: 'desktop:1', title: 'Airbag', artist: 'Radiohead', started_at: 2800, seconds_played: 3, duration_sec: 284 },
    ],
    track_metadata: [
      { track_id: 'desktop:1', status: 'matched', source: 'itunes', title: 'Airbag', artist: 'Radiohead', album: 'OK Computer', genre: 'Rock', year: 1997, artwork_url: `${DESKTOP_ART}airbag.jpg`, fetched_at: 5, track_number: 1, disc_number: 1, cover_searched_at: 6, album_artist: null, cover_removed_at: null, latin_title: null, latin_artist: null, native_title: null, native_artist: null },
      { track_id: 'desktop:2', status: 'manual', source: null, title: null, artist: null, album: null, genre: null, year: null, artwork_url: 'https://example.test/c.jpg', fetched_at: 9, track_number: null, disc_number: null, cover_searched_at: null, album_artist: null, cover_removed_at: null, latin_title: 'Simarik', latin_artist: null, native_title: null, native_artist: null },
      { track_id: 'desktop:7', status: 'not_found', source: null, title: null, artist: null, album: null, genre: null, year: null, artwork_url: null, fetched_at: 3, track_number: null, disc_number: null, cover_searched_at: null, album_artist: null, cover_removed_at: null, latin_title: null, latin_artist: null, native_title: null, native_artist: null },
    ],
    track_tags: [
      { track_id: 'desktop:1', tag: 'rock', position: 0, source: 'manual' },
      { track_id: 'desktop:2', tag: 'pop', position: 0, source: 'lookup' },
    ],
    track_lyrics: [{ track_id: 'desktop:2', plain: 'la la', synced: null, fetched_at: 7, unreachable_at: null, source: 'lrclib', offset_ms: -250 }],
    lyric_translations: [{ track_id: 'desktop:2', target: 'en', source: 'tr', lines: '["x"]', translated_at: 8 }],
    playlists: [
      { id: 1, name: 'Favorites', created_at: 1, updated_at: 50, cover_track_id: null, cover_uri: null, tag: null, kind: 'favorites', rules: null, used_at: null, pinned_at: null, origin: null, position: null },
      { id: 2, name: 'Road', created_at: 1, updated_at: 10, cover_track_id: 'desktop:4', cover_uri: `${DESKTOP_ART}road.jpg`, tag: null, kind: null, rules: null, used_at: 70, pinned_at: 5, origin: 'import', position: 2 },
      { id: 3, name: 'Loud', created_at: 1, updated_at: 1, cover_track_id: null, cover_uri: null, tag: null, kind: 'smart', rules: '{"v":1}', used_at: null, pinned_at: null, origin: null, position: null },
    ],
    playlist_tracks: [
      { playlist_id: 1, track_id: 'desktop:1', position: 0, added_at: 5 },
      { playlist_id: 2, track_id: 'desktop:2', position: 0, added_at: 5 },
      { playlist_id: 2, track_id: 'desktop:7', position: 1, added_at: 6 },
    ],
    podcasts: [{ feed_url: 'https://feed', title: 'A show', author: null, image: null, summary: null, subscribed_at: 1, checked_at: 4, auto_download: 1, keep: 5, fetch_next: 0, next_count: 3, folder: null }],
    tape_marks: [{ track_id: 'desktop:3', position_sec: 61.5, note: 'here', created_at: 9 }],
    set_aside: [{ kind: 'list', key: '2', added_at: 4 }, { kind: 'track', key: 'desktop:9', added_at: 4 }],
  };
  const SETTINGS_HERE = {
    'player:repeat': 'all', 'ui:theme': 'sundown', 'library:root': 'Music', 'lyrics:folders': '["/x"]',
    'listenbrainz:token': 'not-a-real-one', 'backup:folder': 'x', 'youtube:playlist-imports:v1': '[]',
  };
  // The player's answers, as its getters give them.
  const SOUND_HERE = {
    effects: { preampDb: -1.5, width: 1.5, balance: 0.25, swap: true, crossfeed: 0.5, rotate: 0, rotateSeconds: 12, voice: 'robot', voiceMix: 0.75, reverb: 0.25 },
    transitions: {
      enabled: true, autoMs: 6000, manualMs: 500, pauseMs: 300, seekMs: 200, skipSameAlbum: true, equalPower: false,
      maxAutoMs: 8000, maxManualMs: 2000, maxPauseMs: 2000, maxSeekMs: 1000, defaults: { autoMs: 2500, manualMs: 0 },
    },
    loudness: { enabled: true },
    equalizer: {
      attached: true, enabled: true, bass: 300, virtualizer: 0, loudness: 0, bassSupported: true, virtualizerSupported: true, maxLoudnessMb: 1000,
      parametric: {
        bands: [{ type: 'peak', frequencyHz: 160, gainDb: -4, q: 1 }, { type: 'highShelf', frequencyHz: 8000, gainDb: 3.5, q: 0.7 }],
        preampDb: null,
        presets: [{ name: 'Mine', preampDb: -2, bands: [{ type: 'lowShelf', frequencyHz: 100, gainDb: 2, q: 0.7 }] }],
        notice: null,
      },
    },
  };
  const TAPES_HERE = {
    places: {
      'desktop:3': { positionSec: 600.5, durationSec: 3600, at: 1_760_000_000_500, finished: false },
      'desktop:6': { positionSec: 30, durationSec: 120, at: 70, finished: true },
    },
    smartRewind: false,
    flags: { skipSilence: true, voiceClarity: false, skipSponsors: true },
  };
  // Midday in Greenwich: the same day in the file's name in nearly every zone.
  const EXPORTED_AT = Date.UTC(2026, 11, 5, 12, 0);

  const phoneDb = new DatabaseSync(':memory:');
  migrate({ execSync: (sql) => phoneDb.exec(sql), getFirstSync: (sql) => phoneDb.prepare(sql).get() ?? null });
  for (const [name, rows] of Object.entries(TABLES_HERE)) {
    for (const row of rows) {
      const columns = Object.keys(row);
      phoneDb.prepare(`INSERT INTO ${name} (${columns.join(', ')}) VALUES (${columns.map(() => '?').join(', ')})`).run(...Object.values(row));
    }
  }
  for (const [key, value] of Object.entries(SETTINGS_HERE)) phoneDb.prepare('INSERT INTO settings (key, value) VALUES (?, ?)').run(key, value);

  let saved = null;
  globalThis.__backupDb = { getAllSync: (sql, params) => phoneDb.prepare(sql).all(...params) };
  globalThis.__backupLibrary = HERE_LIBRARY;
  globalThis.__backupTapes = TAPES_HERE;
  globalThis.__backupAudio = {
    getAudioEffectsAsync: async () => SOUND_HERE.effects,
    getTransitionsAsync: async () => ({ ...SOUND_HERE.transitions }),
    getLoudnessAsync: async () => SOUND_HERE.loudness,
    getEqualizerAsync: async () => SOUND_HERE.equalizer,
    getTapePlacesAsync: async () => TAPES_HERE.places,
    exportBackupAsync: async (name, document, pictures) => {
      saved = { name, document: JSON.parse(document), pictures };
      return true;
    },
  };
  const { exportBackup } = await import(`${backupLib}/index.ts`);
  const clock = Date.now;
  Date.now = () => EXPORTED_AT;
  await exportBackup();
  Date.now = clock;

  // The phone that reads it: the same files under its own numbers, and the song deleted on the
  // desktop still on it.
  const PHONE_LIBRARY = [
    song('501', 'a.mp3', 'Music/Jukebox/Kid A/', 'Airbag', 'Radiohead', 284.4),
    song('502', 'b.flac', 'Music/Jukebox/', 'Şımarık', 'Tarkan', 241),
    song('503', 'Part 1.mp3', 'Music/Jukebox/Tapes/Book/', 'Part One', 'Reader', 3600),
    song('504', 'untagged.mp3', 'Music/Jukebox/', 'untagged', null, 100),
    song('507', 'gone.mp3', 'Music/Jukebox/', 'Gone', 'Nobody', 201),
  ];
  const there = parseBackup(JSON.stringify(saved.document));
  const thereMatched = matchTracks(there.tracks, PHONE_LIBRARY);
  const thereRemapped = remapTables(there.tables, thereMatched, there.tracks, PHONE_HOME);
  write('backup-export.json', {
    library: HERE_LIBRARY,
    tables: TABLES_HERE,
    settings: SETTINGS_HERE,
    sound: SOUND_HERE,
    tapes: TAPES_HERE,
    exportedAt: EXPORTED_AT,
    name: saved.name,
    document: saved.document,
    pictures: saved.pictures,
    phone: {
      library: PHONE_LIBRARY,
      home: PHONE_HOME,
      matched: Object.fromEntries([...thereMatched].sort(([a], [b]) => (a < b ? -1 : 1))),
      remapped: thereRemapped.tables,
      dropped: thereRemapped.dropped,
      tapePlaces: remapPlaces(there.tapes.places, thereMatched),
    },
  }, 'data');
}

// The library's views (src/lib/media/albums.ts, artists.ts, folders.ts, search.ts, the tapes'
// groups.ts and order.ts, and the credits they read, metadata/credit.ts): a library made to try
// them, grouped and ordered by the phone, for the desktop's tests to hold its own to (albums.rs,
// artists.rs, folders.rs, tapes.rs, credit.rs). The tracks as the desktop reads them; of what the
// phone's lookups add, a few discs and years (DISCS_AND_YEARS: a record's songs ordered by disc,
// its year its first song's that has one), no tags.
const { splitCredit, guestsNamedIn } = await import(`${android}/src/lib/metadata/credit.ts`);
const { albumsOf } = await import(`${android}/src/lib/media/albums.ts`);
const { sortAlbums } = await import(`${android}/src/lib/media/sort.ts`);
const { foldersOf, sortFolders } = await import(`${android}/src/lib/media/folders.ts`);
const { searchNamed } = await import(`${android}/src/lib/media/search.ts`);
const { tapeGroupsOf } = await import(`${android}/src/lib/tapes/groups.ts`);
const { inSeriesOrder, partsOf } = await import(`${android}/src/lib/tapes/order.ts`);
const { isTapeFolder } = await import(`${android}/src/lib/tapes/rule.ts`);
// artists.ts names the heading of the songs naming nobody in the app's words, from the string
// tables, which do not load here: that one word given as the desktop says it.
const { registerHooks } = await import('node:module');
registerHooks({
  resolve(specifier, context, next) {
    return specifier.endsWith('i18n/languages.ts')
      ? { url: 'data:text/javascript,export const strings = () => ({ common: { unknownArtist: "Unknown artist" } });', shortCircuit: true }
      : next(specifier, context);
  },
});
const { artistsOf, sortArtists } = await import(`${android}/src/lib/media/artists.ts`);

const ROOT = 'Music/Jukebox';
// [title, artist, album, album artist, track number, folder under the root, file name, added]
const SONGS = [
  ['Bohemian Rhapsody', 'Queen', 'Greatest Hits', 'Queen', 1, 'Queen', '01 Bohemian.mp3', 50],
  ['Another One Bites the Dust', 'Queen', 'Greatest Hits', 'Queen', 2, 'Queen', '02 Another.mp3', 51],
  ['Dancing Queen', 'ABBA', 'Greatest Hits', 'ABBA', 1, 'ABBA', 'Dancing.mp3', 10],
  ['Waterloo', 'ABBA', 'Greatest Hits', null, null, 'ABBA', 'Waterloo.mp3', 11],
  ['Fix You', 'Coldplay', 'Ghost Stories', null, 3, 'Coldplay', 'b.mp3', 20],
  ['Magic', 'Coldplay', 'ghost stories ', null, 1, 'Coldplay', 'a.mp3', 21],
  ['Ink', 'Coldplay', 'Ghost Stories', null, null, 'Coldplay', 'z.mp3', 22],
  ['Midnight City', 'M83', 'Now 2012', 'Various Artists', 4, 'Now', 'm83.mp3', 30],
  ['Somebody That I Used to Know', 'Gotye feat. Kimbra', 'Now 2012', 'Various Artists', 2, 'Now', 'gotye.mp3', 31],
  ['Pumped Up Kicks', 'Foster the People', 'Now 2012', null, 9, 'Now', 'foster.mp3', 32],
  ['One', 'Ayla', 'Kuşlar', 'Ayla', 1, 'Kuslar', '1.mp3', 40],
  ['Two', 'Barış', 'Kuşlar', 'Barış', 2, 'Kuslar', '2.mp3', 41],
  ['Three', 'Cem', 'Kuşlar', 'Cem', 3, 'Kuslar', '3.mp3', 42],
  ['Love The Way You Lie ft. Rihanna - Live', 'Eminem', 'Recovery', 'Eminem', 15, 'Eminem', 'love.mp3', 60],
  ['Not Afraid', 'Eminem', 'Recovery', 'Eminem', 4, 'Eminem', 'afraid.mp3', 61],
  ['Monster', 'Eminem, Rihanna', 'The Marshall Mathers LP2', null, 12, 'Eminem', 'monster.mp3', 62],
  ['September', 'Earth, Wind & Fire', 'The Best of', 'Earth, Wind & Fire', 1, 'EWF', 'sept.mp3', 70],
  ['Thunderstruck', 'AC/DC', 'The Razors Edge', 'AC/DC', 1, 'Rock', 'thunder.mp3', 80],
  ['Back in Black (Live)', 'AC/DC', null, null, null, 'Rock/Live', 'back.mp3', 81],
  ['November Rain', 'Guns N\' Roses', null, null, null, 'Rock Ballads', 'nov.mp3', 82],
  ['Dog Days Are Over', 'Florence & the Machine', 'Lungs', null, 1, 'Florence', 'dog.mp3', 90],
  ['Pigstep', 'Lena Raine & Minecraft', 'Nether Update', null, null, 'Minecraft', 'pig.mp3', 91],
  ['Halo (feat. Dido)', 'Logan Mader/Jamie Christopherson', null, null, null, '', 'halo.mp3', 92],
  ['Untitled', null, null, null, null, '', 'untitled.mp3', 0],
  ['Şımarık', 'Tarkan', 'Ölürüm Sana', 'Tarkan', 3, 'Şarkılar', 'simarik.mp3', 93],
  ['Kuzu Kuzu', 'TARKAN', 'Karma', null, 1, 'Şarkılar', 'kuzu.mp3', 94],
  ['Mustafa', 'Simon & Garfunkel', null, null, null, 'Şarkılar', 'mustafa.mp3', 95],
  ['Intro', 'Sun Tzu', 'The Art of War', 'Sun Tzu', 1, 'Tapes/The Art of War', '01 - Intro.mp3', 100],
  ['Laying Plans', 'Sun Tzu', 'The Art of War', 'Sun Tzu', 2, 'Tapes/The Art of War', '02 - Laying Plans.mp3', 101],
  ['Terrain', 'Sun Tzu', 'The Art of War', 'Sun Tzu', 10, 'Tapes/The Art of War', '10 - Terrain.mp3', 102],
  ['Video Two', 'Channel', null, null, null, 'Tapes/Channel', '2024-05-02 Video Two.mp3', 110],
  ['Video One', 'Channel', null, null, null, 'Tapes/Channel', '2024-05-01 Video One.mp3', 111],
  ['Bir Tat Bir Doku 3 C', 'Cem Yılmaz - Topic', null, null, null, 'Tapes', 'Bir Tat.m4a', 120],
  ['Lone Chapter', 'Someone', null, null, null, 'Tapes/Lone', 'lone.mp3', 121],
  // A followed show's episodes, in the folder named after it, and one more in a show's folder not followed.
  ['Second Talk', 'Hosts', 'Talk Show', null, null, 'Tapes/Talk Show', '2024-02-01 Second Talk.mp3', 130],
  ['First Talk', 'Hosts', 'Talk Show', null, null, 'Tapes/Talk Show', '2024-01-01 First Talk.mp3', 131],
  ['Third Talk', 'Hosts', 'Talk Show', null, null, 'Tapes/Talk Show', '2024-03-01 Third Talk.mp3', 132],
];
// [disc, year] by a song's place in SONGS: Queen's second song on the first disc and the first on
// the second, Coldplay's year on its second song only, a year on a song with no record.
const DISCS_AND_YEARS = { 0: [2, 1981], 1: [1, 1980], 4: [null, 2014], 6: [null, 2015], 17: [1, 1990], 22: [null, 2001] };
const library = SONGS.map(([title, artist, album, albumArtist, trackNumber, under, filename, added], at) => ({
  id: `s${at}`,
  title,
  artist,
  album,
  albumArtist,
  trackNumber,
  discNumber: DISCS_AND_YEARS[at]?.[0] ?? null,
  year: DISCS_AND_YEARS[at]?.[1] ?? null,
  genre: null,
  tags: [],
  folder: `${ROOT}/${under ? `${under}/` : ''}`,
  filename,
  addedAt: added ? 1_000_000 + added : null,
  durationSec: 60 + at,
}));
const tapes = library.filter((track) => isTapeFolder(track.folder, ROOT));
const music = library.filter((track) => !isTapeFolder(track.folder, ROOT));
const namesOn = (listen) => [...splitCredit(listen.artist), ...guestsNamedIn(listen.title)];
const ids = (tracks) => tracks.map((track) => track.id);
const albums = albumsOf(music);
const artists = artistsOf(music, namesOn);
const folders = foldersOf(music, ROOT);
const plays = new Map(music.map((track, at) => [track.id, (at * 7) % 5]));
const CREDIT_LINES = [
  'Eminem feat. Rihanna', 'Eminem, Rihanna', 'Earth, Wind & Fire', 'Tyler, The Creator', 'AC/DC',
  'Logan Mader/Jamie Christopherson', 'Lena Raine & Minecraft', 'Florence & the Machine', 'Bob Marley and The Wailers',
  'Taku Iwasaki, LotusJuice, Taku Iwasaki', 'Skrillex x Diplo', 'Armin vs. Tiësto', 'A (feat. B)', '[ft. Dido] Someone',
  'Kanye West; Jay-Z / Frank Ocean', 'Simon & Garfunkel', '  ', 'Daft Punk ft. Pharrell Williams & Nile Rodgers',
];
const TITLES = [
  'Love The Way You Lie ft. Rihanna - Live', 'Halo (feat. Dido)', 'Stan [ft. Dido]', 'Song (with Halsey)',
  'Get Lucky feat. Pharrell Williams (Radio Edit)', 'Plain', 'Lose Yourself Ft. Eminem & Rihanna', 'X featuring Y, Z',
];
const SERIES = ['10 - Ten.mp3', '2 - Two.mp3', '01 - One.mp3', 'Part 9', 'part 10', 'Part 1', 'Élan', 'elan', 'Zeta', 'alpha', '2024-05-01 A', '2024-04-30 B'];
write('library.json', {
  root: ROOT,
  tracks: library.map(({ id, title, artist, album, albumArtist, trackNumber, discNumber, year, folder, filename, addedAt, durationSec }) => ({
    id, title, artist, album, albumArtist, trackNumber, discNumber, year, folder, filename, addedAt, durationSec,
  })),
  credits: CREDIT_LINES.map((credit) => [credit, splitCredit(credit)]),
  guests: TITLES.map((title) => [title, guestsNamedIn(title)]),
  albums: albums.map((album) => ({
    key: album.key, name: album.name, artist: album.artist, albumArtist: album.albumArtist,
    compilation: album.compilation, year: album.year, tracks: ids(album.tracks),
  })),
  albumsByName: sortAlbums(albums, 'name', new Map()).map((album) => album.key),
  albumsByAdded: sortAlbums(albums, 'added', new Map()).map((album) => album.key),
  artists: artists.map((artist) => ({
    key: artist.key, name: artist.name, tracks: ids(artist.tracks),
    albums: artist.albums.map((album) => ({ key: album.key, tracks: ids(album.tracks) })),
  })),
  plays: [...plays],
  artistsByTracks: sortArtists(artists, 'tracks', plays).map((artist) => artist.key),
  artistsByPlayed: sortArtists(artists, 'played', plays).map((artist) => artist.key),
  artistsByAdded: sortArtists(artists, 'added', plays).map((artist) => artist.key),
  folders: folders.map((folder) => ({ key: folder.key, path: folder.path, name: folder.name, tracks: ids(folder.tracks) })),
  foldersByTracks: sortFolders(folders, 'tracks').map((folder) => folder.key),
  foldersByAdded: sortFolders(folders, 'added').map((folder) => folder.key),
  foldersFound: ['rock/live', 'sarki', 'jukebox', 'zzz'].map((query) => [
    query, searchNamed(folders, query, (folder) => folder.path || folder.name).map((folder) => folder.key),
  ]),
  tapeGroups: tapeGroupsOf(tapes, () => null).map((group) => ({
    kind: group.kind, name: group.name, by: group.by, parts: ids(group.parts), folder: group.folder,
  })),
  tapeParts: tapes.map((tape) => {
    const { tracks, index } = partsOf(tape, tapes);
    return [tape.id, ids(tracks), index];
  }),
  series: inSeriesOrder(SERIES.map((filename) => ({ filename }))).map((tape) => tape.filename),
}, 'data');

// The wall of covers (src/lib/ui/wall.ts): every level's measure for a few widths and sizes of
// type, with a screen reader and without, which cover a point across a row is on, and the rows
// of a wall with headings and without, for the desktop's wall.rs.
{
  const { wallMeasure, wallRows, wallCellAt } = await import(`${android}/src/lib/ui/wall.ts`);
  // The levels are in a component's file, which does not load here: read from its text, and an
  // export that cannot find them stops rather than writing nothing.
  const said = readFileSync(`${android}/src/components/looks/shared.tsx`, 'utf8').match(/export const WALL_COLUMNS = (\[[^\]]*\])/);
  if (!said) throw new Error('WALL_COLUMNS not found in components/looks/shared.tsx');
  const WALL_COLUMNS = JSON.parse(said[1]);
  const measures = [];
  for (const columns of [3, 5, 8, 13, 21]) {
    for (const width of [0, 412, 1170, 1920]) {
      for (const [fontScale, detailed, reader] of [[1, true, false], [1.3, false, false], [2.4, true, true]]) {
        const measure = wallMeasure(columns, width, fontScale, detailed, reader);
        const cells = [-5, 0, 12, 13, 40, 130, 600, 1100, 1900, 5000].map((x) => [x, wallCellAt(measure, x)]);
        measures.push({ ask: { columns, width, fontScale, detailed, reader }, measure, cells });
      }
    }
  }
  const ITEMS = ['apple', 'avocado', 'banana', 'blueberry', 'cherry', 'date', 'damson', 'dragonfruit', 'elder', 'fig', 'grape'];
  const rows = [];
  for (const columns of [1, 3, 5, 21]) {
    for (const sectioned of [false, true]) {
      const out = wallRows(ITEMS, columns, sectioned ? (item) => item[0] : undefined, (item, at) => `${item}@${at}`);
      rows.push({ items: ITEMS, columns, sectioned, out });
    }
  }
  // The headings the songs stand under on their wall by name (fastLabels.ts' letterLabel).
  const { letterLabel } = await import(`${android}/src/lib/ui/fastLabels.ts`);
  const NAMES = ['Apple', 'avocado', 'İstanbul', 'ılık', 'Isparta', 'çiçek', 'Écho', 'Ölüm', 'ß', 'ñu', '1979', '(Live)', '"Quoted"', '', '  space',
    'Ωmega', '東京', 'Ğ', 'ü', 'Zebra', 'øre', 'Ångström'];
  const labels = NAMES.map((name) => [name, letterLabel(name)]);
  write('wall.json', { columns: WALL_COLUMNS, measures, rows, labels }, 'data');
}

// The rack of sleeves (components/CoverFlow.tsx), for the desktop's src/flow: its tables and
// constants, where each card stands for where it is from the rack and how fast the rack goes, a
// sleeve's size for its room, and how a finger drags it, lets it go and glides it to rest. The
// component reaches React Native and Reanimated and cannot be imported here: its constants, its
// functions and the bodies of its pan and glide are lifted out of the source as written (and
// stop this where they are not found), and run against stand-ins for Reanimated's values that
// write down what they are handed.
{
  const source = readFileSync(`${android}/src/components/CoverFlow.tsx`, 'utf8');
  const take = (pattern, name) => {
    const found = source.match(pattern)?.[0];
    if (!found) throw new Error(`${name} not found in components/CoverFlow.tsx`);
    return found;
  };
  // A constant to the semicolon that ends it, past any inside the brackets it opens.
  const constant = (name) => {
    const start = take(new RegExp(`^const ${name} =`, 'm'), name);
    const from = source.indexOf(start);
    let depth = 0;
    for (let at = from; at < source.length; at += 1) {
      const ch = source[at];
      if ('([{'.includes(ch)) depth += 1;
      else if (')]}'.includes(ch)) depth -= 1;
      else if (ch === ';' && depth === 0) return source.slice(from, at + 1);
    }
    throw new Error(`${name} has no end in components/CoverFlow.tsx`);
  };
  const named = (name) => take(new RegExp(`^function ${name}\\([\\s\\S]*?^\\}$`, 'm'), name);
  const NAMES = ['NEIGHBOURS', 'FAR_NEIGHBOURS', 'FAR_MOST', 'FAR_WIDE', 'AHEAD', 'SHARP', 'SPREAD', 'LEAVING', 'SCALE', 'ANGLE',
    'TURN_SOFT', 'TURN_POINTS', 'FAN_AT', 'LEAN_AT', 'FAN', 'LEAN', 'STEPS', 'SHRINK', 'FADE_AT', 'FADE', 'RAIL_STEP', 'GLIDE_LONGEST',
    'BACK_FROM', 'BACK_MS', 'GLIDE_LEAST', 'GLIDE_PER_POINT', 'SLOWING', 'PAST_END', 'STILL_SPEED', 'THROW_REACH', 'RECEDED',
    'RECEDE_SPEED', 'PERSPECTIVE', 'captionHeight', 'CAPTION_LIFT', 'EDGE', 'SQUARE_ENOUGH', 'FITS_TO', 'HALF_SPAN', 'MIRROR', 'MIRROR_FROM'];
  const code = [named('turnOf'), named('spreadAt'), ...NAMES.map(constant)].join('\n');
  const flow = new Function(`${stripTypeScriptTypes(code)}\nreturn { ${NAMES.join(', ')}, turnOf };`)();
  // Reanimated's interpolate with its ends clamped, which the placed style reads through.
  const interpolate = (x, at, to) => {
    if (x <= at[0]) return to[0];
    if (x >= at[at.length - 1]) return to[to.length - 1];
    let step = 1;
    while (at[step] < x) step += 1;
    return to[step - 1] + ((to[step] - to[step - 1]) * (x - at[step - 1])) / (at[step] - at[step - 1]);
  };
  const Extrapolation = { CLAMP: 'clamp' };
  // A card's placed style, its worklet lifted whole; handed where the rack is and how fast it goes.
  const placedBody = take(/^ {2}const placed = useAnimatedStyle\(\(\) => \{[\s\S]*?^ {2}\}\);$/m, 'placed')
    .replace(/^ {2}const placed = useAnimatedStyle\(/, '').replace(/\);$/, '');
  const placedOf = new Function('flow', 'interpolate', 'Extrapolation', 'index', 'position', 'lift', 'size',
    `const { RECEDED, FADE_AT, FADE, PERSPECTIVE, FAN_AT, FAN, LEAN_AT, LEAN, STEPS, SHRINK } = flow; return (${stripTypeScriptTypes(placedBody)})();`);
  const stances = [];
  for (const away of [-19, -18, -17.5, -9, -3.3, -1, -0.8, -0.5, -0.3, -0.1, 0, 0.05, 0.25, 0.4, 0.75, 1, 1.6, 2, 5.25, 17, 18.2, 30]) {
    for (const lift of [0, 0.5, 1]) {
      const style = placedOf(flow, interpolate, Extrapolation, 10 + away, { value: 10 }, { value: lift }, 1);
      const [, { translateX }, { rotateY }, { scale }] = style.transform;
      stances.push({ away, lift, across: translateX, turn: parseFloat(rotateY), scale, opacity: style.opacity });
    }
  }
  // A sleeve's size for its room, as the component works it out from its own box.
  const cardBody = take(/^ {2}const along = [\s\S]*?^ {2}const card =[\s\S]*?;$/m, 'card');
  const cardOf = new Function('flow', 'width', 'height', 'PixelRatio',
    `const { EDGE, HALF_SPAN, MIRROR } = flow; ${stripTypeScriptTypes(cardBody)} return card;`);
  const cards = [];
  for (const [width, height] of [[0, 0], [700, 300], [780, 320], [1600, 700], [1600, 1400], [2400, 600]]) {
    for (const ratio of [1, 1.25, 2.8125]) cards.push({ width, height, ratio, card: cardOf(flow, width, height, { get: () => ratio }) });
  }
  // The pan: its update and its end, lifted, with the rack's values standing in.
  const handler = (name) => take(new RegExp(`^ {4}\\.${name}\\(\\(event\\) => \\{[\\s\\S]*?^ {4}\\}\\)`, 'm'), name)
    .replace(new RegExp(`^ {4}\\.${name}\\(`), '').replace(/\)$/, '');
  const value = (now) => ({ value: now, get: () => now, set: (next) => { now = next; } });
  const onUpdate = new Function('flow', 'grabbed', 'position', 'lift', 'span', 'last',
    `const { PAST_END, RECEDE_SPEED } = flow; return ${stripTypeScriptTypes(handler('onUpdate'))};`);
  const drags = [];
  for (const [grabbed, records, last, speed] of [[3, 1.5, 10, 0], [3, 4.5, 10, 900], [0.5, 2, 10, -4000], [8, -5, 10, 12000], [0, 0.2, 0, 3000]]) {
    const position = value(0);
    const lift = value(0);
    onUpdate(flow, value(grabbed), position, lift, () => 100, last)({ translationX: records * 100, velocityX: speed });
    drags.push({ grabbed, records, last, speed, at: position.get(), lift: lift.get() });
  }
  const onEnd = new Function('flow', 'position', 'span', 'last', 'runOnJS', 'glide', 'setLanding',
    `const { STILL_SPEED, THROW_REACH, SQUARE_ENOUGH } = flow; return ${stripTypeScriptTypes(handler('onEnd'))};`);
  const throws = [];
  for (const [here, velocity, span, last] of [[3.2, 0, 180, 20], [3.6, 0.1, 180, 20], [3.2, 0.5, 180, 20], [3.2, -0.5, 180, 20], [3.95, 4, 180, 20],
    [5, -6, 60, 20], [19.7, 3, 180, 20], [0.4, -3, 180, 20], [2, 0.15, 180, 2], [7.02, 0.2, 100, 30], [6.995, -0.2, 100, 30]]) {
    let target = null;
    onEnd(flow, value(here), () => span, last, () => () => undefined, (resting) => { target = resting; })({ velocityX: -velocity * 1000 });
    throws.push({ here, velocity, span, last, target });
  }
  // The glide, lifted whole: what it hands withTiming is written down and its easing read along.
  const glideBody = take(/^ {2}const glide = \(target: number, speed: number\) => \{[\s\S]*?^ {2}\};$/m, 'glide')
    .replace(/^ {2}const glide = /, '').replace(/;$/, '');
  const Easing = { quad: (x) => x * x, out: (f) => (x) => 1 - f(1 - x) };
  const glides = [];
  for (const [from, target, speed, span] of [[3, 3, 0, 180], [3, 3.0005, 0.1, 180], [3, 4, 0, 180], [3, 9, 0, 180], [3, 40, 0, 180], [3, 4, 0.01, 180],
    [3, 4, 0.005, 180], [3.4, 7, 0.02, 180], [2.6, 12, 0.05, 160], [5, 1, -0.03, 180], [5, 1, 0.03, 180], [0, 30, 0.2, 40], [4.2, 5, 0.0007, 180]]) {
    const handed = {};
    const position = { get: () => from, set: (to) => { handed.position = to; } };
    const lift = { get: () => 1, set: (to) => { handed.lift = to; } };
    const withTiming = (to, options) => ({ to, ...options });
    const run = new Function('flow', 'position', 'lift', 'span', 'withTiming', 'Easing', 'ReduceMotion', 'runOnJS', 'settled', 'MEASURE', 'reportFlick',
      `const { SLOWING, GLIDE_LONGEST, GLIDE_LEAST, GLIDE_PER_POINT } = flow; return ${stripTypeScriptTypes(glideBody)};`)(
      flow, position, lift, () => span, withTiming, Easing, { Never: 'never' }, () => () => undefined, () => undefined, false, () => undefined);
    run(target, speed);
    const timed = typeof handed.position === 'object' ? handed.position : null;
    const points = [0, 0.1, 0.25, 0.5, 0.75, 0.9, 1];
    glides.push({
      from, target, speed, span,
      glide: timed
        ? {
            duration: timed.duration,
            curve: points.map((x) => [x, timed.easing(x)]),
            lift: points.map((x) => [x, 1 - handed.lift.easing(x)]),
          }
        : { there: true },
    });
  }
  // The rack's order by colour (lib/media/colourOrder.ts): each colour's place, and a run of
  // covers put in order, some with none.
  const { colourRank, byColour } = await import(`${android}/src/lib/media/colourOrder.ts`);
  const HEXES = ['#C81828', '#ff0000', '#ff3355', '#f0a020', '#e8e030', '#22aa44', '#2266dd', '#8833cc', '#ee55aa', '#000000', '#0a0a0a',
    '#ffffff', '#f8f8f8', '#808080', '#7a8088', '#a0522d', '#123', 'nonsense', '', '#FFEE00', '336699'];
  const given = ['#2266dd', null, '#C81828', '#ffffff', '#ee55aa', '#22aa44', 'x', '#000000', '#ff3355', '#f0a020', null, '#7a8088'];
  const colours = {
    ranks: HEXES.map((hex) => [hex, colourRank(hex)]),
    given,
    ordered: byColour(given.map((_, at) => at), (at) => given[at]),
  };
  const constants = Object.fromEntries(NAMES.filter((name) => typeof flow[name] === 'number').map((name) => [name, flow[name]]));
  write('flow.json', {
    constants,
    tables: { FAN_AT: flow.FAN_AT, FAN: flow.FAN, LEAN_AT: flow.LEAN_AT, LEAN: flow.LEAN, STEPS: flow.STEPS, SHRINK: flow.SHRINK, FADE_AT: flow.FADE_AT, FADE: flow.FADE },
    HALF_SPAN: flow.HALF_SPAN,
    captions: [0.8, 1, 1.3, 1.5, 2, 3].map((scale) => [scale, flow.captionHeight(scale)]),
    stances,
    cards,
    drags,
    throws,
    glides,
    colours,
  }, 'data');
}

// The Folders view's tree (lib/media/folderTree.ts, components/library/FolderTree.tsx):
// the tree of a made-up library and its lines with some folders laid open, for the desktop's
// port (src/folder_tree.rs) to be held to. The library has its own files at the top, a folder of
// nothing but folders, the same folder spelt twice, a folder deep down with nothing between, one
// outside the library folder and the tapes left out; the tree of the Library views' library
// above too, as the Library tab makes it (no folder left out: the tapes are not among its
// songs). FolderTree.tsx's search, its every-folder-open, its covers on a row and its reading of
// the folders kept open reach React and cannot be imported here: they are lifted out of the
// source as written, their types stripped, and stop this where they are not found.
{
  const { folderTree, treeLines } = await import(`${android}/src/lib/media/folderTree.ts`);
  const treeSource = readFileSync(`${android}/src/components/library/FolderTree.tsx`, 'utf8');
  const liftTree = (pattern, name) => {
    const found = treeSource.match(pattern)?.[0];
    if (!found) throw new Error(`${name} is not in FolderTree.tsx`);
    return stripTypeScriptTypes(found);
  };
  const coversShown = Number(treeSource.match(/^const COVERS_SHOWN = (\d+);$/m)?.[1]);
  if (!coversShown) throw new Error('COVERS_SHOWN is not in FolderTree.tsx');
  const everyKey = new Function(`return ${liftTree(/^function everyKey\([\s\S]*?^}$/m, 'everyKey')}`)();
  const coversOf = new Function('COVERS_SHOWN', `return ${liftTree(/^function coversOf\([\s\S]*?^}$/m, 'coversOf')}`)(coversShown);
  const readOpen = (kept) =>
    new Function('readSetting', 'SETTINGS', `return ${liftTree(/^function readOpen\([\s\S]*?^}$/m, 'readOpen')}`)(() => kept, { libraryFolderOpen: 'open' })();
  // The search: the useMemo's body, a function of what was asked and the folders.
  const shownBody = treeSource.match(/const shown = useMemo\(\(\) => \{([\s\S]*?)\n {2}\}, \[asked, folders\]\);/)?.[1];
  if (!shownBody) throw new Error('the search is not in FolderTree.tsx');
  const searched = new Function('foldForMatch', `return ${stripTypeScriptTypes(`(asked, folders) => {${shownBody}\n}`)}`)(foldForMatch);
  // The settings' names, read from where they are written: the database's module needs the
  // phone's SQLite, which does not load here this early.
  const dbSource = readFileSync(`${android}/src/lib/db/index.ts`, 'utf8');
  const setting = (name) => {
    const found = dbSource.match(new RegExp(`^ +${name}: '([^']+)',$`, 'm'))?.[1];
    if (!found) throw new Error(`${name} is not in db/index.ts`);
    return found;
  };
  const SETTINGS = { libraryFolderOpen: setting('libraryFolderOpen'), libraryFolderLook: setting('libraryFolderLook') };

  const song = (id, folder, durationSec, album = null, title = id, artist = null) => ({
    id, title, artist, album, albumArtist: null, trackNumber: null, discNumber: null, year: null, genre: null, tags: [],
    folder, filename: `${id}.mp3`, addedAt: null, durationSec,
  });
  const made = [
    song('a', 'Music/Jukebox/', 100),
    song('b', 'Music/Jukebox/', 100.5),
    song('q1', 'Music/Jukebox/Queen/A Night at the Opera/', 100, 'Opera', 'Bohemian Rhapsody', 'Queen'),
    song('q2', 'Music/Jukebox/Queen/A Night at the Opera/', 100, 'Opera', 'Love of My Life', 'Queen'),
    song('q3', 'Music/Jukebox/queen/Jazz/', 100, 'Jazz', 'Mustapha', 'Queen'),
    song('q4', 'Music/Jukebox/Queen/', 120, 'Single'),
    song('x', 'Music/Jukebox/x d/', 50),
    song('d', 'Music/Jukebox/deep/er/still/', 70, null, 'Şarkı', 'Ayla'),
    song('o1', 'Music/Jukebox/Ölü/', 30, 'A'),
    song('o2', 'Music/Jukebox/Ölü/', 30, 'A'),
    song('o3', 'Music/Jukebox/Ölü/', 30, 'B'),
    song('o4', 'Music/Jukebox/Ölü/', 30, null),
    song('o5', 'Music/Jukebox/Ölü/', 30, 'C'),
    song('o6', 'Music/Jukebox/Ölü/', 30, 'D'),
    song('z', 'Music/Jukebox/Zebra/', 10),
    song('e', 'Download/Elsewhere/', 40),
    song('t', 'Music/Jukebox/Tapes/Dune/', 1000),
  ];
  const nodeOut = (node) => ({
    key: node.key, path: node.path, name: node.name, tracks: ids(node.tracks), total: node.total, seconds: node.seconds,
    children: node.children.map(nodeOut),
  });
  const lineOut = (line) =>
    line.kind === 'folder'
      ? `${line.depth}:folder:${line.node.key}:${line.open ? 'open' : 'shut'}`
      : `${line.depth}:track:${line.track.id}:${line.folder.key}:${line.index}`;
  const leaveOutTapes = (name) => name.toLowerCase() === 'tapes';
  const madeFolders = foldersOf(made, ROOT);
  const madeTree = folderTree(madeFolders, 'Jukebox', leaveOutTapes);
  const libraryTree = folderTree(folders, 'Jukebox');
  const nodesOf = (nodes) => nodes.flatMap((node) => [node, ...nodesOf(node.children)]);
  const OPEN = [
    [],
    ['Music/Jukebox/Queen'],
    ['Music/Jukebox/Queen', 'Music/Jukebox/queen/Jazz', 'Music/Jukebox', 'Music/Jukebox/deep'],
    // Open under a shut folder: not seen until that is opened too.
    ['Music/Jukebox/deep/er', 'Music/Jukebox/deep/er/still'],
    ['Music/Jukebox/deep', 'Music/Jukebox/deep/er', 'Music/Jukebox/deep/er/still', 'Download', 'Download/Elsewhere', 'nowhere'],
  ];
  const QUERIES = ['', 'queen', 'jazz', 'sarki', 'ayla', 'el', 'zzz', 'jukebox', ' Opera '];
  write('folder-tree.json', {
    root: ROOT,
    rootName: 'Jukebox',
    openKey: SETTINGS.libraryFolderOpen,
    lookKey: SETTINGS.libraryFolderLook,
    tracks: made.map(({ id, title, artist, album, folder, filename, durationSec }) => ({ id, title, artist, album, folder, filename, durationSec })),
    tree: madeTree.map(nodeOut),
    lines: OPEN.map((open) => [open, treeLines(madeTree, new Set(open)).map(lineOut)]),
    libraryTree: libraryTree.map(nodeOut),
    libraryLines: treeLines(libraryTree, new Set(['Music/Jukebox', 'Music/Jukebox/Rock'])).map(lineOut),
    everyKey: [...everyKey(madeTree)],
    covers: nodesOf(madeTree).map((node) => [node.key, node.name, ids(coversOf(node))]),
    searched: QUERIES.map((query) => {
      const asked = foldForMatch(query.trim());
      const shown = asked ? searched(asked, madeFolders) : madeFolders;
      const tree = folderTree(shown, 'Jukebox', leaveOutTapes);
      return [query, treeLines(tree, asked ? everyKey(tree) : new Set()).map(lineOut)];
    }),
    readOpen: ['["Music/Jukebox/Queen","Music/Jukebox"]', '[1,"a",null]', '{"a":1}', 'not json', null].map((kept) => [kept, [...readOpen(kept)]]),
  }, 'data');
}

// The tapes as the library shows them once there are places and shows (src/lib/tapes): where
// each was left, made up in the seconds the app reads them in; the followed shows, of which one
// has its episodes here; the folders their episodes go in (tapes/folders.ts), the tapes put in
// order (orderTapes) and grouped with the show (tapeGroupsOf), and what each group carries on
// with (nextToPlay); and the words their rows say, in each language, counted where the phone
// puts numbers.
{
  const { orderTapes, nextToPlay } = await import(`${android}/src/lib/tapes/order.ts`);
  const { tapeFolderOf } = await import(`${android}/src/lib/tapes/folders.ts`);
  const { folderKey } = await import(`${android}/src/lib/media/folders.ts`);
  const place = (positionSec, durationSec, at, finished = false) => ({ positionSec, durationSec, at, finished });
  const PLACES = {
    s27: place(61, 61, 100, true),
    s28: place(30, 62, 300),
    s30: place(5, 64, 400),
    s32: place(66, 66, 200, true),
    s33: place(12.5, 67, 250),
    s35: place(40, 69, 500),
    s36: place(70, 70, 50, true),
  };
  const places = new Map(Object.entries(PLACES));
  const SHOWS = [
    { feedUrl: 'https://talk.example/feed', title: 'Talk Show', author: 'Hosts', image: null, folder: 'Talk Show', subscribedAt: 5 },
    { feedUrl: 'https://quiet.example/feed', title: 'Quiet: A Show?', author: null, image: null, folder: 'Quiet: A Show?', subscribedAt: 7 },
  ];
  const byFolder = new Map(SHOWS.map((show) => [folderKey(tapeFolderOf(ROOT, show.folder)).toLowerCase(), show]));
  const ordered = orderTapes(tapes, places);
  const groups = tapeGroupsOf(ordered, (track) => {
    const show = byFolder.get(folderKey(track.folder ?? '').toLowerCase());
    return show ? { feedUrl: show.feedUrl, title: show.title, author: show.author, image: show.image } : null;
  });
  const NAMES = [
    [ROOT, 'Quiet: A Show?'], [ROOT, '  ..Dots.. '], [ROOT, ''], ['', 'a/b\\c|d'], ['/Music/Jukebox/', 'x'.repeat(90)],
    [ROOT, 'Çok   uzun\tbir ad'], [ROOT, '...'], [ROOT, '🎙️ Pod'],
  ];
  WORDS_OF.tapes = (t) => {
    const tapesSaid = t.library.tapes;
    const counted = countedIn(t);
    return {
      following: tapesSaid.seriesHeading,
      books: tapesSaid.booksHeading,
      tapes: tapesSaid.singlesHeading,
      played: tapesSaid.played,
      left: counted(tapesSaid.left),
      heard: counted(tapesSaid.heard, OTHERS),
      // How many parts and how many not begun; a show's episodes and how many are new.
      bookLine: counted(tapesSaid.bookLine, OTHERS),
      seriesLine: counted(tapesSaid.seriesLine, OTHERS),
      seriesNone: tapesSaid.seriesNone,
      continue: t.search.tapes.podcasts.continue,
      start: t.search.tapes.podcasts.start,
      speed: t.player.tape.speed('{speed}'),
      show: tapesSaid.details.show,
      book: tapesSaid.details.book,
      // The tray over the view: all of it, or one of its parts.
      filter: tapesSaid.filter,
      // The tapes' settings, the page and the button on the view that opens it
      // (TapeSettings.tsx), the rows the desktop has.
      settingsButton: tapesSaid.settings,
      page: (({ tapes, sections }) => ({
        smartRewind: tapes.smartRewind,
        voiceClarity: tapes.voiceClarity,
        skipSponsors: tapes.skipSponsors,
        back: tapes.back,
        forward: tapes.forward,
        jumpNote: tapes.jumpNote,
        experimental: sections.experimental,
      }))(t.settings),
      // Shows followed (PodcastsPane.tsx, the podcast's page, TapeSettings' heard episodes):
      // what the desktop does of them; the Wi-Fi switch, channels and OPML are not the
      // desktop's. Where a word says "phone", the desktop's own (desktop.json) stands for it.
      podcasts: (({ podcasts }, { tapes }, library) => ({
        add: library.add,
        searchFailed: podcasts.searchFailed,
        feedFailed: podcasts.feedFailed,
        podcastsHeading: podcasts.podcastsHeading,
        nothingFound: podcasts.nothingFound,
        yours: podcasts.yours,
        noneYet: podcasts.noneYet,
        withoutFollowing: podcasts.withoutFollowing,
        showTitle: podcasts.showTitle,
        follow: podcasts.follow,
        unfollow: podcasts.unfollow,
        autoDownload: podcasts.autoDownload,
        autoDownloadNote: counted(podcasts.autoDownloadNote),
        fetchNext: podcasts.fetchNext,
        fetchNextNote: counted(podcasts.fetchNextNote),
        episodes: counted(podcasts.episodes),
        noEpisodes: podcasts.noEpisodes,
        download: podcasts.download,
        downloadNamed: podcasts.downloadNamed('{title}'),
        when: podcasts.when,
        newest: podcasts.newest,
        oldest: podcasts.oldest,
        noneThen: podcasts.noneThen,
        line: podcasts.line('{date}', '{length}'),
        shelfFresh: counted(library.shelfFresh),
        deletePlayed: { title: tapes.deletePlayed.title, after: counted(tapes.deletePlayed.after) },
        section: tapes.podcasts,
      }))(t.search.tapes, t.settings, tapesSaid),
      // Places marked in tapes (MarksPage.tsx, MarksSheet.tsx and the player's buttons).
      marks: (({ marks }) => ({
        screen: marks.screen,
        heading: marks.heading,
        add: marks.add,
        list: counted(marks.list),
        noteAt: marks.noteAt('{time}'),
        noteHint: marks.noteHint,
        notePlaceholder: marks.notePlaceholder,
        save: marks.save,
        none: marks.none,
        noneAnywhere: marks.noneAnywhere,
        noNote: marks.noNote,
        remove: marks.remove('{time}'),
        editNote: marks.editNote,
        howTo: marks.howTo,
        all: marks.all,
        count: counted(marks.count),
      }))(t.player),
    };
  };
  write('tapes.json', {
    folders: NAMES.map(([root, name]) => [root, name, tapeFolderOf(root, name)]),
    shows: SHOWS,
    places: PLACES,
    ordered: ids(ordered),
    groups: groups.map((group) => ({
      kind: group.kind, name: group.name, by: group.by, parts: ids(group.parts), feed: group.feed, folder: group.folder,
      next: nextToPlay(group.parts, places, 'newest')?.id ?? null,
      first: nextToPlay(group.parts, places, 'first')?.id ?? null,
    })),
  }, 'data');
}

// A podcast's episodes as the phone names, orders and fetches them (src/lib/podcasts/episodes.ts):
// the queue's names for them (episodeId, FNV-1a by UTF-16 units) over feeds, channels and guids
// in other alphabets; an episode as a download (episodeVideo), its day in Istanbul's time, which
// the desktop's test reads them in; newest first, the next ones after one heard, the new ones.
// For src/podcasts/episodes.rs. The feeds themselves are read by the phone's Kotlin, not here:
// scripts/podcasts/outputs.sh.
{
  const zone = process.env.TZ;
  process.env.TZ = 'Europe/Istanbul';
  const { episodeId, episodeVideo, newestFirst, episodesAfter, newEpisodes } = await import(`${android}/src/lib/podcasts/episodes.ts`);
  const FEEDS = ['https://feeds.example.com/talk', 'http://example.org/rss?x=1', 'https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv'];
  const GUIDS = ['a', 'talk-3', 'AAAAAAAAAAA', 'https://cdn.example.com/talk/1.mp3', 'çay ve söz', 'Ğ İ ı Ş', '🎙️ pod', '日本語のエピソード', '', 'x'.repeat(300)];
  const ids = FEEDS.flatMap((feed) => GUIDS.map((guid) => [feed, guid, episodeId(feed, guid)]));
  const episode = (guid, publishedAt, extra = {}) => ({
    guid, title: `Episode ${guid}`, url: `https://cdn.example.com/${guid}.mp3`, publishedAt, durationSec: 1800, image: null, summary: null, ...extra,
  });
  const SHOWS = [
    { title: 'Talk & Tea', author: 'Ada', image: 'https://talk.example.com/cover.jpg', summary: null },
    { title: 'Quiet: A Show?', author: null, image: null, summary: null },
    { title: 'Kanal', author: '', image: null, summary: null },
  ];
  const EPISODES = [
    episode('late-night', Date.UTC(2024, 11, 3, 22, 30)),
    episode('early', Date.UTC(2024, 11, 3, 0, 30), { image: 'https://talk.example.com/e.jpg' }),
    episode('undated', null, { durationSec: null }),
    episode('with-extras', Date.UTC(2025, 0, 1, 12), { chaptersUrl: 'https://talk.example.com/c.json', transcriptUrl: 'https://talk.example.com/t.srt', transcriptType: 'application/x-subrip' }),
    episode('AAAAAAAAAAA', Date.UTC(2024, 5, 1), { url: 'https://www.youtube.com/watch?v=AAAAAAAAAAA' }),
  ];
  const videos = FEEDS.flatMap((feed, f) => EPISODES.map((one) => ({ feed, show: SHOWS[f], episode: one, video: episodeVideo(feed, SHOWS[f], one) })));
  const all = [
    episode('a', 1000), episode('b', 3000), episode('c', 2000), episode('d', null), episode('e', 3000), episode('f', 5000), episode('g', 4000), episode('h', null),
  ];
  const AFTER = [['a', 2], ['a', 10], ['c', 1], ['b', 3], ['f', 3], ['d', 3], ['zz', 3], ['g', 0]];
  write('episodes.json', {
    ids,
    videos,
    episodes: all,
    newestFirst: newestFirst(all).map((one) => one.guid),
    after: AFTER.map(([guid, count]) => [guid, count, episodesAfter(all, guid, count).map((one) => one.guid)]),
    newAfterA: newEpisodes(all, new Set(['a'])).map((one) => one.guid),
  }, 'data/podcasts');
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
}

// The one kind of menu and the cards that ask (MenuSheet.tsx, TrackMenu.tsx, ConfirmSheet.tsx):
// what each of a song's entries says, across the top and in the list, and the words the cards
// answer with, in each language; and what the
// phone's queue makes of an insertion or a removal (player/queue.ts), worked out by its own code
// over a grid of queues, for src/queue.rs to be held to.
const queue = await import(`${android}/src/lib/player/queue.ts`);
const QUEUE_LENGTHS = [0, 1, 2, 5];
const QUEUE_PLACES = [-1, 0, 1, 2, 4, 5, 7];
WORDS_OF.menus = (t) => {
  const said = sayIn(t);
  const menuSaid = (action) => ({ label: said(`library.menu.${action}.label`), hint: said(`library.menu.${action}.hint`) });
  return {
    entries: Object.fromEntries(
      ['playNext', 'addToQueue', 'addToPlaylist', 'share', 'keepListened', 'playSimilar', 'playOnly', 'album', 'details', 'tapeFolder', 'trim', 'takeOutQueue', 'takeOutList', 'setAside', 'bringBack', 'asideWith', 'delete'].map((action) => [action, menuSaid(action)]),
    ),
    quick: { playNext: said('library.menu.quickNext'), addToQueue: said('library.menu.quickQueue'), addToPlaylist: said('library.menu.quickList') },
    // The heart beside a song's name, as it is filled and as it is emptied.
    heart: { add: menuSaid('favoriteAdd'), remove: menuSaid('favoriteRemove') },
    rowMenu: said('library.trackMenu'),
    close: said('common.close'),
    cancel: said('common.cancel'),
    unknownArtist: said('common.unknownArtist'),
    // A question as one of the phone's asks it, for a picture of the card that asks (JUKEBOX_ASK).
    sample: { title: t.lists.list.deleteQuestion('Road trip'), body: said('lists.list.deleteHint'), yes: said('common.delete') },
  };
};
// The card that trims a song (TrimCard.tsx), `{length}` where how long it plays for goes.
WORDS_OF.trim = (t) => ({ ...t.trim, plays: t.trim.plays('{length}') });
write('menus.json', {
  queue: {
    afterInsert: QUEUE_PLACES.flatMap((current) => QUEUE_PLACES.map((at) => [current, at, queue.indexAfterInsert(current, at)])),
    afterRemove: QUEUE_PLACES.flatMap((current) => QUEUE_PLACES.map((at) => [current, at, queue.indexAfterRemove(current, at)])),
    playNext: QUEUE_PLACES.map((current) => [current, queue.playNextPosition(current)]),
    // A row dragged from one place to another: how far each other row slides, and where the one playing goes.
    rowShift: QUEUE_PLACES.flatMap((index) => QUEUE_PLACES.flatMap((from) => QUEUE_PLACES.map((to) => [index, from, to, queue.rowShift(index, from, to)]))),
    afterMove: QUEUE_PLACES.flatMap((current) => QUEUE_PLACES.flatMap((from) => QUEUE_PLACES.map((to) => [current, from, to, queue.indexAfterMove(current, from, to)]))),
    plan: QUEUE_LENGTHS.flatMap((length) => QUEUE_PLACES.map((at) => [length, at, queue.insertPlan(length, at)])),
  },
}, 'data');

// Settings › Listening as far as the desktop's player goes (src/sound.rs): the words of the
// Sound page, of the Crossfade page (TransitionsPage.tsx) and of the Player page's jump, and the
// phone's own answers for how a length is snapped and written beside its slider
// (roundTransition, transitionSeconds in useTransitions.ts) and for the jump a stored setting
// means (stepFrom in jump.ts), for the desktop's tests to hold its own to. useTransitions.ts
// reaches the player's native module and cannot be imported here: its two functions are lifted
// out of the source as written, their types stripped, and stop this where they are not found.
const transitionsSource = readFileSync(`${android}/src/lib/player/useTransitions.ts`, 'utf8');
const lifted = (name) => {
  const found = transitionsSource.match(new RegExp(`^export function ${name}\\([\\s\\S]*?^}$`, 'm'))?.[0];
  if (!found) throw new Error(`${name} is not in useTransitions.ts`);
  return new Function(`return ${stripTypeScriptTypes(found.replace(/^export /, ''))}`)();
};
const roundTransition = lifted('roundTransition');
const transitionSeconds = lifted('transitionSeconds');
const { stepFrom } = await import(`${android}/src/lib/player/jump.ts`);
const SOUND_WORDS = {
  crossfade: 'nav.crossfade',
  crossfadeNote: 'settings.crossfade.note',
  title: 'sound.transitions.title',
  about: 'sound.transitions.about',
  betweenTracks: 'sound.transitions.betweenTracks',
  overlap: 'sound.transitions.overlap',
  overlapNote: 'sound.transitions.overlapNote',
  albums: 'sound.transitions.albums.title',
  albumsNote: 'sound.transitions.albums.note',
  skipping: 'sound.transitions.others.manualMs.label',
  skippingNote: 'sound.transitions.others.manualMs.hint',
  pausing: 'sound.transitions.others.pauseMs.label',
  pausingNote: 'sound.transitions.others.pauseMs.hint',
  seeking: 'sound.transitions.others.seekMs.label',
  seekingNote: 'sound.transitions.others.seekMs.hint',
  equalPower: 'sound.transitions.equalPower.title',
  equalPowerNote: 'sound.transitions.equalPower.note',
  more: 'sound.transitions.more',
  fewer: 'sound.transitions.fewer',
  reset: 'sound.transitions.reset',
  off: 'common.off',
  jump: 'settings.jump.title',
  jumpNote: 'settings.jump.note',
};
// Lengths as a slider sweeps them (whole, fractions, halves, below nothing), against each
// ceiling the page has and one just past where the step changes.
const swept = [-150, -50, -25, 0, 1, 24, 25, 26, 49.999, 50, 74.9, 75, 99, 100, 149, 150, 1234.5, 2450, 2475.3, 2499.999, 7949, 7950, 7999, 8000];
for (let k = 0; k <= 337; k++) swept.push((8000 * k) / 337);
const shownAt = [-100, 49, 49.99, 50.0001, 1005, 1234, 7.5];
for (let ms = 0; ms <= 8000; ms += 25) shownAt.push(ms);
const STORED = [null, '', '   ', '10', ' 15 ', '0', '1', '60', '61', '1.5', '10.0', '1e1', '0x10', '0b11', '0o7', '+5', '-5', 'abc', '5s', 'Infinity', 'NaN', '30', '7.', '.5e1', '1_0'];
WORDS_OF.sound = (t) => ({
  ...Object.fromEntries(Object.entries(SOUND_WORDS).map(([name, place]) => [name, sayIn(t)(place)])),
  // How a length is written, with `{written}` where the figure goes.
  seconds: t.sound.transitions.seconds('{written}'),
});
write('sound.json', {
  round: [1000, 2000, 2001, 8000].flatMap((ceiling) => swept.map((ms) => [ms, ceiling, roundTransition(ms, ceiling)])),
  // In each language, as each writes a figure.
  seconds: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, shownAt.map((ms) => [ms, transitionSeconds(ms, strings)])])),
  jump: STORED.map((saved) => [saved, stepFrom(saved)]),
}, 'data', true);

// How far the jump buttons go (src/jumps.rs): the music's range and default (jump.ts), a tape's
// range and its two defaults, back and on (tapes/settings.ts), and what a book's or a show's own
// jumps come to (ownJumps.ts), worked out by the phone's own code for src/jumps.rs to be held
// to. tapes/settings.ts reaches the player's native module and cannot be imported here: its
// constants are lifted out of the source as written, and stop this where they are not found.
{
  const music = await import(`${android}/src/lib/player/jump.ts`);
  const { wholeIn } = await import(`${android}/src/lib/ui/range.ts`);
  const { ownJumpsFrom, jumpsFor } = await import(`${android}/src/lib/tapes/ownJumps.ts`);
  const tapeSource = readFileSync(`${android}/src/lib/tapes/settings.ts`, 'utf8');
  const constant = (name) => {
    const found = tapeSource.match(new RegExp(`^export const ${name}(?::[^=]*)? = (.*);$`, 'm'))?.[1];
    if (!found) throw new Error(`${name} is not in tapes/settings.ts`);
    return new Function(`return ${found}`)();
  };
  const range = constant('TAPE_JUMP_RANGE');
  const general = { back: constant('DEFAULT_TAPE_BACK'), forward: constant('DEFAULT_TAPE_FORWARD') };
  // Stored maps a book or a show could be found under: its own of either or both, out of range,
  // as words, wrong in shape, and not a map at all.
  const OWN = [
    null, '', 'not json', '[]', '5', 'null', '{}',
    '{"Tapes/Book":{"back":20}}', '{"Tapes/Book":{"forward":45}}', '{"Tapes/Book":{"back":5,"forward":90}}',
    '{"Tapes/Book":{"back":0,"forward":121}}', '{"Tapes/Book":{"back":"25","forward":" 40 "}}',
    '{"Tapes/Book":{"back":7.5,"forward":1e1}}', '{"Tapes/Book":5}', '{"Tapes/Book":null}', '{"Other":{"back":3}}',
    '{"Tapes/Book":{"back":120,"forward":1}}', '{"Tapes/Book":{"back":"0x10","forward":""}}',
  ];
  write('jumps.json', {
    music: { least: music.JUMP_RANGE.min, most: music.JUMP_RANGE.max, default: music.DEFAULT_JUMP },
    tape: { least: range.min, most: range.max, back: general.back, forward: general.forward },
    // A tape's general jumps as stored, read as the phone reads them (tapeJumps).
    stored: [...STORED, '90', '120', '121'].map((saved) => [saved, wholeIn(saved, range)]),
    own: OWN.map((stored) => [stored, jumpsFor(ownJumpsFrom(stored), 'Tapes/Book', general, range)]),
  }, 'data');
}

// The music's shape (src/audio/equalizer.rs, effects.rs, src/sound/shaping.rs): the words of
// the Equalizer and Effects pages and of the Sound page's rows, and the phone's own answers
// from its pure code for the desktop's tests to hold its port to: the equalizer's bands held
// inside their limits, their filters, the curve drawn and its preamp, where a new band goes and
// how a frequency, a gain and a width are rounded and written (equalizer/bands.ts), the curves
// that come with the app and which a curve is (presets.ts), and the effects' presets and voices
// and which preset the stereo half is on (player/effects.ts). effects.ts reaches the player's
// native module and React and cannot be imported here: its constants and functions are lifted
// out of the source as written, their types stripped, and stop this where they are not found.
{
  const bands = await import(`${android}/src/lib/equalizer/bands.ts`);
  const presets = await import(`${android}/src/lib/equalizer/presets.ts`);
  const effectsSource = readFileSync(`${android}/src/lib/player/effects.ts`, 'utf8');
  const piece = (kind, name) => {
    const found = effectsSource.match(new RegExp(`^export ${kind} ${name}\\b[\\s\\S]*?^(}|\\]).*$`, 'm'))?.[0];
    if (!found) throw new Error(`${name} is not in effects.ts`);
    return stripTypeScriptTypes(found.replace(/^export /, ''));
  };
  const lifted = new Function(
    [piece('const', 'BLANK'), piece('const', 'VOICES'), piece('const', 'PRESETS'), piece('const', 'SHAPE_KEYS'),
      piece('function', 'shapeOf'), piece('function', 'shapePresetFor'), piece('function', 'matches'), piece('function', 'isBlank'),
      'return { BLANK, VOICES, PRESETS, SHAPE_KEYS, shapePresetFor, isBlank };'].join('\n'),
  )();
  // Nightcore and Slowed (PLAY_PRESETS, playPresetFor in effects.ts), with the pitch's arithmetic
  // from player/playback.ts they are made of.
  const playback = await import(`${android}/src/lib/player/playback.ts`);
  const played = new Function('semitonesOf',
    [piece('const', 'PLAY_PRESETS'), piece('function', 'playPresetFor'), 'return { PLAY_PRESETS, playPresetFor };'].join('\n'),
  )(playback.semitonesOf);
  const autoeq = await import(`${android}/src/lib/equalizer/autoeq.ts`);
  const AUTOEQ_FILE = [
    'Preamp: -6.2 dB',
    'Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70',
    'Filter 2: ON PK Fc 105 Hz Gain -3.4 dB Q 0.70',
    'Filter 3: ON PK Fc 190 Hz Gain -2.6 dB Q 0.52',
    'Filter 4: ON PK Fc 1447 Hz Gain 2.1 dB Q 1.83',
    'Filter 5: ON PK Fc 3312 Hz Gain -4.6 dB Q 3.12',
    'Filter 6: ON PK Fc 5820 Hz Gain 4.0 dB Q 4.55',
    'Filter 7: ON PK Fc 7523 Hz Gain -1.3 dB Q 5.20',
    'Filter 8: ON PK Fc 8870 Hz Gain 1.9 dB Q 2.98',
    'Filter 9: ON PK Fc 46 Hz Gain 0.6 dB Q 1.41',
    'Filter 10: ON HSC Fc 10000 Hz Gain -2.1 dB Q 0.70',
    '',
  ].join('\n');
  // The texts a correction may come in (autoeq.test.ts's, and more): what the phone reads in each
  // and what it says it did, in every language.
  const AUTOEQ_TEXTS = [
    AUTOEQ_FILE, AUTOEQ_FILE.replace(/\n/g, '\r\n'), AUTOEQ_FILE.replace(/\n/g, '\r'), '﻿' + AUTOEQ_FILE,
    AUTOEQ_FILE.replace(/\n/g, '\n\n   \n'), AUTOEQ_FILE.replace(/ /g, '   ').replace(/^/gm, '\t'), AUTOEQ_FILE.toLowerCase(),
    AUTOEQ_FILE.replace(/(\d)\.(\d)/g, '$1,$2'),
    ...['PK', 'PEQ', 'MODAL', 'LSC', 'LS', 'LSQ', 'HSC', 'HS', 'HSQ', 'lsc', 'Pk'].map((kind) => `Filter 1: ON ${kind} Fc 100 Hz Gain 3 dB Q 0.7`),
    'Filter 1: ON PK Fc 100 Hz Gain 3 dB Q 1\nFilter 2: OFF PK Fc 200 Hz Gain 9 dB Q 1\nFilter 3: ON PK Fc 300 Hz Gain -1 dB Q 1',
    'Filter 1: ON PK Fc 100 Hz Gain 3 dB Q 1',
    'Preamp: -4', 'Preamp:+1.5dB', 'preamp : −3,5 dB', 'Preamp: .5 dB', 'Preamp: x dB\nFilter 1: ON PK Fc 100 Hz Gain 3 dB Q 1',
    'Filter: ON PK Fc 1.2 kHz Gain +2.5 dB Q 1.41   # mine',
    'Filter 1: ON PK Fc 1000 Hz Gain 3 dB BW Oct 1', 'Filter 1: ON PK Fc 1000 Hz Gain 3 dB BW Oct 0.5',
    'Filter 1: ON PK Fc 1000 Hz Gain 3 dB BW Oct 0', 'Filter 1: ON LS Fc 100 Hz Gain 3 dB', 'Filter 1: ON PK Fc 100 Hz Gain 3 dB',
    'Filter 1: ON PK Fc 2 KHZ Gain -1 DB q 2', 'Filter 1: ON PK Fc 100 Hz Gain −2 dB Q ,7',
    ['Filter 1: ON HP Fc 30 Hz', 'Filter 2: ON LPQ Fc 18000 Hz Q 0.7', 'Filter 3: ON NO Fc 60 Hz', 'Filter 4: ON NONE',
      'Filter 5: ON PK Fc 100 Hz Gain 3 dB Q 1'].join('\n'),
    'Filter 1: ON PK Fc 100 Hz Q 1\nFilter 2: ON PK Gain 3 dB Q 1',
    Array.from({ length: 15 }, (_, index) => `Filter ${index + 1}: ON PK Fc ${100 * (index + 1)} Hz Gain 1 dB Q 1`).join('\n'),
    Array.from({ length: 13 }, (_, index) => `Filter ${index + 1}: ON PK Fc ${100 * (index + 1)} Hz Gain 1 dB Q 1`).join('\n')
      + '\nFilter 14: ON HP Fc 30 Hz\nFilter 15: ON PK Fc 5 Hz Gain 1 dB Q 1',
    'Filter 1: ON PK Fc 10 Hz Gain -30 dB Q 0.01\nFilter 2: ON PK Fc 100 Hz Gain 3 dB Q 1',
    'Filter 1: ON PK Fc 30000 Hz Gain 25 dB Q 12\nFilter 2: ON HP Fc 30 Hz\nFilter 3: ON HP Fc 40 Hz',
    '', '   \n\n', 'Sennheiser HD 650', '# Filter 1: ON PK Fc 100 Hz Gain 3 dB Q 1',
    'GraphicEQ: 20 -0.5; 21 -0.5; 22 -0.5; 23 -0.5', 'GraphicEQ: 20 -0.5\nFilter 1: ON PK Fc 100 Hz Gain 3 dB Q 1',
    'Filter 1: ON HP Fc 30 Hz',
  ];
  const FILE_NAMES = [null, '', 'Sennheiser HD 650 ParametricEQ.txt', 'Sennheiser_HD_650_ParametricEQ.txt', 'HD 600 - Parametric EQ.TXT',
    'my-headphones_parametric_eq', 'correction.txt', 'Moondrop Blessing 2 ParametricEQ', 'a.b.c.json', 'ParametricEQ.txt'];
  // The curves kept under names (presets.ts): saved, renamed and taken away, in English and in
  // Turkish, whose built-ins' names are taken too.
  const SHELF = { type: 'lowShelf', frequencyHz: 100, gainDb: 5, q: 0.7 };
  const ODD_BAND = { type: 'peak', frequencyHz: 5, gainDb: 30, q: 0.7 };
  const own = (name, bands = [SHELF], preampDb = null) => ({ name, preampDb, bands });
  const LONG = 'A name far too long to fit on a chip at all, really';
  const FORTY = Array.from({ length: 40 }, (_, at) => own(`Curve ${at + 1}`));
  const PRESET_CASES = [
    ['saved', [], 'Car', [SHELF], null], ['saved', [own('Car')], 'car', [ODD_BAND], -40], ['saved', [own('Car')], ' Car  ', [], 3],
    ['saved', [], 'Warm', [SHELF], null], ['saved', [], 'warm', [SHELF], null], ['saved', [own('Warm 2')], 'Warm', [SHELF], null],
    ['saved', [], '   ', [SHELF], null], ['saved', [own('My curve')], '', [SHELF], null], ['saved', [], LONG, [SHELF], -6.5],
    ['saved', [own(LONG.slice(0, 40))], LONG, [SHELF], null], ['saved', FORTY, 'One more', [SHELF], null],
    ['saved', FORTY, 'curve 7', [], null], ['saved', [], 'Sıcak', [SHELF], null], ['saved', [], 'İstanbul', [SHELF], 'x'],
    ['renamed', [own('Car'), own('Home')], 'Car', 'Warm'], ['renamed', [own('Car'), own('Home')], 'Car', 'home'],
    ['renamed', [own('Car'), own('Home')], 'Car', 'CAR'], ['renamed', [own('Car')], 'Bus', 'Train'], ['renamed', [own('Car')], 'Car', '  '],
    ['renamed', [own('Car')], 'Car', 'Sıcak'], ['renamed', [own('Car')], 'Car', LONG],
    ['removed', [own('Car'), own('Home')], 'Car'], ['removed', [own('Car')], 'car'],
    ['freeName', 'Car', ['car', 'Car 2']], ['freeName', '', []], ['freeName', LONG, [LONG.slice(0, 40)]], ['freeName', ' x ', ['X', 'x 2', 'X 3']],
  ];
  const presetCases = ['en', 'tr'].flatMap((id) => {
    const { strings: t } = LANGUAGES.find((language) => language.id === id);
    return PRESET_CASES.map(([op, ...args]) => {
      const answer = op === 'saved' ? presets.saved(...args, t) : op === 'renamed' ? presets.renamed(...args, t)
        : op === 'removed' ? { presets: presets.removed(...args) } : { name: presets.freeName(...args, t) };
      return { language: id, op, args, answer };
    });
  });
  const ODD = [
    null, {}, { type: 'lowShelf', frequencyHz: 5, gainDb: 30, q: 0.01 }, { type: 'odd', frequencyHz: 'x', gainDb: NaN, q: Infinity },
    { type: 'highShelf', frequencyHz: 25000, gainDb: -25, q: 12 }, { type: 'peak', frequencyHz: 432.1, gainDb: -3.25, q: 0.71 },
  ];
  const BANDS = [
    { type: 'peak', frequencyHz: 1000, gainDb: 6, q: 1.41 }, { type: 'lowShelf', frequencyHz: 105, gainDb: 5.5, q: 0.7 },
    { type: 'highShelf', frequencyHz: 9000, gainDb: -3, q: 0.7 }, { type: 'peak', frequencyHz: 20, gainDb: -12, q: 10 },
    { type: 'peak', frequencyHz: 21000, gainDb: 6, q: 1 }, { type: 'lowShelf', frequencyHz: 23000, gainDb: 3, q: 1 },
  ];
  const RATES = [22050, 44100, 48000, 96000];
  const curves = [...presets.BUILT_IN.map((p) => p.bands), BANDS, BANDS.slice(0, 2)];
  const EFFECT_CASES = [
    lifted.BLANK, { ...lifted.BLANK, width: 0 }, { ...lifted.BLANK, width: 1.5, voice: 'robot', voiceMix: 0.85 },
    { ...lifted.BLANK, crossfeed: 0.6 }, { ...lifted.BLANK, rotate: 0.9, rotateSeconds: 12, crossfeed: 0.4 },
    { ...lifted.BLANK, width: 2, preampDb: -3 }, { ...lifted.BLANK, width: 0.899999976 }, { ...lifted.BLANK, width: 1.2 },
  ];
  WORDS_OF.shaping = (t) => {
    const said = sayIn(t);
    const sayEq = t.sound.equalizer;
    const sayBand = t.sound.band;
    const sayFx = t.sound.effects;
    return {
      equalizer: said('nav.equalizer'),
      equalizerNote: said('settings.equalizer.note'),
      effects: said('nav.effects'),
      effectsNote: said('settings.effects.note'),
      loudness: said('settings.loudness.title'),
      loudnessNote: said('settings.loudness.note'),
      eqTitle: sayEq.title, attached: sayEq.attached, saved: sayEq.saved, presets: sayEq.presets,
      bands: sayEq.bands, noBands: sayEq.noBands, addBand: sayEq.addBand, full: sayEq.full(12),
      preamp: sayEq.preamp, automatic: sayEq.automatic, byHand: sayEq.byHand, nothingBoosted: sayEq.nothingBoosted,
      turnedDown: sayEq.turnedDown('{by}'), clipsAbove: sayEq.clipsAbove('{level}'), lowEnough: sayEq.lowEnough,
      resetAll: sayEq.resetAll, confirmDelete: sayEq.confirmDelete('{name}'), delete: said('common.delete'),
      builtIn: t.sound.presets.builtIn,
      types: sayBand.types, frequency: sayBand.frequency, gain: sayBand.gain, widthQ: sayBand.widthQ, cornerQ: sayBand.cornerQ,
      peakHint: sayBand.peakHint, shelfHint: sayBand.shelfHint, removeThis: sayBand.removeThis,
      bandSaid: sayBand.said(987654, '{type}', '{frequency}', '{gain}', '{q}').replace(t.format.number(987654), '{band}'),
      curveFlat: t.sound.curve.flat,
      fxTitle: sayFx.title, fxPresets: Object.fromEntries(Object.entries(sayFx.presets).map(([id, p]) => [id, p])),
      voices: sayFx.voices, ownSettings: sayFx.ownSettings, howMuch: sayFx.howMuch, voiceNote: sayFx.voiceNote,
      stereo: sayFx.stereo, width: sayFx.width, mono: sayFx.mono, asRecorded: sayFx.asRecorded, balance: sayFx.balance,
      centre: sayFx.centre, left: sayFx.left('{percent}'), right: sayFx.right('{percent}'), swap: sayFx.swap.title,
      swapNote: sayFx.swap.note, room: sayFx.room, reverb: sayFx.reverb, reverbNote: sayFx.reverbNote,
      headphones: sayFx.headphones, crossfeed: sayFx.crossfeed, crossfeedNote: sayFx.crossfeedNote,
      rotation: sayFx.rotation, depth: sayFx.depth, turnTakes: sayFx.turnTakes, seconds: sayFx.seconds('{count}'),
      rotationNote: sayFx.rotationNote, level: sayFx.level, fxPreamp: sayFx.preamp, levelNote: sayFx.levelNote,
      off: said('common.off'),
      // Curves kept under names, and a correction brought in from AutoEQ (EqualizerPage's actions
      // and prompts, ImportSheet).
      saveAs: sayEq.saveAs, renameAs: sayEq.rename, importAutoEq: sayEq.importAutoEq,
      keptAs: sayEq.keptAs('{name}'), renamedTo: sayEq.renamedTo('{name}'),
      keepCurveAs: sayEq.prompt.keepCurveAs, keepCorrectionAs: sayEq.prompt.keepCorrectionAs,
      namePlaceholder: sayEq.prompt.namePlaceholder, keep: sayEq.prompt.keep, aName: sayEq.prompt.aName,
      rename: said('common.rename'), save: said('common.save'), cancel: said('common.cancel'), import: said('common.import'),
      fileUnreadable: said('common.fileUnreadable'), myCurve: t.sound.presets.myCurve,
      autoEq: {
        title: t.sound.autoEq.title, about: t.sound.autoEq.about, textLabel: t.sound.autoEq.textLabel,
        chooseFile: t.sound.autoEq.chooseFile, graphic: t.sound.autoEq.graphic,
        noneSupported: t.sound.autoEq.noneSupported, noneFound: t.sound.autoEq.noneFound,
        imported: countedIn(t)(t.sound.autoEq.imported),
        // The room is always the twelve bands there are.
        leftOut: countedIn(t)(t.sound.autoEq.leftOut, [12]),
        unsupported: countedIn(t)(t.sound.autoEq.unsupported),
        adjusted: countedIn(t)(t.sound.autoEq.adjusted),
      },
    };
  };
  write('shaping.json', {
    equalizer: {
      builtIn: presets.BUILT_IN,
      held: ODD.map((band) => [band, bands.heldBand(band)]),
      preamps: [null, 'x', -40, -6.5, 20].map((p) => [p, bands.heldPreamp(p)]),
      sections: RATES.flatMap((rate) => BANDS.map((band) => [band, rate, bands.section(band, rate)])),
      curves: curves.map((list) => ({
        bands: list,
        response: bands.responseCurve(list, 81),
        span: bands.curveSpan(bands.responseCurve(list, 81)),
        peak: RATES.map((rate) => [rate, bands.peakDb(list, rate)]),
        preamp: bands.autoPreampDb(list),
        next: bands.nextBandHz(list),
        matching: presets.matching(list, null, presets.BUILT_IN),
      })),
      roundedHz: [-5, 19.4, 20.5, 99.4, 99.5, 102.5, 997.4, 1234, 9_975, 9_999, 10_049, 19_999, 25_000].map((hz) => [hz, bands.roundedHz(hz)]),
      roundedQ: [0.05, 0.704, 0.705, 0.995, 1.04, 1.05, 3.333, 9.96, 12].map((q) => [q, bands.roundedQ(q)]),
      // Each language's, as each writes a figure.
      formatHz: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, [20, 99.5, 105, 432, 999, 1000, 1450, 1455, 10000, 12345, 20000].map((hz) => [hz, bands.formatHz(hz, strings)])])),
      formatDb: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, [0, 0.04, -0.04, 5.5, -3.4, 12, -20, 1.25, -1.25].map((db) => [db, bands.formatDb(db, strings)])])),
      formatQ: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, [0.1, 0.7, 0.71, 1, 1.4, 4.25, 10].map((q) => [q, bands.formatQ(q, strings)])])),
    },
    effects: {
      blank: lifted.BLANK,
      voices: lifted.VOICES,
      presets: lifted.PRESETS,
      shapeOf: EFFECT_CASES.map((settings) => [settings, lifted.shapePresetFor(settings), lifted.isBlank(settings)]),
      // Nightcore and Slowed, which of them a speed and a pitch are (the pitch as the player
      // holds it, a 32-bit float, among them), and the pitch's semitones as a multiplier and back.
      play: played.PLAY_PRESETS,
      playFor: [[1, 1], [1.25, playback.multiplierOf(4)], [1.25, Math.fround(playback.multiplierOf(4))], [0.8, playback.multiplierOf(-4)],
        [0.8, Math.fround(playback.multiplierOf(-4))], [1.25, 1], [1, playback.multiplierOf(4)], [1.2505, playback.multiplierOf(4)],
        [1.2509, playback.multiplierOf(4)], [1.25, playback.multiplierOf(3)], [1.25, playback.multiplierOf(4.4)], [0.8, playback.multiplierOf(4)]]
        .map(([speed, pitch]) => [speed, pitch, played.playPresetFor(speed, pitch)]),
      multiplierOf: [-9, -7, -4, -3.4, -0.6, 0, 0.6, 0.71, 1, 4, 6.5, 7, 12, NaN].map((n) => [Number.isNaN(n) ? null : n, playback.multiplierOf(n)]),
      semitonesOf: [0.5, 0.66, 0.7937, 0.8, 0.95, 0.97, 1, 1.03, 1.0594630943592953, 1.2599210739135742, 1.26, 1.5, 2, 0, -1]
        .map((m) => [m, playback.semitonesOf(m)]),
    },
    // Bringing in a correction from AutoEQ's text (equalizer/autoeq.ts): what is read from each
    // text, what is said of it in each language, and the name offered from a file's.
    autoEq: {
      texts: AUTOEQ_TEXTS.map((text) => ({
        text,
        read: autoeq.parseAutoEq(text),
        said: Object.fromEntries(LANGUAGES.map(({ id, strings: t }) => [id, autoeq.describeImport(autoeq.parseAutoEq(text), t)])),
      })),
      names: FILE_NAMES.map((name) => [name, autoeq.nameFromFile(name)]),
    },
    // Curves kept under names (presets.ts saved, renamed, removed, freeName).
    presets: presetCases,
  }, 'data', true);
}

// The statistics (Stats): the phone's own periods and columns (src/lib/stats/period.ts), its
// splitting of credits into artists (metadata/credit.ts, stats/artists.ts) and its readings of
// the history (db/history.ts, topGenres in db/metadata.ts), each worked out by the phone's code
// over made-up listens, for the desktop's tests to hold its port to (src/stats). The calendar is
// asked in a zone with summer time, Berlin's, so that days of 23 and 25 hours are tried; the
// queries run in Node's SQLite, handed to the phone's db() in place of expo-sqlite. Nothing in
// it is anybody's history.
{
  const zoneBefore = process.env.TZ;
  const ZONE = 'Europe/Berlin';
  process.env.TZ = ZONE;
  const shim = 'export function openDatabaseSync() { return globalThis.__statsDatabase; }';
  // The app's words are its own here, where the library's views above were given one of them.
  const languages = new URL(`file://${android}/src/lib/i18n/languages.ts`).href;
  registerHooks({
    resolve(specifier, context, next) {
      if (specifier === 'expo-sqlite') return { url: `data:text/javascript,${encodeURIComponent(shim)}`, shortCircuit: true };
      if (specifier.endsWith('i18n/languages.ts')) return { url: languages, shortCircuit: true };
      return next(specifier, context);
    },
  });
  const stats = `${android}/src/lib/stats`;
  const period = await import(`${stats}/period.ts`);
  const artists = await import(`${stats}/artists.ts`);
  const credit = await import(`${android}/src/lib/metadata/credit.ts`);

  // A clock that runs the same everywhere: listens made up from a seed.
  let seed = 20261204;
  const random = () => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed / 2147483648;
  };
  const at = (y, m, d, h = 0, min = 0, s = 0, ms = 0) => +new Date(y, m - 1, d, h, min, s, ms);

  const NOWS = [
    at(2026, 3, 29, 12, 0), // the day summer time begins, a Sunday
    at(2026, 3, 30, 0, 30), // the Monday after it
    Date.UTC(2026, 9, 25, 0, 30), // 02:30 the first time, the day summer time ends
    Date.UTC(2026, 9, 25, 1, 30), // 02:30 the second time
    at(2026, 12, 4, 15, 37, 12, 345),
    at(2024, 2, 29, 23, 59, 59, 999), // the end of a leap day
    at(2027, 1, 1), // the first moment of a year
    at(2026, 11, 30, 14), // on the hour, the last day of a month
    at(2026, 3, 31, 10, 5),
  ];
  const FIRSTS = [null, at(2026, 9, 14, 8), at(2023, 12, 1), at(2023, 11, 30, 23), at(2021, 3, 3, 3)];
  const listens = [];
  for (let i = 0; i < 700; i += 1) {
    // Most of them about the moments above, a few far before.
    const near = NOWS[i % NOWS.length];
    const back = i % 23 === 0 ? random() * 900 * 86_400_000 : random() * 70 * 86_400_000;
    listens.push({ at: Math.round(near - back), seconds: Math.round(random() * 4000) / 10, completed: random() < 0.7 ? 1 : 0 });
  }
  listens.sort((a, b) => a.at - b.at);
  const inRange = (range) => listens.filter((l) => l.at >= range.since && l.at < range.until);

  const readings = [];
  for (const now of NOWS) {
    for (const { id } of period.PERIODS) {
      for (const which of id === 'all' ? ['this', 'last'] : period.WHICH) {
        for (const first of id === 'all' ? FIRSTS : [FIRSTS[1]]) {
          const range = period.rangeOf(id, now, which);
          const buckets = period.bucketsOf(id, now, first, undefined, which);
          const heard = inRange(range);
          readings.push({
            now, id, which, first,
            range: id === 'all' ? null : range,
            previous: period.previousRange(id, now, which),
            title: period.titleOf(id, now, undefined, which),
            comparison: period.comparisonOf(id, undefined, which),
            buckets,
            tally: period.tally(listens, buckets),
            busiestHour: period.busiestHour(heard),
            longestStreak: period.longestStreak(heard),
            byHour: period.byHour(heard),
          });
        }
      }
    }
  }
  const DURATIONS = [0, 0.4, 0.5, 1, 29.5, 59.4, 59.5, 60, 89, 90, 149.9, 3569, 3570, 3599, 3600, 3629, 3630, 7199.9, 259217, -5];
  const CHANGES = [[10, 0], [0, 10], [15, 10], [5, 10], [10.5, 7], [1, 3], [7, 3], [3, 2]];
  const CREDITS = [
    'Eminem', '  The Cranberries ', '', 'Eminem, Rihanna', 'Rihanna; Eminem', 'SEGA / Mariko Nanba', 'Daft Punk',
    'Defeater', 'Lift', 'Taku Iwasaki, LotusJuice, Taku Iwasaki, Taku Iwasaki', 'Fumie Kumatani, Fumie Kumatani, FUMIE KUMATANI',
    'Tyson Yen, Logan Mader/Jamie Christopherson, Logan Mader/Jamie Christopherson', 'AC/DC', 'Au/Ra', 'AC/DC, Eminem',
    'Lena Raine & Minecraft', 'Calvin Harris, Dua Lipa & Young Thug', 'Marshmello x Bastille', 'Florence + the Machine',
    'Bob Marley & The Wailers', 'Lindsey Stirling feat. Royal & the Serpent', 'Mumford and Sons', 'Lil Nas X',
    'Lil Nas X & Jack Harlow', 'Earth, Wind & Fire', 'Simon & Garfunkel', 'Tyler, The Creator', 'TYLER, THE CREATOR feat. Kali Uchis',
    'Eminem feat. Simon & Garfunkel', 'Oliver & Company', 'Rihanna, Oliver & Company', 'Eminem & The Roots',
    'Castlevania Sound Team, Konami Digital Entertainment(Michiru Yamane)', 'A (feat. B)', 'Şebnem Ferah ft. Teoman',
    'Şft Band', 'X vs. Y', 'X vs Y & Z', 'Hall & Oates ft. Someone', 'Big Band [feat. Small & Tall]', 'Who / What/When',
    'Ünlü x ünlü', 'A;;B', 'feat. Nobody', 'Kelis Featuring Pharrell', 'Featuring', '(feat. Lonely)',
  ];
  const VERDICT = { 'Oliver & Company': true, 'Eminem & The Roots': false, 'Daft Punk': false, 'A (feat. B)': true };
  const verdict = (name) => VERDICT[Object.keys(VERDICT).find((key) => foldForMatch(key) === foldForMatch(name))];
  const TITLES = [
    'Love the Way You Lie (feat. Rihanna)', 'Stan (Long Version)', 'Forever [feat. Kanye West, Lil Wayne & Eminem]',
    'Back In Black', 'Closer (with strings)', 'Hurt (with Orchestra)', 'Song ft. Dido - Live', 'Song feat.Dido (Remix)',
    'Song feat Dido', 'Song FT. Dido & Eve', 'Two ft. A ft. B', 'Lift', 'Left feat. Right (feat. Up)', '', null,
  ];

  // The history: tracks by credits that name one artist, several, a guest in the title,
  // nobody; genres for some of them; a verdict or two.
  const CATALOGUE = [
    ['t1', 'Stan', 'Eminem feat. Dido'], ['t2', 'Love the Way You Lie (feat. Rihanna)', 'Eminem'],
    ['t3', 'Umbrella', 'Rihanna, Jay-Z'], ['t4', 'September', 'Earth, Wind & Fire'], ['t5', 'Şımarık', 'Tarkan'],
    ['t6', 'Kuzu Kuzu', 'TARKAN'], ['t7', 'Untitled', null], ['t8', 'One More Time', 'Daft Punk'],
    ['t9', 'Get Lucky', 'Daft Punk & Pharrell Williams'], ['t10', 'Hey', 'Oliver & Company'],
    ['t11', 'Bad Habits', 'Ed Sheeran'], ['t12', 'Shivers', 'Ed Sheeran x Someone'], ['t13', 'Mr. Brightside', 'The Killers'],
    ['t14', 'Dog Days', 'Florence + the Machine'], ['t15', 'Kiss', 'Prince & The Revolution'], ['t16', 'Stan', 'Eminem feat. Dido'],
  ];
  const GENRES = { t1: 'Hip Hop', t2: 'Hip Hop', t3: 'Pop', t4: 'Funk', t5: 'Pop', t6: 'Pop', t8: 'House', t9: 'House', t13: 'Rock', t14: null };
  const plays = [];
  for (let i = 0; i < 240; i += 1) {
    const [track_id, title, artist] = CATALOGUE[Math.floor(random() * random() * CATALOGUE.length)];
    plays.push({
      track_id,
      // A track renamed part way through its history: the newest name is the one shown.
      title: track_id === 't6' && i % 2 === 0 ? 'Kuzu Kuzu (Remastered)' : title,
      artist,
      filename: `${track_id}.mp3`,
      started_at: at(2026, 9, 1) + Math.floor(random() * 120 * 86_400_000),
      seconds_played: Math.round(random() * 30000) / 100,
      completed: random() < 0.6 ? 1 : 0,
    });
  }
  const metadata = Object.entries(GENRES).map(([track_id, genre]) => ({ track_id, status: 'matched', genre, fetched_at: 1 }));
  const verdicts = [
    { credit: foldForMatch('Oliver & Company'), one_artist: 1, fetched_at: 1 },
    { credit: foldForMatch('Daft Punk & Pharrell Williams'), one_artist: 0, fetched_at: 1 },
  ];

  const database = new DatabaseSync(':memory:');
  const args = (values) => values.flat();
  globalThis.__statsDatabase = {
    execSync: (sql) => database.exec(sql),
    getFirstSync: (sql, ...values) => database.prepare(sql).get(...args(values)) ?? null,
    getAllSync: (sql, ...values) => database.prepare(sql).all(...args(values)),
    runSync: (sql, ...values) => {
      const done = database.prepare(sql).run(...args(values));
      return { lastInsertRowId: Number(done.lastInsertRowid), changes: Number(done.changes) };
    },
    getFirstAsync: async (sql, ...values) => database.prepare(sql).get(...args(values)) ?? null,
    getAllAsync: async (sql, ...values) => database.prepare(sql).all(...args(values)),
  };
  const history = await import(`${android}/src/lib/db/history.ts`);
  const { topGenres } = await import(`${android}/src/lib/db/metadata.ts`);
  // Made by the phone's own db(), so that the tables are its own.
  await history.firstPlayAt();
  const insert = (table, row) =>
    database.prepare(`INSERT INTO ${table} (${Object.keys(row).join(', ')}) VALUES (${Object.keys(row).map(() => '?').join(', ')})`).run(...Object.values(row));
  plays.forEach((row) => insert('plays', row));
  metadata.forEach((row) => insert('track_metadata', row));
  verdicts.forEach((row) => insert('artist_credits', row));
  const plain = (value) => JSON.parse(JSON.stringify(value));
  const recapQueries = await import(`${android}/src/lib/db/recapQueries.ts`);
  const SKIPPED = ['t1', 't5', 't12'];
  const RANGES = [period.ALL_TIME, period.rangeOf('month', at(2026, 10, 15)), period.rangeOf('week', at(2026, 11, 3)), { since: 0, until: 1 }];
  const queries = [];
  for (const range of RANGES) {
    queries.push({
      range,
      summary: await history.summarize(range),
      listens: await history.listens(range),
      tracks: { plays: await history.topTracks(8, range), time: await history.topTracks(3, range, 'time') },
      artists: { plays: await history.topArtists(8, range), time: await history.topArtists(5, range, 'time') },
      genres: { plays: plain(await topGenres(8, range)), time: plain(await topGenres(2, range, 'time')) },
      // The recap's readings: each with the listens of some tracks left out, as the recap
      // leaves the tapes out of the music's, and the listens with their tracks and when each
      // credit was first heard (db/recapQueries.ts).
      skipped: {
        skip: SKIPPED,
        summary: await history.summarize(range, SKIPPED),
        listens: await history.listens(range, SKIPPED),
        tracks: await history.topTracks(30, range, 'time', SKIPPED),
        artists: await history.topArtists(30, range, 'time', SKIPPED),
        genres: plain(await topGenres(30, range, 'time', SKIPPED)),
        heard: plain(await recapQueries.heardIn(range, SKIPPED)),
        firsts: plain(await recapQueries.firstHeardByCredit(SKIPPED)),
      },
    });
  }
  const creditRows = plays.map((play) => ({ artist: play.artist ?? '', title: play.title, trackId: play.track_id, plays: 1 + (play.started_at % 3), seconds: play.seconds_played }));
  const reader = (listen) => [...credit.splitCredit(listen.artist), ...credit.guestsNamedIn(listen.title)];

  write('stats.json', {
    zone: ZONE,
    readings,
    listens,
    durations: DURATIONS.map((seconds) => [seconds, period.formatDuration(seconds)]),
    changes: CHANGES.map(([now, before]) => [now, before, period.changeBetween(now, before)]),
    hours: [0, 7, 13, 23].map((hour) => [hour, period.formatHour(hour)]),
    narrow: ['Jan', 'Jun', '1月', '10月', 'Май'].map((short) => [short, period.narrowMonth(short)]),
    credits: CREDITS.map((text) => [text, credit.splitCredit(text), credit.splitCredit(text, verdict)]),
    verdicts: VERDICT,
    guests: TITLES.map((title) => [title, credit.guestsNamedIn(title)]),
    tallied: {
      rows: creditRows,
      plays: artists.tallyArtists(creditRows, reader, 10),
      time: artists.tallyArtists(creditRows, reader, 4, 'time'),
      count: artists.countArtists(creditRows, reader),
    },
    database: { plays, metadata, verdicts },
    first: await history.firstPlayAt(),
    queries,
  }, 'data', true);
  if (zoneBefore === undefined) delete process.env.TZ;
  else process.env.TZ = zoneBefore;
}

// The Recap (src/recap): the phone's own cards made by its own buildReport (stats/report.ts)
// from made-up listens, with the later cards (stats/recapMore.ts), the tapes' (tapesRecap.ts),
// the grounds' stripes (ground.ts) and the rule that keeps a card's writing readable
// (cardPalette.ts), for the desktop's port to be held to. Asked in Berlin's zone, as the
// statistics are, the listens running over both of its clock changes; nothing in it is
// anybody's listening.
{
  const zoneBefore = process.env.TZ;
  process.env.TZ = 'Europe/Berlin';
  const stats = `${android}/src/lib/stats`;
  const period = await import(`${stats}/period.ts`);
  const artists = await import(`${stats}/artists.ts`);
  const report = await import(`${stats}/report.ts`);
  const later = await import(`${stats}/recapMore.ts`);
  const ground = await import(`${stats}/ground.ts`);
  const palette = await import(`${stats}/cardPalette.ts`);
  const tapes = await import(`${stats}/tapesRecap.ts`);
  const credit = await import(`${android}/src/lib/metadata/credit.ts`);
  const text = await import(`${android}/src/lib/metadata/text.ts`);
  const colour = await import(`${android}/src/lib/theme/colour.ts`);
  const ja = LANGUAGES.find(({ id }) => id === 'ja').strings;

  let seed = 20261205;
  const random = () => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed / 2147483648;
  };
  const at = (y, m, d, h = 0, min = 0) => +new Date(y, m - 1, d, h, min);
  const NOW = at(2026, 12, 5, 15, 7);
  // Each song: its id, what it was played as, its record and the record's artist; those from
  // [s11] on first heard in 2026, [s12] gone from the library, [s16] with no artist at all.
  const CATALOGUE = [
    ['s1', 'Stan', 'Eminem feat. Dido', 'The Marshall Mathers LP', 'Eminem'],
    ['s2', 'The Real Slim Shady', 'Eminem', 'The Marshall Mathers LP', 'Eminem'],
    ['s3', 'Umbrella', 'Rihanna, Jay-Z', 'Good Girl Gone Bad', 'Rihanna'],
    ['s4', 'Şımarık', 'Tarkan', 'Ölürüm Sana', 'Tarkan'],
    ['s5', 'Kuzu Kuzu', 'TARKAN', 'Karma', 'Tarkan'],
    ['s6', 'One More Time', 'Daft Punk', 'Discovery', 'Daft Punk'],
    ['s7', 'Digital Love', 'Daft Punk', 'Discovery', 'Daft Punk'],
    ['s8', 'Get Lucky', 'Daft Punk & Pharrell Williams', 'Random Access Memories', 'Daft Punk'],
    ['s9', 'Mr. Brightside', 'The Killers', 'Hot Fuss', 'The Killers'],
    ['s10', 'Dog Days Are Over', 'Florence + the Machine', 'Lungs', 'Florence + the Machine'],
    ['s11', 'Runaway', 'AURORA', 'All My Demons Greeting Me as a Friend', 'AURORA'],
    ['s12', 'Someone New - Gone (Official Audio)', 'Someone New', null, null],
    ['s13', 'Yalnızlık Senfonisi', 'Sezen Aksu', 'Deniz Yıldızı', 'Sezen Aksu'],
    ['s14', 'Everything In Its Right Place', 'Radiohead', 'Kid A', 'Radiohead'],
    ['s15', 'Idioteque', 'Radiohead', 'Kid A', 'Radiohead'],
    ['s16', 'Untitled', null, null, null],
  ];
  const NEW_FROM = 10;
  const GENRES = { s1: 'Hip Hop', s2: 'Hip Hop', s3: 'Pop', s4: 'Pop', s5: 'Pop', s6: 'House', s7: 'House', s8: 'Funk', s9: 'Rock', s10: 'Indie', s11: 'Pop', s14: 'Electronic', s15: 'Electronic' };
  const plays = [];
  for (let i = 0; i < 1600; i += 1) {
    const which = Math.floor(random() * random() * CATALOGUE.length);
    const [id, title, artist] = CATALOGUE[which];
    const since = which >= NEW_FROM ? at(2026, 2, 1) : at(2025, 5, 20);
    const when = since + Math.floor(random() * (NOW - since));
    // Most of it in the evening and at night, some in the morning.
    const date = new Date(when);
    const hour = random() < 0.45 ? [22, 23, 0, 1, 2][Math.floor(random() * 5)] : random() < 0.4 ? 7 + Math.floor(random() * 3) : Math.floor(random() * 24);
    date.setHours(hour, Math.floor(random() * 60), Math.floor(random() * 60), 0);
    if (+date >= NOW) continue;
    plays.push({ id, at: +date, seconds: Math.round(random() * 30000) / 100, completed: random() < 0.7 ? 1 : 0, title, artist });
  }
  // A song on repeat one day, and a day of nothing but it.
  for (let i = 0; i < 7; i += 1) plays.push({ id: 's9', at: at(2026, 3, 14, 9 + i, 5), seconds: 220, completed: 1, title: 'Mr. Brightside', artist: 'The Killers' });
  for (let i = 0; i < 4; i += 1) plays.push({ id: 's3', at: at(2026, 12, 2, 20, i * 4), seconds: 200, completed: 1, title: 'Umbrella', artist: 'Rihanna, Jay-Z' });
  plays.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  // Some of the plays under another name than the library's, as a title put right later.
  plays.forEach((play, index) => {
    if (play.id === 's5' && index % 2 === 0) play.title = 'Kuzu Kuzu (Remastered)';
  });

  const reader = (listen) => [...credit.splitCredit(listen.artist), ...credit.guestsNamedIn(listen.title)];
  // What the library calls each song now, and its record: the one gone from it has neither.
  const LIBRARY = Object.fromEntries(
    CATALOGUE.filter(([id]) => id !== 's12').map(([id, title, artist, album, albumArtist]) => [
      id,
      { title: id === 's1' ? 'Stan (feat. Dido)' : title, artist, album, albumArtist },
    ])
  );
  const nowOf = (id) => (LIBRARY[id] ? { title: LIBRARY[id].title, artist: LIBRARY[id].artist } : null);
  const albumOf = (id) => {
    const track = LIBRARY[id];
    if (!track?.album) return null;
    const artist = track.albumArtist ?? track.artist ?? null;
    return { key: `${(artist ?? '').toLowerCase()}\u0001${track.album.toLowerCase()}`, name: track.album, artist };
  };
  const firstsOf = (heard) => {
    const firsts = new Map();
    for (const play of heard) {
      if (!play.artist) continue;
      const key = `${play.artist}\u0000${play.title}`;
      const known = firsts.get(key);
      if (!known || play.at < known.first) firsts.set(key, { artist: play.artist, title: play.title, first: play.at });
    }
    return [...firsts.values()];
  };
  const creditRows = (heard) => {
    const rows = new Map();
    for (const play of heard) {
      if (!play.artist) continue;
      const key = `${play.artist}\u0000${play.title}\u0000${play.id}`;
      const row = rows.get(key) ?? { artist: play.artist, title: play.title, trackId: play.id, plays: 0, seconds: 0 };
      row.plays += 1;
      row.seconds += play.seconds;
      rows.set(key, row);
    }
    return [...rows.values()];
  };
  const summaryOf = (heard) => ({
    playCount: heard.length,
    totalSeconds: heard.reduce((sum, play) => sum + play.seconds, 0),
    distinctTracks: new Set(heard.map((play) => play.id)).size,
    distinctArtists: artists.countArtists(creditRows(heard).map((row) => ({ artist: row.artist, title: row.title })), reader),
    completedCount: heard.reduce((sum, play) => sum + play.completed, 0),
  });
  const topOf = (heard, by) => {
    const rows = new Map();
    for (const play of heard) {
      const row = rows.get(play.id) ?? { key: play.id, label: play.title, detail: play.artist, playCount: 0, totalSeconds: 0, sample: play.id };
      row.playCount += 1;
      row.totalSeconds += play.seconds;
      row.label = play.title;
      rows.set(play.id, row);
    }
    return [...rows.values()].sort((a, b) => artists.heavier(by)({ plays: a.playCount, seconds: a.totalSeconds }, { plays: b.playCount, seconds: b.totalSeconds })).slice(0, 30);
  };
  const genresOf = (heard, by) => {
    const rows = new Map();
    for (const play of heard) {
      const genre = GENRES[play.id];
      if (!genre) continue;
      const row = rows.get(genre) ?? { key: genre, label: genre, playCount: 0, totalSeconds: 0, sample: play.id };
      row.playCount += 1;
      row.totalSeconds += play.seconds;
      rows.set(genre, row);
    }
    return [...rows.values()].sort((a, b) => artists.heavier(by)({ plays: a.playCount, seconds: a.totalSeconds }, { plays: b.playCount, seconds: b.totalSeconds }));
  };
  const look = (changes) => ({ ...report.PLAIN_LOOK, ...changes });
  const TAPE_GROUPS = [
    { key: 'show:https://example.org/feed', kind: 'show', name: 'A Show', by: 'Its Host', image: 'https://example.org/show.jpg', feed: 'https://example.org/feed', folder: null,
      parts: [{ id: 'e1' }, { id: 'e2' }, { id: 'e3' }] },
    { key: 'book:Books/A Book', kind: 'book', name: 'A Book', by: 'Its Writer', image: null, feed: null, folder: 'Books/A Book',
      parts: [{ id: 'b1' }, { id: 'b2' }, { id: 'b3' }] },
    { key: 'single:c1', kind: 'single', name: 'A Talk', by: null, image: null, feed: null, folder: null, parts: [{ id: 'c1' }] },
    { key: 'single:c2', kind: 'single', name: 'Never Heard', by: null, image: null, feed: null, folder: null, parts: [{ id: 'c2' }] },
  ].map((group) => ({ ...group, parts: group.parts.map((part) => ({ ...part, title: part.id, artist: null, folder: null, filename: null })) }));
  const TAPES_HEARD = [['e1', { plays: 2, seconds: 3000 }], ['e3', { plays: 1, seconds: 900 }], ['b1', { plays: 3, seconds: 5400 }], ['b2', { plays: 1, seconds: 1200 }], ['c1', { plays: 1, seconds: 2500 }]];
  const PLACES = { b1: { positionSec: 3600, durationSec: 3600, finished: true }, b2: { positionSec: 1200, durationSec: 3000, finished: false }, c1: { positionSec: 10, durationSec: 2500, finished: true } };
  const tapesRead = tapes.tapesRecapOf(TAPE_GROUPS, new Map(TAPES_HEARD), (id) => PLACES[id] ?? null);

  const SCENES = [
    { id: 'year', which: 'this', look: look({}), tapes: true },
    { id: 'year', which: 'last', look: look({ rows: 10, time: 'hours', plays: true, totals: true }) },
    { id: 'month', which: 'this', look: look({ compare: true, daily: false }) },
    { id: 'week', which: 'rolling', look: look({ rows: 10, minutes: false }), rankBy: 'plays' },
    { id: 'all', which: 'this', look: look({}), rankBy: 'plays', hidden: { tracks: ['s3'], artists: ['daft punk'] }, headings: { tracks: '  My songs ', first: '', listener: 'Who I am' }, cardsOn: { first: false } },
    { id: 'day', which: 'last', look: look({}) },
    { id: 'year', which: 'rolling', look: look({ time: 'hours' }), hidden: { tracks: ['s9', 's11'], artists: [] }, cardsOn: { months: false, album: false } },
  ];
  const scenes = SCENES.map((scene) => {
    const range = period.rangeOf(scene.id, NOW, scene.which);
    const earlier = period.previousRange(scene.id, NOW, scene.which);
    const heard = plays.filter((play) => play.at >= range.since && play.at < range.until);
    const before = earlier ? plays.filter((play) => play.at >= earlier.since && play.at < earlier.until) : null;
    const by = scene.rankBy ?? 'time';
    const firsts = scene.id === 'all' ? [] : firstsOf(plays);
    const more = later.recapMoreOf({ plays: heard, firsts, range, at: NOW, period: scene.id, namesOn: reader, albumOf, now: nowOf, hidden: scene.hidden });
    const ids = topOf(heard, 'plays').map((entry) => entry.key);
    const input = {
      period: scene.id,
      which: scene.which,
      at: NOW,
      summary: summaryOf(heard),
      before: before ? summaryOf(before) : null,
      listens: heard.map(({ at, seconds, completed }) => ({ at, seconds, completed })),
      tracks: report.namedNow(topOf(heard, by), nowOf),
      artists: artists.tallyArtists(creditRows(heard), reader, 30, by).map((artist) => ({ ...artist, detail: null })),
      genres: genresOf(heard, by),
      days: Math.max(1, Math.round((Math.min(range.until, NOW) - Math.max(range.since, plays[0].at)) / 86_400_000)),
      rankBy: by,
      look: scene.look,
      headings: scene.headings,
      hidden: scene.hidden,
      tapes: scene.tapes ? tapesRead : null,
      more,
      cardsOn: scene.cardsOn,
      wall: report.wallOf(ids, (id) => albumOf(id)?.key ?? null, 3 * report.wallRows(16 / 9)),
    };
    const stripe = ground.stripeOf(scene.id);
    const stripes = ground.listeningStripes(input.listens, range, stripe, NOW);
    return {
      range,
      heard,
      firsts,
      input,
      en: report.buildReport(input, en),
      ja: report.buildReport(input, ja),
      stripe,
      stripes,
      stripeColours: ground.stripeColours(stripes, palette.CARD_PALETTES.opening),
    };
  });

  const COLOURS = ['#ffffff', '#ffe08a', '#8E36D9', '#000000', '#7f7f7f', '#00ff00', '#123456', '#fff2b0', '#f6f3ec', '#ff0000', '#2e1f52', '#a04a6a'];
  const MEASURE_CASES = [];
  for (const night of [0.05, 0.25, 0.5])
    for (const morning of [0.05, 0.3])
      for (const top of [0.05, 0.2, 0.4])
        for (const replay of [0.05, 0.3])
          for (const fresh of [null, 0.05, 0.4])
            for (const finished of [0.4, 0.8, 0.97])
              for (const plays of [10, 40]) MEASURE_CASES.push({ night, morning, top, replay, fresh, finished, plays });
  write('recap.json', {
    zone: process.env.TZ,
    now: NOW,
    plays,
    library: LIBRARY,
    scenes,
    tapes: { groups: TAPE_GROUPS, heard: TAPES_HEARD, places: PLACES, read: tapesRead },
    listeners: MEASURE_CASES.map((measures) => [measures, later.listenerOf(measures)]),
    wallRows: [16 / 9, 1350 / 1080, 1, 2.5].map((shape) => [shape, report.wallRows(shape)]),
    plainTitles: ['Someone New - Gone (Official Audio)', 'I Don’t Know (Lyrics)', "I Don't Know (Lyrics)", 'Numb [HD] - Official Video', '(Official Audio)', 'Song (Live)', 'Song (Remastered 2011)'].map((title) => [title, text.plainTitle(title, 'Someone New')]),
    colours: COLOURS.map((one) => ({
      colour: one,
      legible: palette.legibleStop(one),
      readable: palette.readableUnder(one),
      lch: colour.toLch(one),
      back: colour.fromLch(colour.toLch(one)),
      mixed: colour.mix(one, '#ffffff', 0.35),
      contrast: colour.contrast(one, '#f6f3ec'),
      alpha: colour.withAlpha(one, 0.28),
    })),
    palettes: palette.CARD_PALETTES,
    listenerPalettes: palette.LISTENER_PALETTES,
    listenerAccents: palette.LISTENER_ACCENTS,
    legiblePalettes: Object.fromEntries(Object.entries(palette.LISTENER_PALETTES).map(([kind, stops]) => [kind, palette.legibleStops(stops)])),
    softAlpha: palette.CARD_SOFT_ALPHA,
    grounds: ground.GROUNDS,
    defaults: report.PLAIN_LOOK,
    sizes: report.RECAP_SIZES,
  }, 'data', true);
  if (zoneBefore === undefined) delete process.env.TZ;
  else process.env.TZ = zoneBefore;
}
// The Recap's words (src/recap): its cards' headings and leads, what is drawn on them, and the
// period said as each card says it. A lead made from a period is asked of every period and
// reading; a line made from a date is the phone's own at the 24th of each month, `{d}` the day.
WORDS_OF.recap = (t) => {
  const counted = countedIn(t);
  const r = t.stats.report;
  const c = t.stats.cards;
  const PERIODS = ['day', 'week', 'month', 'year', 'all'];
  const WHICH = ['last', 'this', 'rolling'];
  const each = (line) => Object.fromEntries(PERIODS.map((p) => [p, Object.fromEntries(WHICH.map((w) => [w, line(p, w)]))]));
  const MONTHS = [...Array(12).keys()];
  const slotted = (line, figure, slot) => {
    if (!line.includes(figure)) throw new Error(`${line} has no ${figure}`);
    return line.replace(figure, slot);
  };
  return {
    recap: t.stats.screen.recap,
    openRecap: t.stats.screen.openRecap,
    tracksHeading: r.tracksHeading,
    tracksLead: each(r.tracksLead),
    artistsHeading: r.artistsHeading,
    artistsLead: each(r.artistsLead),
    genresHeading: r.genresHeading,
    genresLead: each(r.genresLead),
    clockHeading: r.clockHeading,
    clockLead: r.clockLead('{hour}'),
    numbersHeading: r.numbersHeading,
    tapesHeading: r.tapesHeading,
    tapesLead: r.tapesLead,
    tapeLead: r.tapeLead,
    streakDays: counted(r.streakDays),
    firstHeading: r.firstHeading,
    obsessionHeading: r.obsessionHeading,
    newFacesHeading: r.newFacesHeading,
    albumHeading: r.albumHeading,
    monthsHeading: r.monthsHeading,
    listenerHeading: r.listenerHeading,
    figures: { minutes: t.stats.figures.minutes, listened: t.stats.figures.listened },
    listenedFor: c.listenedFor,
    changeUp: slotted(c.change(987, '{comparison}'), '987', '{n}'),
    changeDown: slotted(c.change(-987, '{comparison}'), '987', '{n}'),
    plays: counted(c.plays),
    minutesWord: counted(c.minutesWord),
    minutesShort: counted(c.minutesShort),
    minutes: counted(c.minutes),
    perDay: c.perDay('{amount}'),
    total: c.total('{amount}'),
    mostPlayed: c.mostPlayed,
    mostPlayedArtist: c.mostPlayedArtist,
    tapesCount: counted(c.tapesCount, OTHERS),
    tapeFinished: c.tapeFinished,
    episodes: counted(c.episodes),
    progressIn: c.progressIn('{share}'),
    andMore: c.andMore('{names}'),
    endedWith: c.endedWith('{title}', '{date}'),
    obsessionLine: counted((n) => c.obsessionLine('{date}', n)),
    obsessionOneDay: c.obsessionOneDay,
    newFacesWord: counted(c.newFacesWord),
    stuck: c.stuck,
    biggestMonth: c.biggestMonth('{month}', '{amount}'),
    mostIn: c.mostIn('{month}'),
    listeners: c.listeners,
    listenerChips: Object.fromEntries(Object.entries(c.listenerChips).map(([measure, line]) => [measure, line('{share}')])),
    // A day as running text says it, by month, and a month alone.
    date: MONTHS.map((m) => slotted(t.stats.chart.date(new Date(2026, m, 24, 12)), '24', '{d}')),
    monthName: MONTHS.map((m) => t.stats.chart.monthName(new Date(2026, m, 24, 12))),
    which: counted(t.stats.viewer.which, OTHERS.filter((m) => m > 0)),
    save: t.common.save,
    // The credit a card owes its photographs (stats/photos.ts creditsOn): with the photographers'
    // names, and with only the licences where Commons names nobody.
    photosNamed: counted((n) => c.photos(n, '{names}', '{licences}')),
    photosUnnamed: counted((n) => c.photos(n, null, '{licences}')),
    // The recap's own choices (RecapSettings.tsx), and the button that opens them.
    customize: t.stats.customize,
    customizeLabel: t.stats.viewer.customize,
  };
};

// The artists' photographs on the recap's cards (src/recap/photos.rs, src/details/artist_photo.rs):
// the phone's chain (metadata/artistPhoto.ts: MusicBrainz's search and relations, then Commons)
// run on a table of made-up answers, with what it asked and what it found; which picture a card
// owes a credit for and the credit it says (stats/photos.ts), in every language; and what a few
// letters find to keep off the recap (stats/hideSearch.ts).
await exportArtistPhotos();

async function exportArtistPhotos() {
  const chain = await import(`${android}/src/lib/metadata/artistPhoto.ts`);
  const photos = await import(`${android}/src/lib/stats/photos.ts`);
  const { hideMatches } = await import(`${android}/src/lib/stats/hideSearch.ts`);
  const { stubFetch, withoutWaiting } = await import(`${android}/src/lib/metadata/__tests__/support.ts`);
  const { statusOf } = await import(`${android}/src/lib/metadata/http.ts`);

  const commons = (extmetadata, info = {}) => ({
    query: { pages: { 12345: { imageinfo: [{ url: 'https://upload.wikimedia.org/wikipedia/commons/a/ab/Photo.jpg', thumburl: 'https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/Photo.jpg/640px-Photo.jpg', extmetadata, ...info }] } } },
  });
  const LICENSED = commons({ LicenseShortName: { value: 'CC BY-SA 3.0' }, Artist: { value: '<a href="//commons.wikimedia.org/wiki/User:Jd" title="User:Jd">Jane&nbsp;Doe</a> &amp; Ali' } });
  const relations = (resource) => ({ relations: [{ type: 'url', url: { resource: 'https://example.com' } }, { type: 'image', url: { resource } }] });
  const FILE = 'https://commons.wikimedia.org/wiki/File:Aurora_WBW_(2)%C3%A9.jpg';
  // Each scene: a name, and what each service answers (an answer, or a status refused with).
  const SCENES = [
    { name: 'Şebnem Ferah', search: { artists: [{ id: 'mbid-1', name: 'Şebnem Ferah', score: 100 }] }, relations: relations(FILE), commons: LICENSED },
    { name: 'AC/DC - Live', search: { artists: [{ id: 'mbid-2', name: 'AC/DC - Live', score: 95 }] }, relations: relations(FILE), commons: commons({ LicenseShortName: { value: 'Public domain' } }) },
    { name: 'Nobody', search: { artists: [{ id: 'x', name: 'Somebody Else', score: 100 }] } },
    { name: 'Low', search: { artists: [{ id: 'x', name: 'Low', score: 89 }] } },
    { name: 'Empty', search: { artists: [] } },
    { name: 'Site', search: { artists: [{ id: 'mbid-3', name: 'Site', score: 100 }] }, relations: relations('https://en.wikipedia.org/wiki/File:X.jpg') },
    { name: 'No licence', search: { artists: [{ id: 'mbid-4', name: 'No licence', score: 100 }] }, relations: relations(FILE), commons: commons({ Artist: { value: 'Somebody' } }) },
    { name: 'Missing', search: { artists: [{ id: 'mbid-5', name: 'Missing', score: 100 }] }, relations: relations('https://commons.wikimedia.org/wiki/File:Bad%E0%A4.jpg'), commons: { query: { pages: { '-1': { missing: '' } } } } },
    { name: 'Original only', search: { artists: [{ id: 'mbid-6', name: 'Original only', score: 100 }] }, relations: relations(FILE), commons: commons({ LicenseShortName: { value: 'CC BY 4.0' } }, { thumburl: undefined }) },
    { name: 'Refused', search: 404 },
    { name: 'Commons down', search: { artists: [{ id: 'mbid-7', name: 'Commons down', score: 100 }] }, relations: relations(FILE), commons: 500 },
    { name: '   ', search: { artists: [] } },
  ];
  const lookups = [];
  for (const scene of SCENES) {
    const answer = (value) => (typeof value === 'number' ? { status: value, body: { error: 'no' } } : { body: value ?? {} });
    const asked = stubFetch((url) => {
      if (url.includes('/ws/2/artist/?')) return answer(scene.search);
      if (url.includes('/ws/2/artist/')) return answer(scene.relations);
      return answer(scene.commons);
    });
    let found = null;
    let refused = null;
    try {
      found = await withoutWaiting(() => chain.lookupArtistPhoto(scene.name));
    } catch (error) {
      refused = statusOf(error) ?? 0;
    }
    lookups.push({ name: scene.name, search: scene.search, relations: scene.relations ?? null, commons: scene.commons ?? null, asked: [...asked], found, refused });
  }

  // Which cards owe a credit and for what, said in every language.
  const photo = (credit, licence) => ({ uri: 'file:///p.jpg', credit, licence });
  const PHOTOS = {
    'Şebnem Ferah': photo('User:Jane Doe', 'CC BY-SA 3.0'),
    Ali: photo('Ali Veli', 'CC BY 4.0'),
    Given: photo('Someone', 'Public domain'),
    Zero: photo(null, 'CC0'),
    Unnamed: photo(null, 'CC BY-SA 4.0'),
    Twice: photo('Jane Doe', 'CC BY-SA 3.0'),
  };
  const entry = (key) => ({ key, label: key, detail: null, plays: 1, seconds: 60, share: 1, sample: null });
  const CARDS = [
    { kind: 'ranking', of: 'artists', entries: ['Şebnem Ferah', 'Ali', 'Given', 'Nobody', 'Twice'].map(entry) },
    { kind: 'ranking', of: 'tracks', entries: ['Şebnem Ferah'].map(entry) },
    { kind: 'ranking', of: 'artists', entries: ['Zero', 'Given'].map(entry) },
    { kind: 'closing', artist: 'Unnamed' },
    { kind: 'closing', artist: null },
    { kind: 'newFaces', stuck: { name: 'Ali' } },
    { kind: 'listener', pictures: [{ name: 'Unnamed' }, { name: null }, { name: 'Şebnem Ferah' }] },
    { kind: 'numbers' },
  ];
  const credits = Object.fromEntries(
    LANGUAGES.map(({ id, strings: t }) => [id, CARDS.map((card) => photos.creditsOn(card, new Map(Object.entries(PHOTOS)), t))])
  );

  const TRACKS = [
    { id: 'a', title: 'Gölgesizler', artist: 'Şebnem Ferah' },
    { id: 'b', title: 'Sil Baştan', artist: 'Şebnem Ferah & Teoman' },
    { id: 'c', title: 'Fear', artist: 'Ferahnaz' },
    { id: 'd', title: 'Ferah', artist: 'Somebody' },
    { id: 'e', title: 'Out of Breath', artist: 'Ali Veli feat. Ferah Duo' },
    { id: 'f', title: 'Nothing', artist: null },
  ];
  const HIDDEN = [{ songs: [], artists: [] }, { songs: ['d'], artists: ['şebnem ferah'] }];
  const hides = [];
  for (const query of ['', 'f', 'fe', 'FERAH', 'ali', 'teo', 'sil', 'xyz', 'ş'])
    for (const hidden of HIDDEN) hides.push({ query, hidden, found: hideMatches(query, TRACKS, hidden) });

  write('artist-photos.json', {
    lookups,
    pure: {
      strip: ['<a href="x">Jane</a>&nbsp;Doe', '&#233;&#x41;&bogus; &amp;', '  <span>  a\n b </span> '].map((html) => [html, chain.stripMarkup(html)]),
      queries: ['Aurora WBW (2)é.jpg', 'A&B=C?.jpg'].map((file) => [file, chain.commonsQuery(file)]),
    },
    photos: PHOTOS,
    cards: CARDS,
    credits,
    hide: { tracks: TRACKS, cases: hides },
  }, 'data');
}

// The lyrics (src/lib/lyrics): the phone's own reading of made-up words, files and answers, for
// the desktop's tests to hold its port to (src/lyrics). Nothing in it is anybody's lyrics: the
// words are written here, and LRCLIB is played by a table of answers that both sides read.
await exportLyrics();

// Settings › Player's row for `.lrc` files beside the songs (LyricsFolderSetting.tsx), its note
// without what it says from Android on (the last sentence or two, in every language): a computer reads any folder it is shown, and the
// folders are there for the same reason as on the phone, to say where to look.
WORDS_OF.lyrics = (t) => {
  const said = t.lyrics.folders;
  const note = said.note.replace(/\s*[^.。]*Android[\s\S]*$/, '');
  if (note === said.note || note.includes('Android')) throw new Error('the phone\'s lyrics folders note no longer says what Android does');
  return { folders: { title: said.title, note, add: said.add, remove: said.remove, removeLabel: said.removeLabel('{folder}') } };
};

async function exportLyrics() {
  const lyricsLib = `${android}/src/lib/lyrics`;
  const lrc = await import(`${lyricsLib}/lrc.ts`);
  const local = await import(`${lyricsLib}/local.ts`);
  const { decodeLyricsFile } = await import(`${lyricsLib}/decode.ts`);
  const { parseOffsetMs } = await import(`${lyricsLib}/offset.ts`);
  const lrclib = await import(`${lyricsLib}/lrclib.ts`);
  const { bareTitle, matchScore } = await import(`${android}/src/lib/metadata/text.ts`);
  const { withoutPackaging, featuredIn } = await import(`${android}/src/lib/metadata/credit.ts`);
  const { identify } = await import(`${android}/src/lib/metadata/identify.ts`);
  const { stubFetch, withoutWaiting } = await import(`${android}/src/lib/metadata/__tests__/support.ts`);

  const LRC = [
    '[ar:Nobody]\n[ti:Made Up]\n[00:01.00]First line\n[00:04.50][01:10.25]Chorus again\n[00:08.123]Third\n[00:12.00]\n[00:13.00]After a pause [00:20.00] inside\n[1:02:50]Long one\nno stamp at all\n  [00:30.00]indented stamp',
    '[00:02.5]Tenths\r\n[00:01:7]Colon fraction\r\n[100:00]Hundred minutes\r\n[0:3]short\r\n[00:05.00]  spaced words  ',
    'Plain words\nwith no times',
    '',
    '[00:03.00]Same time\n[00:03.00]Same time again\n[00:01.00]Earlier',
  ];
  const AT = [-1, 0, 0.99, 1, 4.5, 5, 8.123, 62.5, 70.25, 100, 6000];
  const parsed = LRC.map((text) => {
    const lines = lrc.parseLrc(text);
    return { text, lines, synced: lrc.isSynced(text), at: AT.map((s) => [s, lrc.lineAt(lines, s)]) };
  });

  const TEXTS = [
    '﻿a\r\nb\rc\nd', '\n\nfirst  \n\nsecond\t\n\n', '[ar:LiSA]\n[ti:Gurenge]\n[00:01.00]One\n[00:05.00]Two',
    '[00:01.00]One\n[00:04.00]\n[00:05.00]Two', '[0:30] slowly\nThe first line\nThe second line\nThe third',
    'Just words\nand more', '[ar:Somebody]\n[ti:Something]', '[00:01.00]One\r\n[00:02.00]Two\r\n',
    '[00:01.00]<00:01.00>One <00:01.50>two', 'Words\r\nMore words', ' \r\n\t', '[offset:+500]\n[00:01.00]a',
    '[offset: -250]\n[00:01.00]a', '[OFFSET:+0]\n[00:01.00]a', '[00:01.00]a\n[Offset:  120 ]', '[offset:1.5]\n[00:01.00]a',
    '[#a comment]\n[00:01.00]a\nb', '[00:01.00]a\nb\nc', '  [00:01.00]  a  \n[00:02.00]b',
  ];
  const texts = TEXTS.map((text) => ({
    text,
    clean: local.cleanText(text),
    timed: local.isTimedText(local.cleanText(text)),
    offset: local.lrcOffsetMs(text),
    lyrics: local.asLyrics(text),
  }));

  const SYLT = [
    [{ ms: 1000, text: 'Hello there' }, { ms: 3000, text: 'Second\nline' }, { ms: 2000, text: 'Between' }],
    [{ ms: 500, text: 'Ka' }, { ms: 700, text: 'ra' }, { ms: 900, text: 'o' }, { ms: 2000, text: '\nke' }, { ms: 2300, text: '\r\nNext ' }],
    [{ ms: -5, text: 'gone' }, { ms: 1234.5, text: 'kept' }, { ms: 61005, text: 'minute' }],
    [{ ms: 10, text: '  ' }, { ms: 20, text: '' }],
    [{ ms: 3725999, text: 'past the hour' }],
  ];
  const sylt = SYLT.map((entries) => ({ entries, lrc: local.fromSylt(entries) }));

  const SAID = [
    null,
    [],
    ['text', '[00:01.00]a\n[00:02.00]b', 'text', 'plain words'],
    ['text', 'plain first', 'text', 'plain second', 'text', '[00:01.00]timed'],
    ['sylt', '1000\tHello', 'sylt', '2000\tWorld', 'text', '[00:05.00]from a field', 'text', 'words too'],
    ['text', '  '],
    ['sylt', 'bad', 'sylt', '\tno time', 'text', 'kept'],
    ['sylt', '100\t ', 'text', '[00:09.00]field'],
    ['text'],
  ];
  const embedded = SAID.map((said) => ({ said, lyrics: local.embeddedLyrics(said) }));

  const file = (name, size = 10) => ({ name, uri: `file:${name}`, size });
  const FOLDERS = [
    ['Song.mp3', ['song.LRC', 'Song.lrc', 'Song.mp3.lrc', 'Song.txt', 'Other.lrc']],
    ['Song.mp3', ['song.LRC', 'Song.txt']],
    ['Song.mp3', ['Song.mp3.lrc', 'SONG.MP3.LRC', 'Song.txt']],
    ['Song.mp3', ['Song.txt', 'song.txt']],
    ['Song.mp3', ['.lrc', 'Song', 'Song.lyrics', 'Song.mp3']],
    ['Café.flac', ['Café.lrc']],
    ['noext', ['noext.lrc', 'noext.txt']],
    ['.hidden', ['.hidden.lrc']],
    ['İz.opus', ['iz.lrc', 'İz.lrc']],
  ];
  const siblings = FOLDERS.map(([song, names]) => ({ song, files: names, chosen: local.siblingFor(song, names.map((n) => file(n)))?.name ?? null }));

  const L = (synced, plain) => ({ synced, plain });
  const words = L('[00:01.00]a', null);
  const other = L(null, 'b');
  const SETTLE = [
    [null, null],
    [null, { lyrics: words, source: 'file' }],
    [{ lyrics: words, source: 'manual' }, { lyrics: other, source: 'lrc' }],
    [{ lyrics: words, source: 'manual' }, null],
    [{ lyrics: words, source: 'file' }, { lyrics: words, source: 'file' }],
    [{ lyrics: words, source: 'file' }, { lyrics: words, source: 'lrc' }],
    [{ lyrics: words, source: 'lrc' }, { lyrics: other, source: 'lrc' }],
    [{ lyrics: words, source: 'lookup' }, { lyrics: words, source: 'file' }],
    [{ lyrics: words, source: 'file' }, null],
    [{ lyrics: words, source: 'lrc' }, null],
    [{ lyrics: words, source: 'lookup' }, null],
  ];
  const settled = SETTLE.map(([kept, found]) => ({ kept, found, settled: local.settle(kept, found) }));

  const RAW_FOLDERS = [null, '', 'not json', '{}', '[]', '[{"uri":"a","label":"A"},{"uri":"a"},{"uri":""},5,null,{"uri":"b"},{"uri":"c","label":""},{"label":"x"}]'];
  RAW_FOLDERS.push('[{"uri":"file:///home/k/M%C3%BCzik/","label":"~/Müzik \\"Ü\\" / €"},{"label":"no uri","uri":"/abs/path"}]');
  // Read, and written back as the setting keeps them (writeFolders).
  const folders = RAW_FOLDERS.map((raw) => ({ raw, folders: local.readFolders(raw), written: local.writeFolders(local.readFolders(raw)) }));

  const utf16le = (text) => [0xff, 0xfe, ...[...text].flatMap((c) => [c.charCodeAt(0) & 0xff, c.charCodeAt(0) >> 8])];
  const utf16be = (text) => [0xfe, 0xff, ...[...text].flatMap((c) => [c.charCodeAt(0) >> 8, c.charCodeAt(0) & 0xff])];
  const bare = (bytes) => bytes.slice(2);
  const utf8 = (text) => [...Buffer.from(text, 'utf8')];
  const BYTES = [
    [0xef, 0xbb, 0xbf, ...utf8('[00:01.00]Şarkı\n')],
    utf8('[00:01.00]Ünlü — söz\n'),
    utf16le('[00:01.00]Ça va\r\n'),
    utf16be('[00:01.00]Ça va\r\n'),
    bare(utf16le('[00:01.00]plain ascii words\n')),
    bare(utf16be('[00:01.00]plain ascii words\n')),
    [...utf8('caf'), 0xe9, 0x20, 0x93, ...utf8('quoted'), 0x94, 0x20, 0x80],
    [...utf8('[00:01.00]'), 0xc4, 0xe3, 0xba, 0xc3, 0xca, 0xc0, 0xbd, 0xe7, 0x0a],
    [...utf8('words'), 0x01, ...utf8('more')],
    [...utf8('ends in nothing'), 0x00, 0x00],
    [0xc0, 0x80, 0x41],
    [0xed, 0xa0, 0x80],
    [0xf4, 0x90, 0x80, 0x80],
    [0xe2, 0x82],
    utf8('tab\tand\fform'),
    [],
    [0x41, 0x00],
  ];
  const decoded = BYTES.map((bytes) => ({ bytes, text: decodeLyricsFile(Uint8Array.from(bytes)) }));

  const OFFSETS = ['1,5', '-0.25', '+2', '.5', '5.', '', ' ', 'abc', '0x10', '1e3', '61', '-75', '1.234', '0.005', '-0.005', '0.015', '1,5,0', ' 2 ', '+-1', '-.5'];
  const offsets = OFFSETS.map((text) => [text, parseOffsetMs(text)]);

  const candidate = (id, durationSec, synced) => ({ id, title: `t${id}`, artist: 'a', album: null, durationSec, synced, lyrics: { plain: 'p', synced: synced ? '[00:01.00]s' : null } });
  const CANDIDATES = [candidate(1, 100, false), candidate(2, 240, false), candidate(3, 238, true), candidate(4, null, true), candidate(5, 244.5, true), candidate(6, 236, false), candidate(7, 300, true)];
  const ranked = [240, null, 0, 300].map((duration) => ({
    duration,
    order: lrclib.rankCandidates(CANDIDATES, duration).map((c) => c.id),
    same: CANDIDATES.map((c) => lrclib.sameLength(c, duration)),
  }));

  // LRCLIB as a table of answers: the first rule whose endpoint and parameters agree with what
  // was asked answers it; anything else is a 404 from /get and nothing found from /search.
  const record = (fields) => ({ id: 1, trackName: 'A Made Up Song', artistName: 'Nobody Real', albumName: null, duration: 200, instrumental: false, plainLyrics: null, syncedLyrics: null, ...fields });
  const TIMED = '[00:01.00]One made up line\n[00:03.00]Another';
  const FETCHES = [
    { name: 'exact', track: { title: 'A Made Up Song', artist: 'Nobody Real', album: 'Some Record', durationSec: 200.4 },
      rules: [{ path: 'get', when: { album_name: 'Some Record', duration: '200' }, body: record({ syncedLyrics: TIMED, plainLyrics: 'One made up line\nAnother' }) }] },
    { name: 'no album', track: { title: 'A Made Up Song', artist: 'Nobody Real', album: 'Wrong Record', durationSec: 199.5 },
      rules: [{ path: 'get', when: { album_name: 'Wrong Record' }, status: 404 }, { path: 'get', when: { duration: '200' }, body: record({ plainLyrics: 'Plain only' }) }] },
    { name: 'packaging', track: { title: 'Nobody Real - A Made Up Song (Official Video)', artist: 'Nobody Real', album: null, durationSec: 210 },
      rules: [
        { path: 'get', body: record({ instrumental: true }) },
        { path: 'search', body: [
          record({ id: 2, duration: 230, plainLyrics: 'too long' }),
          record({ id: 3, duration: null, plainLyrics: 'no length' }),
          record({ id: 4, duration: 211, trackName: 'Something Else Entirely', plainLyrics: 'other song' }),
          record({ id: 5, duration: 208, instrumental: true }),
          record({ id: 6, duration: 212.5, plainLyrics: 'the words', syncedLyrics: 'not timed at all' }),
        ] },
      ] },
    { name: 'named in the title', track: { title: 'Nobody Real - Another Made Up Song', artist: null, album: null, durationSec: 180 },
      rules: [{ path: 'get', when: { artist_name: 'Nobody Real', track_name: 'Another Made Up Song' }, body: record({ syncedLyrics: TIMED }) }] },
    { name: 'no artist at all', track: { title: 'Lonely Made Up Title', artist: null, album: null, durationSec: null },
      rules: [{ path: 'search', body: [record({ trackName: 'Lonely Made Up Title', artistName: 'Whoever', duration: 99, plainLyrics: 'found by name' })] }] },
    { name: 'nothing to narrow by', track: { title: 'Bare Song', artist: 'Bare Artist', album: null, durationSec: null }, rules: [] },
    { name: 'empty record', track: { title: 'Gaps', artist: 'Nobody Real', album: 'R', durationSec: 100 },
      rules: [{ path: 'get', when: { album_name: 'R' }, body: record({}) }, { path: 'get', body: record({ plainLyrics: 'second entry' }) }] },
    { name: 'unreachable', track: { title: 'Offline Song', artist: 'Nobody Real', album: null, durationSec: 100 },
      rules: [{ path: 'get', fail: 'network' }] },
    { name: 'server error', track: { title: 'Broken Song', artist: 'Nobody Real', album: null, durationSec: 100 },
      rules: [{ path: 'get', status: 500 }] },
    { name: 'unicode', track: { title: 'Şarkı & Söz / 歌 (Live)', artist: 'Sanatçı+Co', album: 'Albüm?', durationSec: 61 }, rules: [] },
  ];
  const answer = (rules, url) => {
    const parsed = new URL(url);
    const path = parsed.pathname.endsWith('/search') ? 'search' : 'get';
    const rule = rules.find((r) => r.path === path && Object.entries(r.when ?? {}).every(([k, v]) => parsed.searchParams.get(k) === v));
    if (!rule) return path === 'get' ? { status: 404 } : { body: [] };
    return rule;
  };
  const fetches = [];
  for (const scenario of FETCHES) {
    const asked = stubFetch((url) => answer(scenario.rules, url));
    let outcome;
    try {
      outcome = { found: await withoutWaiting(() => lrclib.fetchLyrics(scenario.track)) };
    } catch (error) {
      outcome = { failed: (await import(`${android}/src/lib/metadata/http.ts`)).isNetworkError(error) ? 'unreachable' : 'other' };
    }
    fetches.push({ ...scenario, asked: [...asked], ...outcome });
  }

  // A search typed by hand on a song's Lyrics tab (findLyricsCandidates): everything LRCLIB has
  // for it, nothing ruled out by its length, an instrumental or an empty entry left out.
  const SEARCHES = [
    { query: '  Nobody Real Made Up  ', rules: [{ path: 'search', when: { q: 'Nobody Real Made Up' }, body: [
      record({ id: 11, duration: 200, albumName: 'Some Record', syncedLyrics: TIMED, plainLyrics: 'One made up line\nAnother' }),
      record({ id: 12, instrumental: true, plainLyrics: 'hummed' }),
      record({ id: 13, duration: null, trackName: 'Made Up (Live)', plainLyrics: 'only plain' }),
      record({ id: 14 }),
      record({ id: 15, duration: 238.5, artistName: 'Somebody Else', syncedLyrics: 'not timed at all', plainLyrics: 'plain beside' }),
      record({ id: 16, duration: 199.6, syncedLyrics: TIMED }),
    ] }] },
    { query: '   ', rules: [] },
    { query: 'Şarkı & Söz / 歌', rules: [] },
    { query: 'Offline', rules: [{ path: 'search', fail: 'network' }] },
    { query: 'Broken', rules: [{ path: 'search', status: 500 }] },
  ];
  const searches = [];
  for (const scenario of SEARCHES) {
    const asked = stubFetch((url) => answer(scenario.rules, url));
    let outcome;
    try {
      outcome = { found: await withoutWaiting(() => lrclib.findLyricsCandidates(scenario.query)) };
    } catch (error) {
      outcome = { failed: (await import(`${android}/src/lib/metadata/http.ts`)).isNetworkError(error) ? 'unreachable' : 'other' };
    }
    searches.push({ ...scenario, asked: [...asked], ...outcome });
  }

  // The names the lookup asks by (lrclib.ts songOf and named, through metadata/), over titles
  // that try them.
  const TITLES = [
    'Numb Official Video (Live)', 'Video Games (Remix)', 'Lyrics (Acoustic)', 'The Monster (Explicit) [Official Video]',
    'Yetmez (Official Video)', 'Shatter Me (Official Music Video)', 'Snake Eyes [Monstercat Release]', 'Kingslayer (Lyric Video)',
    'Stan (Long Version)', 'Hikaru Nara (TV Size)', 'Numb (Live)', '(Official Video)', 'Numb - Official Audio', 'Numb | Lyrics',
    'Numb Official Music Video', 'Berzerk (Official) (Explicit)', 'Lemon 【MV】', 'Dernière Danse (Clip Officiel)',
    'Gülümse (Resmi Video)', 'Yalnızlık (Şarkı Sözleri)', 'Numb (Official Live Video)', 'Zitti E Buoni (Official Video – Sanremo 2021 Winners)',
    'Video Games', 'Music', 'Video Killed the Radio Star', 'Lose Yourself - Live', '『Lemon』- Kenshi Yonezu', 'Song (Official Live Video)',
    'Ashley\'s Song with lyrics (Super Smash Bros. Version)', '「chase」MUSIC VIDEO', 'Akuma no Ko M/V', 'Kaikai Kitan [Kan/Rom/Eng]',
    '＜ノラガミARAGOTO＞OPテーマ THE ORAL CIGARETTES「狂乱 Hey Kids!!」', 'Unravel 歌詞付き', 'Gurenge (TVアニメ「鬼滅の刃」オープニングテーマ)',
    'Love The Way You Lie ft. Rihanna', 'The Monster (feat. Rihanna)', 'Eminem ft. Rihanna - The Monster (Explicit) [Official Video]',
    'Eminem - Stan (Long Version) ft. Dido', 'Atiye feat. İskender Paydaş - Yetmez (Official Video)',
    '[DnB] - Feint - Snake Eyes (feat. CoMa) [Monstercat Release]', 'September', '???', '【Ado】ルル (RuLe)', 'YOASOBI「勇者」',
    '和楽器バンド / 千本桜', '青のすみか / キタニタツヤ - Where Our Blue Is / Tatsuya Kitani', 'Hologram (ホログラム)', 'Kyomu Densen - 凶夢伝染',
    'アイナ・ジ・エンド 革命道中 - On The Way', '『Lemon』 - Kenshi Yonezu', '緑黄色社会『花になって』 Official Video / Ryokuoushoku Shakai – Be a flower',
    'Ai Higuchi - Akuma no Ko', 'Hikaru Nara - TV Size', 'AC - DC - Thunderstruck', 'Numb  -  Video', 'Something ／ Official Video',
    'Song x Other — Official Lyric Video', 'Tune [HD] [Lyrics]', 'Mix (2011 Remaster)', 'Title 4K', 'Title MV', 'Title Video Official',
  ];
  const ARTISTS = [null, 'Eminem', 'Ai Higuchi', 'AC - DC', 'Nobody Real', 'Hikaru Nara'];
  const names = TITLES.map((title) => ({
    title,
    packaged: withoutPackaging(title),
    featured: featuredIn(title),
    identity: (({ artist, title: named }) => ({ artist, title: named }))(identify({ title, artist: null })),
    bare: ARTISTS.map((artist) => bareTitle(title, artist)),
  }));
    const MATCHES = [
    ['Nobody Real A Made Up Song', { title: 'A Made Up Song', artist: 'Nobody Real' }],
    ['Nobody Real A Made Up Song', { title: 'A Made Up Song (Live)', artist: 'Nobody Real' }],
    ['Nobody Real A Made Up Song Live', { title: 'A Made Up Song (Live)', artist: 'Nobody Real' }],
    ['Shakra song', { title: 'Shakra', artist: 'Someone' }],
    ['Yousei Teikoku Filament', { title: 'Teikoku', artist: 'Yousei Teikoku' }],
    ['Iron Maiden Iron Maiden', { title: 'Iron Maiden', artist: 'Iron Maiden' }],
    ['妖精帝國 歌', { title: '妖精帝國' }],
    ['妖精帝國', { title: '妖精帝國 歌' }],
    ['妖精帝國', { title: '全然違う' }],
    ['Sonic theme', { title: 'Sonic', artist: 'Sega' }],
    ['Şımarık Tarkan', { title: 'Simarik', artist: 'Tarkan' }],
    ['ab cd', { title: 'ab cd' }],
    ['Gothic Lolita Agitator Yousei Teikoku', { title: 'Gothic Lolita Agitator', artist: 'Yousei Teikoku', album: 'Gothic' }],
    ['', { title: '' }],
  ];
  const matches = MATCHES.map(([query, candidate]) => ({ query, candidate, score: matchScore(query, candidate) }));

  write('lyrics.json', { parsed, texts, sylt, embedded, siblings, settled, folders, decoded, offsets, ranked, fetches, searches, names, matches }, 'data');
}

// The words translated, and a tape's captions in their place (src/lib/lyrics: identify, languages,
// segments, partners, target; src/lib/tapes/transcript.ts; src/lyrics/translate, src/tapes/captions):
// `franc`, which tells what language words are in, its trigrams and its scripts as the code
// points each takes (franc.json, read whole by the port), and the phone's own answers about
// made-up words, verses from its own tests, for the desktop's port to be held to (translate-tests.json).
await exportTranslation();

async function exportTranslation() {
  const lyricsLib = `${android}/src/lib/lyrics`;
  const { franc } = await import(`${android}/node_modules/franc/index.js`);
  const { data } = await import(`${android}/node_modules/franc/data.js`);
  const { expressions } = await import(`${android}/node_modules/franc/expressions.js`);
  const { identifyLanguage } = await import(`${lyricsLib}/identify.ts`);
  const { LANGUAGE_OF_GUESS, languageOf } = await import(`${lyricsLib}/languages.ts`);
  const segments = await import(`${lyricsLib}/segments.ts`);
  const { partnersByTime, partnersByOrder } = await import(`${lyricsLib}/partners.ts`);
  const target = await import(`${lyricsLib}/target.ts`);
  const transcript = await import(`${android}/src/lib/tapes/transcript.ts`);

  // Each script's expression as the code points it takes, in runs: every one of franc's is a
  // set of single code points (a class, or a surrogate pair standing for one), so a run of
  // them counts what a match would. Asked of each code point, without the `g` that keeps state.
  const ranges = (expression) => {
    const one = new RegExp(`^(?:${expression.source})$`, expression.flags.replace('g', ''));
    const runs = [];
    let start = -1;
    for (let point = 0; point <= 0x110000; point += 1) {
      const takes = point < 0x110000 && !(point >= 0xd800 && point <= 0xdfff) && one.test(String.fromCodePoint(point));
      if (takes && start < 0) start = point;
      if (!takes && start >= 0) {
        runs.push([start, point - 1]);
        start = -1;
      }
    }
    return runs;
  };
  // In franc's own order, which decides between equals.
  const scripts = Object.entries(expressions).map(([name, expression]) => [name, ranges(expression)]);
  const models = Object.entries(data).map(([script, languages]) => [script, Object.entries(languages)]);
  write('franc.json', { scripts, models }, 'data', true);

  const VERSES = [
    'Yine de düşüyor kar\nKalbim senin için atıyor\nGece bitmeden dön bana\nSeni burada bekliyorum hâlâ',
    'Der Himmel ist grau und die Straßen sind leer\nIch warte auf dich an der alten Brücke\nDie Lichter der Stadt gehen langsam aus',
    'La vida es un sueño que nunca termina\nCamino sin rumbo por calles vacías\nY el viento me habla de lo que perdí',
    "Le ciel est gris et la ville s'endort\nJe marche seul le long de la rivière\nEt je pense encore à ce que tu m'as dit",
    'Я помню чудное мгновенье\nПередо мной явилась ты\nКак мимолётное виденье',
    '君の名前を呼んでみる\n夜の街に響く声\n明日もきっと晴れるだろう',
    '오늘 밤 하늘을 바라보며\n너의 이름을 불러본다\n내일은 맑을 거야',
    'Ο ουρανός είναι γκρίζος απόψε\nΠερπατάω μόνος στους δρόμους\nΚαι σκέφτομαι όσα μου είπες',
    'oh oh',
    'La mondo estas bela kaj la vivo estas mallonga sed ni kantas',
    '今天天气很好我们去哪里都可以',
    '今天天氣很好我們去哪裡都可以',
    'I keep on running through the night\nNobody told me it would be this hard\nBut I will find my way back home to you',
    'Il cielo è grigio e la città dorme\nCammino da solo lungo il fiume\nE penso ancora a quello che mi hai detto',
    'O céu está cinzento e a cidade dorme\nCaminho sozinho ao longo do rio\nE penso ainda no que me disseste',
    'Niebo jest szare a miasto zasypia\nIdę sam wzdłuż rzeki\nI wciąż myślę o tym co mi powiedziałaś',
    'Himlen er grå og byen sover\nJeg går alene langs floden\nOg jeg tænker stadig på det du sagde',
    'De lucht is grijs en de stad slaapt\nIk loop alleen langs de rivier\nEn ik denk nog steeds aan wat je zei',
    'Небо сіре і місто засинає\nЯ йду сам уздовж річки\nІ досі думаю про те що ти сказала',
    'السماء رمادية والمدينة نائمة\nأمشي وحدي على طول النهر',
    'השמיים אפורים והעיר ישנה\nאני הולך לבד לאורך הנהר',
    'ท้องฟ้าเป็นสีเทาและเมืองกำลังหลับ\nฉันเดินคนเดียวริมแม่น้ำ',
    'आसमान धूसर है और शहर सो रहा है\nमैं अकेला नदी के किनारे चलता हूँ',
    '1234567890 !!! ???',
    '',
    'short',
    '𠀀𠀁𠀂 漢字の歌 𠀃',
    'Ｆｕｌｌ ｗｉｄｔｈ ｌｅｔｔｅｒｓ ａｒｅ ｓｔｉｌｌ ｌｅｔｔｅｒｓ',
    'ŒUVRE ÉTÉ İSTANBUL ΣΊΣΥΦΟΣ',
  ];
  const identified = VERSES.map((text) => ({ text, franc: franc(text), language: identifyLanguage(text) }));
  const guesses = [['cmn', '今天天氣'], ['cmn', '今天天气'], ['tur', 'x'], ['epo', 'x'], ['eng', 'x']].map(([guess, text]) => ({
    guess, text, language: languageOf(guess, text),
  }));

  // The phone's own tests' verses (segments.test.ts, partners.test.ts).
  const JAPANESE = ['君の名前を呼んでみる', '夜の街に響く声', '明日もきっと晴れるだろう', '遠く離れていても'];
  const ENGLISH = ['I keep on running through the night', 'Nobody told me it would be this hard', 'But I will find my way back home to you', 'Hold on to every word you said to me', 'The city lights are fading out behind us now'];
  const ROMAJI_VERSE = ['Kimi no namae wo yonde miru', 'Yoru no machi ni hibiku koe', 'Ashita mo kitto hareru darou', 'Tooku hanarete ite mo', 'Boku wa koko de matte iru yo'];
  const SONGS = [
    JAPANESE,
    [JAPANESE[0], JAPANESE[1], ...ENGLISH, JAPANESE[2], JAPANESE[3]],
    [...ENGLISH, ...ENGLISH, ...ENGLISH, ...JAPANESE],
    [...JAPANESE, '愛してる baby tonight'],
    [...JAPANESE, 'oh baby', 'la la la'],
    [...ROMAJI_VERSE, ...ROMAJI_VERSE],
    [...ROMAJI_VERSE, '', 'I keep on running through the night', ...ROMAJI_VERSE],
    ['', '♪', '...', ...ENGLISH, '', '♪'],
    ['오늘 밤 하늘을 바라보며', '너의 이름을 불러본다', ...ENGLISH],
    ['Yine de düşüyor kar', 'Kalbim senin için atıyor', 'Gece bitmeden dön bana', 'Seni burada bekliyorum hâlâ', 'Oh baby baby'],
    ['Ο ουρανός είναι γκρίζος απόψε', 'Περπατάω μόνος στους δρόμους', ...ENGLISH, 'אני הולך'],
    [],
    ['', ''],
  ];
  const segmented = SONGS.map((lines) => ({ lines, segments: segments.segmentsOf(lines) }));
  const ROMAJI_TEXTS = [
    ROMAJI_VERSE.join('\n'),
    ENGLISH.join('\n'),
    'Selamat pagi apa kabar saya baik terima kasih banyak sekali hari ini',
    'la la la la la la la la la la la la',
    'Aloha mai kakou e na hoa aloha mai kakou nui loa',
    'Kimi no koe ga kikoeru\nboku wa matte iru\nsora no iro ga kawaru made zutto',
    "Shitte iru kitto kimi wa tatta hitotsu no koto dake nani mo nai n'da yo ne",
    'Ōkii sora no shita de kimi to boku wa kyō mo aruite iru dake',
  ];
  const romaji = ROMAJI_TEXTS.map((text) => ({ text, romaji: segments.looksLikeRomaji(text) }));
  const japanese = ['君の名前を呼んでみる', 'きみのなまえをよんでみる よるのまち', 'カタカナ', '中文没有假名的句子很长很长', ''].map((text) => ({
    text, written: segments.isWrittenJapanese(text),
  }));

  const PAIRED_LINES = ['Kimi no namae wo yonde miru', 'Yoru no machi ni hibiku koe', '', 'Ashita mo kitto hareru darou'];
  const TIMES = [12.3, 15.6, 19, 22.4];
  const OTHER = [{ at: 12.1, text: '君の名前を呼んでみる' }, { at: 15.9, text: '夜の街に響く声' }, { at: 22.0, text: '明日もきっと晴れるだろう' }];
  const byTime = [
    { lines: PAIRED_LINES, times: TIMES, other: OTHER },
    { lines: [...PAIRED_LINES, 'Tooku hanarete ite mo'], times: [...TIMES, 40], other: OTHER },
    { lines: PAIRED_LINES, times: TIMES, other: [{ at: 11.2, text: '遠い' }, { at: 12.4, text: '近い' }, ...OTHER.slice(1)] },
    { lines: PAIRED_LINES, times: TIMES, other: [{ at: 50, text: 'far' }, { at: 60, text: 'away' }] },
    { lines: PAIRED_LINES, times: [1, 2], other: OTHER },
    { lines: ['', ''], times: [1, 2], other: OTHER },
    { lines: PAIRED_LINES, times: TIMES, other: [{ at: 12.3, text: '  ' }, ...OTHER] },
  ].map((one) => ({ ...one, partners: partnersByTime(one.lines, one.times, one.other) }));
  const byOrder = [
    { lines: PAIRED_LINES, other: ['一', '', '二', '三'] },
    { lines: PAIRED_LINES, other: ['一', '二'] },
    { lines: ['', ''], other: [] },
    { lines: ['a', '', 'b'], other: ['  ', 'x', 'y'] },
  ].map((one) => ({ ...one, partners: partnersByOrder(one.lines, one.other) }));

  const targetsFrom = [null, '', 'tr', 'zh-Hans', 'is', 'tur', 'en', 'zh-Hant', 'pt'].map((stored) => ({ stored, target: target.targetFrom(stored) }));

  const stamps = [0, 0.16, 0.004, 0.005, 59.999, 83.5, 3725.04, -3, 6000.123].map((seconds) => [seconds, transcript.stampOf(seconds)]);
  const captions = [
    [{ startSec: 1, text: 'Merhaba' }, { startSec: 2, text: ' ' }, { startSec: 3.25, text: 'Nasılsın' }],
    [],
    [{ startSec: 0.5, text: '  spaced out  ' }, { startSec: 61.125, text: 'a minute on' }],
  ].map((lines) => ({ lines, lyrics: transcript.asLyrics(lines) }));

  // The tables the port reads as it runs, apart from the answers its tests read.
  write('translate.json', {
    languageOfGuess: LANGUAGE_OF_GUESS,
    targets: target.TARGETS,
    defaultTarget: target.DEFAULT_TARGET,
    romajiTag: segments.ROMAJI,
  }, 'data');
  write('translate-tests.json', { identified, guesses, segmented, romaji, japanese, byTime, byOrder, targetsFrom, stamps, captions }, 'data');

  // What the translation and the captions say, and the list of languages to translate into named
  // in the language in use, in the phone's own order for it (namedTargets, its collator).
  WORDS_OF.translate = (t) => {
    const { id } = LANGUAGES.find((language) => language.strings === t);
    return {
      translating: t.lyrics.translating,
      notes: t.lyrics.translation,
      button: t.player.sheet.translateLyrics,
      transcript: t.player.transcript,
      target: t.settings.lyricsLanguage,
      targets: target.namedTargets(t.languages, id),
    };
  };
}

// A song's details (src/app/…/details.tsx, components/details, lib/metadata): the phone's own
// lookups of made-up songs from MusicBrainz and Apple, played by a table of answers both sides
// read, what a lookup's genres and tags come to, what the boxes show and what Save keeps, and
// the words of the page. For the desktop's port (src/details) to be held to. Nothing in it is
// anybody's song: the names are made up here, the answers written here.
await exportDetails();

async function exportDetails() {
  const meta = `${android}/src/lib/metadata`;
  const { MUSICBRAINZ_GENRES } = await import(`${meta}/data/genre-vocabulary.ts`);
  const { rankGenres, fromItunesGenre } = await import(`${meta}/genres.ts`);
  const single = await import(`${meta}/single.ts`);
  const musicbrainz = await import(`${meta}/musicbrainz.ts`);
  const itunes = await import(`${meta}/itunes.ts`);
  const { fieldsOf, manualEntry, sharedFields, sharedPlaceholder, fieldsSet, sharedEditEntry, SHARED_FIELDS, CLEARS } = await import(`${meta}/edit.ts`);
  const enriched = await import(`${android}/src/lib/media/enriched.ts`);
  const { versionWordsOf } = await import(`${android}/src/lib/library/copies.ts`);
  const { withoutBrackets } = await import(`${meta}/credit.ts`);
  const plan = await import(`${android}/src/lib/filetags/plan.ts`);
  const { stubFetch, withoutWaiting, track } = await import(`${meta}/__tests__/support.ts`);
  const { isNetworkError, isThrottle, statusOf } = await import(`${meta}/http.ts`);

  // The genres a lookup's labels are held to, which the desktop reads as the phone bundles them.
  const RANKED = [
    [[{ name: 'Rock', count: 3 }, { name: 'female vocals', count: 9 }], [{ name: 'rock', count: 1 }, { name: 'Pop', count: 5 }]],
    [undefined, [{ name: 'dark wave', count: 0 }], [{ name: 'gothic rock', count: 2 }, { name: 'darkwave', count: 1 }]],
    [[{ name: 'jazz', count: 2 }, { name: 'soul', count: 2 }], [], [{ name: 'funk', count: 6 }]],
    [[{ name: 'Seen Live', count: 4 }]],
    [[{ name: 'pop', count: 1 }, { name: 'rock', count: 1 }, { name: 'j-pop', count: 1 }]],
    [[{ name: 'İndie Rock', count: 2 }], [{ name: 'indie rock', count: 1 }, { name: 'electronic', count: 3 }]],
  ];
  const ranked = RANKED.map((sources) => ({ sources: sources.map((s) => s ?? null), genres: rankGenres(...sources) }));
  const LABELS = ['Hip-Hop/Rap', 'Alternative', 'Singer/Songwriter', 'Türkçe Pop', 'Rock', 'Pop/Rock', 'Anime', 'Soundtrack', 'R&B/Soul', 'Electronica', 'Dance/Electronic', 'J-Pop', ' JAZZ ', 'Halk Müziği'];
  const itunesGenres = LABELS.map((label) => ({ label, genres: fromItunesGenre(label) }));
  const T = (tag, source) => ({ tag, source });
  const LOOKUP_TAGS = [
    [[T('mine', 'manual'), T('rock', 'musicbrainz'), T('pop', 'itunes')], { tags: ['Rock', 'Indie Rock', 'mine', '  '], source: 'musicbrainz' }],
    [[], { tags: ['hip hop'], source: 'itunes' }],
    [[T('rock', 'manual')], { tags: ['ROCK', 'rock', 'İstanbul'], source: 'musicbrainz' }],
  ];
  const lookupTags = LOOKUP_TAGS.map(([current, found]) => ({ current, found, tags: single.withLookupTags(current, found) }));

  // What the boxes take: a year from the phonograph to next year, a place from one up.
  const NOW = new Date(2026, 11, 4);
  const TYPED = ['2019', ' 1877 ', '1876', '2027', '2028', '19', 'abcd', '', '0', '1', '01', '999', '1000', '3.5', '-2', '٢٠١٩', '２０１９'];
  const typed = TYPED.map((text) => ({ text, year: single.typedYear(text, NOW), place: single.typedPlace(text) }));
  const versions = ['Song (Live)', 'Song (Album Version)', 'Song [Acoustic] (Official Video)', 'Song (2011 Remastered Version)', 'Song (Piano Session)', 'Song【Remix】', 'Song (from the series Arcane)', 'Plain Song']
    .map((title) => ({ title, words: versionWordsOf(title), bare: withoutBrackets(title) }));

  // What a song is shown as, from its file and the row kept for it, and what Save keeps.
  const SONG = (fields) => track({ id: 'desktop:1', filename: 'Song.mp3', folder: 'Music/Jukebox/', albumArtist: null, ...fields });
  const ROW = (fields) => ({
    trackId: 'desktop:1', status: 'matched', source: 'itunes', title: null, artist: null, album: null, albumArtist: null, genre: null, year: null,
    artworkUrl: null, trackNumber: null, discNumber: null, coverRemovedAt: null, latinTitle: null, latinArtist: null, nativeTitle: null, nativeArtist: null, ...fields,
  });
  const SHOWN = [
    [SONG({ title: 'Paper Lanterns', artist: 'Nobody Real', album: 'Night Shapes', trackNumber: 3 }), null],
    [SONG({ title: 'Nobody Real - Paper Lanterns (Official Video)', artist: 'Nobody Real' }), ROW({ title: 'Paper Lanterns', artist: 'Somebody Else', album: 'Night Shapes', albumArtist: 'Nobody Real', year: 2019, trackNumber: 3, discNumber: 1 })],
    [SONG({ title: 'Paper Lanterns', artist: null, album: 'Compilation', albumArtist: null }), ROW({ title: 'Paper Lanterns (Cover)', artist: 'Nobody Real', album: 'Night Shapes', albumArtist: 'Nobody Real' })],
    [SONG({ title: 'Paper Lanterns', artist: 'Nobody Real', album: null }), ROW({ album: 'Night Shapes', albumArtist: 'Nobody Real', year: 2001 })],
    [SONG({ title: 'Old', artist: 'Nobody Real', album: 'File Record', albumArtist: 'Wrong Person', trackNumber: 7 }), ROW({ status: 'manual', source: 'manual', title: 'New', artist: 'Typed Artist', album: '', albumArtist: '', year: 1999, trackNumber: null })],
    [SONG({ title: 'Old', artist: 'Nobody Real', album: 'File Record' }), ROW({ status: 'not_found', source: null, title: 'Ignored', year: 1990 })],
    [SONG({ title: 'Hoshi no Uta', artist: 'Made Up Band' }), ROW({ title: 'Hoshi no Uta', nativeTitle: '星の歌', latinTitle: 'Hoshi no Uta', nativeArtist: 'メイドアップバンド', latinArtist: 'Made Up Band' })],
    [SONG({ title: '星の歌', artist: 'メイドアップバンド' }), ROW({ title: '星の歌', nativeTitle: '星の歌', latinTitle: 'Hoshi no Uta', nativeArtist: 'メイドアップバンド', latinArtist: 'Made Up Band' })],
    [SONG({ title: 'paper lanterns', artist: 'Nobody Real', album: 'night shapes' }), ROW({ title: 'Paper Lanterns', album: 'Night Shapes', albumArtist: 'Nobody Real' })],
  ];
  const shown = SHOWN.map(([song, row]) => ({
    song,
    row,
    latin: { title: enriched.titleShown(song, row), artist: enriched.artistShown(song, row), album: enriched.albumShown(song, row), albumArtist: enriched.albumArtistShown(song, row) },
    original: { title: enriched.titleShown(song, row, 'original'), artist: enriched.artistShown(song, row, 'original') },
    fields: fieldsOf(song, row),
  }));
  const EDITS = [
    [SHOWN[0][0], null, { title: ' Paper Lanterns ', artist: 'Nobody Real', albumArtist: '', album: 'Night Shapes', year: '2019', trackNumber: '3', discNumber: '' }, 'rock'],
    [SHOWN[4][0], SHOWN[4][1], { title: '', artist: '  ', albumArtist: '', album: '', year: 'soon', trackNumber: '0', discNumber: '2' }, null],
    [SHOWN[1][0], ROW({ genre: 'pop', artworkUrl: 'file:///covers/a.jpg', coverRemovedAt: 5 }), { title: 'X', artist: 'Y', albumArtist: 'Z', album: 'W', year: '1877', trackNumber: '12', discNumber: '1' }, null],
  ];
  const edits = EDITS.map(([song, kept, fields, genre]) => ({ song, kept, fields, genre, entry: manualEntry(song, kept, fields, genre) }));

  // Several songs edited at once (SelectionActions' EditForm, metadata/edit.ts): what each box
  // says over a run of songs (sharedFields, its faint words sharedPlaceholder), which fields an
  // edit sets or clears (fieldsSet), and the row each song is saved as (sharedEditEntry).
  const RUNS = [
    [[SHOWN[0], SHOWN[8]], 'two of one record'],
    [[SHOWN[0], SHOWN[3], SHOWN[4]], 'three that differ'],
    [[SHOWN[5]], 'one with nothing found'],
    [[SHOWN[4]], 'one edited by hand'],
    [[[SONG({ title: 'A', artist: ' ', album: null }), null], [SONG({ title: 'B', artist: null, album: '  ' }), null]], 'empty on all'],
  ];
  const SHARED_EDITS = [
    {},
    { artist: '  ' },
    { artist: ' New Artist ', year: '1999' },
    { album: 'Together', albumArtist: 'Various Artists' },
    { album: 'Typed but cleared', cleared: ['album'] },
    { cleared: ['artist', 'albumArtist', 'year'] },
    { year: 'soon' },
  ];
  const shared = {
    fields: SHARED_FIELDS,
    clears: CLEARS,
    runs: RUNS.map(([pairs, name]) => {
      // Each song of a run its own id, as the library has them.
      const ided = pairs.map(([one], at) => ({ ...one, id: `desktop:${at + 1}` }));
      const rowsByNew = new Map(pairs.flatMap(([, row], at) => (row ? [[`desktop:${at + 1}`, { ...row, trackId: `desktop:${at + 1}` }]] : [])));
      const said = sharedFields(ided, rowsByNew);
      return {
        name,
        songs: ided,
        rows: ided.map((one) => rowsByNew.get(one.id) ?? null),
        shared: said,
        placeholders: Object.fromEntries(SHARED_FIELDS.map((field) => [field, sharedPlaceholder(said[field], { keepEach: '{keepEach}', empty: '{empty}' })])),
        edits: SHARED_EDITS.map((edit) => ({
          edit,
          set: fieldsSet(edit),
          entries: ided.map((one) => sharedEditEntry(one, rowsByNew.get(one.id) ?? null, edit, one.id === 'desktop:1' ? 'rock' : null)),
        })),
      };
    }),
  };

  // MusicBrainz and Apple as a table of answers: the first rule whose service, path and words
  // agree with what was asked answers it, as often as it says (`times`), else the next; anything
  // else is an empty answer. `has` is words the address, read back, has in it.
  const record = (id, title, date, groups = [{ id: `g-${id}`, title: 'Night Shapes', 'primary-type': 'Album' }], extra = {}) =>
    ({ id, title, score: 100, 'first-release-date': date, releases: groups.map((group) => ({ 'release-group': group })), ...extra });
  const song = (fields) => ({ trackId: 11, trackName: 'Paper Lanterns', artistName: 'Nobody Real', collectionName: 'Night Shapes', releaseDate: '2020-03-01T08:00:00Z', artworkUrl100: 'https://is1.example/a/100x100bb.jpg', trackNumber: 3, discNumber: 1, primaryGenreName: 'Alternative', ...fields });
  const MB = 'musicbrainz', IT = 'itunes';
  const GENERAL = [
    { name: 'both', track: { title: 'Paper Lanterns', artist: 'Nobody Real', album: 'Night Shapes' }, rules: [
      { service: MB, path: '/recording', body: { recordings: [
        record('r1', 'Paper Lanterns', '2019-05-01'),
        record('r2', 'Paper Lanterns', '2015', [{ id: 'g2', title: 'Best Of', 'primary-type': 'Album', 'secondary-types': ['Compilation'] }]),
        record('r3', 'Paper Lanterns (Live)', '2010'),
        record('r4', 'Something Else', '2001'),
      ] } },
      { service: IT, has: 'country=TR', body: { results: [song({ artistName: 'Another Singer', trackId: 12 }), song({ collectionName: 'Paper Lanterns - Single', trackNumber: 1, trackId: 13 }), song({})] } },
    ] },
    { name: 'apple only, from another storefront', track: { title: 'Glass River', artist: 'Nobody Real', album: null }, rules: [
      { service: IT, has: 'country=US', body: { results: [song({ trackName: 'Glass River', collectionName: 'Glass River - Single', collectionArtistName: 'Various Artists', releaseDate: '2018-01-01', trackNumber: 0, discNumber: undefined, artworkUrl100: undefined })] } },
    ] },
    { name: 'musicbrainz only', track: { title: 'Quiet Engine', artist: 'Nobody Real & The Others', album: null }, rules: [
      { service: MB, path: '/recording', body: { recordings: [record('q1', 'Quiet Engine', 'nope'), record('q2', 'quiet engine', '1998-02', [])] } },
    ] },
    { name: 'nothing', track: { title: 'Nowhere Song', artist: 'Nobody Real', album: null }, rules: [] },
    { name: 'refused, then answered', track: { title: 'Slow Door', artist: 'Nobody Real', album: null }, rules: [
      { service: MB, path: '/recording', status: 503, times: 2 },
      { service: MB, path: '/recording', body: { recordings: [record('s1', 'Slow Door', '2003')] } },
    ] },
    { name: 'refused four times', track: { title: 'Shut Door', artist: 'Nobody Real', album: null }, rules: [
      { service: MB, path: '/recording', status: 503 },
      { service: IT, has: 'country=JP', body: { results: [song({ trackName: 'Shut Door', trackId: 21 })] } },
    ] },
    { name: 'unreachable', track: { title: 'Offline Song', artist: 'Nobody Real', album: null }, rules: [
      { service: MB, fail: 'network' }, { service: IT, fail: 'network' },
    ] },
    { name: 'apple throttled', track: { title: 'Busy Line', artist: 'Nobody Real', album: null }, rules: [
      { service: IT, status: 403 },
      { service: MB, path: '/recording', body: { recordings: [record('b1', 'Busy Line', '2011')] } },
    ] },
    { name: 'a download\'s name', track: { title: 'Nobody Real - Paper Boats (Official Video)', artist: null, album: null }, rules: [
      { service: IT, has: 'country=TR', body: { results: [song({ trackName: 'Paper Boats', collectionName: 'Harbour', trackId: 31 })] } },
      { service: MB, path: '/recording', has: 'Paper Boats', body: { recordings: [record('p1', 'Paper Boats', '2012')] } },
    ] },
    { name: 'two writings', track: { title: 'Hoshi no Uta', artist: 'Made Up Band', album: null }, rules: [
      { service: IT, has: 'lookup', body: { results: [{ trackId: 77, trackName: '星の歌', artistName: 'メイドアップバンド' }] } },
      { service: IT, has: 'country=TR', body: { results: [song({ trackName: 'Hoshi no Uta', artistName: 'Made Up Band', collectionName: 'Stars', primaryGenreName: 'J-Pop', trackId: 77 })] } },
    ] },
    { name: 'a version not asked for', track: { title: 'Paper Lanterns', artist: 'Nobody Real', album: null }, rules: [
      { service: IT, body: { results: [song({ trackName: 'Paper Lanterns (Acoustic)' })] } },
      { service: MB, path: '/recording', body: { recordings: [record('v1', 'Paper Lanterns (Acoustic)', '2009'), record('v2', 'Paper Lanterns (Album Version)', '2014')] } },
    ] },
    { name: 'a bad answer', track: { title: 'Broken Answer', artist: 'Nobody Real', album: null }, rules: [
      { service: MB, status: 400 }, { service: IT, status: 500 },
    ] },
  ];
  const TAGS = [
    { name: 'genres at every level', track: { title: 'Paper Lanterns', artist: 'Tagged Band One', album: null }, rules: [
      { service: MB, path: '/artist', has: 'query', body: { artists: [{ id: 'a1', name: 'Tagged Band One', score: 100 }] } },
      { service: MB, path: '/artist/a1', body: { genres: [{ name: 'rock', count: 3 }], tags: [{ name: 'seen live', count: 9 }, { name: 'indie rock', count: 1 }] } },
      { service: MB, path: '/recording', body: { recordings: [record('t1', 'Paper Lanterns', '2019', [{ id: 'tg1', title: 'Night Shapes', 'primary-type': 'Album' }], { tags: [{ name: 'dream pop', count: 2 }] })] } },
      { service: MB, path: '/release-group/tg1', body: { genres: [{ name: 'shoegaze', count: 1 }, { name: 'dream pop', count: 1 }] } },
    ] },
    { name: 'apple\'s genre', track: { title: 'Glass River', artist: 'Tagged Band Two', album: null }, rules: [
      { service: MB, path: '/artist', has: 'query', body: { artists: [{ id: 'a2', name: 'Somebody', score: 100 }, { id: 'a3', name: 'Tagged Band Two', score: 95 }] } },
      { service: MB, path: '/artist/a2', body: {} },
      { service: IT, has: 'country=TR', body: { results: [song({ trackName: 'Glass River', artistName: 'Tagged Band Two', primaryGenreName: 'Hip-Hop/Rap' })] } },
    ] },
    { name: 'by the length', track: { title: 'Sono Uta', artist: 'Tagged Band Three', album: null, durationSec: 201.4 }, rules: [
      { service: MB, path: '/artist', has: 'query', body: { artists: [{ id: 'a4', name: '歌う人', score: 100 }] } },
      { service: MB, path: '/artist/a4', body: { genres: [{ name: 'j-pop', count: 2 }] } },
      { service: MB, path: '/recording', has: 'dur:', body: { recordings: [{ ...record('l1', 'その歌', '2005'), length: 201000 }, { ...record('l2', 'その歌 (Live)', '2006'), length: 201300 }] } },
    ] },
    { name: 'none', track: { title: 'Untagged', artist: 'Tagged Band Four', album: null }, rules: [] },
    { name: 'offline', track: { title: 'Untagged', artist: 'Tagged Band Five', album: null }, rules: [{ service: MB, fail: 'network' }, { service: IT, fail: 'network' }] },
  ];
  const serviceOf = (url) => (url.includes('musicbrainz.org') ? MB : IT);
  const answering = (rules) => {
    const used = rules.map(() => 0);
    return (url) => {
      const parsed = new URL(url);
      const read = decodeURIComponent(url);
      const at = rules.findIndex((rule, index) =>
        rule.service === serviceOf(url) &&
        (rule.path == null || parsed.pathname.endsWith(`/ws/2${rule.path}`)) &&
        (rule.has == null || read.includes(rule.has)) &&
        (rule.times == null || used[index] < rule.times));
      if (at < 0) return { body: serviceOf(url) === MB ? {} : { results: [] } };
      used[at]++;
      return rules[at];
    };
  };
  const failure = (error) => ({ network: isNetworkError(error), throttled: isThrottle(error), status: statusOf(error) });
  const general = [];
  for (const scenario of GENERAL) {
    const asked = stubFetch(answering(scenario.rules));
    const songOf = track({ ...scenario.track, durationSec: scenario.track.durationSec ?? 0 });
    // Apple's answer first and MusicBrainz's after it, so that what is told early (`first`) and
    // the order of what is asked are the same each time.
    let release;
    const gate = new Promise((resolve) => (release = resolve));
    const catalogues = {
      musicbrainz: musicbrainz.lookupTrack,
      itunes: async (one, signal) => { try { return await itunes.lookupTrack(one, signal); } finally { release(); } },
      named: async (one, signal) => { await gate; return musicbrainz.lookupTrackNamed(one, signal); },
    };
    let first = null;
    let outcome;
    try {
      outcome = { found: await withoutWaiting(() => single.lookUpGeneral(songOf, undefined, catalogues, (early) => (first = early))) };
    } catch (error) {
      outcome = { failed: failure(error) };
    }
    general.push({ name: scenario.name, track: scenario.track, rules: scenario.rules, asked: [...asked], first, ...outcome });
  }
  const tags = [];
  for (const scenario of TAGS) {
    const asked = stubFetch(answering(scenario.rules));
    const songOf = track({ ...scenario.track, durationSec: scenario.track.durationSec ?? 0 });
    let outcome;
    try {
      outcome = { found: await withoutWaiting(() => single.lookUpTags(songOf)) };
    } catch (error) {
      outcome = { failed: failure(error) };
    }
    tags.push({ name: scenario.name, track: scenario.track, rules: scenario.rules, asked: [...asked], ...outcome });
  }

  // Into the file: which files can take it, what goes in, and how what came of it is said.
  const enrichedSong = (fields) => ({ id: 'desktop:1', filename: 'Song.mp3', title: 'Song', artist: null, album: null, albumArtist: null, tags: [], year: null, trackNumber: null, discNumber: null, ...fields });
  const FILES = [
    [enrichedSong({ title: ' Paper Lanterns ', artist: 'Nobody Real', album: 'Night Shapes', albumArtist: '', tags: ['dream pop', 'rock'], year: 2019, trackNumber: 3, discNumber: 0 }), 'file:///covers/a.jpg'],
    [enrichedSong({ title: 'X', year: 2019.5, trackNumber: -1 }), 'https://example.com/a.jpg'],
    [enrichedSong({ filename: 'Song.FLAC', title: '', tags: [' '] }), null],
  ];
  const details = FILES.map(([one, cover]) => ({ song: one, cover, details: plan.detailsFor(one, cover) }));
  const writable = ['a.mp3', 'b.FLAC', 'c.m4a', 'd.opus', 'mp3', 'e.mp3.ogg', null].map((filename) => ({ filename, writable: plan.writable({ filename }) }));
  const RESULTS = [
    { status: 'written', changed: ['title'] }, { status: 'written', changed: ['title', 'artist', 'cover'] }, { status: 'written', changed: [] },
    { status: 'unchanged' }, { status: 'skipped', why: 'format' }, { status: 'skipped', why: 'playing' }, { status: 'failed', reason: 'The disc is full.', kept: null },
  ];
  const lines = RESULTS.map((result) => ({ result, line: plan.lineFor(result, en) }));

  // Why a file was not written, in the native side's own words (res/values*/strings.xml, each
  // language's folder by Android's name for it), with `{1}` and `{2}` where its %1$s and %2$d go.
  const RES = { en: 'values', 'pt-BR': 'values-pt-rBR', 'zh-Hans': 'values-b+zh+Hans' };
  const reasonsIn = (t) => {
    const { id } = LANGUAGES.find((language) => language.strings === t);
    const xml = readFileSync(`${android}/modules/jukebox-audio/android/src/main/res/${RES[id] ?? `values-${id}`}/strings.xml`, 'utf8');
    const reasons = Object.fromEntries([...xml.matchAll(/<string name="jukebox_tags_([a-z0-9_]+)">([^<]*)<\/string>/g)]
      .map(([, name, text]) => [name, text.replace(/\\'/g, "'").replace(/\\"/g, '"').replace(/%(\d)\$[sd]/g, '{$1}')]));
    if (!reasons.untouched || !reasons.field_title) throw new Error(`the phone's reasons for not writing a file were not found in ${id}`);
    return reasons;
  };

  // MusicBrainz's genres as the phone bundles them (CC0): what a lookup's labels are held to.
  write('genres.json', MUSICBRAINZ_GENRES, 'data', true);
  // The details' words, the native side's reasons for not writing a file among them.
  WORDS_OF.details = (t) => {
    const said = t.details;
    const counted = countedIn(t);
    // What a list of fields is said as, from inside the line that says they were written.
    const [before, after] = said.write.written(['{list}']).split('{list}');
    const listOf = (line) => {
      if (!line.startsWith(before) || !line.endsWith(after)) throw new Error(`${line} is not said as ${before}…${after}`);
      return line.slice(before.length, line.length - after.length);
    };
    return {
      reasons: reasonsIn(t),
      bar: t.nav.details,
      tabs: [said.screen.tabs.general, said.screen.tabs.tags, said.screen.tabs.lyrics],
      missing: said.screen.missing,
      goBack: said.screen.goBack,
      lookUp: said.lookUp,
      save: t.common.save,
      saved: t.common.saved,
      searchFailed: said.searchFailed,
      unsaved: said.unsaved,
      fields: ['title', 'artist', 'albumArtist', 'album', 'year', 'trackNumber', 'discNumber'].map((key) => said.general.fields[key]),
      notAYear: said.general.notAYear,
      notAPlace: said.general.notAPlace,
      noCover: said.general.noCover,
      keepCover: said.general.keepCover,
      // The cover chosen by hand (GeneralTab's pick): the phone's gallery is a file chosen here,
      // its button the words a list's own picture is chosen with ("Choose a picture…").
      choosePicture: t.lists.list.choosePicture,
      pictureFailed: sayIn(t)('common.pictureFailed'),
      removeCover: said.general.removeCover,
      coverChosen: said.general.coverChosen,
      lookUpHint: said.general.lookUpHint,
      nothingFound: said.general.nothingFound,
      stillAsking: said.general.stillAsking,
      // With `{sources}` where the catalogues' names go, joined by ` and `.
      found: said.general.found(['{sources}'], false),
      foundWithCover: said.general.found(['{sources}'], true),
      discard: said.general.discard,
      saveHint: said.general.saveHint,
      editGone: said.general.editGone,
      inFile: said.general.inFile,
      writeToFile: said.general.writeToFile,
      saveFirst: said.general.saveFirst,
      // Without what Android does: nothing on a computer asks before a file is changed.
      writeHint: (() => {
        const hint = said.general.writeHint.replace(/\s*[^.。]*Android[^.。]*[.。]/, '');
        if (hint === said.general.writeHint || hint.includes('Android')) throw new Error('the phone\'s writeHint no longer says what Android does');
        return hint;
      })(),
      cannotWrite: said.general.cannotWrite,
      nothingWritten: said.general.nothingWritten,
      couldNotWrite: said.general.couldNotWrite,
      listening: said.general.listening,
      timesPlayed: said.general.timesPlayed,
      playedToEnd: said.general.playedToEnd,
      timeSpent: said.general.timeSpent,
      firstPlayed: said.general.firstPlayed,
      lastPlayed: said.general.lastPlayed,
      never: said.general.never,
      file: said.general.file,
      name: said.general.name,
      folder: said.general.folder,
      length: said.general.length,
      detailsFrom: said.general.detailsFrom,
      unknown: said.general.unknown,
      from: said.general.from,
      tagsLookUpHint: said.tags.lookUpHint,
      tagsNoneFound: said.tags.noneFound,
      // With `{count}` and `{source}` in their places.
      tagsFound: counted((n) => said.tags.found(n, '{source}')),
      tagsSaveHint: said.tags.saveHint,
      editorLabel: said.editor.label,
      editorAdd: said.editor.add,
      moveUp: said.editor.moveUp('{tag}'),
      moveDown: said.editor.moveDown('{tag}'),
      remove: said.editor.remove('{tag}'),
      lyricsNone: said.lyrics.none,
      // The Lyrics tab's tools (LyricsTab.tsx): a search by hand and its answers, the box of
      // words, and the shift of their timings, a step of a quarter of a second (STEP_MS) and the
      // figure written with `{written}` where the seconds go.
      lyricsEdit: (() => {
        const l = said.lyrics;
        return {
          find: l.find,
          queryPlaceholder: l.queryPlaceholder,
          search: t.common.search,
          close: t.common.close,
          results: counted(l.results),
          onComputer: l.onPhone,
          candidateTimed: l.candidateTimed,
          candidatePlain: l.candidatePlain,
          sameLength: l.sameLength,
          nothingCameBack: l.nothingCameBack,
          foundHere: t.lyrics.found,
          wordsField: l.wordsField,
          wordsPlaceholder: l.wordsPlaceholder,
          clearBox: l.clearBox,
          undo: l.undo,
          removeWords: l.removeWords,
          removed: l.removed,
          removedByHand: l.removedByHand,
          cleared: l.cleared,
          forget: l.forget,
          timedHint: l.timedHint,
          timing: l.timing,
          timingHint: l.timingHint,
          earlier: l.earlier(0.25),
          later: l.later(0.25),
          shiftedEarlier: l.shiftedEarlier('{written}'),
          shiftedLater: l.shiftedLater('{written}'),
          noShift: l.noShift,
          reset: l.reset,
          offsetHeading: l.offsetHeading,
          offsetPlaceholder: l.offsetPlaceholder,
          typeOffset: l.typeOffset,
          notSeconds: l.notSeconds,
        };
      })(),
      // The time listened, with `{n}`, `{h}` and `{m}` where the numbers go.
      listenedSeconds: counted(said.general.listenedSeconds),
      listenedMinutes: counted(said.general.listenedMinutes),
      listenedHours: counted(said.general.listenedHours, OTHERS.filter((m) => m < 60)),
      // What kind of words are kept: timed or plain, by hand or not, and then how many lines.
      kept: [[true, false], [false, false], [true, true], [false, true]].map(([timed, byHand]) => ({ timed, byHand, said: said.lyrics.kept(timed, byHand, 0) })),
      // One file's outcome: `{list}` where what was written goes, each field's name as it is
      // said there, and how a list of them is joined (`{a}`, `{b}`, `{c}`).
      written: said.write.written(['{list}']),
      writtenNothing: said.write.written([]),
      fieldNames: Object.fromEntries(['title', 'artist', 'album', 'albumArtist', 'genre', 'year', 'track', 'disc', 'cover']
        .map((key) => [key, listOf(said.write.written([key]))])),
      listedTwo: listOf(said.write.written(['{a}', '{b}'])),
      listedThree: listOf(said.write.written(['{a}', '{b}', '{c}'])),
      unchanged: said.write.unchanged,
      skippedPlaying: said.write.skippedPlaying,
      skippedFormat: said.write.skippedFormat,
      failed: said.write.failed('{reason}'),
      noReason: said.write.noReason,
      // A run of files written (summarise): each part said alone, the parts that happened joined
      // by `between`, and the line where nothing was to be written.
      summary: (() => {
        const ZERO = { written: 0, unchanged: 0, skipped: 0, failed: 0 };
        const part = (key) => counted((n) => said.write.summary({ ...ZERO, [key]: n }));
        const one = (key) => said.write.summary({ ...ZERO, [key]: 1 });
        const both = said.write.summary({ ...ZERO, written: 1, unchanged: 1 });
        const [a, b] = [one('written'), one('unchanged')];
        if (!both.startsWith(a) || !both.endsWith(b)) throw new Error(`${both} is not ${a} and ${b} joined`);
        return {
          written: part('written'), unchanged: part('unchanged'), skipped: part('skipped'), failed: part('failed'),
          between: both.slice(a.length, both.length - b.length),
          nothing: said.write.summary(ZERO),
        };
      })(),
      stored: [[true, 'file'], [false, 'file'], [true, 'lrc'], [false, 'lrc']].map(([timed, from]) => ({ timed, from, said: t.lyrics.stored(timed, from, 0) })),
      // How many lines, after what kind of words: the line at a count less the line at none.
      keptLines: counted((n) => {
        const none = said.lyrics.kept(true, false, 0);
        const line = said.lyrics.kept(true, false, n);
        if (n > 0 && !line.startsWith(none)) throw new Error(`${line} does not follow ${none}`);
        return n > 0 ? line.slice(none.length) : '';
      }),
    
    };
  };
  write('details.json', {
    ranked, itunesGenres, lookupTags, typed, versions, shown, edits, shared, general, tags, details, writable, lines,
  }, 'data', true);
}

// Lists changed as the phone changes them (src/lib/db/playlists.ts, playlists/recent.ts,
// playlists/members.ts): made-up lists made, filled, emptied, put back, moved within, renamed,
// pinned, copied and deleted by the phone's own code in Node's SQLite, the tables as they stand
// after each step written down, for src/lists/write.rs to be held to step by step; the order of
// the lists picker's lists read from its setting; and the words of the cards that do all this,
// in each language. Runs on the database the
// statistics above handed to the phone's db(), whose playlists are empty.
{
  const { db } = await import(`${android}/src/lib/db/index.ts`);
  const lists = await import(`${android}/src/lib/db/playlists.ts`);
  const recent = await import(`${android}/src/lib/playlists/recent.ts`);
  const { moveOnto } = await import(`${android}/src/lib/playlists/members.ts`);
  // expo-sqlite's transaction, which the statistics never needed of the stand-in.
  db().withTransactionSync = (work) => {
    db().execSync('SAVEPOINT work');
    try {
      work();
      db().execSync('RELEASE work');
    } catch (error) {
      db().execSync('ROLLBACK TO work');
      throw error;
    }
  };
  const tables = () => ({
    lists: db().getAllSync(
      'SELECT id, name, created_at, updated_at, used_at, cover_track_id, cover_uri, tag, kind, rules, pinned_at, position FROM playlists ORDER BY id',
    ),
    members: db().getAllSync('SELECT playlist_id, track_id, position, added_at FROM playlist_tracks ORDER BY playlist_id, position'),
    aside: db().getAllSync("SELECT key FROM set_aside WHERE kind = 'list' ORDER BY key").map((row) => row.key),
  });
  const steps = [];
  const step = (op, args, run) => {
    const answer = run();
    steps.push({ op, args, answer: answer === undefined ? null : answer, ...tables() });
    return answer;
  };
  const road = step('create', ['Road trip', 1000.4], () => lists.createPlaylist('Road trip', 1000.4));
  const spaced = step('create', ['  Spaced  ', 1100], () => lists.createPlaylist('  Spaced  ', 1100));
  const favorites = step('ensureFavorites', [' Favorites ', 1200], () => lists.ensureFavorites(' Favorites ', 1200));
  step('ensureFavorites', ['Other', 1300], () => lists.ensureFavorites('Other', 1300));
  step('add', [road, ['a', 'b', 'c'], 2000], () => lists.addToPlaylist(road, ['a', 'b', 'c'], 2000));
  step('add', [road, ['b', 'd'], 2100], () => lists.addToPlaylist(road, ['b', 'd'], 2100));
  step('add', [road, [], 2150], () => lists.addToPlaylist(road, [], 2150));
  step('add', [favorites, ['a'], 2200], () => lists.addToPlaylist(favorites, ['a'], 2200));
  step('add', [favorites, ['b', 'c'], 2300], () => lists.addToPlaylist(favorites, ['b', 'c'], 2300));
  step('add', [favorites, ['a', 'e'], 2350], () => lists.addToPlaylist(favorites, ['a', 'e'], 2350));
  const place = step('remove', [road, 'b', 2400], () => lists.removeFromPlaylist(road, 'b', 2400));
  step('remove', [road, 'zz', 2450], () => lists.removeFromPlaylist(road, 'zz', 2450));
  step('remove', [favorites, 'b', 2460], () => lists.removeFromPlaylist(favorites, 'b', 2460));
  step('putBack', [road, 'b', place, 2500], () => lists.putBackInPlaylist(road, 'b', place, 2500));
  step('putBack', [road, 'b', place, 2550], () => lists.putBackInPlaylist(road, 'b', place, 2550));
  step('putBack', [999, 'b', place, 2560], () => lists.putBackInPlaylist(999, 'b', place, 2560));
  step('reorder', [road, 'd', 'a', 2600], () => lists.reorderPlaylist(road, 'd', 'a', 2600));
  step('reorder', [road, 'a', 'c', 2650], () => lists.reorderPlaylist(road, 'a', 'c', 2650));
  step('reorder', [road, 'a', 'a', 2700], () => lists.reorderPlaylist(road, 'a', 'a', 2700));
  step('reorder', [road, 'a', 'zz', 2710], () => lists.reorderPlaylist(road, 'a', 'zz', 2710));
  step('rename', [road, '  Road  ', 2800], () => lists.renamePlaylist(road, '  Road  ', 2800));
  step('pin', [road, true, 2900], () => lists.setPinned(road, true, 2900));
  step('pin', [spaced, true, 2950], () => lists.setPinned(spaced, true, 2950));
  step('pin', [road, false, 3000], () => lists.setPinned(road, false, 3000));
  step('pin', [favorites, false, 3010], () => lists.setPinned(favorites, false, 3010));
  step('played', [spaced, 3100], () => lists.markListPlayed(spaced, 3100));
  step('copy', [road, 'Road (copy)', 3200], () => lists.copyPlaylist(road, 'Road (copy)', 3200));
  step('copy', [999, 'Nothing', 3210], () => lists.copyPlaylist(999, 'Nothing', 3210));
  step('listOf', ['Queue', ['c', 'a', 'c', 'b'], 3300], () => lists.playlistOf('Queue', ['c', 'a', 'c', 'b'], 3300));
  db().runSync("INSERT INTO set_aside (kind, key, added_at) VALUES ('list', ?, 1), ('list', '77', 1)", String(spaced));
  step('delete', [spaced], () => lists.deletePlaylist(spaced));
  step('delete', [favorites], () => lists.deletePlaylist(favorites));
  // A smart list made and its rules changed, a list following a tag, a list's cover chosen as a
  // song's and then as a picture and given back, and an order of somebody's own written.
  const rules = '{"v":1,"match":"all","rules":[],"limit":null,"order":"title"}';
  const smartOne = step('createSmart', [' Loud ', rules, 4000.6], () => lists.createSmartList(' Loud ', rules, 4000.6));
  step('setRules', [smartOne, rules.replace('all', 'any'), 4100], () => lists.setSmartRules(smartOne, rules.replace('all', 'any'), 4100));
  step('setRules', [road, rules, 4150], () => lists.setSmartRules(road, rules, 4150));
  const tagged = step('createTag', ['rock', 'rock', 4200], () => lists.createPlaylist('rock', 4200, 'rock'));
  step('cover', [road, 'c'], () => lists.setPlaylistCover(road, 'c'));
  step('image', [road, 'file:///x/album-artwork/ab.jpg'], () => lists.setPlaylistImage(road, 'file:///x/album-artwork/ab.jpg'));
  step('cover', [road, null], () => lists.setPlaylistCover(road, null));
  step('image', [tagged, 'file:///y.jpg'], () => lists.setPlaylistImage(tagged, 'file:///y.jpg'));
  step('image', [tagged, null], () => lists.setPlaylistImage(tagged, null));
  step('positions', [[tagged, road, smartOne]], () => lists.setListPositions([tagged, road, smartOne]));
  step('positions', [[smartOne, tagged]], () => lists.setListPositions([smartOne, tagged]));
  const held = [favorites, road].map((id) => ({ id, holds: ['a', 'b', 'zz'].map((track) => [track, lists.inPlaylist(id, track)]) }));
  const RECENT = [null, '', 'not json', '{"a":1}', '[3, "4", 5.5, 6, null, 7]', '[1,2,3]'];
  const manyRecent = JSON.stringify(Array.from({ length: 30 }, (_, at) => at + 1));
  const listed = [{ id: 1 }, { id: 2 }, { id: 3 }, { id: 4 }, { id: 5 }];
  const MOVES = [[['a', 'b', 'c', 'd'], 'a', 'c'], [['a', 'b', 'c', 'd'], 'd', 'a'], [['a', 'b', 'c'], 'b', 'b'], [['a', 'b'], 'x', 'a'], [['a', 'b', 'c'], 'c', 'b']];
  write('list-edits.json', {
    steps,
    held,
    recent: {
      read: RECENT.map((words) => [words, recent.recentFrom(words)]),
      used: [[[], 4], [[1, 2, 3], 2], [[1, 2, 3], 9], [JSON.parse(manyRecent), 31]].map(([had, id]) => [had, id, recent.usedNow(had, id)]),
      ordered: [[], [3], [5, 1], [9, 2, 4]].map((kept) => [kept, recent.byRecent(listed, kept).map((list) => list.id)]),
    },
    moves: MOVES.map(([ids, moved, target]) => [ids, moved, target, moveOnto(ids, moved, target)]),
  }, 'data');

  // A song's words chosen, typed, taken away, shifted and given back on its Lyrics tab, as the
  // phone's db/lyrics.ts keeps them, on the same database: the rows after each step, for
  // src/lyrics/store.rs to be held to; and the shift as each language writes it (formatOffset).
  {
    const kept = await import(`${android}/src/lib/db/lyrics.ts`);
    const { formatOffset } = await import(`${android}/src/lib/lyrics/offset.ts`);
    const rows = () => ({
      lyrics: db().getAllSync('SELECT track_id, plain, synced, fetched_at, unreachable_at, source, offset_ms FROM track_lyrics ORDER BY track_id'),
      translations: db().getAllSync('SELECT track_id, target FROM lyric_translations ORDER BY track_id, target'),
    });
    const lyricSteps = [];
    const lyricStep = (op, args, run) => {
      const answer = run();
      lyricSteps.push({ op, args, answer: answer === undefined ? null : answer, ...rows() });
    };
    const translated = (track) => `INSERT OR REPLACE INTO lyric_translations (track_id, target, source, lines, translated_at) VALUES ('${track}', 'tr', NULL, '[]', 1)`;
    lyricStep('sql', [translated('a')], () => db().runSync(translated('a')) && undefined);
    lyricStep('lookup', ['a', { plain: 'p', synced: '[00:01.00]s' }, 10], () => kept.writeLyrics('a', { plain: 'p', synced: '[00:01.00]s' }, 10));
    lyricStep('offset', ['a', 250.4], () => kept.writeLyricsOffset('a', 250.4));
    lyricStep('manual', ['a', { plain: 'mine', synced: null }, 20], () => kept.writeManualLyrics('a', { plain: 'mine', synced: null }, 20));
    lyricStep('isManual', ['a'], () => kept.isManual('a'));
    lyricStep('lookup', ['a', { plain: 'theirs', synced: null }, 30], () => kept.writeLyrics('a', { plain: 'theirs', synced: null }, 30));
    lyricStep('offset', ['a', -1500], () => kept.writeLyricsOffset('a', -1500));
    lyricStep('read', ['a'], () => kept.readLyrics('a'));
    lyricStep('sql', [translated('b')], () => db().runSync(translated('b')) && undefined);
    lyricStep('manual', ['b', { plain: null, synced: null }, 40.6], () => kept.writeManualLyrics('b', { plain: null, synced: null }, 40.6));
    lyricStep('read', ['b'], () => kept.readLyrics('b'));
    lyricStep('isManual', ['b'], () => kept.isManual('b'));
    lyricStep('manual', ['b', { plain: null, synced: '[00:02.00]typed' }, 50], () => kept.writeManualLyrics('b', { plain: null, synced: '[00:02.00]typed' }, 50));
    lyricStep('offset', ['c', 100], () => kept.writeLyricsOffset('c', 100));
    lyricStep('clear', ['a'], () => kept.clearLyrics('a'));
    lyricStep('isManual', ['a'], () => kept.isManual('a'));
    lyricStep('read', ['a'], () => kept.readLyrics('a'));
    const SHIFTS = [0, 250, -250, 1000, -1500, 1230, -60000, 10, 5, 2005, 59990];
    const shifts = Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, SHIFTS.map((ms) => [ms, formatOffset(ms, strings)])]));
    db().runSync('DELETE FROM track_lyrics');
    db().runSync('DELETE FROM lyric_translations');
    write('lyrics-edits.json', { steps: lyricSteps, shifts }, 'data');
  }

  WORDS_OF.lists = (t) => {
    const counted = countedIn(t);
    return {
      favorites: t.lists.favorites.name,
      favoritesKept: t.lists.favorites.kept,
      naming: t.lists.naming,
      renameHeading: t.lists.list.renameHeading,
      rename: sayIn(t)('common.rename'),
      save: sayIn(t)('common.save'),
      delete: sayIn(t)('common.delete'),
      deleteList: t.lists.list.deleteList,
      deleteQuestion: t.lists.list.deleteQuestion('{name}'),
      deleteHint: t.lists.list.deleteHint,
      pin: t.lists.list.pin,
      unpin: t.lists.list.unpin,
      play: sayIn(t)('common.play'),
      shuffle: sayIn(t)('common.shuffle'),
      moveUp: sayIn(t)('common.moveUp'),
      moveDown: sayIn(t)('common.moveDown'),
      copy: t.lists.menu.copy.label,
      copyName: t.lists.menu.copyName('{name}'),
      listMenu: t.lists.screen.listMenu,
      newHeading: t.lists.screen.new.heading,
      newEmpty: t.lists.screen.new.list,
      newQueue: t.lists.screen.new.queue,
      queueEmpty: t.lists.screen.queueEmpty,
      next: { label: sayIn(t)('library.menu.playNext.label'), short: sayIn(t)('library.menu.quickNext') },
      queue: { label: sayIn(t)('library.menu.addToQueue.label'), short: sayIn(t)('library.menu.quickQueue') },
      // The ways of making a list besides an empty one and the queue (PlaylistsScreen's New), and
      // the page that makes one out of a tag.
      newSmart: t.lists.screen.new.smart,
      newTag: t.lists.screen.new.tag,
      tagSheet: t.lists.screen.tagSheet,
      // A list's page: songs fetched into it (TrackPicker), its cover chosen (CoverPage), its rules.
      addTracks: t.lists.list.addTracks,
      cover: t.lists.list.cover,
      choosePicture: t.lists.list.choosePicture,
      firstFour: t.lists.list.firstFour,
      pictureFailed: sayIn(t)('common.pictureFailed'),
      editRules: t.smart.editRules,
      trackPicker: {
        heading: t.lists.trackPicker.heading,
        search: t.lists.trackPicker.search,
        alreadyHere: t.lists.trackPicker.alreadyHere,
        add: counted(t.lists.trackPicker.add),
      },
      done: sayIn(t)('common.done'),
      // Lists ticked together, and what is done to them along the foot.
      select: t.lists.menu.select,
      stopSelecting: t.library.screen.stopSelecting,
      chosen: counted(t.lists.screen.chosen),
      merge: t.lists.menu.merge,
      mergeHeading: t.lists.menu.mergeHeading,
      merged: counted((n) => t.lists.menu.merged(n, '{name}')),
      deleteMany: counted(t.lists.menu.deleteMany),
      deleted: counted(t.lists.menu.deleted),
      picker: {
        heading: counted(t.lists.picker.heading),
        noLists: t.lists.picker.noLists,
        newList: t.lists.picker.newList,
        inIt: counted(t.lists.picker.inIt),
        someInIt: counted(t.lists.picker.someInIt, OTHERS),
      },
    };
  };
}

// What plays next (Settings › What plays next, the player's shuffle and repeat, its sleep timer
// and the mini player's page; src/next): the words of those pages and of the player, and the
// phone's own answers for how a queue is shuffled (media/shuffle.ts spreadShuffle, artistKey),
// what a tap on a song plays (player/tap.ts), when the end of the queue is seen to and with how
// many (player/autoplay/plan.ts), which songs of the library are like the ones playing
// (autoplay/library.ts, listening.ts, data.ts) and how the sleep timer is read and written
// (player/sleep.ts), each worked out by the phone's code over made-up queues and songs. The
// shuffles toss Math.random, which is put in the hands of the lists' coin (MINSTD from a seed)
// while they run, so that the desktop can toss the same.
{
  const { spreadShuffle, artistKey } = await import(`${android}/src/lib/media/shuffle.ts`);
  const tap = await import(`${android}/src/lib/player/tap.ts`);
  const plan = await import(`${android}/src/lib/player/autoplay/plan.ts`);
  const picking = await import(`${android}/src/lib/player/autoplay/library.ts`);
  const listening = await import(`${android}/src/lib/player/autoplay/listening.ts`);
  const data = await import(`${android}/src/lib/player/autoplay/data.ts`);
  const sleep = await import(`${android}/src/lib/player/sleep.ts`);
  const section = await import(`${android}/src/lib/player/autoplay/section.ts`);
  const withCoin = (seed, work) => {
    const was = Math.random;
    Math.random = minstd(seed);
    try {
      return work();
    } finally {
      Math.random = was;
    }
  };

  // Queues of made-up songs, by artists written as a library writes them: a guest credited, one
  // name in two cases, nobody at all, two names to one song.
  const CREDITS = ['Sertab Erener', 'Sertab Erener feat. Ozan', 'AURORA', 'Aurora', null, 'Tarkan & Sezen Aksu', 'Barış Manço', 'Nirvana', '  ', 'Cem Karaca'];
  const queueOf = (count, credits) => Array.from({ length: count }, (_, at) => ({ id: `s${at}`, artist: credits[(at * 7 + Math.floor(at / 3)) % credits.length] }));
  const SHUFFLES = [];
  for (const count of [0, 1, 2, 3, 4, 7, 12, 30, 61]) {
    for (const [name, credits] of [['many', CREDITS], ['two', ['Nirvana', 'AURORA']], ['one', ['Tarkan']]]) {
      for (const after of [undefined, 'nirvana', 'tarkan', 'sertab erener']) {
        for (const seed of [SEED, 7, 99991]) {
          const queue = queueOf(count, credits);
          SHUFFLES.push({ queue, after: after ?? null, seed, order: withCoin(seed, () => spreadShuffle(queue, artistKey, after)).map((song) => song.id) });
        }
      }
    }
  }

  // A tap on a row of made-up lists, the rest laid out by a shuffle that turns them round.
  const TAPS = [];
  for (const mode of [...tap.TAP_MODES, 'nonsense']) {
    for (const list of [[], ['a'], ['a', 'b', 'c', 'd', 'e']]) {
      for (const index of [-1, 0, 2, 4, 5]) {
        TAPS.push({ mode, list, index, queue: tap.tapQueue(tap.tapModeFrom(mode), list, index, (rest) => [...rest].reverse()) });
      }
    }
  }

  const STANDINGS = [];
  for (const mode of [...plan.AUTOPLAY_MODES]) {
    for (const repeat of ['off', 'all', 'one']) {
      for (const dismissed of [false, true]) {
        for (const onLoan of [false, true]) {
          for (const length of [0, 1, 3, 10]) {
            for (const currentIndex of [-1, 0, 1, 2, 4, 5, 6, 7, 9, 10]) {
              for (const ended of [false, true]) {
                for (const nextIsPicked of [false, true]) {
                  const standing = { mode, repeat, dismissed, onLoan, length, currentIndex, ended, nextIsPicked };
                  STANDINGS.push([standing, plan.topUp(standing)]);
                }
              }
            }
          }
        }
      }
    }
  }
  const SIZES_STORED = [null, '', '8,4', '1,1', '30,10', '31,11', '0,0', '12', ',3', '5.5,2', 'x,y', ' 9 , 3 ', '-1,4', '20,5,7'];

  // A made-up library to find songs like the ones playing in: its tags, its people, its years.
  const LIBRARY = [
    { id: 'a', title: 'Ruins', artist: 'Barış Manço', albumArtist: 'Barış Manço', tags: ['anadolu rock', 'Turkish'], genre: 'Anadolu Rock', year: 1975 },
    { id: 'b', title: 'Dönence', artist: 'Barış Manço', albumArtist: null, tags: ['Anadolu Rock'], genre: 'Rock', year: 1981 },
    { id: 'c', title: 'Namus Belası', artist: 'Cem Karaca', albumArtist: 'Various Artists', tags: ['anadolu rock', 'protest'], genre: 'anadolu rock', year: 1977 },
    { id: 'd', title: 'Lithium', artist: 'Nirvana', albumArtist: 'Nirvana', tags: ['grunge', 'rock'], genre: 'Grunge', year: 1991 },
    { id: 'e', title: 'Heart-Shaped Box', artist: 'Nirvana', albumArtist: 'Nirvana', tags: ['grunge'], genre: 'Grunge', year: 1993 },
    { id: 'f', title: 'Şımarık (feat. Ozan)', artist: 'Tarkan', albumArtist: null, tags: ['pop', 'turkish'], genre: 'Pop', year: 1997 },
    { id: 'g', title: 'Kuzu Kuzu', artist: 'Tarkan & Sezen Aksu', albumArtist: null, tags: ['pop'], genre: 'pop', year: 2001 },
    { id: 'h', title: 'Feint - Snake Eyes', artist: null, albumArtist: null, tags: [], genre: null, year: null },
    { id: 'i', title: 'Runaway', artist: 'AURORA', albumArtist: 'Aurora', tags: ['rock', 'nordic'], genre: null, year: 2015 },
    { id: 'j', title: 'Ozan Solo', artist: 'Ozan', albumArtist: null, tags: ['turkish', 'pop', 'rock'], genre: 'Pop', year: 1999 },
    { id: 'k', title: 'Unknown', artist: 'Unknown Artist', albumArtist: 'various', tags: ['rock'], genre: null, year: 1990 },
    { id: 'l', title: 'Cemalim', artist: 'Erkin Koray', albumArtist: null, tags: ['anadolu rock', 'psychedelic'], genre: 'Anadolu Rock', year: 1974 },
  ];
  const index = data.libraryIndex(LIBRARY);
  const LISTENS = [
    { track_id: 'a', started_at: 1_000_000, seconds_played: 200 },
    { track_id: 'c', started_at: 1_000_000 + 205_000, seconds_played: 180 },
    { track_id: 'c', started_at: 1_000_000 + 400_000, seconds_played: 180 },
    { track_id: 'l', started_at: 1_000_000 + 600_000, seconds_played: 100 },
    { track_id: 'd', started_at: 1_000_000 + 600_000 + 100_000 + 15 * 60_000 + 1, seconds_played: 100 },
    { track_id: 'e', started_at: 1_000_000 + 600_000 + 100_000 + 15 * 60_000 + 100_000 + 15 * 60_000, seconds_played: 0 },
    { track_id: 'a', started_at: 50_000_000, seconds_played: -5 },
    { track_id: 'l', started_at: 50_000_000 + 1000, seconds_played: 50 },
    { track_id: 'a', started_at: 60_000_000, seconds_played: 60 },
    { track_id: 'l', started_at: 60_000_000 + 61_000, seconds_played: 50 },
  ];
  const together = listening.listenedTogether(LISTENS);
  const COMPLETED = [['a', 5], ['d', 1], ['e', 0], ['g', 2]];
  const SKIPPED = [['d', 2], ['e', 3], ['f', 1], ['g', 1]];
  const skipRate = listening.skipRates(new Map(COMPLETED), new Map(SKIPPED));
  const NEAR = [['barış manço', [['erkin koray', 0.8], ['cem karaca', 0.4]]], ['nirvana', [['aurora', 0.3]]]];
  const near = new Map(NEAR.map(([name, others]) => [name, new Map(others)]));
  const QUEUES = [
    { queue: ['a'], at: 0 },
    { queue: ['d', 'e', 'a', 'b'], at: 2 },
    { queue: ['f', 'g', 'j', 'h', 'i', 'a'], at: 5 },
    { queue: ['h'], at: 0 },
    { queue: ['l', 'k', 'c', 'a', 'b', 'd', 'e'], at: 1 },
    { queue: ['a', 'a', 'b'], at: 1 },
  ];
  const PICKS = [];
  for (const { queue, at } of QUEUES) {
    const tracks = queue.map((id) => LIBRARY.find((track) => track.id === id));
    const seeds = picking.seedsOf(tracks, at).map(({ track, weight }) => ({ candidate: index.byId.get(track.id), weight }));
    for (const withNear of [false, true]) {
      for (const lastBatch of [[], ['b', 'l']]) {
        const context = { idf: index.idf, together: (id) => together.get(id), near: withNear ? near : new Map(), skipRate };
        const excluded = new Set(queue.slice(0, 1));
        const scored = picking.scoreLibrary(index.candidates, seeds, context, excluded, new Set(lastBatch));
        const after = index.byId.get(queue[queue.length - 1]).lead || null;
        PICKS.push({
          queue, at, near: withNear, lastBatch, excluded: [...excluded],
          seeds: seeds.map(({ candidate, weight }) => [candidate.id, weight]),
          scored: scored.map(({ candidate, score }) => [candidate.id, score]),
          drawn: [1, 3, 8].map((count) => [count, picking.drawBatch(scored, count, after, minstd(SEED + count)).map((candidate) => candidate.id)]),
        });
      }
    }
  }
  const APART = [
    [['a', 'b', 'd', 'e', 'f'], null],
    [['a', 'b', 'c'], 'barış manço'],
    [['d', 'e', 'd'], null],
    [['h', 'h', 'a'], ''],
    [[], 'x'],
  ].map(([ids, before]) => {
    const tracks = ids.map((id) => index.byId.get(id));
    return { ids, before, apart: plan.apart(tracks, (candidate) => candidate.lead, before).map((candidate) => candidate.id) };
  });

  // The sleep timer as it is read and written: what a typed line means, the remembered choice, a
  // time left, and the one line that says what it is doing, for a song and for a tape.
  const TYPED = ['30', ' 45 ', '0', '1', '720', '721', '1.5', '-5', 'abc', '', '0030', '12345', '+5', '1e2', '٣٠'];
  const KEPT = [null, '', 'junk', '{}', '[]', 'null', '{"minutes":45,"finishTrack":true}', '{"minutes":0}', '{"minutes":721,"finishTrack":"yes"}', '{"minutes":"30"}', '{"minutes":12.5}', '{"minutes":90,"finishTrack":false}'];
  const LEFT = [-1, 0, 1, 999, 1000, 1001, 59_999, 60_000, 61_500, 3_599_000, 3_600_000, 3_661_001, 36_000_000, Infinity, NaN];
  const NOW = 1_000_000;
  const TIMERS = [
    { kind: 'off', endsAt: null, finishTrack: false, fade: false, finishing: false },
    { kind: 'endOfTrack', endsAt: null, finishTrack: false, fade: false, finishing: false },
    { kind: 'duration', endsAt: null, finishTrack: true, fade: true, finishing: true },
    ...[NOW - 5, NOW, NOW + 1, NOW + 29_999, NOW + 30_000, NOW + 30_001, NOW + 15 * 60_000].flatMap((endsAt) => [
      { kind: 'duration', endsAt, finishTrack: false, fade: true, finishing: false },
      { kind: 'duration', endsAt, finishTrack: true, fade: true, finishing: false },
      { kind: 'duration', endsAt, finishTrack: false, fade: false, finishing: false },
    ]),
  ];

  // The words apart from the answers, which only the tests read: the app reads the words.
  WORDS_OF.next = (t) => ({
      queue: sayIn(t)('settings.sections.queue'),
      miniPlayer: sayIn(t)('settings.sections.miniPlayer'),
      tap: {
        ...Object.fromEntries(['title', 'note', 'sheetNote'].map((key) => [key, sayIn(t)(`settings.tap.${key}`)])),
        modes: Object.fromEntries(tap.TAP_MODES.map((mode) => [mode, { label: sayIn(t)(`settings.tap.${mode}.label`), note: sayIn(t)(`settings.tap.${mode}.note`) }])),
        everywhere: { title: sayIn(t)('settings.tap.everywhere.title'), note: sayIn(t)('settings.tap.everywhere.note') },
      },
      autoplay: {
        ...Object.fromEntries(['title', 'note', 'sheetNote'].map((key) => [key, sayIn(t)(`settings.autoplay.${key}`)])),
        modes: Object.fromEntries(plan.AUTOPLAY_MODES.map((mode) => [mode, { label: sayIn(t)(`settings.autoplay.${mode}.label`), note: sayIn(t)(`settings.autoplay.${mode}.note`) }])),
      },
      sizes: Object.fromEntries(['title', 'library', 'fresh', 'note'].map((key) => [key, sayIn(t)(`settings.autoplaySizes.${key}`)])),
      player: {
        shuffle: sayIn(t)('player.sheet.shuffleQueue'),
        repeat: t.player.sheet.repeat,
      },
      sleep: {
        ...Object.fromEntries(['title', 'cancel', 'about', 'pauseAfterTyped', 'custom', 'pauseAtEnd', 'endOfTrack', 'howMany', 'minutes', 'start'].map((key) => [key, sayIn(t)(`player.sleepTimer.${key}`)])),
        pauseAfter: t.player.sleepTimer.pauseAfter('{minutes}'),
        refused: t.player.sleepTimer.refused('{most}'),
        finish: t.player.sleepTimer.finish,
        tape: t.player.sleepTimer.tape,
        line: {
          endOfTrack: t.player.sleep.endOfTrack,
          thenToTheEnd: t.player.sleep.thenToTheEnd('{time}'),
          fadingOut: t.player.sleep.fadingOut('{time}'),
          pausesIn: t.player.sleep.pausesIn('{time}'),
          tape: { endOfTrack: t.player.sleep.tape.endOfTrack, thenToTheEnd: t.player.sleep.tape.thenToTheEnd('{time}') },
        },
        // A number of minutes on a chip, `{count}` where the figure goes.
        chip: countedIn(t)(t.common.minutes),
        cancelShort: sayIn(t)('common.cancel'),
      },
      mini: {
        shows: sayIn(t)('settings.miniPlayer.shows'),
        look: sayIn(t)('settings.miniPlayer.look'),
        progress: t.settings.miniPlayer.progress,
        line: t.settings.miniPlayer.line,
        cover: t.settings.miniPlayer.cover,
        buttons: t.settings.miniPlayer.buttons,
        leftHanded: t.settings.miniPlayer.leftHanded,
        moveUp: sayIn(t)('common.moveUp'),
        moveDown: sayIn(t)('common.moveDown'),
        // The line under the name where it says what comes next or how long is left.
        upNext: t.player.bar.upNext('{title}'),
        lastInQueue: t.player.bar.lastInQueue,
        timeLeft: t.player.bar.timeLeft('{clock}'),
        // How it answers a finger, which the desktop's pointer answers as it does: what pulling it
        // sideways does, and what it says meanwhile of the volume, `{share}` the share as written.
        handling: sayIn(t)('settings.miniPlayer.handling'),
        swipe: t.settings.miniPlayer.swipe,
        // What holding it opens, `title`, `note` and a name for each choice (MINI_HOLDS).
        hold: t.settings.miniPlayer.hold,
        volume: t.player.bar.volume('{share}'),
      },
  });
  write('next.json', {
    shuffle: {
      keys: CREDITS.concat(['Sertab Erener & Demir', 'Nirvana feat. Someone', 'İz', '']).map((artist) => [artist, artistKey({ artist })]),
      spread: SHUFFLES,
    },
    tap: TAPS,
    autoplay: {
      lowWater: plan.LOW_WATER,
      standings: STANDINGS,
      batches: plan.AUTOPLAY_MODES.filter((mode) => mode !== 'off').flatMap((mode) => [[1, 1], [8, 4], [30, 10], [5, 3], [2, 1]].map(([library, fresh]) => [mode, { library, fresh }, plan.batchFor(mode, { library, fresh })])),
      sizes: SIZES_STORED.map((stored) => [stored, plan.sizesFrom(stored)]),
      modes: [null, '', 'off', 'library', 'fresh', 'mixed', 'LIBRARY', 'on'].map((stored) => [stored, plan.modeFrom(stored)]),
      apart: APART,
      // Where the picked songs begin, through each edit of a queue (section.ts).
      section: [0, 1, 4, 6].flatMap((length) => [-1, 0, 1, 3, 5, 6].flatMap((autoFrom) => [-1, 0, 2, 5].flatMap((currentIndex) => [0, 1, 3, 6].flatMap((index) => [
        { length, autoFrom, currentIndex, index, pending: section.pendingFrom(autoFrom, currentIndex, length), next: section.placeQueued(length, autoFrom, currentIndex, index, false), end: section.placeQueued(length, autoFrom, currentIndex, index, true), removed: section.afterRemoving(autoFrom, index, Math.max(0, length - 1)) },
      ])))),
      // Which heading the picks go under, by what they turned out to be (sectionKind).
      kinds: [[], ['a'], ['discover:x'], ['a', 'discover:y'], ['discover:a', 'discover:b'], ['listen:a']].map((ids) => [ids, plan.sectionKind(ids)]),
      // A row dragged in the queue: where the picks begin after it, and the heading over them among
      // the rows on screen, a drag from one row to another as a move in the queue (QueueList).
      moves: [1, 4, 6].flatMap((length) => [-1, 0, 2, 5].flatMap((autoFrom) => [0, 1, 2, 3, 5, 6].flatMap((from) => [0, 1, 2, 3, 4, 5, 6].map((to) => {
        const divider = section.dividerAt(autoFrom, length);
        return {
          length, autoFrom, from, to, moved: section.afterMoving(autoFrom, from, to, length), divider,
          shown: section.shownIndex(from, divider), row: section.queueIndex(from, divider), move: section.queueMove(from, to, divider),
        };
      })))),
    },
    library: {
      tracks: LIBRARY,
      candidates: index.candidates,
      idf: [...index.idf],
      listens: LISTENS,
      together: [...together].map(([id, row]) => [id, [...row]]),
      completed: COMPLETED,
      skipped: SKIPPED,
      skipRate: [...skipRate],
      near: NEAR,
      seed: SEED,
      picks: PICKS,
    },
    sleep: {
      presets: sleep.SLEEP_PRESETS,
      typed: TYPED.map((typed) => [typed, sleep.minutesFrom(typed)]),
      kept: KEPT.map((kept) => [kept, sleep.preferencesFrom(kept), sleep.preferencesToSetting(sleep.preferencesFrom(kept))]),
      left: LEFT.map((ms) => [Number.isFinite(ms) ? ms : String(ms), sleep.formatRemaining(ms)]),
      now: NOW,
      timers: TIMERS.map((timer) => [timer, sleep.remainingMs(timer, NOW), sleep.describeTimer(timer, NOW, en, false), sleep.describeTimer(timer, NOW, en, true)]),
    },
  }, 'data', true);
}

// The short notice along the foot (Snack, UndoNotice, lib/ui/undo.ts): how long one stands, its
// own words, in each language (what the lists' tell is
// in list-edits.json), the setting that turns the offers to undo off, and what the
// phone's actionTime makes of a time asked for against the time somebody asked the system for.
// undo.ts and actionTime.ts reach React and React Native and cannot be imported here: the one
// number and the one function are lifted out of their source as written, and stop this where
// they are not found.
{
  const undoSource = readFileSync(`${android}/src/lib/ui/undo.ts`, 'utf8');
  const undoMs = Number(undoSource.match(/^export const UNDO_MS = (\d+);$/m)?.[1]);
  if (!undoMs) throw new Error('UNDO_MS is not in undo.ts');
  const timeSource = readFileSync(`${android}/src/lib/ui/actionTime.ts`, 'utf8');
  const found = timeSource.match(/^export function actionTime\([\s\S]*?^}$/m)?.[0];
  if (!found) throw new Error('actionTime is not in actionTime.ts');
  const actionTime = (asked) => new Function('asked', `return ${stripTypeScriptTypes(found.replace(/^export /, ''))}`)(asked);
  const { SETTINGS } = await import(`${android}/src/lib/db/index.ts`);
  const TIMES = [[6000, 0], [6000, 4000], [6000, 6000], [6000, 20000], [0, 0], [160, 30000]];
  write('notices.json', {
    undoMs,
    actionTime: TIMES.map(([ms, asked]) => [ms, asked, actionTime(asked)(ms)]),
    undoOffers: SETTINGS.undoOffers,
  }, 'data');
  WORDS_OF.notices = (t) => ({
    undo: t.common.undo,
    removedFromList: t.common.undone.removedFromList('{title}'),
    removedFromQueue: t.common.undone.removedFromQueue('{title}'),
    reset: t.common.undone.reset,
  });
}

// The upkeep of the library (the phone's CardList.tsx pages, and what they stand on):
// which songs the library holds twice and which copy of each is best kept (library/copies.ts),
// what is set aside (library/setAsideRule.ts, hiding.ts' isUnder), which songs could go to make
// room and why (space/candidates.ts, the readings of the history in space/read.ts), a song's
// history moved to another id (identity/store.ts' readdress, which the copies' deleting does) and
// what is let go of when a file is deleted (media/remove.ts' forgetTracks), each worked out by the
// phone's own code over made-up songs and tables, for the desktop's port (src/upkeep, copies.rs)
// to be held to; and the words of those pages. The two readings and forgetTracks reach the
// phone's native modules and cannot be imported here: they are lifted out of the source as
// written, their types stripped, and stop this where they are not found. Runs on the database
// the statistics handed to the phone's db(), its made-up rows kept apart by their ids (`u:`).
{
  const copies = await import(`${android}/src/lib/library/copies.ts`);
  const aside = await import(`${android}/src/lib/library/setAsideRule.ts`);
  const { isUnder } = await import(`${android}/src/lib/library/hiding.ts`);
  const space = await import(`${android}/src/lib/space/candidates.ts`);
  const identity = await import(`${android}/src/lib/identity/store.ts`);
  const { db } = await import(`${android}/src/lib/db/index.ts`);
  const { dropFromEveryList } = await import(`${android}/src/lib/db/playlists.ts`);
  const liftFrom = (file, name, names) => {
    const source = readFileSync(`${android}/${file}`, 'utf8');
    const found = source.match(new RegExp(`^export function ${name}\\([\\s\\S]*?^}$`, 'm'))?.[0];
    if (!found) throw new Error(`${name} is not in ${file}`);
    return (...given) => new Function(...names, `return ${stripTypeScriptTypes(found.replace(/^export /, ''))}`)(...given);
  };

  // A made-up library of songs, some saved twice: as the computer and the app save them, a
  // second save with (1), lengths a little apart and too far apart, names that say nothing,
  // the same bytes, tags that agree and disagree, a demo beside the record's take.
  let next = 1;
  const song = (filename, durationSec, extra = {}) => ({
    id: String(next++),
    title: filename.replace(/\.[^.]+$/, ''),
    artist: null,
    album: null,
    filename,
    durationSec,
    size: null,
    ...extra,
  });
  const LIBRARY = [
    song('Eminem - Berzerk (Official) (Explicit) [ab9176Srb5Y].mp3', 238.4),
    song('Some Other Song.mp3', 238),
    song('Eminem - Berzerk (Official) (Explicit).mp3', 239.1),
    song('Indila - Dernière Danse (Clip Officiel).mp3', 214),
    song('Indila - Dernière Danse (Clip Officiel) (1).mp3', 214.5),
    song('AURORA - Runaway [d_HlPboLRL8].mp3', 250),
    song('AURORA - Runaway.mp3', 250.8),
    song('AURORA - Runaway (1).mp3', 251.2),
    song('Daft Punk - One More Time.mp3', 320),
    song('Daft Punk - One More Time (1).mp3', 230),
    song('Tarkan - Şımarık.mp3', 233),
    song('Tarkan - Şımarık [abcdefghijk].mp3', 236),
    song('Daft Punk - Digital Love.mp3', 300),
    song('Daft Punk - Digital Love (1).mp3', 302),
    song('Daft Punk - Veridis Quo.mp3', 200),
    song('Daft Punk - Veridis Quo (1).mp3', 201.9),
    song('Daft Punk - Veridis Quo (2).mp3', 203.8),
    song('Sezen Aksu - Gülümse.mp3', 245),
    song('Sezen Aksu - Gulumse [xyzxyzxyzxy].mp3', 245.6),
    song('Track 01.mp3', 180, { size: 5_000_000 }),
    song('Track 01 (1).mp3', 180.5, { size: 5_000_000 }),
    song('Track 02.mp3', 180, { size: 4_000_000 }),
    song('Track 03.mp3', 180, { size: 4_000_000 }),
    song('a.mp3', 60, { title: 'Intro', artist: 'Kaan', album: 'Birinci' }),
    song('b.mp3', 60.5, { title: 'Intro', artist: 'Kaan', album: 'İkinci' }),
    song('c.mp3', 61, { title: 'Intro', artist: 'Kaan', album: 'Birinci (Deluxe)' }),
    song('duvet.mp3', 210, { title: 'Duvet (Acoustic)', artist: 'bôa' }),
    song('duvet2.mp3', 211, { title: 'Duvet', artist: 'bôa' }),
    song('bôa - Duvet.mp3', 211.1),
    song('yoru.mp3', 261, { title: '夜に駆ける', artist: 'YOASOBI' }),
    song('YOASOBI - 夜に駆ける [abcdefghij1].mp3', 261.05),
    song('Nameless - Song Nobody Timed.mp3', 0),
    song('Nameless - Song Nobody Timed (1).mp3', 0),
    song('x.mp3', 199.9, { title: 'Let Me Heal You (demo)', artist: 'Sea Wolf' }),
    song('y.mp3', 200, { title: 'Let Me Heal You', artist: 'Sea Wolf', size: 7_000_000 }),
    song('z.mp3', 200.05, { title: 'Let Me Heal You (Album Version)', artist: 'Sea Wolf', size: 7_100_000 }),
    song('Eminem - Rap God.mp3', 363, { title: 'Rap God', artist: 'EminemVEVO' }),
    song('Eminem - Rap God (1).mp3', 363.5, { title: 'Rap God', artist: 'Eminem' }),
  ];
  const ids = (groups) => groups.map((group) => group.map((track) => track.id));
  const APART = [[], [copies.pairKey('6', '7')], [copies.pairKey('6', '7'), copies.pairKey('7', '8'), copies.pairKey('6', '8')]];
  const WEIGHED = [
    [
      { id: '3', listens: 2, described: false, cover: false, inLibrary: true, durationSec: 200, size: 1, addedAt: 10 },
      { id: '1', listens: 5, described: false, cover: false, inLibrary: false, durationSec: 200, size: 1, addedAt: 20 },
    ],
    [
      { id: '1', listens: 0, described: false, cover: true, inLibrary: true, durationSec: 200, size: 1, addedAt: 10 },
      { id: '2', listens: 0, described: true, cover: true, inLibrary: true, durationSec: 200, size: 1, addedAt: 20 },
    ],
    [
      { id: '1', listens: 0, described: false, cover: false, inLibrary: false, durationSec: 200, size: 1, addedAt: 10 },
      { id: '2', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 1, addedAt: 20 },
    ],
    [
      { id: '1', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 8_000_000, addedAt: 10 },
      { id: '2', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 8_100_000, addedAt: 20 },
    ],
    [
      { id: '1', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 8_000_000, addedAt: 10 },
      { id: '2', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 8_200_000, addedAt: 20 },
    ],
    [
      { id: '7', listens: 1, described: true, cover: false, inLibrary: true, durationSec: 200, size: null, addedAt: 30 },
      { id: '5', listens: 1, described: false, cover: true, inLibrary: true, durationSec: 200, size: null, addedAt: 20 },
      { id: '6', listens: 1, described: true, cover: false, inLibrary: true, durationSec: 0, size: 3, addedAt: null },
    ],
    [
      { id: 'desktop:10', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: null, addedAt: null },
      { id: 'desktop:9', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: null, addedAt: null },
    ],
    [
      { id: 'desktop:4', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 1, addedAt: 5 },
      { id: '12', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 1, addedAt: 5 },
      { id: '3', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 200, size: 1, addedAt: 5 },
    ],
    [{ id: '4', listens: 0, described: false, cover: false, inLibrary: true, durationSec: 1, size: 1, addedAt: 1 }],
  ];
  const NAMES = ['Eminem - Berzerk (Official) (Explicit) [ab9176Srb5Y].mp3', 'Song (2011 Remaster).mp3', 'Song [Live].mp3', 'A (12).m4a', 'A (123).m4a', 'noextension', 'x [short].mp3'];
  const SAYS = ['track 01', '01 intro', 'audio track 3', 'eminem berzerk', 'kayit 12', '夜に駆ける', '夜に', 'abc defgh', 'abc defg', 'новая песня', 'yeni sarki'];
  const PAIRS_SAID = [null, '', 'not json', '{"a":1}', '["1:2", 3, "2:3", null]'];

  // What is set aside: songs with their folders and tags, rules of every kind, and the groups
  // the screens would key records and artists by.
  const ASIDE_TRACKS = [
    { id: 's1', folder: 'Music/Jukebox/Game/', tags: ['Soundtrack'] },
    { id: 's2', folder: 'Music/Jukebox/Game/OST/', tags: [] },
    { id: 's3', folder: 'Music/Jukebox/Gamer/', tags: ['  soundtrack '] },
    { id: 's4', folder: 'Music/Jukebox/', tags: ['Rock'] },
    { id: 's5', folder: null, tags: ['rock', 'live'] },
    { id: 's6', folder: 'music/jukebox/game', tags: [] },
    { id: 's7', folder: 'Music//Jukebox/Other/', tags: [] },
  ];
  const ASIDE_GROUPS = {
    albums: [{ key: 'game|ost', tracks: [{ id: 's2' }, { id: 's7' }] }, { key: 'rock|x', tracks: [{ id: 's4' }] }],
    artists: [{ key: 'nobuo', tracks: [{ id: 's1' }, { id: 's3' }] }],
    lists: { 7: ['s5', 'gone'], 8: [] },
  };
  const ASIDE_RULES = [
    [],
    [{ kind: 'track', key: 's4' }, { kind: 'track', key: 'gone' }],
    [{ kind: 'album', key: 'game|ost' }, { kind: 'album', key: 'nothing' }],
    [{ kind: 'artist', key: 'nobuo' }],
    [{ kind: 'list', key: '7' }, { kind: 'list', key: '8' }, { kind: 'list', key: '99' }],
    [{ kind: 'folder', key: 'Music/Jukebox/Game' }],
    [{ kind: 'folder', key: '/Music/Jukebox/' }],
    [{ kind: 'folder', key: '' }],
    [{ kind: 'tag', key: 'SOUNDTRACK' }, { kind: 'tag', key: 'live' }],
    [{ kind: 'weird', key: 'x' }, { kind: 'tag', key: 'rock' }, { kind: 'folder', key: 'Music/Jukebox/Other' }],
  ];
  const UNDER = [
    ['Music/Rec', 'Music/Rec'], ['Music/Records', 'Music/Rec'], ['Music/Rec/a', 'Music/Rec'], ['music/rec/', 'Music/Rec'],
    ['\\Music\\Rec\\a', 'Music/Rec'], [null, 'Music'], ['Music', ''], ['Music', '/'], ['', ''], ['Music//Rec', 'Music/Rec/'],
  ];
  const listOf = (key) => ASIDE_GROUPS.lists[key] ?? [];
  const groupsFor = { albums: () => ASIDE_GROUPS.albums, artists: () => ASIDE_GROUPS.artists, list: listOf };

  // Which songs could go to make room, in Berlin's zone like the statistics, so that a month
  // back is asked across summer time.
  const zoneBefore = process.env.TZ;
  process.env.TZ = 'Europe/Berlin';
  const day = 86_400_000;
  const at = (y, m, d, h = 12) => +new Date(y, m - 1, d, h);
  const NOW = at(2026, 8, 31, 10);
  const MB = 1024 * 1024;
  const SPACE_TRACKS = [
    { id: 'c1', size: 9 * MB, addedAt: at(2025, 1, 1) },
    { id: 'c2', size: 8 * MB, addedAt: at(2025, 1, 2) },
    { id: 'c3', size: 7 * MB, addedAt: at(2025, 1, 3) },
    { id: 'sk', size: 5 * MB, addedAt: at(2026, 8, 1) },
    { id: 'sk2', size: 5 * MB, addedAt: at(2026, 8, 1) },
    { id: 'np', size: 4 * MB, addedAt: at(2026, 2, 27) },
    { id: 'np2', size: 4 * MB, addedAt: at(2026, 2, 28, 23) },
    { id: 'np3', size: null, addedAt: null },
    { id: 'fg', size: 3 * MB, addedAt: at(2024, 1, 1) },
    { id: 'fg2', size: 3 * MB, addedAt: at(2026, 7, 1) },
    ...Array.from({ length: 25 }, (_, n) => ({ id: `big${String(n).padStart(2, '0')}`, size: (14 + n) * MB + (n % 3), addedAt: at(2026, 8, 20) })),
    { id: 'same1', size: 16 * MB, addedAt: at(2026, 8, 20) },
    { id: 'same0', size: 16 * MB, addedAt: at(2026, 8, 20) },
  ];
  const heard = (plays, completed, skips, lateSkips, skippedAfter, lastPlayedAt) => ({ plays, completed, skips, lateSkips, skippedAfter, lastPlayedAt });
  const LISTENING = {
    c1: heard(3, 3, 0, 0, null, NOW - day),
    sk: heard(1, 1, 3, 0, 12.5, NOW - day),
    sk2: heard(1, 1, 3, 1, 12.5, NOW - day),
    fg: heard(2, 2, 0, 0, null, at(2025, 12, 1)),
    fg2: heard(2, 2, 0, 0, null, at(2024, 12, 1)),
    big03: heard(1, 1, 0, 0, null, NOW - day),
  };
  const COPY_GROUPS = [{ keep: 'c1', ids: ['c1', 'c2'] }, { keep: 'gone', ids: ['gone', 'c3'] }];
  const listeningMap = new Map(Object.entries(LISTENING));
  const MONTHS = [6, 1, 12];
  const SKIPS = [
    { trackId: 'a', secondsPlayed: 2, durationSec: 200 },
    { trackId: 'a', secondsPlayed: 30, durationSec: 200 },
    { trackId: 'a', secondsPlayed: 70, durationSec: 200 },
    { trackId: 'b', secondsPlayed: 100, durationSec: 600 },
    { trackId: 'b', secondsPlayed: 89, durationSec: 600 },
    { trackId: 'c', secondsPlayed: 59, durationSec: null },
    { trackId: 'c', secondsPlayed: 61, durationSec: 0 },
    { trackId: 'd', secondsPlayed: 4.9, durationSec: 10 },
  ];
  const KINDS = [[4.99, 100], [5, 100], [33, 100], [33.4, 100], [89, 1000], [90, 1000], [59, null], [60, -1], [5, 12]];
  const BEFORE = [at(2026, 8, 31, 10), at(2026, 3, 31, 2), at(2026, 10, 25, 2), at(2024, 2, 29), at(2026, 1, 31, 23)];

  // The two readings, over made-up listens and lists in the database.
  const readListening = liftFrom('src/lib/space/read.ts', 'readListening', ['db', 'tallySkips'])(db, space.tallySkips);
  const readLists = liftFrom('src/lib/space/read.ts', 'readLists', ['db'])(db);
  const database = db();
  database.runSync('DELETE FROM plays');
  database.runSync('DELETE FROM skips');
  database.runSync('DELETE FROM playlist_tracks');
  database.runSync('DELETE FROM playlists');
  database.runSync('DELETE FROM set_aside');
  const HISTORY = {
    plays: [
      [1, 'u:1', 'One', 'A', 'one.mp3', 1000, 200, 1, null],
      [2, 'u:1', 'One', 'A', 'one.mp3', 3000, 20, 0, null],
      [3, 'u:2', 'Two', null, null, 2000, 100, 1, 'lastfm'],
      [4, 'u:6', 'Six', 'B', 'six.mp3', 500, 300, 1, null],
    ],
    skips: [
      [1, 'u:3', 'Three', 'C', 900, 3, 240],
      [2, 'u:3', 'Three', 'C', 950, 40, 240],
      [3, 'u:3', 'Three', 'C', 990, 200, 240],
      [4, 'u:1', 'One', 'A', 1100, 10, 0],
    ],
    playlists: [
      [900, 'Road', 10, 20, 'u:1', null, null, null, 50, null, null, null, null],
      [901, 'Favorites', 10, 30, null, null, null, 'favorites', null, null, null, null, null],
      [902, 'Tagged', 10, 40, null, null, 'rock', null, 60, null, null, null, null],
      [903, 'Older', 10, 15, 'u:3', null, null, null, null, null, null, null, null],
    ],
    playlist_tracks: [
      [900, 'u:1', 0, 1], [900, 'u:5', 1, 1], [900, 'u:2', 2, 1],
      [901, 'u:2', 0, 1], [901, 'u:3', 1, 1],
      [902, 'u:1', 0, 1],
      [903, 'u:3', 0, 1], [903, 'u:1', 1, 1],
    ],
    track_metadata: [
      ['u:1', 'manual', 'manual', 'One!', null, null, 'Pop', 2001, null, 100, null, null, null, null, null, null, null, null, null],
      ['u:2', 'matched', 'musicbrainz', 'One', 'A', 'Rec', null, 2000, 'https://x/a.jpg', 200, 3, 1, null, null, null, null, null, null, null],
      ['u:3', 'matched', 'itunes', 'Three', 'C', null, null, null, null, 50, null, null, null, null, null, null, null, null, null],
    ],
    track_tags: [['u:1', 'a', 0, 'manual'], ['u:1', 'b', 1, 'lookup'], ['u:2', 'b', 0, 'lookup'], ['u:2', 'c', 1, 'lookup'], ['u:3', 'd', 0, 'manual']],
    track_lyrics: [['u:1', 'la la', null, 10, null, 'lrclib', 0], ['u:2', null, null, 20, 30, null, 0], ['u:3', 'x', '[00:01]x', 5, null, 'manual', 250]],
    lyric_translations: [['u:1', 'tr', 'en', '[]', 10], ['u:2', 'tr', 'en', '["b"]', 5], ['u:3', 'de', 'en', '[]', 1]],
    shared_covers: [['u:1', 'file:///a.jpg', 1], ['u:2', 'file:///b.jpg', 2], ['u:3', 'file:///c.jpg', 3]],
    tape_marks: [[1, 'u:3', 12.5, 'here', 1], [2, 'u:4', 12.5, null, 2]],
    tape_listens: [[1, 'u:3', 100, 60], [2, 'u:5', 50, 30]],
    set_aside: [['track', 'u:1', 1], ['track', 'u:2', 2], ['track', 'u:3', 3], ['album', 'u:1', 4]],
    track_files: [
      ['u:1', 'one.mp3', 'Music/', 'One', 'A', 200, 1000, 1],
      ['u:3', 'three.mp3', 'Music/', 'Three', 'C', 240, 2000, 1],
      ['u:6', 'six.mp3', 'Music/', 'Six', 'B', 300, 3000, 1],
    ],
    track_pairs: [['u:1', 'u:9', 'asked', 1], ['u:3', 'u:8', 'apart', 2], ['u:7', 'u:3', 'asked', 3], ['u:6', 'u:2', 'asked', 4]],
  };
  const COLUMNS = {
    plays: 'id, track_id, title, artist, filename, started_at, seconds_played, completed, source',
    skips: 'id, track_id, title, artist, started_at, seconds_played, duration_sec',
    playlists: 'id, name, created_at, updated_at, cover_track_id, cover_uri, tag, kind, used_at, rules, pinned_at, origin, position',
    playlist_tracks: 'playlist_id, track_id, position, added_at',
    track_metadata:
      'track_id, status, source, title, artist, album, genre, year, artwork_url, fetched_at, track_number, disc_number, cover_searched_at, album_artist, cover_removed_at, latin_title, latin_artist, native_title, native_artist',
    track_tags: 'track_id, tag, position, source',
    track_lyrics: 'track_id, plain, synced, fetched_at, unreachable_at, source, offset_ms',
    lyric_translations: 'track_id, target, source, lines, translated_at',
    shared_covers: 'track_id, artwork_url, shared_at',
    tape_marks: 'id, track_id, position_sec, note, created_at',
    tape_listens: 'id, track_id, started_at, seconds_played',
    set_aside: 'kind, key, added_at',
    track_files: 'track_id, filename, folder, title, artist, duration_sec, size, seen_at',
    track_pairs: 'old_id, new_id, state, noted_at',
  };
  const ORDER = {
    plays: 'id', skips: 'id', playlists: 'id', playlist_tracks: 'playlist_id, position, track_id', track_metadata: 'track_id',
    track_tags: 'track_id, tag', track_lyrics: 'track_id', lyric_translations: 'track_id, target', shared_covers: 'track_id',
    tape_marks: 'id', tape_listens: 'id', set_aside: 'kind, key', track_files: 'track_id', track_pairs: 'old_id, new_id',
  };
  const fill = () => {
    for (const table of Object.keys(COLUMNS)) database.runSync(`DELETE FROM ${table}`);
    for (const [table, rows] of Object.entries(HISTORY)) {
      const columns = COLUMNS[table];
      const marks = columns.split(',').map(() => '?').join(', ');
      for (const row of rows) database.runSync(`INSERT INTO ${table} (${columns}) VALUES (${marks})`, ...row);
    }
  };
  const dump = () => Object.fromEntries(Object.keys(COLUMNS).map((table) => [table, database.getAllSync(`SELECT ${COLUMNS[table]} FROM ${table} ORDER BY ${ORDER[table]}`)]));
  fill();
  const listening = Object.fromEntries([...readListening()].sort(([a], [b]) => (a < b ? -1 : 1)));
  const listsOf = Object.fromEntries([...readLists()].sort(([a], [b]) => (a < b ? -1 : 1)));

  // A history moved, as the copies' deleting moves it (mergeSongs: readdress), and files
  // deleted, as every delete lets go of them (forgetTracks).
  const backupDb = {
    all: (sql, ...params) => database.getAllSync(sql, params),
    run: (sql, ...params) => {
      database.runSync(sql, params);
    },
    transaction: (work) => database.withTransactionSync(work),
  };
  const MOVES = [
    { moves: [{ from: 'u:1', to: 'u:2' }], stays: [] },
    { moves: [{ from: 'u:3', to: 'u:4' }, { from: 'u:1', to: 'u:2' }], stays: ['u:3'] },
    { moves: [{ from: 'u:2', to: 'u:1' }, { from: 'u:5', to: 'u:5' }], stays: ['u:2', 'u:1'] },
  ];
  const moved = MOVES.map(({ moves, stays }) => {
    fill();
    database.withTransactionSync(() => {
      identity.dropPairs(backupDb, moves);
      identity.readdress(backupDb, moves, (id) => stays.includes(id));
    });
    return { moves, stays, tables: dump() };
  });
  const forgetTracks = liftFrom('src/lib/media/remove.ts', 'forgetTracks', ['db', 'dropFromEveryList', 'forgetErased', 'marksChanged'])(
    db,
    dropFromEveryList,
    (ids) => identity.forgetFiles(backupDb, ids),
    () => {},
  );
  const FORGOTTEN = [['u:1'], ['u:3', 'u:6', 'nobody'], []];
  const forgotten = FORGOTTEN.map((gone) => {
    fill();
    forgetTracks(gone);
    return { gone, tables: dump() };
  });
  fill();
  const before = dump();
  for (const table of Object.keys(COLUMNS)) database.runSync(`DELETE FROM ${table}`);

  write('upkeep.json', {
    copies: {
      library: LIBRARY,
      found: APART.map((apart) => ({ apart, groups: ids(copies.findCopies(LIBRARY, new Set(apart))) })),
      keep: WEIGHED.map((group) => ({ copies: group, ...copies.chooseKeep(group) })),
      names: NAMES.map((name) => [name, copies.nameOfFile(name)]),
      says: SAYS.map((name) => [name, copies.namesASong(name)]),
      songNames: LIBRARY.map((track) => [track.title, track.artist, copies.songNameOf(track.title, track.artist)]),
      pairs: [[], ['a'], ['b', 'a', 'c'], ['3', '10', '2']].map((group) => [group, copies.pairsOf(group)]),
      apart: PAIRS_SAID.map((words) => [words, [...copies.parseApart(words)]]),
    },
    aside: {
      tracks: ASIDE_TRACKS,
      groups: ASIDE_GROUPS,
      kinds: aside.SET_ASIDE_KINDS,
      sets: ASIDE_RULES.map((rows) => ({ rows, ids: [...aside.setAsideIds(ASIDE_TRACKS, aside.setAsideOf(rows), groupsFor)].sort() })),
      under: UNDER.map(([path, folder]) => [path, folder, isUnder(path, folder)]),
    },
    space: {
      now: NOW,
      tracks: SPACE_TRACKS,
      listening: LISTENING,
      copies: COPY_GROUPS,
      groups: MONTHS.map((months) => ({ months, groups: space.freeUpCandidates(SPACE_TRACKS, listeningMap, COPY_GROUPS, NOW, months) })),
      freed: [[], ['c2', 'sk', 'nobody'], ['big24', 'big24', 'same1']].map((chosen) => {
        const groups = space.freeUpCandidates(SPACE_TRACKS, listeningMap, COPY_GROUPS, NOW);
        return [chosen, space.bytesFreed(groups, new Set(chosen))];
      }),
      skips: SKIPS,
      tally: Object.fromEntries([...space.tallySkips(SKIPS)].sort(([a], [b]) => (a < b ? -1 : 1))),
      kinds: KINDS.map(([seconds, length]) => [seconds, length, space.skipKind(seconds, length)]),
      before: BEFORE.flatMap((when) => MONTHS.map((months) => [when, months, space.monthsBefore(when, months)])),
      often: Object.values(LISTENING).map((heard) => [heard, space.skippedOften(heard)]),
      zone: process.env.TZ,
    },
    history: { columns: COLUMNS, before, listening, lists: listsOf, moved, forgotten },
  }, 'data', true);
  if (zoneBefore === undefined) delete process.env.TZ;
  else process.env.TZ = zoneBefore;

  // The words of the pages, each language's own. A line that says a size, a date or another
  // figure the phone works out is asked with a figure nobody would write, which is then put back
  // as a slot (`{size}`, `{date}`): its own number, decimal and date ways are the phone's.
  const SLOTS = { 9_000_001: '{size}', 9_000_002: '{skips}', 9_000_003: '{after}' };
  const WHEN = Date.UTC(1901, 0, 2);
  const slotted = (t, work) => {
    const { number, decimal, date } = t.format;
    t.format.number = (value) => SLOTS[value] ?? number(value);
    t.format.decimal = (value, places) => SLOTS[value] ?? decimal(value, places);
    t.format.date = (value) => (+value === WHEN ? '{date}' : date(value));
    try {
      return work();
    } finally {
      Object.assign(t.format, { number, decimal, date });
    }
  };
  WORDS_OF.upkeep = (t) => {
    const counted = countedIn(t);
    const said = sayIn(t);
    const copy = t.library.copies;
    const holds = (extra) => copy.holds({ listens: 0, described: false, cover: false, outside: false, ...extra });
    const holdsPart = (extra) => {
      const base = holds({});
      const whole = holds(extra);
      if (!whole.startsWith(`${base} · `)) throw new Error(`${whole} is not ${base} with a part after it`);
      return whole.slice(base.length + 3);
    };
    const s = t.space;
    return {
      selectAll: said('common.selectAll'),
      clear: said('common.clear'),
      tidy: said('settings.tidy'),
      unknownArtist: said('common.unknownArtist'),
      aside: {
        title: t.library.setAside.title,
        none: t.library.setAside.none,
        some: counted(t.library.setAside.some),
        note: t.library.setAside.note,
        empty: t.library.setAside.empty,
        kinds: t.library.setAside.kinds,
        songs: counted(t.library.setAside.songs),
        bringBack: t.library.setAside.bringBack,
        bringBackSpoken: t.library.setAside.bringBackSpoken('{name}'),
        addTag: t.library.setAside.addTag,
        noTags: t.library.setAside.noTags,
        // Under the head of a record's, an artist's or a folder's page (SetAsideLink).
        links: { album: t.library.setAside.album, artist: t.library.setAside.artist, folder: t.library.setAside.folder },
      },
      copies: {
        title: copy.title,
        some: counted(copy.some),
        note: copy.note,
        empty: copy.empty,
        cleanAll: counted(copy.cleanAll),
        deleteOthers: counted(copy.deleteOthers),
        different: copy.different,
        choose: copy.choose,
        keepHint: copy.keepHint,
        keeps: copy.keeps,
        goes: copy.goes,
        why: copy.why,
        yourChoice: copy.yourChoice,
        listens: counted((n) => holds({ listens: n })),
        described: holdsPart({ described: true }),
        cover: holdsPart({ cover: true }),
        outside: holdsPart({ outside: true }),
        deleted: counted(copy.deleted),
        notDeleted: copy.notDeleted,
        failed: copy.failed('{error}'),
      },
      space: {
        title: s.title,
        rowNote: s.rowNote,
        groups: s.groups,
        groupSize: counted((n) => s.groupSize(n, '{size}')),
        megabytes: slotted(t, () => s.megabytes(9_000_001)),
        gigabytes: slotted(t, () => s.gigabytes(9_000_001)),
        // A song never played says since when it has been on the phone: the desktop's own words.
        why: {
          copy: s.why.copy,
          skipped: counted((n) => slotted(t, () => s.why.skipped(9_000_002, n, 9_000_003))),
          forgotten: slotted(t, () => s.why.forgotten(WHEN)),
          large: s.why.large,
        },
        listSeparator: s.listSeparator,
        inLists: s.inLists('{names}'),
        showHint: s.showHint,
        tickGroup: s.tickGroup('{group}'),
        delete: counted((n) => s.delete(n, '{size}')),
        freed: counted((n) => s.freed(n, '{size}')),
        notDeleted: s.notDeleted,
        empty: s.empty,
      },
      favorites: t.lists.favorites.name,
    };
  };
}

// The words of every part above, in each of the app's languages (src/words): a file to each,
// and the languages themselves, named in their own words as the phone's picker lists them, with
// what each one's format makes of numbers, shares, dates and capitals, for the desktop's port of
// those to be held to. The months' and weekdays' short names are data, the rest is code there.
// The words the window's own parts say, wherever they are (src/words, the `Words` global): its
// buttons, the player's, the cards' answers, the headings over what plays next.
WORDS_OF.window = (t) => {
  const counted = countedIn(t);
  return {
    // The tabs down the left.
    tabs: { library: t.nav.library, lists: t.nav.lists, search: t.nav.search, stats: t.nav.stats, settings: t.nav.settings },
    back: t.common.back,
    close: t.common.close,
    cancel: t.common.cancel,
    save: t.common.save,
    play: t.common.play,
    pause: t.common.pause,
    next: t.common.nextTrack,
    previous: t.common.previousTrack,
    shuffle: t.common.shuffle,
    clearSearch: t.common.clearSearch,
    position: t.player.sheet.position,
    lyrics: t.player.sheet.lyrics,
    // Over the songs to come, with how many there are; over a tape's parts.
    upNext: counted(t.player.sheet.upNext),
    parts: counted(t.player.tape.parts),
    // The player's jumps, by the seconds they jump.
    backSeconds: counted(t.player.sheet.back),
    forwardSeconds: counted(t.player.sheet.forward),
    jumpBack: t.player.settings.jumps.back,
    jumpForward: t.player.settings.jumps.forward,
    opensPlayer: t.player.bar.opensPlayer,
    noLyrics: t.lyrics.none,
    followLyrics: t.lyrics.follow,
    trackMenu: t.library.trackMenu,
    view: t.library.screen.view,
    pinned: t.lists.screen.pinned,
    listMenu: t.lists.screen.listMenu,
    newList: t.lists.screen.newList,
    yourLists: t.lists.screen.yours,
    fromListening: t.lists.screen.fromListening,
    searchLists: t.lists.screen.search,
    followsTag: t.lists.screen.tagSheet.follows,
    smartList: t.smart.sign,
    shuffleList: t.lists.screen.shuffleList('{list}'),
  };
};
// The player's card of settings and its queue (PlayerSettings.tsx, TabbedCard.tsx,
// QueueList.tsx, AutoplayDivider.tsx; src/player_panel.rs, src/playing.rs): the gear, the card's
// tabs, the quick choices of the sound beside the ways to the whole of each, and the queue's
// cross and the heading over the songs picked to keep the music going.
WORDS_OF.panel = (t) => ({
  settings: t.player.sheet.playbackSettings,
  tabs: t.player.settings.tabs,
  sleep: t.player.tape.sleep,
  effects: t.player.settings.effects,
  moreEffects: t.player.settings.moreEffects,
  fewerEffects: t.player.settings.fewerEffects,
  allEffects: t.player.settings.allEffects,
  equalizerNote: t.player.settings.equalizer.note,
  // A tape's speed on its slider, and the button that puts it back.
  playback: t.player.settings.playback,
  normal: t.player.settings.normal,
  backToNormal: t.player.settings.backToNormal,
  speed: t.player.settings.speed,
  remove: t.player.queue.remove('{title}'),
  auto: {
    library: t.player.queue.auto.library,
    fresh: t.player.queue.auto.fresh,
    mixed: t.player.queue.auto.mixed,
    remove: t.player.queue.auto.remove,
    removeLabel: t.player.queue.auto.removeLabel,
    removeHint: t.player.queue.auto.removeHint,
  },
});
// The speed slider's arithmetic (player/playback.ts): where a value dragged to is snapped, and
// how a speed is written beside it in each language, for src/player_panel.rs to be held to.
{
  const playback = await import(`${android}/src/lib/player/playback.ts`);
  const dragged = [-1, 0, 0.4, 0.5, 0.52, 0.53, 0.74, 0.76, 0.964, 0.966, 1, 1.034, 1.036, 1.04, 1.07, 1.234, 1.5, 1.976, 1.999, 2, 2.5];
  write('panel.json', {
    speed: playback.SPEED,
    snap: dragged.map((value) => [value, playback.snap(value, playback.SPEED)]),
    written: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, [0.5, 0.75, 0.8, 1, 1.05, 1.2, 1.25, 1.75, 2].map((value) => [value, playback.formatSpeed(value, strings)])])),
  }, 'data');
}

// What stands where the cover is in the player (ui/coverLook.ts, ui/coverFace.ts, CoverFace.tsx,
// spectrum/TonearmView.kt, CoverLookSettings.tsx; src/face): the Look tab's words; the settings'
// keys and choices; the record's and the cassette's measures, colours and timings, read out of
// the phone's own files rather than copied; and the arithmetic of the arm, the reels and a
// record spun to a jump, worked out by the phone's own code, for src/face to be held to.
WORDS_OF.face = (t) => {
  const said = t.settings.coverLook;
  return {
    songs: said.songs,
    tapes: said.tapes,
    cover: said.cover,
    record: said.record,
    cassette: said.cassette,
    note: said.note,
    tonearm: said.tonearm,
    tonearmNote: said.tonearmNote,
    // What moves with the music: the row, its note, and each choice by its key with its line.
    motion: said.motion,
    motionNote: said.motionNote,
    motions: Object.fromEntries(MOTIONS.map((motion) => [motion, said[motion]])),
    motionNotes: said.notes,
  };
};
// The choices of what moves with the music, in their order (coverLook.ts).
const MOTIONS = Function(`return ${readFileSync(`${android}/src/lib/ui/coverLook.ts`, 'utf8').match(/^export const MOTIONS: readonly CoverMotion\[\] = (\[[^\]]*\]);$/m)?.[1]}`)();
{
  const face = await import(`${android}/src/lib/ui/coverFace.ts`);
  const lookSource = readFileSync(`${android}/src/lib/ui/coverLook.ts`, 'utf8');
  const looks = (name) => {
    const found = lookSource.match(new RegExp(`^const ${name}: readonly \\w+\\[\\] = (\\[[^\\]]*\\]);$`, 'm'))?.[1];
    if (!found) throw new Error(`${name} is not in coverLook.ts`);
    return Function(`return ${found}`)();
  };
  const arm = lookSource.match(/^const arm = lookStore\(SETTINGS\.tonearm, (\[[^\]]*\]) as const\);$/m)?.[1];
  if (!arm) throw new Error('the tonearm is not in coverLook.ts');
  const { SETTINGS } = await import(`${android}/src/lib/db/index.ts`);

  const faceFile = 'src/components/CoverFace.tsx';
  const faceSource = readFileSync(`${android}/${faceFile}`, 'utf8');
  const number = (name) => {
    const found = faceSource.match(new RegExp(`^const ${name} = ([^;]+);`, 'm'))?.[1];
    if (found == null) throw new Error(`${name} is not in ${faceFile}`);
    return Function(`return ${found.replace(/ as const$/, '')}`)();
  };
  // A colour as `#rrggbbaa`, the way every colour of the phone's themes is written for the desktop.
  const hexOf = (css) => {
    if (css == null || /^#[0-9a-f]{6}$/i.test(css)) return css ?? null;
    const found = css.match(/^rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)$/);
    if (!found) throw new Error(`${css} is not a colour the desktop reads`);
    const [r, g, b] = found.slice(1, 4).map(Number);
    return '#' + [r, g, b, Math.round(Number(found[4]) * 255)].map((part) => part.toString(16).padStart(2, '0')).join('');
  };
  // The colours its plain views are drawn in, by the name of each style, and how wide a border is.
  const sheet = faceSource.match(/^const styles = StyleSheet\.create\(\{([\s\S]*?)^\}\);$/m)?.[1];
  if (!sheet) throw new Error(`the styles are not in ${faceFile}`);
  const styles = {};
  for (const [, name, body] of sheet.matchAll(/^\s+(\w+): \{([^}]*)\}/gm)) {
    const colour = (key) => body.match(new RegExp(`${key}: '([^']+)'`))?.[1];
    const width = body.match(/borderWidth: ([^,}]+)/)?.[1]?.trim();
    styles[name] = {
      fill: hexOf(colour('backgroundColor')),
      edge: hexOf(colour('borderColor')),
      // StyleSheet.hairlineWidth is one pixel of the screen; otherwise points.
      edgeWidth: width == null ? null : width === 'StyleSheet.hairlineWidth' ? 'hairline' : Number(width),
      round: Number(body.match(/borderRadius: ([\d.]+)/)?.[1] ?? 0),
    };
  }
  for (const name of ['disc', 'groove', 'runOut', 'body', 'screw', 'label', 'head', 'hole', 'slot', 'window', 'pack', 'hub', 'hubHole', 'spoke']) {
    if (!styles[name]) throw new Error(`the style ${name} is not in ${faceFile}`);
  }
  const spunSource = faceSource.match(/^const spunThrough = ([^;]+);$/m)?.[1];
  if (!spunSource) throw new Error(`spunThrough is not in ${faceFile}`);
  const spunThrough = new Function('SPIN_ALL', 'SPIN_MOST', `return ${stripTypeScriptTypes(`(${spunSource})`)}`)(number('SPIN_ALL'), number('SPIN_MOST'));

  // The arm's own drawing: its colours and how far its headshell is turned in.
  const armFile = 'modules/jukebox-audio/android/src/main/java/expo/modules/jukeboxaudio/spectrum/TonearmView.kt';
  const armSource = readFileSync(`${android}/${armFile}`, 'utf8');
  const kotlinColour = (name) => {
    const found = armSource.match(new RegExp(`val ${name} = Color\\.(a?rgb)\\(([^)]*)\\)`));
    if (!found) throw new Error(`${name} is not in ${armFile}`);
    const parts = found[2].split(',').map((part) => Number(part.trim()));
    const [a, r, g, b] = found[1] === 'argb' ? parts : [255, ...parts];
    return '#' + [r, g, b, a].map((part) => part.toString(16).padStart(2, '0')).join('');
  };
  // How much of a paper sleeve's width its round label takes (media/standIns.ts).
  const standInLabel = Number(readFileSync(`${android}/src/lib/media/standIns.ts`, 'utf8').match(/^export const STAND_IN_LABEL = ([\d.]+);$/m)?.[1]);
  if (!standInLabel) throw new Error('STAND_IN_LABEL is not in standIns.ts');
  const offset = Number(armSource.match(/const val OFFSET = ([\d.]+)f/)?.[1]);
  if (!offset) throw new Error(`OFFSET is not in ${armFile}`);

  write('face.json', {
    keys: { song: SETTINGS.songLook, tape: SETTINGS.tapeLook, tonearm: SETTINGS.tonearm, motion: SETTINGS.coverMotion },
    songLooks: looks('SONG_LOOKS'),
    tapeLooks: looks('TAPE_LOOKS'),
    tonearm: Function(`return ${arm}`)(),
    recordTurnMs: face.RECORD_TURN_MS,
    reelTurnMs: face.REEL_TURN_MS,
    pivot: [face.PIVOT_X, face.PIVOT_Y],
    arm: face.ARM,
    grooves: [face.FIRST_GROOVE, face.LAST_GROOVE],
    record: { lines: number('GROOVES'), label: number('LABEL'), sheen: number('SHEEN').map(hexOf), sheenAt: number('SHEEN_AT') },
    cassette: { tall: number('CASSETTE_TALL'), window: number('WINDOW_TALL') },
    standInLabel,
    turning: {
      easeMs: number('EASE_MS'),
      spinMs: number('SPIN_MS'),
      spinMsATurn: number('SPIN_MS_A_TURN'),
      seekGapS: number('SEEK_GAP_S'),
      driftS: number('DRIFT_S'),
      catchUpMs: number('CATCH_UP_MS'),
      settleMs: number('SETTLE_MS'),
      coastS: number('COAST_S'),
      runS: number('RUN_S'),
      spinAll: number('SPIN_ALL'),
      spinMost: number('SPIN_MOST'),
    },
    styles,
    tonearmView: { body: kotlinColour('BODY'), shine: kotlinColour('SHINE'), cartridge: kotlinColour('CARTRIDGE'), rim: kotlinColour('RIM'), offset },
    // Worked out by the phone.
    woundTo: [[0, 0.4], [1, 0.4], [0.5, 0.4], [0.25, 0.42], [0.9, 0.42], [-1, 0.4], [2, 0.4], [Number.NaN, 0.4]].map(([share, hub]) => [Number.isNaN(share) ? null : share, hub, face.woundTo(share, hub)]),
    armTurn: [[0.46, 300], [0.4, 300], [0.35, 300], [0.3, 300], [0.24, 300], [0.46, 512], [0.24, 77]].map(([from, size]) => [from, size, face.armTurn(from * size, size)]),
    spunThrough: [0, 0.4, 1, 1.9, 2, 3, 3.5, 6, 12, 36, 100, 1000].map((turns) => [turns, spunThrough(turns)]),
  }, 'data');
}

// What moves with the music in the player (spectrum/*.kt, Spectrum.tsx; src/audio/spectrum.rs,
// src/spectrum): its own script, which compiles the phone's Kotlin to write down its answers.
await (await import(resolve(here, 'scripts/spectrum/export.mjs'))).default(android, write);

// The themes' names and their shelves' (`<group>Group`), by the keys the themes name them by.
WORDS_OF.themes = (t) => t.themes;
// Words many places say alike: counts of things, and what stands in for a name not known.
WORDS_OF.common = (t) => {
  const counted = countedIn(t);
  return {
    tracks: counted(t.common.tracks),
    albums: counted(t.common.albums),
    lists: counted(t.common.lists),
    files: counted(t.common.files),
    minutes: counted(t.common.minutes),
    hours: counted(t.common.hours),
    unknownArtist: t.common.unknownArtist,
    // What a row pulled sideways uncovers (SwipeRow): the queue's row taken out, a song's row of
    // the Library put next or at the end of the queue.
    remove: t.common.remove,
    swipePlayNext: t.library.screen.swipePlayNext,
    swipeQueue: t.library.screen.swipeQueue,
  };
};
// The Library tab: its views on the tray, what its search box says over each, its orders in
// words, the kinds of page it opens, and a length as the phone writes one (formatDuration).
WORDS_OF.library = (t) => {
  const counted = countedIn(t);
  const screen = t.library.screen;
  return {
    views: t.library.views,
    searchShort: screen.searchShort,
    sortedBy: screen.sortedBy,
    groupSortedBy: screen.groupSortedBy,
    kinds: { album: t.nav.album, artist: t.nav.artist, folder: t.nav.folder },
    // The button beside the order: how the view is drawn (looks), said with `view` before it;
    // and a folder's row in the tree, how many folders are in it.
    view: screen.view,
    looks: screen.looks,
    lookSwitch: screen.lookSwitch,
    // The shuffle button over the music (LibraryScreen's Shuffle all, lists/shuffleSource.ts):
    // what it says, its menu held, and its two rows under Settings › Library; `{name}` where
    // what it plays goes. Its note speaks of the phone's widget and car: the desktop's own.
    shuffleAll: screen.shuffleAll,
    // What a record held offers (AlbumMenu): choosing its songs, finding the rest of it, looking
    // it up, setting it aside and bringing it back; each a label and a hint.
    albumActions: t.library.albumActions,
    // The artists' map (ArtistMap.tsx, the Artists view's second look): its words, how many
    // artists a card speaks of, and its cards' Close.
    artistMap: { ...screen.artistMap, artists: counted(t.common.artists), close: t.common.close },
    // The heads of the song table's columns (SongTable, the desktop's own list of songs),
    // from the details' names of the fields, the length of a file, Stats' plays and the
    // order's Added; `#` for the place in a record or a list.
    columns: {
      title: t.details.general.fields.title,
      artist: t.details.general.fields.artist,
      album: t.details.general.fields.album,
      year: t.details.general.fields.year,
      length: t.details.general.length,
      plays: t.stats.figures.plays,
      added: screen.sortShort.added,
      cover: t.settings.coverLook.cover,
    },
    // The page Find the rest of this album opens (album-rest.tsx): every track of the record, the
    // ones here and the missing ones to download; `{year}` where the year goes.
    rest: (({ release, have, disc, download, ordered, source, byHandLabel, failed, ...rest }) => ({
      ...rest,
      // Where the list was read from: MusicBrainz, or YouTube and `{list}` the playlist and whose.
      source: { musicbrainz: source.musicbrainz, youtube: source.youtube('{list}', '') },
      ordered: counted((n) => ordered(n)),
      title: t.nav.albumRest,
      tryAgain: t.common.tryAgain,
      release: counted((n) => release(n, null)),
      releaseYear: counted((n) => release(n, 1999).replace('1999', '{year}')),
      have: counted((n, m) => have(n, m), OTHERS),
      disc: counted((n) => disc(n)),
      download: counted((n) => download(n)),
      failed: (({ tooOld, ...said }) => said)(failed),
    }))(t.library.rest),
    shuffle: (({ note, spoken, ...rest }) => ({ ...rest, spoken: spoken('{name}') }))(t.library.shuffle),
    folders: counted(screen.folders),
    // The Tracks view's shelves (Shelves.tsx): each shelf's name (`{hour}` where the hour goes),
    // the heading of the songs under them, and what the buttons by a shelf's name say they do
    // (`{name}` the shelf's).
    shelf: (({ around, play, shuffle, queue, ...rest }) => ({
      ...rest,
      around: around('{hour}'),
      play: play('{name}'),
      shuffle: shuffle('{name}'),
      queue: queue('{name}'),
    }))(screen.shelf),
    // The rack (CoverFlow): what the sleeve in front and one beside it say they do, and what
    // stands there with no records.
    rack: {
      open: t.library.rack.open('{name}'),
      openHint: t.library.rack.openHint,
      bringForward: t.library.rack.bringForward,
      noAlbums: t.library.noAlbums,
    },
    duration: {
      seconds: counted(t.stats.duration.seconds),
      minutes: counted(t.stats.duration.minutes),
      hours: counted(t.stats.duration.hours),
      hoursMinutes: counted(t.stats.duration.hoursMinutes, OTHERS.filter((m) => m < 60)),
    },
  };
};
// Stats: its periods as they are chosen and as titles, what a total is set against, its figures
// and lists, and its columns' days and months said in full. Those made from a date are asked at
// a day of each month on each weekday (24th, a figure found nowhere else in them) and at each
// month of a year, `{d}` where the day went and `{y}` the year.
WORDS_OF.stats = (t) => {
  const s = t.stats;
  const counted = countedIn(t);
  const PERIODS = ['day', 'week', 'month', 'year'];
  const WHICH = ['last', 'this', 'rolling'];
  const onWeekday = (month, weekday) => {
    for (let year = 2026; ; year++) {
      const date = new Date(year, month, 24, 12);
      if ((date.getDay() + 6) % 7 === weekday) return date;
    }
  };
  const MONTHS = [...Array(12).keys()];
  const slotted = (line, figure, slot) => {
    if (!line.includes(figure)) throw new Error(`${line} has no ${figure}`);
    return line.replace(figure, slot);
  };
  return {
    labels: s.period.labels,
    which: s.period.which,
    allTime: s.period.allTime,
    monthOf: MONTHS.map((m) => slotted(s.period.monthOf(new Date(2026, m, 1, 12)), '2026', '{y}')),
    versus: Object.fromEntries(PERIODS.map((period) => [period, Object.fromEntries(WHICH.map((which) => [which, s.period.versus(period, which)]))])),
    figures: { plays: s.figures.plays, tracks: s.figures.tracks, artists: s.figures.artists, finished: s.figures.finished, aDay: s.figures.aDay, peakHour: s.figures.peakHour, streak: s.figures.streak },
    days: counted(s.figures.days),
    // Monday first, as the week is drawn.
    day: MONTHS.map((m) => [...Array(7).keys()].map((w) => slotted(s.chart.day(onWeekday(m, w)), '24', '{d}'))),
    month: MONTHS.map((m) => slotted(s.chart.month(new Date(2026, m, 1, 12)), '2026', '{y}')),
    screen: {
      emptyTitle: s.screen.emptyTitle,
      emptyBody: s.screen.emptyBody,
      nothingYet: s.screen.nothingYet,
      time: s.screen.time,
      plays: s.screen.plays,
      playsCount: counted(s.screen.playsCount),
      was: s.screen.was('{before}'),
      // A change up and a change down, `{n}` its size.
      changeUp: slotted(s.screen.changeFigure(987), '987', '{n}'),
      changeDown: slotted(s.screen.changeFigure(-987), '987', '{n}'),
      against: s.screen.against('{comparison}', '{before}'),
      lists: s.screen.lists,
      lookUpForGenres: s.screen.lookUpForGenres,
      nothingInPeriod: s.screen.nothingInPeriod,
    },
  };
};
// The Lists tab: the lists made from listening, the order said aloud, what the tab says with
// nothing to show, the kind of page a list opens as, and where a song's words came from.
// The editor of a smart list's rules (smart-list.tsx): its words, each field's name, each way
// of asking (a number's in the kind of thing it counts), a rule's number with what it counts,
// the orders, the count under the rules, and why it cannot be saved yet; with the question asked
// before what was written goes unsaved (the details').
WORDS_OF.smart = (t) => {
  const counted = countedIn(t);
  const editor = t.smart.editor;
  return {
    newTitle: editor.newTitle,
    editTitle: editor.editTitle,
    name: editor.name,
    namePlaceholder: editor.namePlaceholder,
    match: editor.match,
    all: editor.all,
    any: editor.any,
    rules: editor.rules,
    noRules: editor.noRules,
    addRule: editor.addRule,
    removeRule: counted(editor.removeRule),
    chooseField: editor.chooseField,
    asksAbout: editor.asksAbout('{field}'),
    chooseTag: editor.chooseTag,
    tagSheet: editor.tagSheet,
    noTags: editor.noTags,
    textPlaceholder: editor.textPlaceholder,
    tagPlaceholder: editor.tagPlaceholder,
    valueOf: editor.valueOf('{field}', '{op}'),
    fromOf: editor.fromOf('{field}'),
    toOf: editor.toOf('{field}'),
    and: editor.and,
    limit: editor.limit,
    limitOff: editor.limitOff,
    limitOn: editor.limitOn,
    order: editor.order,
    matching: counted(editor.matching),
    matchingKept: counted(editor.matchingKept, OTHERS),
    save: editor.save,
    create: editor.create,
    problems: {
      name: editor.problems.name,
      text: editor.problems.text,
      value: editor.problems.value,
      range: editor.problems.range,
      rule: counted(editor.problems.rule),
    },
    fields: t.smart.fields,
    ops: t.smart.ops,
    units: {
      days: counted(t.smart.units.days),
      minutes: counted(t.smart.units.minutes),
      times: counted(t.smart.units.times),
      songs: counted(t.smart.units.songs),
    },
    orders: t.smart.orders,
    unsaved: t.details.unsaved,
  };
};
// A song shared (lib/share/song.ts, ways.ts): its link, made and read back by the phone's own
// code from made-up songs and links, well and badly made (data/share.json); and the words of the
// card that asks how it goes (ShareMenu).
{
  const share = await import(`${android}/src/lib/share/song.ts`);
  const SONGS = [
    { title: 'Smooth Criminal', artist: 'Michael Jackson', album: 'Bad', durationSec: 257.4, video: 'h_D3VFfhvs4' },
    { title: 'Değeri Bilinmemiş Çocuk', artist: 'orkundk', album: null, durationSec: null, video: null },
    { title: '悪ノ娘', artist: '鏡音リン', album: null, durationSec: 270.5, video: 'not a video!' },
    { title: '  Untitled\u001fpart  ', artist: '  ', album: null, durationSec: 0, video: 'abc_DEF-12' },
    { title: 'x'.repeat(250), artist: '😀'.repeat(150), album: null, durationSec: -3, video: null },
  ];
  const v1 = (body) => `https://jukeboxandroid.github.io/s#v1.${btoa(body).replace(/=+$/, '')}`;
  const LINKS = [
    ...SONGS.map((song) => share.linkFor(song)),
    'https://jukeboxandroid.github.io/s#v1.eyJ0IjoiU21vb3RoIENyaW1pbmFsIiwiYSI6Ik1pY2hhZWwgSmFja3NvbiIsImwiOiJCYWQiLCJkIjoyNTd9',
    `  ${share.linkFor(SONGS[0]).replace('https://jukeboxandroid', 'HTTP://JukeboxAndroid').replace('/s#', '/S//#')}  `,
    share.linkFor(SONGS[0]).replace('jukeboxandroid.github.io', 'example.com'),
    share.linkFor(SONGS[0]).replace('/s#', '/other#'),
    'https://jukeboxandroid.github.io/s#2.@@@', 'https://jukeboxandroid.github.io/s#v9.abc', 'https://jukeboxandroid.github.io/s', '',
    'https://jukeboxandroid.github.io/s?x=1#2.' + btoa('Title\u001fArtist\u001f12.6\u001fabcdefg').replace(/=+$/, ''),
    'https://jukeboxandroid.github.io/s#2.' + btoa('Title\u001f\u001fnope').replace(/=+$/, ''),
    v1(JSON.stringify({ t: 'x'.repeat(500), a: 7, d: -4, y: 'not a video id!' })),
    v1(JSON.stringify({ a: 'no title' })), v1('not json'), v1(JSON.stringify({ t: 'Long', d: 90000 })),
  ];
  write('share.json', {
    links: SONGS.map((song) => [song, share.linkFor(song), share.lineFor(song)]),
    read: LINKS.map((link) => [link, share.songOfLink(link)]),
  }, 'data');
}
WORDS_OF.share = (t) => ({
  title: t.share.ways.title,
  link: t.share.ways.link,
  linkDetail: t.share.ways.linkDetail,
});
// A song's link opened (SharedSongPage, share/foreign.ts): what a link of YouTube's or Spotify's
// is to, a Spotify page's tags, a video's name read as a song's, and which songs of a library a
// song shared is (matchesOf, looseSongKey), all by the phone's own code (data/shared.json); and
// the page's words.
{
  const foreign = await import(`${android}/src/lib/share/foreign.ts`);
  const share = await import(`${android}/src/lib/share/song.ts`);
  const { nameOfVideo } = await import(`${android}/src/lib/discover/verify.ts`);
  const { looseSongKey } = await import(`${android}/src/lib/discover/variants.ts`);
  const LINKS = [
    'https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=abc', 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
    'https://youtube.com/watch?feature=x&v=dQw4w9WgXcQ', 'https://m.youtube.com/watch?v=dQw4w9WgXcQ',
    'https://youtu.be/dQw4w9WgXcQ?t=12', 'https://youtu.be/', 'https://youtu.be/short', 'https://music.youtube.com/playlist?list=PL123',
    'https://music.youtube.com/channel/UC123', 'https://www.youtube.com/watch?v=dQw4w9WgXc', 'HTTPS://MUSIC.YOUTUBE.COM/watch?v=dQw4w9WgXcQ',
    'https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=1', 'https://open.spotify.com/intl-tr/track/4cOdK2wGLETKBW3PvgPWqT',
    'https://open.spotify.com/album/4cOdK2wGLETKBW3PvgPWqT', 'https://open.spotify.com/track/short', 'https://open.spotify.com/',
    'ftp://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT', 'https://example.com/watch?v=dQw4w9WgXcQ', 'not a link', '', '  https://youtu.be/dQw4w9WgXcQ  ',
    'https://jukeboxandroid.github.io/s#2.abc', 'http://youtu.be/dQw4w9WgXcQ', 'https://music.youtube.com/watch?v=dQw4w9WgXcQ+',
  ];
  const TEXTS = [
    'Listen to this https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=1 now', 'Rick Astley - Never Gonna Give You Up\nhttps://youtu.be/dQw4w9WgXcQ',
    'nothing here', 'https://example.com and https://music.youtube.com/watch?v=dQw4w9WgXcQ', 'www.youtube.com/watch?v=dQw4w9WgXcQ',
  ];
  const page = (tags) => `<!doctype html><html><head>${tags.map(([key, value]) => `<meta property="${key}" content="${value}"/>`).join('')}</head></html>`;
  const PAGES = [
    page([['og:title', 'Smooth Criminal - 2012 Remaster'], ['music:musician_description', 'Michael Jackson'], ['og:description', 'Michael Jackson · Bad 25th Anniversary · Song · 1987'], ['music:duration', '257']]),
    page([['og:title', 'Rock &amp; Roll &quot;Live&quot; &#39;77'], ['og:description', 'Led Zeppelin'], ['music:duration', 'abc']]),
    `<meta name="og:title" content="  Değeri Bilinmemiş Çocuk "><META NAME="music:duration" CONTENT="0">`,
    page([['og:description', 'No title · here']]), page([['og:title', '']]), '',
  ];
  const VIDEOS = [
    ['Rick Astley - Never Gonna Give You Up (Official Music Video)', 'Rick Astley'], ['Numb', 'Linkin Park - Topic'], ['Thriller', 'MichaelJacksonVEVO'],
    ['Bury the Light', 'Casey Edwards'], ['Anything', ''], ['  ', 'Someone'], ['Tarkan - Şımarık (feat. Nobody)', 'TarkanVEVO'], ['Song', 'VEVO'],
  ];
  const LIBRARY = [
    { id: 'a', title: 'Numb', artist: 'Linkin Park', durationSec: 185 }, { id: 'b', title: 'Numb (2011 Remaster)', artist: 'Linkin Park', durationSec: 186 },
    { id: 'c', title: 'Numb (Live)', artist: 'Linkin Park', durationSec: 200 }, { id: 'd', title: 'Numb', artist: 'Linkin Park feat. Jay-Z', durationSec: 205 },
    { id: 'e', title: 'Numb', artist: null, durationSec: 185 }, { id: 'f', title: 'Şımarık', artist: 'Tarkan', durationSec: 230 },
    { id: 'g', title: 'Tarkan - Şımarık', artist: 'Tarkan', durationSec: 231 }, { id: 'h', title: 'Smooth Criminal (2012 Remaster)', artist: 'Michael Jackson', durationSec: 257 },
  ];
  const SONGS = [
    { title: 'Numb', artist: 'Linkin Park', album: null, durationSec: 185, video: null }, { title: 'Numb', artist: 'Linkin Park', album: null, durationSec: null, video: null },
    { title: 'NUMB', artist: 'linkin park', album: null, durationSec: 300, video: null }, { title: 'Numb', artist: null, album: null, durationSec: 185, video: null },
    { title: 'Simarik', artist: 'TARKAN', album: null, durationSec: 228, video: null }, { title: 'Smooth Criminal', artist: 'Michael Jackson', album: 'Bad', durationSec: 257, video: null },
    { title: 'Nothing', artist: 'Nobody', album: null, durationSec: 1, video: null },
  ];
  write('shared.json', {
    links: LINKS.map((link) => [link, foreign.foreignLink(link)]),
    within: TEXTS.map((text) => [text, foreign.foreignLinkIn(text)]),
    spotify: PAGES.map((each) => [each, foreign.spotifySong(each)]),
    videos: VIDEOS.map(([title, channel]) => [title, channel, nameOfVideo({ title, channel }, null)]),
    library: LIBRARY,
    matches: SONGS.map((song) => [song, share.matchesOf(song, LIBRARY).map(({ track, likeness }) => [track.id, likeness])]),
    keys: LIBRARY.map((track) => [track.title, track.artist, looseSongKey(track)]),
  }, 'data');
}
WORDS_OF.shared = (t) => ({
  title: t.share.title,
  unreadable: t.share.unreadable,
  noSongLink: t.share.noSongLink,
  onlySongs: t.share.onlySongs('{service}'),
  notReached: t.share.notReached('{service}'),
  inLibrary: t.share.inLibrary,
  otherCut: t.share.otherCut('{length}'),
  notInLibrary: t.share.notInLibrary,
  play: t.share.play,
  queue: t.share.queue,
  download: t.share.download,
  retry: sayIn(t)('common.retry'),
});
// Choosing songs in the library (media/selection.ts; useDragSelect.ts, its responder driven here
// with the rows' places as a finger would drag down their boxes, React and React Native standing
// in by a line each): a group's box, a press of it and whether all is chosen; runs dragged
// (data/selection.json). And the words of choosing and of what is done to what is chosen
// (LibraryScreen's bar, SelectionActions).
{
  const { registerHooks: hooks } = await import('node:module');
  hooks({
    resolve(specifier, context, next) {
      if (!(context.parentURL ?? '').includes('useDragSelect')) return next(specifier, context);
      const stand = {
        react: 'export const useRef = (v) => ({ current: v }); export const useCallback = (f) => f; export const useMemo = (f) => f();',
        'react-native': 'export const PanResponder = { create: (config) => ({ panHandlers: config }) };',
        './haptics': 'export const haptic = () => {};',
      }[specifier];
      return stand ? { url: `data:text/javascript,${encodeURIComponent(stand)}`, shortCircuit: true } : next(specifier, context);
    },
  });
  const selection = await import(`${android}/src/lib/media/selection.ts`);
  const { useDragSelect, CHECKBOX_COLUMN } = await import(`${android}/src/lib/ui/useDragSelect.ts`);
  const GROUPS = [
    [['a', 'b'], []], [['a', 'b'], ['a']], [['a', 'b'], ['a', 'b', 'c']], [[], ['a']], [['a', 'b', 'c'], ['x']], [['a'], ['a']], [['a', 'b'], ['b', 'x']],
  ];
  const ROW = 68;
  const drag = (ids, selected, rows) => {
    let now = new Set(selected);
    const handle = useDragSelect({ ids, rowHeight: ROW, columns: 1, enabled: true, selected: now, onChange: (next) => (now = next) });
    handle.onWidth(400);
    const at = (row) => ({ nativeEvent: { pageX: CHECKBOX_COLUMN / 2, pageY: row * ROW + ROW / 2 } });
    const touch = handle.panHandlers;
    if (!touch.onStartShouldSetPanResponder(at(rows[0]))) throw new Error('a drag on a box is not taken');
    touch.onPanResponderGrant(at(rows[0]));
    for (const row of rows.slice(1)) touch.onPanResponderMove(at(row));
    touch.onPanResponderRelease();
    return { ids, selected, rows, after: [...now] };
  };
  const SIX = ['a', 'b', 'c', 'd', 'e', 'f'];
  write('selection.json', {
    checkboxColumn: CHECKBOX_COLUMN,
    groups: GROUPS.map(([group, selected]) => {
      const held = group.map((id) => ({ id }));
      const chosen = new Set(selected);
      return {
        group, selected, mark: selection.markOf(held, chosen), toggled: [...selection.withGroupToggled(chosen, held)],
        holdsAll: selection.holdsAll(chosen, new Set(group)),
      };
    }),
    drags: [
      drag(SIX, [], [1, 2, 3]), drag(SIX, ['b'], [1, 2, 4]), drag(SIX, ['f'], [4, 2, 0]), drag(SIX, [], [2, 4, 1]), drag(SIX, ['c', 'd'], [3, 3, 5, -4]),
      drag(SIX, [], [0, 9]), drag(SIX, ['a', 'b', 'c', 'd', 'e', 'f'], [5, 0]), drag(SIX, ['x'], [0]), drag(['only'], [], [0, 3, -1]),
    ],
  }, 'data');
}
WORDS_OF.selection = (t) => {
  const counted = countedIn(t);
  const said = sayIn(t);
  const s = t.details.selection;
  return {
    select: t.library.screen.selectTracks,
    stop: t.library.screen.stopSelecting,
    selected: counted(t.library.screen.selected),
    selectAll: said('common.selectAll'),
    clear: said('common.clear'),
    addToQueue: said('common.addToQueue'),
    addToList: t.library.screen.addToList,
    addTag: t.library.screen.addTag,
    add: said('common.add'),
    more: s.more,
    heading: counted(s.heading),
    quickList: s.quickList,
    quickLookUp: s.quickLookUp,
    actions: Object.fromEntries(Object.entries(s.actions).map(([key, entry]) => [key, { label: entry.label, hint: entry.hint }])),
    busy: s.busy,
    tagHeading: counted(t.details.tagPrompt.heading),
    tagPlaceholder: t.details.tagPrompt.placeholder,
    tagAdded: counted((n) => s.tagAdded('{tag}', n)),
    removeTagHeading: counted(s.removeTagHeading),
    tagOption: counted((n) => s.tagOption('{tag}', n)),
    noTags: s.noTags,
    tagRemoved: counted((n) => s.tagRemoved('{tag}', n)),
    resetQuestion: counted(s.resetQuestion),
    resetBody: s.resetBody,
    reset: t.details.library.reset,
    // Several songs edited at once (EditForm) and one picture chosen for all of them.
    quickEdit: s.quickEdit,
    editHeading: counted(s.editHeading),
    editHint: s.editHint,
    keepEach: s.keepEach,
    empty: s.empty,
    clearOn: s.clearOn,
    cleared: s.cleared,
    edited: counted(s.edited),
    cancel: said('common.cancel'),
    save: said('common.save'),
    coverChosen: counted(t.library.albumTools.coverChosen),
    pictureFailed: said('common.pictureFailed'),
  };
};
WORDS_OF.tab = (t) => ({
  auto: t.lists.auto,
  spoken: t.lists.screen.order.spoken,
  noMatch: t.lists.screen.noMatch,
  heardEmpty: t.lists.screen.heardEmpty,
  nothingYet: t.lists.screen.empty,
  list: t.nav.list,
  lyricsFrom: t.lyrics.from,
  // A list's row and its page: a smart list's songs, a tag's tracks and the tag, what the page
  // says under its name and with nothing in it.
  smartDetail: countedIn(t)(t.smart.detail),
  followingTag: countedIn(t)((n) => t.lists.screen.followingTag(n, '{tag}')),
  everythingTagged: t.lists.list.everythingTagged('{tag}'),
  smartHint: t.smart.hint,
  away: countedIn(t)(t.lists.list.away),
  favoritesKept: t.lists.favorites.kept,
  smartEmpty: t.smart.empty,
  empty: t.lists.list.empty,
});
// A backup taken out and brought in (Settings › Your data): its two rows, what came of each, the
// question asked before one is brought in and what it says of the backup (BackupSheet), the
// songs' sentence as far as it says how many of the backup's songs are here (its first: the rest
// speaks of a phone).
WORDS_OF.backup = (t) => {
  const counted = countedIn(t);
  const first = (line) => line.match(/^.*?(?:[.!?](?=\s|$)|。)/u)?.[0] ?? line;
  return {
    exportAll: { title: t.settings.exportAll.title, note: t.settings.exportAll.note, failed: t.settings.exportAll.failed },
    importBackup: { title: t.settings.importBackup.title, note: t.settings.importBackup.note },
    saved: t.common.saved,
    imported: t.backup.imported,
    importing: t.backup.importing,
    question: t.backup.question,
    // When it was made and by which app, as far as the backup says (made).
    made: {
      both: t.backup.made('{when}', '{app}'),
      undated: t.backup.made(null, '{app}'),
      unsigned: t.backup.made('{when}', null),
      neither: t.backup.made(null, null),
    },
    listens: counted(t.backup.listens),
    tagged: counted(t.backup.tagged),
    withLyrics: counted(t.backup.withLyrics),
    followed: counted(t.backup.followed),
    songs: counted((found, total) => first(t.backup.songs(found, total)), OTHERS.filter((m) => m > 0)),
    // Their hints are the desktop's own (data/words/desktop.json): the phone's say "this phone".
    merge: t.backup.merge,
    replace: t.backup.replace,
    import: t.common.import,
    notABackup: t.backup.notABackup,
    newer: t.backup.newer,
    unreadable: t.common.fileUnreadable,
    failed: t.settings.importBackup.failed,
  };
};
// A run of lookups over many songs, as the phone's Tags screen, a record's page and the end of a
// run say it (metadata/bulk.ts, outcome.ts; the Tags screen's head; AlbumTools.tsx). The Tags
// screen's count of the library, a join of up to four pieces, is asked piece by piece: the
// pieces are put together as the phone does, which the export holds to its whole line.
WORDS_OF.lookup = (t) => {
  const counted = countedIn(t);
  const said = t.details.library;
  const tools = t.library.albumTools;
  const piece = (at, from) => counted((n) => {
    const figures = [0, 0, 0, 0];
    figures[at] = n;
    if (at === 1 && n === 0) return '';
    const parts = said.summary(...figures).split(' · ');
    return from === 'start' ? parts[at] : parts[parts.length - from];
  });
  for (const figures of [[3, 0, 4, 5], [1, 2, 21, 0], [1234, 7, 0, 1]]) {
    const pieces = [said.summary(figures[0], 0, 0, 0).split(' · ')[0]];
    if (figures[1] > 0) pieces.push(said.summary(0, figures[1], 0, 0).split(' · ')[1]);
    pieces.push(said.summary(0, 0, figures[2], 0).split(' · ').at(-2), said.summary(0, 0, 0, figures[3]).split(' · ').at(-1));
    if (pieces.join(' · ') !== said.summary(...figures)) throw new Error(`the Tags count is not its pieces: ${said.summary(...figures)}`);
  }
  return {
    tags: t.nav.tags,
    tagsNote: t.settings.tags.note,
    lookUpMissing: said.lookUpMissing,
    lookUpCovers: t.details.selection.actions.covers.label,
    lookUpCoversHint: t.details.selection.actions.covers.hint,
    stop: said.stop,
    lookingUp: said.lookingUp,
    lookingUpProgress: counted((n, m) => said.lookingUpProgress(n, m), OTHERS),
    lookingUpAlbum: counted((n, m) => said.lookingUpAlbum('{album}', n, m), OTHERS),
    coversProgress: counted((n, m) => t.details.selection.coversProgress(n, m), OTHERS),
    soFar: counted((n, m) => said.soFar(n, m), OTHERS),
    rateLimited: said.rateLimited,
    nothingAnswered: said.nothingAnswered,
    stoppedUnexpectedly: said.stoppedUnexpectedly,
    coversSaved: counted(said.coversSaved),
    stoppedOffline: counted(said.stoppedOffline),
    serviceUnreachable: said.serviceUnreachable('{service}'),
    coversNone: t.details.selection.coversNone,
    matched: piece(0, 'start'),
    edited: piece(1, 'start'),
    notFound: piece(2, 2),
    untried: piece(3, 1),
    album: {
      lookUp: t.library.albumActions.lookUp.label,
      lookUpHint: t.library.albumActions.lookUp.hint,
      stop: tools.stop,
      lookingUp: counted((n, m) => tools.lookingUp(n, m), OTHERS),
      offline: tools.offline,
      failed: tools.failed,
      nothingNew: tools.lookedUp(0, 0),
      details: counted((n) => (n === 0 ? '' : tools.lookedUp(n, 0))),
      cover: counted((n) => (n === 0 ? '' : tools.lookedUp(0, n))),
      both: counted((n, m) => (n === 0 || m === 0 ? '' : tools.lookedUp(n, m)), OTHERS),
    },
  };
};
// The Search tab and its downloads (src/youtube): the tab's words, the queue's, the preview's,
// and the native side's sentence for each failure (res/values*/strings.xml, `jukebox_youtube_*`
// and `jukebox_download_*`), in the app's language and in English, which a job is written in.
{
  const RES = { en: 'values', 'pt-BR': 'values-pt-rBR', 'zh-Hans': 'values-b+zh+Hans' };
  const failuresIn = (id) => {
    const xml = readFileSync(`${android}/modules/jukebox-audio/android/src/main/res/${RES[id] ?? `values-${id}`}/strings.xml`, 'utf8');
    const found = Object.fromEntries([...xml.matchAll(/<string name="jukebox_((?:youtube|download)_[a-z0-9_]+)">([^<]*)<\/string>/g)]
      .map(([, name, text]) => [name, text.replace(/\\'/g, "'").replace(/\\"/g, '"')]));
    if (!found.youtube_network || !found.download_failed) throw new Error(`the phone's download failures were not found in ${id}`);
    return found;
  };
  const english = failuresIn('en');
  // A line made from figures the phone writes as they are (a percentage, the queue's counts):
  // asked with figures no word has in it, each put back as its slot.
  const slotted = (text, figures) => Object.entries(figures).reduce((out, [name, figure]) => out.split(String(figure)).join(`{${name}}`), text);
  WORDS_OF.youtube = (t) => {
    const { id } = LANGUAGES.find((language) => language.strings === t);
    const counted = countedIn(t);
    const s = t.search;
    const d = t.downloads;
    const short = (u, w, p) => slotted(d.short(u ? 713 : 0, w ? 829 : 0, p), { n: 713, m: 829 });
    const state = (u, w, p) => slotted(d.state(u ? 713 : 0, w ? 829 : 0, p), { n: 713, m: 829 });
    return {
      tab: t.nav.search,
      downloads: t.nav.downloads,
      settingsPage: t.settings.sections.downloads,
      settingsNote: t.settings.downloads.note,
      search: t.common.search,
      cancel: t.common.cancel,
      modes: s.modes,
      intro: s.intro,
      inputLabel: s.inputLabel,
      searchShort: s.searchShort,
      formats: s.formats,
      formatHint: s.formatHint,
      searching: s.searching,
      results: counted(s.results),
      empty: s.empty,
      playlist: s.playlist,
      backToResults: s.backToResults,
      openPlaylistLabel: s.openPlaylistLabel('{title}'),
      downloadLabel: s.downloadLabel('{title}'),
      adding: s.adding,
      listenLabel: s.listenLabel('{title}'),
      readying: s.readying,
      addingPlaylist: s.addingPlaylist,
      downloadListed: s.downloadListed,
      listedHint: s.listedHint,
      listCreated: s.listCreated('{name}'),
      inLibrary: s.inLibrary,
      alreadyHave: counted(s.alreadyHave),
      unnamedPlaylist: s.unnamedPlaylist,
      status: { ...s.status, downloading: slotted(s.status.downloading(917), { n: 917 }) },
      failed: s.failed,
      errors: s.errors,
      queue: {
        short: { none: short(0, 0, false), underWay: short(1, 0, false), waiting: short(0, 1, false), both: short(1, 1, false), paused: short(0, 0, true), pausedWaiting: short(0, 1, true) },
        state: { none: state(0, 0, false), underWay: state(1, 0, false), waiting: state(0, 1, false), both: state(1, 1, false), paused: state(0, 0, true), pausedWaiting: state(0, 1, true) },
        pausedNote: d.pausedNote,
        pause: d.pause,
        resume: d.resume,
        cancelAll: d.cancelAll,
        cancelAllQuestion: d.cancelAllQuestion,
        cancelAllHint: d.cancelAllHint,
        keep: d.keep,
        sections: d.sections,
        clear: d.clear,
        clearLabel: d.clearLabel,
        source: { discover: d.source.discover, listen: d.source.listen, search: d.source.search, album: d.source.album('{name}'), playlist: d.source.playlist('{name}'), tape: d.source.tape('{name}') },
        automatic: d.automatic,
        retrying: d.retrying(null),
        retryingWhy: d.retrying('{why}'),
        doNext: d.doNext,
        cancelLabel: d.cancelLabel('{title}'),
        retryLabel: d.retryLabel('{title}'),
        empty: d.empty,
        readFailed: d.readFailed,
      },
      preview: t.discover.preview,
      failures: { english, said: failuresIn(id) },
    };
  };

  // What the phone's screens make of made-up jobs and videos (youtube/types.ts, queueView.ts,
  // owned.ts), for src/youtube/view.rs to be held to.
  const types = await import(`${android}/src/lib/youtube/types.ts`);
  const view = await import(`${android}/src/lib/youtube/queueView.ts`);
  const { ownedVideos } = await import(`${android}/src/lib/youtube/owned.ts`);
  const job = (id, status, more = {}) => ({
    id, status, progress: 0, trackId: null, error: null, described: false, format: 'mp3', folder: 'Music/Jukebox',
    video: { id: `video${id.padStart(5, '0')}x`.slice(0, 11), url: '', title: `Song ${id}`, channel: 'Artist', thumbnail: null, duration: 200, ...(more.video ?? {}) },
    ...Object.fromEntries(Object.entries(more).filter(([key]) => key !== 'video')),
  });
  const JOBS = [
    job('1', 'done', { trackId: 'desktop:1', finishedAt: 300 }),
    job('2', 'downloading', { progress: 41 }),
    job('3', 'queued', { retrying: true, retryText: 'Could not reach YouTube.' }),
    job('4', 'queued', { automatic: true, discoverKey: '1b4e28ba-2fa1-11d2-883f-0016d3cca427' }),
    job('5', 'failed', { finishedAt: 500, error: 'x', video: { sourcePlaylist: { id: 'PL1', name: ' Rock ' } } }),
    job('6', 'cancelled', { finishedAt: 100, cleared: true }),
    job('7', 'done', { trackId: 'desktop:1', finishedAt: 400, video: { discoveryTitle: 'Named', discoveryArtist: 'Someone' } }),
    job('8', 'missing'),
    job('9', 'done', { trackId: 'listen:9', discoverKey: '2b4e28ba-2fa1-11d2-883f-0016d3cca427', video: { listen: true } }),
    job('10', 'saving', { video: { placement: { album: 'Record', title: 'Placed', artist: 'Placer' } } }),
    job('11', 'found', { hold: true, discoverKey: '3b4e28ba-2fa1-11d2-883f-0016d3cca427' }),
    job('12', 'preparing', { video: { tape: { name: 'Book' } } }),
  ];
  const per = JOBS.map((one) => ({
    id: one.id,
    active: types.isActive(one),
    listen: types.isListenJob(one),
    state: (() => { const s = types.statusLabel(one, en); return s; })(),
    action: (({ state, percent }) => ({ state: state ?? null, percent: percent ?? null }))(
      // jobState is the row's, in components/downloads/VideoResults.tsx: the same rule, written out here.
      types.isActive(one) ? { state: 'busy', percent: one.status === 'downloading' ? one.progress : undefined } : one.status === 'done' ? { state: 'done' } : {}),
    source: view.sourceOf(one),
    names: view.namesOf(one),
    retry: view.retryOf(one),
    canMove: view.canMove(one),
    canRetry: view.canRetry(one),
    canCancel: view.canCancel(one),
  }));
  const VIDEOS = [
    { id: 'dQw4w9WgXcQ', title: 'Anything at all', duration: 10 },
    { id: 'aaaaaaaaaaa', title: 'Barış Manço - Dağlar Dağlar (Official Video)', duration: 203 },
    { id: 'bbbbbbbbbbb', title: 'Dağlar Dağlar', duration: 260 },
    { id: 'ccccccccccc', title: 'Jojo bizarre adventure - sono chi no sadame', duration: 240 },
    { id: 'ddddddddddd', title: 'Unknown Song', duration: null },
  ];
  const TRACKS = [
    { id: 'desktop:1', title: 'Never', filename: 'Never Gonna [dQw4w9WgXcQ].mp3', durationSec: 212 },
    { id: 'desktop:2', title: 'Dağlar Dağlar', filename: 'Barış Manço - Dağlar Dağlar.mp3', durationSec: 202, artist: 'Barış Manço' },
    { id: 'desktop:3', title: 'Sono Chi no Sadame', filename: 'Sono Chi no Sadame.mp3', durationSec: 240, artist: 'Shoko Nakagawa' },
  ];
  write('phone.json', {
    jobs: JOBS,
    per,
    jobForVideo: JOBS.map((one) => types.jobForVideo(JOBS, one.video.id)?.id ?? null),
    tally: view.tallyOf(JOBS),
    queue: view.queueOf(JOBS).map((one) => one.id),
    history: view.historyOf(JOBS).map((one) => one.id),
    durations: [null, -1, 0, 59.9, 61, 3599, 3600, 3723.4].map((n) => [n, types.durationLabel(n)]),
    owned: { videos: VIDEOS, tracks: TRACKS, owned: Object.fromEntries(ownedVideos(VIDEOS, TRACKS)) },
  }, 'data/youtube');
}
// Discover's words (discover.ts in the phone's strings) whole, and listening without keeping's
// (search.listenDrop, settings.downloads.listen): a line made from a name has `{name}` where the
// name went, named as the English function names it; one made from counts is counted, `{n}` the
// first and `{m}` the second. The English function says which of its arguments are counts.
{
  const NUMBERS = new Set(['missing', 'percent', 'known', 'total', 'done', 'ready', 'target', 'days']);
  const named = (fn) => {
    const source = fn.toString();
    const found = source.match(/^\s*(?:async\s*)?\(([^)]*)\)/) ?? source.match(/^\s*(?:async\s+)?([A-Za-z_$][\w$]*)\s*=>/);
    return (found?.[1] ?? '').split(',').map((one) => one.trim().split(/[\s=:]/)[0]).filter(Boolean);
  };
  const walk = (value, english, counted, at) => {
    if (typeof value === 'string') return value;
    if (typeof value === 'function') {
      const names = named(english);
      const figures = names.filter((name) => NUMBERS.has(name)).length;
      const given = (counts) => {
        let next = 0;
        return names.map((name) => (NUMBERS.has(name) ? counts[next++] : `{${name}}`));
      };
      if (figures === 0) return value(...given([]));
      if (figures === 1) return counted((n) => value(...given([n])));
      if (figures === 2) return counted((n, m) => value(...given([n, m])), OTHERS);
      throw new Error(`${at} has ${figures} counts`);
    }
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, walk(inner, english?.[key], counted, `${at}.${key}`)]));
    }
    throw new Error(`${at} is not a word`);
  };
  WORDS_OF.discover = (t) => {
    const counted = countedIn(t);
    return {
      ...walk(t.discover, en.discover, counted, 'discover'),
      listen: {
        drop: t.search.listenDrop,
        label: t.search.listenLabel('{title}'),
        days: walk({ title: t.settings.downloads.listen.title, note: t.settings.downloads.listen.note, days: t.settings.downloads.listen.days }, en.settings.downloads.listen, counted, 'listen'),
      },
    };
  };
}
WORDS_OF.format = (t) => ({ monthsShort: t.format.monthsShort, weekdaysShort: t.format.weekdaysShort });
// Settings › Look's pages as the phone has them (settings-look.tsx and ThemeShelves,
// theme.tsx and ColourEditor, settings-layout.tsx, settings-rows.tsx, settings-haptics.tsx):
// the words of the rows the desktop draws. Following the system's light and dark is in the
// desktop's own words (desktop.json: the phone's say "the phone's").
WORDS_OF.look = (t) => {
  const said = sayIn(t);
  const theme = t.settings.theme;
  const custom = t.settings.customTheme;
  return {
    theme: {
      shelves: theme.shelves,
      effectsNote: said('themes.effectsNote'),
      plainGlass: theme.plainGlass,
      follow: { note: theme.follow.note, side: theme.follow.side, crossed: theme.follow.crossed },
      edit: theme.edit,
      shuffle: {
        ...Object.fromEntries(['title', 'note', 'tick', 'done', 'all', 'none', 'now', 'empty'].map((key) => [key, theme.shuffle[key]])),
        split: countedIn(t)(theme.shuffle.split, OTHERS),
      },
      stillGlass: theme.stillGlass,
    },
    custom: {
      ...Object.fromEntries(
        ['preview', 'background', 'accent', 'surface', 'automatic', 'automaticNote', 'presets', 'hue', 'saturation', 'lightness', 'hex', 'note', 'use', 'reset'].map((key) => [key, custom[key]]),
      ),
      sample: custom.sample,
      degrees: custom.degrees('{value}'),
      nudged: custom.nudged('{colour}'),
      undone: said('common.undone.reset'),
    },
    layout: {
      ...Object.fromEntries(['floatingBars', 'floatingBarsNote', 'autoHide', 'autoHideNote', 'title', 'aside'].map((key) => [key, t.settings.tabs[key]])),
      notes: t.settings.tabs.notes,
      tabs: Object.fromEntries(['library', 'lists', 'search', 'stats', 'settings'].map((tab) => [tab, said(`nav.${tab}`)])),
      moveUp: said('common.moveUp'),
      moveDown: said('common.moveDown'),
    },
    rows: {
      moreButton: t.settings.moreButton,
      undoOffers: t.settings.undoOffers,
      scrollBar: t.settings.scrollBar,
    },
    still: t.settings.still,
  };
};
{
  const NUMBERS = [0, 7, 999, 1000, 1234, 9999, 12345, 123456, 1234567, -1234, -12345.6, 0.5, 1.5, 2.5, -0.5, -0.4, 987654321.49];
  const DECIMALS = [[1234.5, 1], [0.05, 1], [-0.04, 1], [12345.678, 2], [-1234.56, 1], [1.25, 1], [0.35, 1], [9.96, 1], [12345, 0], [1234.5, 2], [-0.05, 1], [99999.95, 1]];
  const PERCENTS = [0, 56, 1234, 99.5];
  const DATES = [[2026, 9, 23, 14, 5], [2027, 1, 2, 0, 0], [1999, 12, 31, 23, 59]];
  const UPPERS = ['dinlenme ılık iz', 'Straße', 'écoute à Noël', 'ListenBrainz 東京', 'ёлка', 'Ölçü çağrı', 'Últimas canções'];
  const samples = LANGUAGES.map(({ id, strings: t }) => ({
    id,
    number: NUMBERS.map((n) => [n, t.format.number(n)]),
    decimal: DECIMALS.map(([n, places]) => [n, places, t.format.decimal(n, places)]),
    percent: PERCENTS.map((n) => [n, t.format.percent(n)]),
    date: DATES.map(([y, m, d, h, min]) => {
      const at = new Date(y, m - 1, d, h, min);
      return [[y, m, d, h, min], t.format.date(at), t.format.dateTime(at)];
    }),
    upper: UPPERS.map((line) => [line, t.format.upper(line)]),
  }));
  write('languages.json', { languages: LANGUAGES.map(({ id, name }) => ({ id, name })), samples }, 'data/words');
  // A word named by a place the strings do not have is not left out quietly: it stops this.
  const whole = (value, at) => {
    if (value === undefined || (typeof value === 'number' && Number.isNaN(value))) throw new Error(`${at} is not in the phone's strings`);
    if (typeof value === 'string' && /undefined|NaN/.test(value)) throw new Error(`${at} says ${value}`);
    if (value && typeof value === 'object') for (const [key, inner] of Object.entries(value)) whole(inner, `${at}.${key}`);
  };
  for (const { id, strings: t } of LANGUAGES) {
    const words = Object.fromEntries(Object.entries(WORDS_OF).map(([part, make]) => [part, make(t)]));
    whole(words, id);
    write(`${id}.json`, words, 'data/words');
  }
}

// Covers as the phone holds them and hands them round (db/metadata.ts readAllArtwork,
// db/metadataRows.ts fillCoversIn, media/enriched.ts mergeMetadata's artworkUri,
// metadata/spread.ts planSpread and runSpread): a made-up library whose rows and given covers
// try each rule, read and spread by the phone's own code in Node's SQLite, for src/covers/held.rs
// and spread.rs to be held to. Runs on the database the statistics above handed to db().
{
  const { db } = await import(`${android}/src/lib/db/index.ts`);
  const metadata = await import(`${android}/src/lib/db/metadata.ts`);
  const { fillCoversIn } = await import(`${android}/src/lib/db/metadataRows.ts`);
  const { mergeMetadata } = await import(`${android}/src/lib/media/enriched.ts`);
  const { planSpread, runSpread } = await import(`${android}/src/lib/metadata/spread.ts`);
  const database = db();
  const empty = () => {
    database.runSync('DELETE FROM track_metadata');
    database.runSync('DELETE FROM shared_covers');
  };
  const kept = (name) => `file:///data/user/0/app/files/album-artwork/${name}.jpg`;
  const web = 'https://is1-ssl.mzstatic.com/image/thumb/Music/v4/aa/cover.jpg/600x600bb.jpg';
  // [id, title, artist, album, album artist, track number, folder under Music/Jukebox]
  const SONGS = [
    ['q1', 'Bohemian Rhapsody', 'Queen', 'Greatest Hits', 'Queen', 1, 'Queen'],
    ['q2', 'Another One Bites the Dust', 'Queen', 'Greatest Hits', 'Queen', 2, 'Queen'],
    ['q3', 'Killer Queen', 'Queen', 'Greatest Hits', 'Queen', 3, 'Queen'],
    ['q4', 'Fat Bottomed Girls', 'Queen', 'Greatest Hits', 'Queen', 4, 'Queen'],
    ['q5', 'Bicycle Race', 'Queen', 'Greatest Hits', 'Queen', 5, 'Queen'],
    ['q6', "You're My Best Friend", 'Queen', 'Greatest Hits', 'Queen', 6, 'Queen'],
    ['q7', "Don't Stop Me Now", 'Queen', 'Greatest Hits', 'Queen', 7, 'Queen'],
    ['q8', 'Save Me', 'Queen', 'Greatest Hits', 'Queen', 8, 'Queen'],
    ['a1', 'Dancing Queen', 'ABBA', 'Greatest Hits', 'ABBA', 1, 'ABBA'],
    ['a2', 'Waterloo', 'ABBA', 'Greatest Hits', 'ABBA', 2, 'ABBA'],
    ['c1', 'Magic', 'Coldplay', 'Ghost Stories', null, 1, 'Coldplay'],
    ['c2', 'Ink', 'Coldplay', 'Ghost Stories', null, 2, 'Coldplay'],
    ['c3', 'Fix You', 'Someone Else', 'Ghost Stories', null, 3, 'Coldplay'],
    ['n1', 'Midnight City', 'M83', 'Now 2012', null, 1, 'Now'],
    ['n2', 'Pumped Up Kicks', 'Foster the People', 'Now 2012', null, 2, 'Now'],
    ['n3', 'Somebody', 'Gotye', 'Now 2012', null, 3, 'Now'],
    ['t1', 'One', 'Tie', 'Tie', null, 1, 'Tie'],
    ['t2', 'Two', 'Tie', 'Tie', null, 2, 'Tie'],
    ['t3', 'Three', 'Tie', 'Tie', null, 3, 'Tie'],
    ['m1', 'One', 'Most', 'Most', null, 1, 'Most'],
    ['m2', 'Two', 'Most', 'Most', null, 2, 'Most'],
    ['m3', 'Three', 'Most', 'Most', null, 3, 'Most'],
    ['m4', 'Four', 'Most', 'Most', null, 4, 'Most'],
    ['r1', 'Found One', 'Finder', null, null, 1, 'Found'],
    ['r2', 'Found Two', 'Finder', 'Found Record', null, 2, 'Found'],
    ['e1', 'Gone One', 'Goer', 'Gone', null, 1, 'Gone'],
    ['e2', 'Gone Two', 'Goer', 'Gone', null, 2, 'Gone'],
    ['e3', 'Gone Three', 'Goer', 'Gone', null, 3, 'Gone'],
    ['p1', 'Pictured One', 'Painter', 'Pictures', null, 1, 'Pictures'],
    ['p2', 'Pictured Two', 'Painter', 'Pictures', null, 2, 'Pictures'],
    ['p3', 'Pictured Three', 'Painter', 'Pictures', null, 3, 'Pictures'],
    ['s1', 'Alone', 'Single', 'Alone', null, 1, 'Single'],
    ['x1', 'Nowhere', 'Nobody', null, null, null, ''],
  ];
  // [id, status, album, album artist, artist, artwork_url, cover_removed_at, track number]
  const ROWS = [
    ['q1', 'matched', 'Greatest Hits', null, 'Queen', kept('qa'), null, null],
    ['q2', 'manual', 'Greatest Hits', null, null, kept('qa'), null, null],
    ['q4', 'matched', null, null, null, web, null, null],
    ['q6', 'manual', null, null, null, null, 5, null],
    ['q7', 'not_found', null, null, null, kept('nf'), null, null],
    ['a1', 'matched', null, null, null, kept('ab'), null, null],
    ['c1', 'matched', null, null, null, kept('gs'), null, null],
    ['n1', 'matched', null, null, null, kept('now'), null, null],
    ['t1', 'matched', null, null, null, kept('x'), null, null],
    ['t2', 'matched', null, null, null, kept('y'), null, null],
    ['m1', 'matched', null, null, null, kept('y'), null, null],
    ['m2', 'matched', null, null, null, kept('z'), null, null],
    ['m3', 'manual', null, null, null, kept('z'), null, null],
    ['r1', 'matched', 'Found Record', null, null, kept('fr'), null, 1],
    ['e1', 'manual', '', null, null, kept('gone'), null, null],
    ['e2', 'matched', null, null, null, kept('gone'), null, null],
    ['x1', 'matched', null, null, null, web, null, null],
  ];
  const SHARED = [['q8', kept('qb')], ['q6', kept('old')], ['q7', kept('given')], ['x1', kept('sh')]];
  // Which songs' files carry a picture of their own.
  const PICTURES = new Set(['q5', 'p2']);

  empty();
  for (const [id, status, album, albumArtist, artist, artwork, removed, number] of ROWS) {
    database.runSync(
      `INSERT INTO track_metadata (track_id, status, album, album_artist, artist, artwork_url, cover_removed_at, track_number, fetched_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1)`,
      id, status, album, albumArtist, artist, artwork, removed, number
    );
  }
  for (const [id, uri] of SHARED) database.runSync('INSERT INTO shared_covers (track_id, artwork_url, shared_at) VALUES (?, ?, 1)', id, uri);
  const tracks = SONGS.map(([id, title, artist, album, albumArtist, trackNumber, under]) => ({
    id, title, artist, album, albumArtist, trackNumber, discNumber: null, year: null, genre: null,
    folder: `Music/Jukebox/${under ? `${under}/` : ''}`, filename: `${id}.mp3`, durationSec: 100, addedAt: 1, artworkUri: null,
  }));
  const held = () => Object.fromEntries([...metadata.readAllArtwork()].sort(([a], [b]) => (a < b ? -1 : 1)));
  const heldBefore = held();
  const merged = mergeMetadata(tracks, {
    readAllMetadata: metadata.readAllMetadata,
    allTags: () => new Map(),
    readSharedCovers: metadata.readSharedCovers,
  });
  const removed = metadata.coverRemovedIds();
  const planned = (embedded) =>
    planSpread(merged, { removed, embedded }).map((plan) => ({ key: plan.album.key, cover: plan.cover, wanting: plan.wanting.map((t) => t.id) }));
  const plans = planned(false);
  const plansEmbedded = planned(true);
  const asked = [];
  const filled = await runSpread(planSpread(merged, { removed, embedded: true }), {
    pictures: async (ids, open) => {
      asked.push({ ids, open });
      return new Map(ids.map((id) => [id, open ? PICTURES.has(id) : null]));
    },
    keepPicture: async (id) => kept(`from-${id}`),
    fill: (fills) => fillCoversIn(database, fills),
  });
  write('covers.json', {
    songs: SONGS,
    rows: ROWS,
    shared: SHARED,
    pictures: [...PICTURES],
    held: heldBefore,
    merged: merged.map((t) => ({ id: t.id, title: t.title, artist: t.artist, album: t.album, albumArtist: t.albumArtist, trackNumber: t.trackNumber, artworkUri: t.artworkUri })),
    plans,
    plansEmbedded,
    asked,
    filled,
    after: {
      rows: database.getAllSync('SELECT track_id, status, album, artwork_url FROM track_metadata ORDER BY track_id'),
      shared: database.getAllSync('SELECT track_id, artwork_url FROM shared_covers ORDER BY track_id'),
      held: held(),
    },
  }, 'data');
  empty();
}

// A run of lookups over many songs as the phone runs it (metadata/pipeline.ts runEnrichment,
// metadata/albumLookup.ts lookUpAlbum, album/rest.ts findAlbumRest), on a made-up library and
// made-up answers from the two catalogues, written by the phone's own statements into Node's
// SQLite: for src/lookup to be held to, table by table. The catalogues answer by the title
// asked about; a picture is kept under the last part of its address. The runs are the ordinary
// one over everything, covers alone after it, one with nothing reachable, one with Apple down,
// and a record looked up as a whole.
{
  const { db } = await import(`${android}/src/lib/db/index.ts`);
  const metadata = await import(`${android}/src/lib/db/metadata.ts`);
  const { saveLookupTags } = await import(`${android}/src/lib/db/tags.ts`);
  const { saveCredit } = await import(`${android}/src/lib/db/credits.ts`);
  const { runEnrichment } = await import(`${android}/src/lib/metadata/pipeline.ts`);
  const { lookUpAlbum } = await import(`${android}/src/lib/metadata/albumLookup.ts`);
  const { findAlbumRest, looseTitle } = await import(`${android}/src/lib/album/rest.ts`);
  const { withoutEdition, sameRecordName, byRecord } = await import(`${android}/src/lib/metadata/covers.ts`);
  const { networkError } = await import(`${android}/src/lib/metadata/http.ts`);
  const { withoutWaiting } = await import(`${android}/src/lib/metadata/__tests__/support.ts`);
  const database = db();
  const kept = (url) => `file:///kept/${url.slice(url.lastIndexOf('/') + 1)}`;
  const art = (name) => `https://is1-ssl.mzstatic.com/image/${name}.jpg`;
  // [id, title, artist, album, album artist, track number, length]
  const SONGS = [
    ['a1', 'Alpha One', 'Ann', 'Alpha', 'Ann', 1, 200],
    ['a2', 'Alpha Two', 'Ann', 'Alpha', 'Ann', 2, 210],
    ['a3', 'Alpha Three', 'Ann', 'Alpha', 'Ann', 3, 220],
    ['n1', 'Nada 1', 'Nil', 'Nada', null, 1, 100],
    ['n2', 'Nada 2', 'Nil', 'Nada', null, 2, 100],
    ['n3', 'Nada 3', 'Nil', 'Nada', null, 3, 100],
    ['n4', 'Nada 4', 'Nil', 'Nada', null, 4, 100],
    ['h1', 'Held One', 'Hal', 'Held', null, 1, 150],
    ['h2', 'Held Two', 'Hal', 'Held', null, 2, 150],
    ['h3', 'Held Three', 'Hal', 'Held', null, 3, 150],
    ['p1', 'Pictured', 'Pia', 'Pics', null, 1, 150],
    ['m1', 'Edited One', 'Ed', 'Edited', null, 1, 150],
    ['r1', 'Gone One', 'Gil', 'Gone', null, 1, 150],
    ['w1', 'Webbed One', 'Wes', 'Webbed', null, 1, 150],
    ['x1', 'Lost One', 'Lou', 'Lost', null, 1, 150],
    ['s1', 'Single Song', 'Sol', null, null, null, 180],
    ['s2', 'Other Song', 'Sol', null, null, null, 181],
    ['t1', 'Big One', 'Tia', null, null, null, 182],
    ['t2', 'Big Two', 'Tia', null, null, null, 183],
    ['k1', 'Refused Song', 'Kay', null, null, null, 184],
    ['c1', 'Duet', 'Simon & Garfunkel', null, null, null, 185],
    ['q1', 'Bohemian Rhapsody', 'Queen', 'Greatest Hits', null, 1, 300],
    ['q2', 'Killer Queen', 'Queen', 'Greatest Hits', null, 2, 180],
    ['q3', 'Somebody to Love', 'Queen', 'Greatest Hits', null, 3, 290],
    ['ab1', 'Dancing', 'ABBA', 'Greatest Hits', null, 4, 230],
  ];
  // [id, status, title, artist, album, artwork_url, cover_removed_at, cover_searched_at]
  const ROWS = [
    ['n1', 'matched', 'Nada 1', 'Nil', null, null, null, null],
    ['n2', 'matched', 'Nada 2', 'Nil', null, null, null, null],
    ['n3', 'matched', 'Nada 3', 'Nil', null, null, null, null],
    ['n4', 'matched', 'Nada 4', 'Nil', null, null, null, null],
    ['h1', 'matched', null, null, null, kept('held.jpg'), null, null],
    ['h2', 'matched', null, null, null, null, null, null],
    ['p1', 'matched', null, null, null, null, null, null],
    ['m1', 'manual', 'Edited One', 'Ed', 'Edited', null, null, null],
    ['r1', 'matched', null, null, null, null, 5, null],
    ['w1', 'matched', null, null, null, art('web'), null, null],
    ['x1', 'not_found', null, null, null, null, null, null],
    ['q1', 'matched', null, null, null, kept('queen.jpg'), null, null],
    ['q2', 'matched', null, null, null, null, null, null],
    ['ab1', 'matched', null, null, null, null, null, 7],
  ];
  const PICTURES = ['p1'];
  const TAGS = [['a1', 'favourite', 0, 'manual']];
  const MUSICBRAINZ = {
    'Alpha One': { title: 'Alpha One', artist: 'Ann', genres: ['rock'], year: 2001, oneArtist: null, release: { groupId: 'g-alpha', title: 'Alpha' } },
    'Alpha Two': { title: 'Alpha Two', artist: 'Ann', genres: [], year: 2001, oneArtist: null, release: { groupId: 'g-alpha', title: 'Alpha' } },
    'Held Three': { title: 'Held Three', artist: 'Hal', genres: ['jazz'], year: 1999, oneArtist: null, release: null },
    'Single Song': { title: 'Single Song', artist: 'Sol', genres: ['pop'], year: 2010, oneArtist: null, release: { groupId: 'g-single', title: 'Single Rec' } },
    'Other Song': { title: 'Other Song', artist: 'Sol', genres: ['pop'], year: 2011, oneArtist: null, release: { groupId: 'g-single', title: 'Single Rec' } },
    'Big One': { title: 'Big One', artist: 'Tia', genres: ['soul'], year: 2012, oneArtist: null, release: { groupId: 'g-big', title: 'Big Album' } },
    'Big Two': { title: 'Big Two', artist: 'Tia', genres: ['soul'], year: 2012, oneArtist: null, release: { groupId: 'g-big', title: 'Big Album' } },
    'Refused Song': { refused: 404 },
    'Duet': { title: 'Duet', artist: 'Simon & Garfunkel', genres: ['folk'], year: 1966, oneArtist: true, release: null },
    'Somebody to Love': { title: 'Somebody to Love', artist: 'Queen', genres: ['rock'], year: 1976, oneArtist: null, release: null },
    'B Four': { title: 'B Four', artist: 'Bea', genres: ['indie'], year: 2020, oneArtist: null, release: null },
  };
  const apple = (title, album, artwork, genre = 'Pop') => ({
    title, artist: 'x', album, albumArtist: album ? 'x' : null, genre, year: 2015, artworkUrl: artwork ? art(artwork) : null,
    trackNumber: 1, discNumber: 1, score: 1, storefront: 'TR',
  });
  const APPLE = {
    'Alpha One': { ...apple('Alpha One', 'Alpha', 'alpha'), artist: 'Ann' },
    // Without a picture: with one, whether its download or the record's search came first
    // would decide whether a1's row names the record, on the phone as here.
    'Alpha Two': { ...apple('Alpha Two', 'Alpha', null, 'Rock'), artist: 'Ann', trackNumber: 2 },
    'Nada 1': apple('Nada 1', 'Nada', null),
    'Nada 2': apple('Nada 2', 'Nada', null),
    'Nada 3': apple('Nada 3', 'Nada', null),
    'Nada 4': apple('Nada 4', 'Nada', 'nada'),
    'Edited One': apple('Edited One', 'Edited (Deluxe)', 'edited'),
    'Lost One': apple('Lost One', 'Lost', 'lost'),
    'Single Song': apple('Single Song', 'Single Rec - Single', 'single'),
    'Other Song': apple('Other Song', 'Single Rec - Single', 'single'),
    'Big One': apple('Big One', 'Big One - Single', 'big-one'),
    'Big Two': apple('Big Two', 'Big Two - Single', 'big-two'),
    'Dancing': apple('Dancing', 'Greatest Hits', 'abba'),
  };
  // How a catalogue fails in a run that cannot reach it.
  const fail = (how) => (how === 'network' ? networkError('Network request failed') : Object.assign(new Error('refused'), { status: how }));
  const catalogues = (down = {}) => ({
    musicbrainz: async (track) => {
      if (down.musicbrainz) throw fail('network');
      const said = MUSICBRAINZ[track.title];
      if (said?.refused) throw fail(said.refused);
      return said ?? null;
    },
    itunes: async (track) => {
      if (down.apple) throw fail('network');
      return APPLE[track.title] ?? null;
    },
  });
  const tracks = SONGS.map(([id, title, artist, album, albumArtist, trackNumber, durationSec]) => ({
    id, title, artist, album, albumArtist, trackNumber, discNumber: null, year: null, genre: null,
    folder: 'Music/Jukebox/', filename: `${id}.mp3`, durationSec, addedAt: 1, artworkUri: null,
  }));
  const fresh = () => {
    for (const table of ['track_metadata', 'shared_covers', 'track_tags', 'artist_credits']) database.runSync(`DELETE FROM ${table}`);
    for (const [id, status, title, artist, album, artwork, removed, searched] of ROWS) {
      database.runSync(
        `INSERT INTO track_metadata (track_id, status, title, artist, album, artwork_url, cover_removed_at, cover_searched_at, fetched_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1)`,
        id, status, title, artist, album, artwork, removed, searched
      );
    }
    for (const [id, tag, position, source] of TAGS) {
      database.runSync('INSERT INTO track_tags (track_id, tag, position, source) VALUES (?, ?, ?, ?)', id, tag, position, source);
    }
  };
  const tables = () => ({
    rows: database.getAllSync(
      `SELECT track_id, status, source, title, artist, album, album_artist, genre, year, artwork_url, track_number,
              disc_number, cover_removed_at, cover_searched_at IS NOT NULL AS searched,
              latin_title, latin_artist, native_title, native_artist
       FROM track_metadata ORDER BY track_id`
    ),
    shared: database.getAllSync('SELECT track_id, artwork_url FROM shared_covers ORDER BY track_id'),
    tags: database.getAllSync('SELECT track_id, tag, position, source FROM track_tags ORDER BY track_id, position'),
    credits: database.getAllSync('SELECT credit, one_artist FROM artist_credits ORDER BY credit'),
  });
  const store = {
    filterUnenriched: metadata.filterUnenriched,
    manualTrackIds: metadata.manualTrackIds,
    saveMetadata: metadata.saveMetadata,
    saveLookupTags,
    saveCredit,
    covers: {
      readAllMetadata: metadata.readAllMetadata,
      library: () => tracks,
      download: async (url) => kept(url),
      fillCovers: metadata.fillCovers,
      markCoverSearched: metadata.markCoverSearched,
      readSharedCovers: metadata.readSharedCovers,
      hasOwnPicture: async (id) => PICTURES.includes(id),
    },
  };
  const run = async (name, ids, mode, down, from) => {
    if (from !== 'kept') fresh();
    const chosen = ids ? tracks.filter((track) => ids.includes(track.id)) : tracks;
    let last = null;
    const outcome = await withoutWaiting(() =>
      runEnrichment(chosen, (progress) => (last = progress), undefined, store, catalogues(down), mode)
    );
    return { name, ids: ids ?? null, mode, down: down ?? {}, kept: from === 'kept', outcome, last, after: tables() };
  };
  const runs = [];
  runs.push(await run('everything', null, 'everything'));
  runs.push(await run('covers', ['x1', 'n1', 'n2', 'n3', 'n4', 'r1', 'p1', 'm1', 'k1'], 'covers', {}, 'kept'));
  runs.push(await run('offline', null, 'everything', { musicbrainz: true, apple: true }));
  runs.push(await run('apple down', null, 'everything', { apple: true }));

  // A record looked up as a whole: b3 is on the pressing by its place and length and not by its
  // name, b4 not at all; b2's file has a picture, b1 was edited by hand.
  const RECORD = [
    ['b1', 'B One', 'Bea', 'Albumy', 'Bea', 1, 201],
    ['b2', 'B Two (feat. Cy)', 'Bea', 'Albumy', 'Bea', 2, 202],
    ['b3', 'Bee Tree', 'Bea', 'Albumy', 'Bea', 3, 203],
    ['b4', 'B Four', 'Bea', 'Albumy', 'Bea', 4, 204],
  ];
  const recordTracks = RECORD.map(([id, title, artist, album, albumArtist, trackNumber, durationSec]) => ({
    id, title, artist, album, albumArtist, trackNumber, discNumber: null, year: null, genre: null,
    folder: 'Music/Jukebox/', filename: `${id}.mp3`, durationSec, addedAt: 1, artworkUri: null,
  }));
  const RECORD_ROWS = [['b1', 'manual', 'B One', 'Bea', 'Albumy', null, null, null]];
  const credit = (name) => [{ name, joinphrase: '' }];
  const listed = (position, title, length, who) => ({ position, title, length, recording: { title, length }, 'artist-credit': credit(who ?? 'Bea') });
  const MB_PATHS = {
    '/release-group?': {
      'release-groups': [
        { id: 'g-single', title: 'Albumy', 'primary-type': 'Single' },
        { id: 'g-albumy', title: 'Albumy', 'primary-type': 'Album' },
        { id: 'g-other', title: 'Albumy Live', 'primary-type': 'Album' },
      ],
    },
    '/release?release-group=g-albumy': {
      releases: [
        {
          id: 'r-deluxe', title: 'Albumy (Deluxe)', status: 'Official', date: '2020-05-01', 'artist-credit': credit('Bea'),
          media: [{ position: 1, format: 'CD', tracks: [listed(1, 'B One', 201000), listed(2, 'B Two', 202000), listed(3, 'B Three', 203500), listed(4, 'Bonus', 100000), listed(5, 'Extra', 99000)] }],
        },
        {
          id: 'r-plain', title: 'Albumy', status: 'Official', date: '2020-04-01', 'artist-credit': credit('Bea'),
          media: [
            { position: 1, format: 'CD', tracks: [listed(1, 'B One', 201000), listed(2, 'B Two', 202000), listed(3, 'B Three', 203500, 'Bea & Cy')] },
            { position: 2, format: 'DVD-Video', tracks: [listed(1, 'B One (video)', 201000)] },
          ],
        },
      ],
    },
    '/release?release-group=g-single': { releases: [{ id: 'r-single', title: 'Albumy', status: 'Official', date: '2019', 'artist-credit': credit('Bea'), media: [{ position: 1, tracks: [listed(1, 'Albumy', 180000)] }] }] },
  };
  const asked = [];
  const get = async (path) => {
    asked.push(path);
    const key = Object.keys(MB_PATHS).find((start) => path.startsWith(start));
    return key ? MB_PATHS[key] : {};
  };
  for (const table of ['track_metadata', 'shared_covers', 'track_tags', 'artist_credits']) database.runSync(`DELETE FROM ${table}`);
  for (const [id, status, title, artist, album] of RECORD_ROWS) {
    database.runSync('INSERT INTO track_metadata (track_id, status, title, artist, album, fetched_at) VALUES (?, ?, ?, ?, ?, 1)', id, status, title, artist, album);
  }
  let lastAlbum = null;
  const albumOutcome = await withoutWaiting(() =>
    lookUpAlbum({ name: 'Albumy', artist: 'Bea', tracks: recordTracks }, (progress) => (lastAlbum = progress), undefined, {
      release: (album) => findAlbumRest(album, get),
      genres: async () => ['indie', 'pop'],
      cover: async () => art('albumy'),
      download: async (url) => kept(url),
      pictures: async (ids) => new Map(ids.map((id) => [id, id === 'b2'])),
      readAllMetadata: metadata.readAllMetadata,
      saveMetadata: metadata.saveMetadata,
      saveLookupTags,
      chooseCovers: (ids, uri, keep) => metadata.chooseCovers(ids, uri, keep),
      forgetMetadata: (ids) => metadata.forgetMetadata(ids),
      lookUpEach: (left, progress, stop) =>
        runEnrichment(left, progress, stop, { ...store, covers: { ...store.covers, library: () => recordTracks } }, catalogues()),
    })
  );
  const album = { songs: RECORD, rows: RECORD_ROWS, paths: MB_PATHS, asked, outcome: albumOutcome, last: lastAlbum, after: tables() };

  const NAMES = ['Ruins - Single', 'Ruins (Deluxe Edition)', 'Ruins [Live]', '(Intro)', 'Numb - EP ', 'Album (Remastered) (2011)'];
  const TITLES = ['Numb (feat. Jay-Z)', 'Numb [2011 Remaster]', 'Numb (Live)', 'Song (Acoustic Version)', 'Song ft. Someone', '(Interlude)', 'Ballad (Demo) [Bonus]'];
  write('lookup.json', {
    songs: SONGS,
    rows: ROWS,
    pictures: PICTURES,
    tags: TAGS,
    musicbrainz: MUSICBRAINZ,
    apple: APPLE,
    runs,
    album,
    withoutEdition: NAMES.map((name) => [name, withoutEdition(name)]),
    sameRecordName: [['Ruins - Single', 'Ruins'], ['Ruins (Deluxe)', 'ruins'], ['Ruins', 'Ruined'], ['', 'x'], ['(x)', '(y)']].map(([a, b]) => [a, b, sameRecordName(a, b)]),
    looseTitle: TITLES.map((title) => [title, looseTitle(title)]),
    byRecord: byRecord(['a', 'b', 'c', 'd', 'e', 'f'], (item) => ({ a: 'x', b: null, c: 'y', d: 'x', e: 'y', f: null })[item]),
  }, 'data');
  for (const table of ['track_metadata', 'shared_covers', 'track_tags', 'artist_credits']) database.runSync(`DELETE FROM ${table}`);
}

// The mini player pulled sideways (what the phone does by swiping it, done on the
// desktop by dragging it): what a pull claims, where the strip of songs follows it and what
// letting go decides (TrackStrip.tsx), what a pull through the song or for the volume reads as
// it goes (useBarSwipe.ts, barPull.ts), the spring the strip settles on (React Native's
// SpringConfig and SpringAnimation) and the setting that chooses among them (miniPlayer.ts).
// The handlers are components' closures, which nothing outside can call: each is lifted out of
// the source as written, its types stripped, and run here with what it reaches for answered by
// a recorder, so that the answers are the phone's own code's; a piece not found stops this.
{
  const lift = (source, file, pattern, name) => {
    const found = source.match(pattern)?.[0];
    if (!found) throw new Error(`${name} is not in ${file}`);
    return found;
  };
  const constant = (source, file, name) => {
    const found = source.match(new RegExp(`^const ${name} = ([^;]+);`, 'm'))?.[1];
    if (found == null) throw new Error(`${name} is not in ${file}`);
    return Function(`return ${found}`)();
  };
  // A handler of a PanResponder, `name: (_event, gesture) => { … },` at [indent], as an expression.
  const handler = (source, file, name, indent) =>
    stripTypeScriptTypes(
      `const lifted = ${lift(source, file, new RegExp(`^${indent}${name}: \\([\\s\\S]*?^${indent}\\},?$`, 'm'), name).trim().replace(new RegExp(`^${name}: `), '').replace(/,$/, '')};`,
    ).replace(/^const lifted = /, '').replace(/;\s*$/, '');
  // A closure, `const name = (…) => { … };` at [indent], as an expression.
  const closure = (source, file, name, indent) =>
    stripTypeScriptTypes(lift(source, file, new RegExp(`^${indent}const ${name} = \\([\\s\\S]*?^${indent}\\};$`, 'm'), name).trim())
      .replace(new RegExp(`^const ${name} = `), '')
      .replace(/;\s*$/, '');

  const STRIP = 'TrackStrip.tsx';
  const strip = readFileSync(`${android}/src/components/${STRIP}`, 'utf8');
  const BAR = 'useBarSwipe.ts';
  const bar = readFileSync(`${android}/src/components/${BAR}`, 'utf8');
  const MINI = 'miniPlayer.ts';
  const mini = readFileSync(`${android}/src/lib/ui/${MINI}`, 'utf8');
  const { placeAt, within } = await import(`${android}/src/lib/player/barPull.ts`);
  const typesSource = readFileSync(`${android}/src/lib/youtube/types.ts`, 'utf8');
  const durationLabel = Function(
    `return ${stripTypeScriptTypes(lift(typesSource, 'types.ts', /^export function durationLabel\([\s\S]*?^}$/m, 'durationLabel').replace(/^export /, ''))}`,
  )();

  const CLAIM = constant(strip, STRIP, 'CLAIM');
  const STRAIGHTNESS = constant(strip, STRIP, 'STRAIGHTNESS');
  const COMMIT = constant(strip, STRIP, 'COMMIT');
  const FLICK = constant(strip, STRIP, 'FLICK');
  const PATIENCE_MS = constant(strip, STRIP, 'PATIENCE_MS');
  const step = Function(`return ${closure(strip, STRIP, 'step', '  ')}`)();
  const followMade = Function('live', 'step', `return ${closure(strip, STRIP, 'follow', '    ')}`);
  const claimsMade = Function('live', 'CLAIM', 'STRAIGHTNESS', `return ${handler(strip, STRIP, 'onMoveShouldSetPanResponder', '      ')}`);
  const releaseMade = Function(
    'live', 'now', 'step', 'fling', 'nudge', 'asked', 'setShownAt', 'unlessStill', 'Animated', 'shift', 'haptic', 'COMMIT', 'FLICK',
    `return ${handler(strip, STRIP, 'onPanResponderRelease', '      ')}`,
  );
  // A queue of [count] made-up songs, the strip on [centre] of it, [width] across.
  const queueOf = (count) => Array.from({ length: count }, (_, i) => ({ id: `t${i}` }));
  const live = (count, centre, wraps, width, swipes = true) => ({ current: { queue: queueOf(count), wraps, width, shownAt: centre, swipes, onGo: () => {}, at: centre } });

  const SHAPES = [[0, 0, false], [1, 0, false], [1, 0, true], [2, 0, true], [3, 0, false], [3, 1, false], [3, 2, false], [3, 2, true], [3, 0, true], [5, 4, true]];
  const steps = SHAPES.flatMap(([count, centre, wraps]) => [-1, 1].map((delta) => ({ count, from: centre, delta, wraps, to: step(centre, delta, queueOf(count), wraps) })));
  steps.push(...[-1, 5].map((from) => ({ count: 3, from, delta: 1, wraps: true, to: step(from, 1, queueOf(3), true) })));

  const PULLS = [[0, 0], [13.9, 0], [14, 0], [-14, 0], [14, 8.75], [14, 8.76], [-30, 18.75], [-30, 19], [30, -10], [5, 40], [0, 40], [200, 3]];
  const claims = [300, 0].flatMap((width) => [true, false].flatMap((swipes) => PULLS.map(([dx, dy]) => ({
    width, swipes, dx, dy, claims: claimsMade(live(3, 1, false, width, swipes), CLAIM, STRAIGHTNESS)(null, { dx, dy }),
  }))));

  const follows = SHAPES.flatMap(([count, centre, wraps]) => [0, 40, -40].flatMap((base) => [0, 10, -10, 120, -120, 400, -400].map((dx) => ({
    count, centre, wraps, width: 300, base, dx, at: followMade(live(count, centre, wraps, 300), step)(base, dx),
  }))));

  // Let go with the strip at [total] and the pointer going at [vx], told what was done: gone to
  // a song, or sprung back, and with what.
  const releaseOf = (count, centre, wraps, width, total, vx) => {
    const done = { went: null, shown: null, spring: null, nudge: 0, fling: 0, tick: false };
    const ref = (value) => ({ current: value });
    const fling = ref(0);
    const nudge = ref(0);
    const asked = ref(null);
    const state = live(count, centre, wraps, width);
    state.current.onGo = (to) => (done.went = to);
    const Animated = { spring: (_value, config) => ({ config }) };
    const unlessStill = (animation) => (done.spring = animation.config);
    releaseMade(state, ref(total), step, fling, nudge, asked, (to) => (done.shown = to), unlessStill, Animated, {}, () => (done.tick = true), COMMIT, FLICK)(null, { vx });
    return { ...done, nudge: nudge.current, fling: fling.current };
  };
  const releases = SHAPES.flatMap(([count, centre, wraps]) =>
    [0, 83, 84, 85, -84, -85, -150, 150, 20, -20].flatMap((total) => [0, 0.39, 0.41, -0.41, 1.2, -1.2].map((vx) => ({
      count, centre, wraps, width: 300, total, vx, ...releaseOf(count, centre, wraps, 300, total, vx),
    }))),
  );
  releases.push({ count: 3, centre: 1, wraps: false, width: 0, total: -200, vx: -2, ...releaseOf(3, 1, false, 0, -200, -2) });

  // A pull through the song or for the volume (useBarSwipe): whether it is the pull's, and what
  // each step of it reads, the volume set as it goes and what is said meanwhile.
  const BAR_CLAIM = constant(bar, BAR, 'CLAIM');
  const BAR_STRAIGHTNESS = constant(bar, BAR, 'STRAIGHTNESS');
  const LINGER_MS = constant(bar, BAR, 'LINGER_MS');
  const FADE_MS = constant(bar, BAR, 'FADE_MS');
  const pullClaimsMade = Function('live', 'CLAIM', 'STRAIGHTNESS', `return ${handler(bar, BAR, 'onMoveShouldSetPanResponder', '    ')}`);
  const pullClaims = ['none', 'track', 'seek', 'volume'].flatMap((does) => PULLS.map(([dx, dy]) => ({
    does, dx, dy, claims: pullClaimsMade({ current: { does } }, BAR_CLAIM, BAR_STRAIGHTNESS)(null, { dx, dy }),
  })));
  const moveMade = Function('live', 'run', 'JukeboxAudio', 'placeAt', 'show', `return ${handler(bar, BAR, 'onPanResponderMove', '    ')}`);
  const showMade = Function('live', 'run', 'setPulled', 'durationLabel', `return ${closure(bar, BAR, 'show', '  ')}`);
  // [does] pulled from [at] of [most], along a bar from [left] [across] wide whose strip is
  // [width], the pointer at each of [xs] in turn from [from].
  const pullOf = (does, at, most, left, across, width, from, xs) => {
    const set = [];
    const said = [];
    const t = { player: en.player, format: en.format };
    const liveNow = { current: { does, t, width, seekTo: () => {} } };
    const run = { current: { at, most, lastDx: 0, lastStep: at, timer: null, left, across } };
    const show = showMade(liveNow, run, (pulled) => said.push(pulled), durationLabel);
    const move = moveMade(liveNow, run, { setMusicVolume: (step) => set.push(step) }, placeAt, show);
    show(run.current.at);
    for (const x of xs) move(null, { dx: x - from, moveX: x });
    return { does, at, most, left, across, width, from, xs, set, said, end: run.current.at };
  };
  const pulls = [
    pullOf('volume', 7, 15, 8, 700, 500, 300, [320, 340, 360, 400, 500, 700, 900, 880, 300, 100, -300, -100]),
    pullOf('volume', 0, 25, 8, 700, 300, 100, [101, 103, 106, 110, 115, 121, 112, 99]),
    pullOf('volume', 3, 0, 8, 700, 300, 100, [150, 200]),
    pullOf('volume', 4, 10, 8, 700, 0, 100, [150, 200]),
    pullOf('seek', 30, 245.6, 8, 700, 500, 300, [320, 8, 0, -50, 358, 708, 900, 400.5]),
    pullOf('seek', 3700, 7300, 8, 700, 500, 300, [320, 650]),
    pullOf('seek', 0, 0, 8, 700, 500, 300, [320, 400]),
  ];
  const places = [[8, 8, 700, 200], [358, 8, 700, 200], [708, 8, 700, 200], [0, 8, 700, 200], [900, 8, 700, 200], [100, 8, 0, 200], [100, 8, 700, 0], [100, 8, 700, -5], [400.25, 8, 700, 245.6]]
    .map(([x, left, width, duration]) => ({ x, left, width, duration, at: placeAt(x, left, width, duration) }));
  const withins = [[-1, 10], [5, 10], [11, 10], [5, 0], [5, -3]].map(([at, duration]) => ({ at, duration, within: within(at, duration) }));
  const labels = [null, -1, NaN, Infinity, 0, 0.9, 59.99, 60, 61.5, 3599, 3600, 3661, 36000].map((seconds) => [seconds, durationLabel(seconds)]);

  // React Native's spring as the strip springs: the stiffness and damping its bounciness and
  // speed come to (SpringConfig.fromBouncinessAndSpeed), and the places a frame apart its own
  // onUpdate goes through from a strip let go off its middle, with the velocity it is let go at.
  const animated = `${android}/node_modules/react-native/Libraries/Animated`;
  const configSource = readFileSync(`${animated}/SpringConfig.js`, 'utf8');
  const springSource = readFileSync(`${animated}/animations/SpringAnimation.js`, 'utf8');
  const configPiece = (name) => stripTypeScriptTypes(lift(configSource, 'SpringConfig.js', new RegExp(`^(export )?function ${name}\\([\\s\\S]*?^}$`, 'm'), name).replace(/^export /, ''));
  const fromBouncinessAndSpeed = Function(
    [configPiece('stiffnessFromOrigamiValue'), configPiece('dampingFromOrigamiValue'), configPiece('fromBouncinessAndSpeed'), 'return fromBouncinessAndSpeed;'].join('\n'),
  )();
  const onUpdate = Function(
    `return ${stripTypeScriptTypes(`function ${lift(springSource, 'SpringAnimation.js', /^ {2}onUpdate\(\): void \{[\s\S]*?^ {2}}$/m, 'onUpdate').trim()}`)}`,
  )();
  const springFrames = (bounciness, speed, from, velocity, frameMs) => {
    const { stiffness, damping } = fromBouncinessAndSpeed(bounciness, speed);
    const frames = [];
    let clock = 1_000_000;
    const animation = {
      _damping: damping, _mass: 1, _stiffness: stiffness, _initialVelocity: velocity, _toValue: 0, _startPosition: from,
      _frameTime: 0, _lastTime: clock, _overshootClamping: false, _restDisplacementThreshold: 0.001, _restSpeedThreshold: 0.001,
      __active: true, _onUpdate: (value) => frames.push([animation._frameTime, value]), __notifyAnimationEnd: () => (animation.__active = false),
      onUpdate,
    };
    const realNow = Date.now;
    const realFrame = globalThis.requestAnimationFrame;
    let next = null;
    globalThis.requestAnimationFrame = (callback) => (next = callback);
    Date.now = () => clock;
    try {
      let left = 2000;
      do {
        next = null;
        clock += frameMs;
        onUpdate.call(animation);
      } while (next && --left > 0);
    } finally {
      Date.now = realNow;
      globalThis.requestAnimationFrame = realFrame;
    }
    return { bounciness, speed, from, velocity, frameMs, stiffness, damping, frames };
  };
  const springs = [
    springFrames(4, 16, 84, 0, 16), springFrames(4, 16, -120, -0.6, 16), springFrames(4, 16, 300 * 0.22, 0.2, 6),
    springFrames(0, 16, 216, -1.2, 16), springFrames(0, 16, -180, 0, 16), springFrames(0, 16, 50, 0.5, 100),
  ];

  // The setting, and what is read back from what may be kept under it (choiceSetting with the
  // switch it once was).
  const MINI_SWIPES = Function(`return ${stripTypeScriptTypes(lift(mini, MINI, /^export const MINI_SWIPES = [^;]*;/m, 'MINI_SWIPES').replace(/^export const MINI_SWIPES = /, 'const x = ')).replace(/^const x = /, '').replace(/;\s*$/, '')}`)();
  const chosen = mini.match(/choiceSetting<MiniSwipe>\(SETTINGS\.miniSwipe, MINI_SWIPES, '(\w+)', (\{[^}]*\})\)/);
  if (!chosen) throw new Error(`miniSwipe is not in ${MINI}`);
  const MOST_MINI_BUTTONS = constant(mini.replace(/^export /gm, ''), MINI, 'MOST_MINI_BUTTONS');
  const { SETTINGS } = { SETTINGS: { miniSwipe: readFileSync(`${android}/src/lib/db/index.ts`, 'utf8').match(/miniSwipe: '([^']+)'/)?.[1] } };
  if (!SETTINGS.miniSwipe) throw new Error('miniSwipe is not a key in db/index.ts');
  // What holding it opens (MINI_HOLDS), under its own key.
  const MINI_HOLDS = Function(`return ${stripTypeScriptTypes(lift(mini, MINI, /^export const MINI_HOLDS = [^;]*;/m, 'MINI_HOLDS').replace(/^export const MINI_HOLDS = /, 'const x = ')).replace(/^const x = /, '').replace(/;\s*$/, '')}`)();
  const holdDefault = mini.match(/choiceSetting<MiniHold>\(SETTINGS\.miniHold, MINI_HOLDS, '(\w+)'\)/)?.[1];
  if (!holdDefault) throw new Error(`miniHold is not in ${MINI}`);
  const holdKey = readFileSync(`${android}/src/lib/db/index.ts`, 'utf8').match(/miniHold: '([^']+)'/)?.[1];
  if (!holdKey) throw new Error('miniHold is not a key in db/index.ts');
  // The name on it running along where it is longer than its room (RunningText.tsx): how long it
  // rests at its start, how fast it runs in points a second, and the gap before the same words
  // come round again, worked out from the phone's measures.
  const RUNNING = 'RunningText.tsx';
  const running = readFileSync(`${android}/src/components/${RUNNING}`, 'utf8');
  const gapSaid = running.match(/^const GAP = ([^;]+);/m)?.[1];
  if (!gapSaid) throw new Error(`GAP is not in ${RUNNING}`);

  write('mini.json', {
    strip: { claim: CLAIM, straightness: STRAIGHTNESS, commit: COMMIT, flick: FLICK, patienceMs: PATIENCE_MS, steps, claims, follows, releases },
    pull: { claim: BAR_CLAIM, straightness: BAR_STRAIGHTNESS, lingerMs: LINGER_MS, fadeMs: FADE_MS, claims: pullClaims, pulls, places, withins, labels },
    springs,
    swipe: { key: SETTINGS.miniSwipe, all: MINI_SWIPES, byDefault: chosen[1], before: Function(`return ${chosen[2]}`)() },
    mostButtons: MOST_MINI_BUTTONS,
    hold: { key: holdKey, all: MINI_HOLDS, byDefault: holdDefault },
    running: {
      restMs: constant(running, RUNNING, 'REST_MS'),
      speed: constant(running, RUNNING, 'RUN_SPEED'),
      gap: Function('SPACE', `return ${gapSaid}`)(measures.SPACE),
    },
  }, 'data');
}

// Settings › Look's arithmetic as the phone does it (src/look): a theme drawn at random from the
// ones ticked (theme/shuffle.ts), the pair following the light and dark and how a stored one is
// read (registry.ts, index.tsx's pairCrossed), the Custom theme's whole palette from its few
// colours (custom.ts with colour.ts and repair.ts), the top bar going out of the way with a list
// (hideOnScroll.ts), which bars float (floats.ts), and the tabs' order and those taken off
// (tabChoice.ts, orderOf.ts, tabOrder.ts); and the keys each is kept under.
{
  const shuffle = await from('shuffle.ts');
  const custom = await from('custom.ts');
  const hide = await import(`${android}/src/lib/ui/hideOnScroll.ts`);
  const floats = await import(`${android}/src/lib/ui/floats.ts`);
  const tabChoice = await import(`${android}/src/lib/ui/tabChoice.ts`);
  const orderOf = await import(`${android}/src/lib/ui/orderOf.ts`);
  const ids = registry.THEMES.map((theme) => theme.id);
  const lift = (file, pattern, name) => {
    const found = readFileSync(`${android}/${file}`, 'utf8').match(pattern)?.[0];
    if (!found) throw new Error(`${name} is not in ${file}`);
    return found;
  };
  const pairCrossed = new Function('themeOf', `return ${stripTypeScriptTypes(lift('src/lib/theme/index.tsx', /^export function pairCrossed\([\s\S]*?^}$/m, 'pairCrossed').replace(/^export /, ''))}`)(registry.themeOf);
  const TABS = Function(`return ${lift('src/lib/ui/tabOrder.ts', /export const TABS = \[[^\]]*\]/, 'TABS').replace(/^export const TABS = /, '')}`)();
  const dbIndex = readFileSync(`${android}/src/lib/db/index.ts`, 'utf8');
  const KEYS = ['theme', 'themeLight', 'themeDark', 'themeShuffle', 'themeShufflePool', 'themeShufflePoolLight', 'themeShufflePoolDark',
    'themeShelvesShown', 'stillGlassTold', 'customTheme', 'plainGlass', 'reduceMotion', 'moreButton', 'undoOffers', 'scrollBar',
    'tabFloating', 'topFloating', 'miniFloating', 'topAutoHide', 'hiddenTabs', 'tabOrder'];
  const keys = Object.fromEntries(KEYS.map((name) => {
    const key = dbIndex.match(new RegExp(`\\n\\s*${name}: '([^']+)'`))?.[1];
    if (!key) throw new Error(`${name} is not a key in db/index.ts`);
    return [name, key];
  }));

  // Draws with the dice set: each list from every last theme, at a few throws.
  const THROWS = [0, 0.2, 0.5, 0.75, 0.999999];
  const POOLS = [[], ['light'], ['light', 'dark'], ['glass', 'frost', 'sepia', 'dark'], ids.slice(0, 9), ids];
  const LASTS = ['light', 'dark', 'glass', 'system', 'sepia'];
  const draws = POOLS.flatMap((pool) => LASTS.flatMap((last) => THROWS.map((at) => ({ pool, last, at, drawn: shuffle.drawn(pool, last, () => at) }))));
  const pairs = THROWS.map((at) => {
    const pools = { any: [], light: ['light', 'sepia', 'frost'], dark: at > 0.5 ? [] : ['dark', 'glass'] };
    const pair = { light: 'sepia', dark: 'glass' };
    return { pools, pair, at, drawn: shuffle.drawnPair(pools, pair, () => at) };
  });
  const stored = [null, '', 'glass', 'dark,light', 'light, dark', 'nothing,frost,glass,frost', `${ids.join(',')},gone`];
  const withs = [[['light', 'glass'], 'dark', true], [['light', 'glass'], 'glass', false], [[], 'frost', true], [['frost'], 'frost', true], [ids, 'sepia', false]];

  // The Custom theme from many colours: the ones it suggests, a page from the middle, white,
  // black, an accent lost on its page, a card asked for on the wrong side.
  const P = custom.SEED_PRESETS;
  const seeds = [
    custom.DEFAULT_SEEDS,
    ...P.background.flatMap((background, at) => [
      { background, accent: P.accent[at], surface: null },
      { background, accent: P.accent[(at + 5) % P.accent.length], surface: P.surface[at] },
    ]),
    { background: '#777777', accent: '#7ab8ff', surface: null },
    { background: '#808080', accent: '#808080', surface: '#ffffff' },
    { background: '#ffffff', accent: '#ffff00', surface: null },
    { background: '#000000', accent: '#000080', surface: '#ffffff' },
    { background: '#f4f4f6', accent: '#f4f4f6', surface: '#000000' },
    { background: '#3a2a50', accent: '#c79bff', surface: '#3a2a50' },
  ];
  const customs = seeds.map((given) => ({ seeds: given, made: custom.customColours(given) }));
  const typed = ['#f2b05e', 'F2B05E', 'abc', '#ABC', ' #0f1f20 ', '#12345', '#1234567', '#12345678', 'nope', ''];
  const settings = [null, '', '{', '[]', '{"background":"#000000","accent":"#ffffff"}', '{"background":"#000","accent":"#fff","surface":null}',
    '{"background":"#000000","accent":"#ffffff","surface":"#222222"}', '{"background":"#000000","accent":"#ffffff","surface":"red"}',
    '{"background":"#000000"}', '{"background":5,"accent":"#ffffff"}'];

  // A list scrolled as a hand scrolls it, step by step, the bar's room 56 and the list 3000 tall
  // in a frame of 700: down slowly, down fast, back up slowly and fast, to the top, past the ends;
  // and a list too short to want the room.
  const runs = [
    { content: 3000, frame: 700, room: 56, steps: [[10, 0.2], [30, 0.4], [70, 0.8], [120, 1], [118, 0.1], [100, 0.5], [60, 2], [80, 0.3], [400, 3], [380, 0.4], [300, 0.9], [200, 1.3], [5, 0.2], [-30, 0.5], [2400, 0], [2350, 0.3], [2500, 0.1]] },
    { content: 3000, frame: 700, room: 56, steps: [[20, 0.1], [40, 0.1], [45, 0.1]] },
    { content: 3000, frame: 700, room: 56, steps: [[200, 1], [210, 0.1], [215, 0.05]] },
    { content: 800, frame: 700, room: 56, steps: [[50, 0.5], [100, 0.5]] },
  ].map((run) => {
    const state = hide.startHiding();
    const steps = run.steps.map(([at, speed]) => {
      const answer = hide.outAfter(state, at, speed, run.content, run.frame, run.room);
      return { at, speed, ...answer, settled: settle(structuredClone(state), run.room) };
    });
    return { ...run, steps };
  });
  function settle(state, room) {
    return hide.settle(state, room);
  }

  const bars = [];
  for (let n = 0; n < 32; n++) {
    const set = { top: !!(n & 1), tabs: !!(n & 2), mini: !!(n & 4), topMerged: !!(n & 8), bottomMerged: !!(n & 16) };
    bars.push({ set, upright: floats.floatsFrom(set, false), sideways: floats.floatsFrom(set, true), all: floats.allFloat(set) });
  }

  const hiddenWords = [null, '', 'x', '[]', '["stats"]', '["stats","lists","settings","search"]', '{"stats":true}'];
  const orders = [null, '', 'settings,library', 'stats,stats,gone,lists', TABS.join(','), 'search'];
  const moves = TABS.flatMap((tab) => [-1, 1].map((by) => ({ tab, by, moved: orderOf.moved(TABS, tab, by) })));

  write('look.json', {
    keys,
    themes: ids,
    shuffle: {
      draws,
      pairs,
      pools: stored.map((words) => [words, shuffle.poolFrom(words)]),
      written: POOLS.map((pool) => [pool, shuffle.poolToSetting(pool)]),
      withs: withs.map(([pool, theme, on]) => ({ pool, theme, on, made: shuffle.withTheme(pool, theme, on) })),
    },
    pair: {
      stored: [[null, null], ['dark', 'light'], ['gone', 'glass'], ['sepia', null], ['system', 'system']].map(([light, dark]) => ({ light, dark, pair: registry.systemThemesFrom(light, dark) })),
      choices: [null, '', 'system', 'glass', 'sepia', 'gone'].map((words) => [words, registry.themeChoiceFrom(words)]),
      crossed: ids.flatMap((light) => ['light', 'dark', 'glass', 'frost'].map((dark) => ({ light, dark, crossed: pairCrossed({ light, dark }) }))),
      defaults: { light: registry.SYSTEM_LIGHT, dark: registry.SYSTEM_DARK, choice: registry.DEFAULT_THEME_CHOICE },
    },
    custom: {
      defaults: custom.DEFAULT_SEEDS,
      presets: custom.SEED_PRESETS,
      made: customs,
      typed: typed.map((words) => [words, custom.seedColour(words)]),
      settings: settings.map((words) => [words, custom.seedsFrom(words)]),
      written: seeds.slice(0, 4).map((given) => [given, custom.seedsToSetting(given)]),
    },
    hide: { backSpeed: hide.BACK_SPEED, runs },
    bars,
    tabs: {
      all: TABS,
      optional: tabChoice.OPTIONAL_TABS,
      hidden: hiddenWords.map((words) => [words, [...tabChoice.hiddenFrom(words)]]),
      stored: [[], ['stats'], ['search', 'lists']].map((hidden) => [hidden, tabChoice.storedHidden(new Set(hidden))]),
      orders: orders.map((words) => [words, orderOf.orderFrom(words, TABS)]),
      moves,
    },
  }, 'data');
}

// The shuffle button over the music (LibraryScreen's Shuffle all, lists/shuffleSource.ts): what
// it can play and how many songs each holds (shuffleChoices), the songs a choice plays and what
// it is called (shuffleTracks), what the button says (shuffleWordsFor, in every language) and
// how its two settings are read (sourceOfKey, labelOfSetting), worked out by the phone's own
// file over a made-up library of songs and tapes, lists and what is set aside. The database it
// asks is answered from here, only for that file: the lists (playlists), what each holds
// (listMemberIds: a list that is no more is none), the library folder the tapes are under
// (isTape), the lists made from the listening in the phone's order (AUTO_LISTS, read from its
// file, whose import opens the database). For src/lists/shuffle_source.rs.
{
  const { registerHooks } = await import('node:module');
  const { isTapeFolder } = await import(`${android}/src/lib/tapes/rule.ts`);
  const autoSource = readFileSync(`${android}/src/lib/db/autoLists.ts`, 'utf8');
  const AUTO = [...autoSource.match(/export const AUTO_LISTS[^=]*=\s*\[([\s\S]*?)\];/)[1].matchAll(/'(\w+)'/g)].map((found) => found[1]);
  const ROOT = 'Music/Jukebox';
  const STUBS = {
    'db/autoLists.ts': `export const AUTO_LISTS = ${JSON.stringify(AUTO)};`,
    'db/index.ts': 'export const readSetting = () => null; export const writeSetting = () => {}; export const whenChangedElsewhere = () => () => {}; export const SETTINGS = {};',
    'db/playlists.ts': 'export const playlists = () => globalThis.__shuffleLists;',
    'memberIds.ts': 'export const listMemberIds = (source) => globalThis.__shuffleMembers(source); export const statsOnce = () => () => ({});',
    'tapes/tape.ts': 'export const isTape = (track) => globalThis.__shuffleTape(track);',
  };
  registerHooks({
    resolve(specifier, context, next) {
      if (context.parentURL?.endsWith('/src/lib/lists/shuffleSource.ts')) {
        const stub = Object.entries(STUBS).find(([end]) => specifier.endsWith(end));
        if (stub) return { url: `data:text/javascript,${encodeURIComponent(stub[1])}`, shortCircuit: true };
      }
      return next(specifier, context);
    },
  });
  globalThis.__shuffleTape = (track) => isTapeFolder(track.folder, ROOT);
  const source = await import(`${android}/src/lib/lists/shuffleSource.ts`);

  // Songs in the library's folders and under its Tapes, by artists; s9 and s10 set aside in some.
  const song = (id, folder, artist) => ({ id, folder: `${ROOT}/${folder}`, artist, title: id });
  const MUSIC = [
    song('s1', 'Rock/', 'Nirvana'),
    song('s2', 'Rock/', 'Nirvana'),
    song('s3', 'Pop/', 'Tarkan'),
    song('s4', '', 'AURORA'),
    song('t1', 'Tapes/Book/', 'Reader'),
    song('s5', 'Pop/', 'Sezen Aksu'),
    song('t2', 'Tapes/', 'Someone'),
    song('s6', 'Jazz/', null),
    song('s7', 'Jazz/', 'Cem Karaca'),
    song('s8', '', 'Barış Manço'),
    song('s9', 'Old/', 'Nobody'),
    song('s10', 'Old/', 'Nobody'),
  ];
  const list = (id, name, kind = null) => ({ id, name, kind });
  // Lists as playlists() gives them, most recently touched first: Favorites not first among them.
  const LISTS = [list(4, 'Road'), list(1, 'Favorites', 'favorites'), list(3, 'Loud', 'smart'), list(5, 'Nothing here now'), list(6, 'Tapes only'), list(7, 'Asides')];
  // What each holds: songs gone from the library (x1), tapes, those set aside, twice over.
  const HELD = {
    'list:1': ['s3', 'x1', 's1'],
    'list:3': ['s7', 's6', 's2'],
    'list:4': ['s5', 's4', 'x2', 's4', 's8'],
    'list:5': ['x1', 'x2'],
    'list:6': ['t1', 't2'],
    'list:7': ['s9', 's10', 's1'],
    'auto:mostPlayed': ['s2', 's9', 'x1', 's3'],
    'auto:recentlyAdded': ['s10', 's8', 's7', 's6', 's5', 's4', 's3', 's2', 's1'],
    'auto:neverPlayed': ['x3'],
    'auto:night': ['t1', 's1'],
  };
  globalThis.__shuffleLists = LISTS;
  globalThis.__shuffleMembers = (wanted) => {
    if (wanted.kind === 'auto') return { name: wanted.name, ids: HELD[`auto:${wanted.id}`] ?? [] };
    const found = LISTS.find((one) => one.id === wanted.id);
    return found ? { name: found.name, ids: HELD[`list:${wanted.id}`] ?? [] } : null;
  };
  const names = source.shuffleNamesOf(en);
  const ASIDES = [[], ['s9', 's10'], ['s1', 's3', 's9']];
  const choices = [];
  for (const favorites of [true, false]) {
    for (const aside of ASIDES) {
      choices.push({ favorites, aside, choices: source.shuffleChoices(MUSIC, names, favorites, LISTS, new Set(aside)) });
    }
  }
  const WANTED = ['all', 'list:1', 'list:3', 'list:4', 'list:5', 'list:6', 'list:7', 'list:99', 'auto:mostPlayed', 'auto:recentlyAdded', 'auto:neverPlayed', 'auto:night', 'auto:weekend'];
  const tracks = [];
  for (const wanted of WANTED) {
    for (const aside of ASIDES) {
      const played = source.shuffleTracks(source.sourceOfKey(wanted), MUSIC, names, new Set(aside));
      tracks.push({ wanted, aside, ids: played.tracks.map((track) => track.id), name: played.name, gone: played.gone });
    }
  }
  const KEYS = [null, '', 'all', 'bogus', 'list:3', 'list:', 'list:x', 'list:3.5', 'list:007', 'list:-1', 'auto:mostPlayed', 'auto:night', 'auto:nonsense', 'auto:', 'auto:toString', 'auto:constructor', 'auto:hasOwnProperty', 'auto:mostPlayed:x', 'list:3:4'];
  const LABELS = [null, '', 'x', '{}', '[]', 'null', '"icon"', '{"mode":"icon"}', '{"mode":"name"}', '{"mode":"words","words":"  Mix it  "}', '{"mode":"words","words":"   "}', '{"mode":"words"}', '{"mode":"words","words":7}', '{"mode":"other","words":"x"}', '{"mode":"icon","words":"x"}'];
  const SAYS = [{ mode: 'name' }, { mode: 'icon' }, { mode: 'words', words: 'Mix it' }];
  const words = Object.fromEntries(
    LANGUAGES.map(({ id, strings }) => [
      id,
      ['all', 'list:4', 'auto:night'].flatMap((wanted) =>
        SAYS.map((label) => ({ wanted, label, said: source.shuffleWordsFor(strings, source.sourceOfKey(wanted), label, 'Road') }))
      ),
    ])
  );
  write('shuffle-source.json', {
    root: ROOT,
    music: MUSIC,
    lists: LISTS,
    held: HELD,
    names,
    choices,
    tracks,
    keys: KEYS.map((key) => [key, source.sourceKey(source.sourceOfKey(key))]),
    labels: LABELS.map((value) => [value, source.labelOfSetting(value)]),
    names_of: WANTED.map((wanted) => [wanted, source.sourceName(source.sourceOfKey(wanted), names, LISTS)]),
    words,
  }, 'data');
}

// The Tracks view's shelves (components/looks/Shelves.tsx, looks/shared.tsx, db/history.ts
// shelfListens): which shelves a made-up library has and what is on each, for the
// desktop's port (src/shelves.rs) to be held to; the looks the Tracks view can be in and how its
// setting is read and stepped; and the listens the shelves are made from, as the phone's own
// query reads them from made-up plays in Berlin's zone (a day of summer time going and one
// coming among them). Shelves.tsx and shared.tsx reach React, and history.ts the phone's
// database: what is needed is lifted out of the source as written, its types stripped, and stops
// this where it is not found. The never-played shelf and the genres' shuffle with Math.random,
// put in the hands of the lists' coin (MINSTD from a seed) while they run.
{
  const { spreadShuffle, artistKey } = await import(`${android}/src/lib/media/shuffle.ts`);
  const shelvesSource = readFileSync(`${android}/src/components/looks/Shelves.tsx`, 'utf8');
  const sharedSource = readFileSync(`${android}/src/components/looks/shared.tsx`, 'utf8');
  const historySource = readFileSync(`${android}/src/lib/db/history.ts`, 'utf8');
  const liftFrom = (source, file) => (pattern, name) => {
    const found = source.match(pattern)?.[0];
    if (!found) throw new Error(`${name} is not in ${file}`);
    return stripTypeScriptTypes(found.replace(/^export /, ''));
  };
  const liftShelf = liftFrom(shelvesSource, 'Shelves.tsx');
  const liftLook = liftFrom(sharedSource, 'looks/shared.tsx');
  const liftHistory = liftFrom(historySource, 'db/history.ts');
  const constant = (name) => {
    const found = shelvesSource.match(new RegExp(`^const ${name} = ([^;]+);$`, 'm'))?.[1];
    if (!found) throw new Error(`${name} is not in Shelves.tsx`);
    return new Function(`return ${found}`)();
  };
  const DAY = constant('DAY');
  const MANY = constant('MANY');
  const FIRST = constant('FIRST');
  const genreOf = new Function(`return ${liftShelf(/^function genreOf\([\s\S]*?^}$/m, 'genreOf')}`)();
  const mostOf = new Function('MANY', `return ${liftShelf(/^function mostOf\([\s\S]*?^}$/m, 'mostOf')}`)(MANY);
  const body = shelvesSource.match(/const shelves = useMemo\(\(\) => \{([\s\S]*?)\n {2}\}, \[counts, listens, played, t, tracks\]\);/)?.[1];
  if (!body) throw new Error('the shelves are not made in Shelves.tsx as they were');
  const shelvesOf = new Function('DAY', 'MANY', 'genreOf', 'mostOf', 'spreadShuffle', 'artistKey', 'Date',
    `return ${stripTypeScriptTypes(`(tracks, counts, played, listens, t) => {${body}\n}`)}`);
  const looks = new Function(`${liftLook(/^export const TRACK_LOOKS = [^;]+;$/m, 'TRACK_LOOKS')}
    ${liftLook(/^export function asTrackLook\([\s\S]*?^}$/m, 'asTrackLook')}
    ${liftLook(/^export function nextTrackLook\([\s\S]*?^}$/m, 'nextTrackLook')}
    return { TRACK_LOOKS, asTrackLook, nextTrackLook };`)();
  const lookKey = readFileSync(`${android}/src/lib/db/index.ts`, 'utf8').match(/^ +libraryTracksLook: '([^']+)',$/m)?.[1];
  if (!lookKey) throw new Error('libraryTracksLook is not in db/index.ts');

  // Songs by a few artists, some come in at the same moment and some with no date, their genres
  // as lookups and people write them (none, empty, spaced, in capitals, accented, Turkish), some
  // with a tag in its place; a library of three songs, and one of none.
  const GENRES = [null, '', '  rock ', 'Rock', 'ROCK', 'hip hop', 'électro', 'jazz', 'Jazz', null, 'ıslık', 'pop'];
  const ARTISTS = ['Sertab Erener', 'Sertab Erener feat. Ozan', 'AURORA', 'Aurora', null, 'Tarkan & Sezen Aksu', 'Barış Manço', 'Nirvana', 'Cem Karaca'];
  const song = (at) => ({
    id: `s${at}`,
    title: `Song ${at}`,
    artist: ARTISTS[(at * 5 + Math.floor(at / 4)) % ARTISTS.length],
    addedAt: at % 11 === 3 ? null : 1_700_000_000_000 + ((at * 7919) % 53) * 3_600_000,
    genre: GENRES[(at * 3) % GENRES.length],
    tags: at % 4 === 0 ? ['Folk', 'chill'] : at % 9 === 0 ? ['  '] : [],
    durationSec: at % 13 === 0 ? null : 120 + ((at * 37) % 300) + 0.4,
  });
  const LIBRARIES = { many: Array.from({ length: 64 }, (_, at) => song(at)), few: [0, 1, 2].map(song), none: [] };
  const NOW = Date.UTC(2026, 11, 10, 15, 30);
  // How many times each has been heard and when last, some long ago; and the listens at this
  // hour and this month: ties among them, and a song heard that the library no longer has.
  const heardOf = (tracks) => {
    const counts = new Map();
    const played = new Map();
    const recent = new Map();
    const atHour = new Map();
    tracks.forEach((track, at) => {
      if (at % 3 === 1) return;
      counts.set(track.id, 1 + ((at * 13) % 7));
      played.set(track.id, NOW - ((at * 17) % 120) * DAY - 1000);
      if (at % 2 === 0) recent.set(track.id, 1 + ((at * 5) % 4));
      if (at % 5 !== 1) atHour.set(track.id, (at * 3) % 5);
    });
    counts.set('gone', 40);
    recent.set('gone', 9);
    atHour.set('gone', 9);
    return { counts, played, listens: { recent, atHour } };
  };
  // The clock the shelves read, stopped at [NOW] and at [hour] o'clock.
  const clockAt = (hour) => class {
    getHours() {
      return hour;
    }
    static now() {
      return NOW;
    }
  };
  const SHELVES = [];
  for (const [name, tracks] of Object.entries(LIBRARIES)) {
    const { counts, played, listens } = heardOf(tracks);
    for (const [hour, heard] of [[9, listens], [0, listens], [23, null]]) {
      for (const seed of [SEED, 7, 99991]) {
        const was = Math.random;
        Math.random = minstd(seed);
        let made;
        try {
          made = shelvesOf(DAY, MANY, genreOf, mostOf, spreadShuffle, artistKey, clockAt(hour))(tracks, counts, played, heard, en);
        } finally {
          Math.random = was;
        }
        SHELVES.push({
          library: name,
          hour,
          listens: heard != null,
          seed,
          shelves: made.map((shelf) => ({ key: shelf.key, name: shelf.name, ids: shelf.tracks.map((track) => track.id) })),
        });
      }
    }
  }
  const heardOut = (tracks) => {
    const { counts, played, listens } = heardOf(tracks);
    return { counts: [...counts], played: [...played], recent: [...listens.recent], atHour: [...listens.atHour] };
  };

  // Plays a few days apart at every hour, and about Berlin's summer time going (25 October) and
  // coming (29 March): the query's own reading of the hour in the zone.
  const zoneBefore = process.env.TZ;
  process.env.TZ = 'Europe/Berlin';
  const database = new DatabaseSync(':memory:');
  database.exec('CREATE TABLE plays (id INTEGER PRIMARY KEY AUTOINCREMENT, track_id TEXT NOT NULL, started_at INTEGER NOT NULL)');
  const PLAYS = [];
  for (let at = 0; at < 90; at++) {
    PLAYS.push([`p${at % 7}`, Date.UTC(2026, 10, 1 + (at % 28), at % 24, (at * 11) % 60, 5) + (at % 3) * 999]);
  }
  for (const [day, month] of [[25, 9], [29, 2]]) {
    for (let hour = 0; hour < 4; hour++) PLAYS.push([`d${hour}`, Date.UTC(2026, month, day, hour, 30)]);
  }
  const insert = database.prepare('INSERT INTO plays (track_id, started_at) VALUES (?, ?)');
  for (const [track, started] of PLAYS) insert.run(track, started);
  const asked = { getAllSync: (sql, ...params) => database.prepare(sql).all(...params) };
  const shelfListens = new Function('db', `return ${liftHistory(/^export function shelfListens\([\s\S]*?^}$/m, 'shelfListens')}`)(() => asked);
  const SINCE = Date.UTC(2026, 10, 15);
  const LISTENS = [0, 1, 2, 9, 12, 23].map((hour) => {
    const read = shelfListens(SINCE, hour);
    return { hour, recent: [...read.recent].sort(), atHour: [...read.atHour].sort() };
  });
  if (zoneBefore === undefined) delete process.env.TZ;
  else process.env.TZ = zoneBefore;

  write('shelves.json', {
    day: DAY,
    many: MANY,
    first: FIRST,
    now: NOW,
    lookKey,
    looks: looks.TRACK_LOOKS,
    asLook: [null, '', 'list', 'shelves', 'Shelves', 'rack', 'nonsense'].map((value) => [value, looks.asTrackLook(value)]),
    nextLook: looks.TRACK_LOOKS.map((look) => [look, looks.nextTrackLook(look)]),
    genres: [...GENRES, '  a', 'ß', 'ǆemal', '  '].map((genre) => [genre, genreOf({ genre, tags: [] })]),
    tagged: [[null, ['Folk']], [null, ['  ']], ['', ['Folk']], [null, []]].map(([genre, tags]) => [genre, tags, genreOf({ genre, tags })]),
    libraries: Object.fromEntries(Object.entries(LIBRARIES).map(([name, tracks]) => [name, { tracks, ...heardOut(tracks) }])),
    shelves: SHELVES,
    zone: 'Europe/Berlin',
    plays: PLAYS,
    since: SINCE,
    listens: LISTENS,
  }, 'data');
}

// Discover (src/discover) and what goes with it: each part exported by its own script in
// scripts/discover/ (its default export, given the Android repo and `write`), in the order of
// their names; one alone with `node --no-warnings scripts/discover/run.mjs <part> [android]`.
for (const name of readdirSync(resolve(here, 'scripts/discover')).filter((one) => one.endsWith('.mjs') && one !== 'run.mjs').sort()) {
  const part = await import(resolve(here, 'scripts/discover', name));
  await part.default(android, write);
}

// [compact] for what is only read by a test and would be most of a megabyte laid out.
function write(name, value, folder = 'theme', compact = false) {
  mkdirSync(resolve(here, folder), { recursive: true });
  writeFileSync(resolve(here, folder, name), JSON.stringify(value, null, compact ? 0 : 2) + '\n');
  console.log(`${folder}/${name}`);
}
