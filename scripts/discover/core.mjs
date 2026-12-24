// Discover's mind as the phone has it (src/lib/discover/core.ts, view.ts, before.ts, fault.ts):
// the phone's own tests (core.test.ts, view.test.ts) run here as they are, every event they
// send through the phone's reduce recorded with what it made of it — the state, the things to
// do, when to wake, what is wanted — and walks of made-up events after them, so that the
// desktop's reducer is held to the phone's, step for step, in tests that replay the same events
// (src/discover/tests/core.rs, view.rs). Written to data/discover/core.json.
//
// The tests are copied into a folder of their own with their imports pointed back at the phone,
// core.ts and view.ts through a wrapper that records each call; node:test is a collector here.

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

export default async function (android, write) {
  const lib = `${android}/src/lib`;
  const url = (path) => pathToFileURL(path).href;
  const core = await import(url(`${lib}/discover/core.ts`));
  const view = await import(url(`${lib}/discover/view.ts`));
  const policy = await import(url(`${lib}/discover/policy.ts`));
  const { LANGUAGES } = await import(url(`${lib}/i18n/languages.ts`));
  const { isAbortError, isNetworkError, isSlow } = await import(url(`${lib}/metadata/http.ts`));

  // ---- songs, rows and jobs, each written once ----

  /** Songs, rows of the list and jobs of the queue, each written once and named by its place: `$s3`, `$i12`, `$j40`. */
  const tables = { s: [], i: [], j: [] };
  const places = { s: new Map(), i: new Map(), j: new Map() };
  function once(kind, value) {
    const word = JSON.stringify(value);
    let at = places[kind].get(word);
    if (at === undefined) {
      at = tables[kind].length;
      tables[kind].push(value);
      places[kind].set(word, at);
    }
    return `$${kind}${at}`;
  }
  const isObject = (value) => value && typeof value === 'object' && !Array.isArray(value);
  const isSong = (value) => typeof value.recordingMbid === 'string' && typeof value.artistMbid === 'string' && 'score' in value;
  const isItem = (value) => typeof value.id === 'string' && 'song' in value && typeof value.addedAt === 'number';
  const isJob = (value) => typeof value.id === 'string' && typeof value.status === 'string' && 'video' in value;
  /** [value] as JSON, Sets as sorted lists, Maps as objects, and every song, row and job as its name in the tables. */
  function plain(value) {
    if (value === undefined) return undefined;
    if (value === null || typeof value !== 'object') return value;
    if (value instanceof Set) return [...value].sort();
    if (value instanceof Map) return plain(Object.fromEntries(value));
    if (Array.isArray(value)) return value.map((one) => (one === undefined ? null : plain(one)));
    const out = {};
    for (const [key, one] of Object.entries(value)) if (one !== undefined) out[key] = plain(one);
    if (isSong(value)) return once('s', out);
    if (isItem(value)) return once('i', out);
    if (isJob(value)) return once('j', out);
    return out;
  }
  const languageOf = (t) => LANGUAGES.find((language) => language.strings === t)?.id ?? 'en';

  /** The whole state as the desktop's test writes it: every field, the pool and what it was dry for by whether they are the same. */
  function stateJson(s) {
    const { dry, ...rest } = s;
    const out = {};
    for (const [key, one] of Object.entries(rest)) out[key] = one === undefined ? null : plain(one);
    out.dry = dry ? { pool: dry.pool === s.pool, away: dry.away === s.away, have: dry.have, staged: dry.staged } : null;
    return out;
  }
  /** The fields of [next] that differ from [was]: a step says only what it changed. */
  function diff(was, next) {
    if (!was) return next;
    const out = {};
    for (const key of Object.keys(next)) if (JSON.stringify(was[key]) !== JSON.stringify(next[key])) out[key] = next[key];
    return out;
  }

  // ---- the recording ----

  const scenarios = [];
  let current = null;
  let lastOut = null;
  let lastJson = null;
  let lastPlayable = null;
  let lastConfirmable = null;
  const english = LANGUAGES.find((language) => language.id === 'en').strings;
  const turkish = LANGUAGES.find((language) => language.id === 'tr').strings;
  /** The scenario's last state as a screen shows it, in English and in Turkish. */
  function finish() {
    if (!current || !lastOut) return;
    current.views = { en: plain(view.viewOf(lastOut, view.viewCache(), english)) };
    if (current.name.startsWith('walk')) current.views.tr = plain(view.viewOf(lastOut, view.viewCache(), turkish));
  }
  function begin(name) {
    finish();
    current = { name, steps: [] };
    scenarios.push(current);
    lastOut = null;
    lastJson = null;
    lastPlayable = null;
    lastConfirmable = null;
  }
  const everyItem = (s) => (s.staged ? [...s.list, ...s.staged.items] : s.list);
  globalThis.__discoverReduce = (state, event, now) => {
    const was = stateJson(state);
    const step = {};
    if (state !== lastOut) step.set = diff(lastJson, was);
    const out = core.reduce(state, event, now);
    const made = stateJson(out.state);
    const said = plain(event);
    const after = diff(was, made);
    // The queue as read is the reading the event brought, and is not written twice.
    if (after.jobs && event.type === 'jobs' && JSON.stringify(after.jobs) === JSON.stringify(said.jobs)) after.jobs = '$event';
    Object.assign(step, {
      event: said,
      now,
      after,
      effects: plain(out.effects),
      wake: core.wakeAt(out.state, now),
      wanted: core.wanted(out.state, now).map((item) => item.id),
      staged: core.stagedProgress(out.state),
    });
    // Whether each row can be played, and can still come to be seen: written where it differs from the step before.
    const playable = everyItem(out.state).map((item) => core.playable(item));
    const confirmable = everyItem(out.state).map((item) => core.confirmable(out.state, item, now));
    if (JSON.stringify(playable) !== JSON.stringify(lastPlayable)) step.playable = playable;
    if (JSON.stringify(confirmable) !== JSON.stringify(lastConfirmable)) step.confirmable = confirmable;
    lastPlayable = playable;
    lastConfirmable = confirmable;
    current.steps.push(step);
    lastOut = out.state;
    lastJson = made;
    return out;
  };
  const views = [];
  globalThis.__discoverView = (s, cache, t) => {
    const out = view.viewOf(s, cache, t);
    views.push({ state: stateJson(s), language: languageOf(t ?? undefined), view: plain(out) });
    return out;
  };
  const failures = [];
  globalThis.__discoverFailure = (failure, t) => {
    const out = view.failureText(failure, t);
    failures.push({ failure: plain(failure), language: languageOf(t), text: out });
    return out;
  };
  const migrations = [];
  globalThis.__discoverMigrated = (real) => (value, now) => {
    const out = real(value, now);
    migrations.push({ value: plain(value) ?? null, now, kept: plain(out) });
    return out;
  };
  const faults = [];
  globalThis.__discoverFault = (real) => (error, timedOut) => {
    const out = real(error, timedOut);
    faults.push({
      fault: { discover: error?.discover ?? null, aborted: isAbortError(error), network: isNetworkError(error), slow: isSlow(error) },
      timedOut, problem: out,
    });
    return out;
  };

  // ---- the phone's tests, run here ----

  const folder = mkdtempSync(join(tmpdir(), 'discover-core-'));
  try {
    const at = (file) => url(`${lib}/discover/${file}`);
    writeFileSync(join(folder, 'test.mjs'), 'export const cases = []; export function test(name, run) { cases.push({ name, run }); }\n');
    writeFileSync(join(folder, 'core.mjs'), `export * from '${at('core.ts')}';
export function reduce(state, event, now) { return globalThis.__discoverReduce(state, event, now); }
`);
    writeFileSync(join(folder, 'view.mjs'), `export * from '${at('view.ts')}';
export function viewOf(s, cache, t) { return globalThis.__discoverView(s, cache, t); }
export function failureText(failure, t) { return globalThis.__discoverFailure(failure, t); }
`);
    writeFileSync(join(folder, 'before.mjs'), `import { migrated as real } from '${at('before.ts')}';
export const migrated = globalThis.__discoverMigrated(real);
`);
    writeFileSync(join(folder, 'fault.mjs'), `import { problemOf as real, confirmed } from '${at('fault.ts')}';
export const problemOf = globalThis.__discoverFault(real);
export { confirmed };
`);
    const pointed = (file) => readFileSync(`${lib}/discover/__tests__/${file}`, 'utf8')
      .replace("from 'node:test'", `from '${url(join(folder, 'test.mjs'))}'`)
      .replace(/from '\.\.\/(core|view|before|fault)\.ts'/g, (_, name) => `from '${url(join(folder, `${name}.mjs`))}'`)
      .replace(/from '\.\.\/\.\.\/([^']+)'/g, (_, rest) => `from '${url(`${lib}/${rest}`)}'`)
      .replace(/from '\.\.\/([^']+)'/g, (_, rest) => `from '${url(`${lib}/discover/${rest}`)}'`);
    for (const file of ['core.test.ts', 'view.test.ts']) {
      writeFileSync(join(folder, file), pointed(file));
      const { cases } = await import(url(join(folder, 'test.mjs')));
      cases.length = 0;
      await import(url(join(folder, file)));
      for (const { name, run } of cases.splice(0)) {
        begin(`${file}: ${name}`);
        await run();
      }
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }

  // ---- walks of made-up events ----

  const { EMPTY, initial } = core;
  const DAY = policy.DAY;
  const reduce = globalThis.__discoverReduce;
  const madeSong = (n) => ({
    recordingMbid: `walk-${String(n).padStart(3, '0')}`, title: `Walk ${n}`, artist: `Walker ${n % 23}`, artistMbid: `walker-${n % 23}`,
    release: n % 3 ? `Record ${n % 7}` : null, coverUrl: n % 4 ? null : `https://example.org/${n}.jpg`, because: n % 5 ? 'Seed A · Seed B' : 'Seed C',
    familiar: n % 2 === 0, score: 2000 - n * 7, ...(n % 6 === 0 ? { tags: ['indie', 'rock'] } : {}), ...(n % 9 === 0 ? { durationSec: 180 + n } : {}),
  });
  const video = (more = {}) => ({ id: 'video', url: '', title: '', channel: '', thumbnail: null, duration: null, ...more });
  const TO_FIND = video({ id: '', find: { query: 'q', artist: 'a', title: 't', durationSec: null } });
  const CODES = ['ERR_YOUTUBE_NETWORK', 'ERR_YOUTUBE_TIMED_OUT', 'ERR_DOWNLOAD_NO_MATCH', 'ERR_YOUTUBE_UNAVAILABLE', 'ERR_YOUTUBE_NOT_A_SONG',
    'ERR_DOWNLOAD_WAITING_WIFI', 'ERR_DOWNLOAD_FAILED', 'ERR_YOUTUBE_REFUSED'];

  /** A list worked at by a made-up person, phone and player, each throw of the dice the last one's: [seed] and [settings] say which. */
  function walk(seed, settings, steps) {
    begin(`walk ${seed}`);
    let r = seed;
    const rand = () => (r = (r * 48271) % 2147483647) / 2147483647;
    const pick = (all) => all[Math.floor(rand() * all.length)];
    let now = 1_000_000_000_000;
    let state = initial({ ...EMPTY, pool: Array.from({ length: 70 }, (_, n) => madeSong(n)) }, { ...policy.DEFAULT_SETTINGS, count: 10, ...settings });
    let jobs = [];
    let made = 0;
    let network = { connected: true, wifi: true };
    let paused = false;
    /** What the phone has been asked and has yet to answer. */
    const owed = [];
    const send = (event) => {
      const out = reduce(state, event, now);
      state = out.state;
      for (const effect of out.effects) owed.push(effect);
    };
    const seen = () => state.list.filter((item) => item.seen && item.goneAt == null);
    const answer = (effect) => {
      switch (effect.kind) {
        case 'ask': {
          if (rand() < 0.08) return send({ type: 'askFailed', id: effect.id, code: pick(['ERR_DOWNLOAD_SERVICE', 'ERR_TEST']), hold: effect.hold });
          const old = jobs.find((job) => job.discoverKey === effect.id && !['failed', 'cancelled', 'missing'].includes(job.status));
          let job = old;
          if (!old || rand() < 0.3) {
            made += 1;
            job = { id: `job-${made}`, discoverKey: effect.id, status: 'queued', progress: 0, trackId: null, error: null, described: false,
              format: 'original', folder: 'Music', automatic: !effect.front, video: effect.hold ? TO_FIND : rand() < 0.5 ? TO_FIND : video() };
            if (effect.hold) job.hold = true;
            jobs = [...jobs, job];
          } else if (!effect.hold && old.hold) {
            jobs = jobs.map((other) => (other === old ? { ...other, hold: undefined, status: other.status === 'found' ? 'queued' : other.status, video: video() } : other));
          }
          return send({ type: 'asked', id: effect.id, jobId: job.id, hold: effect.hold || undefined });
        }
        case 'track': {
          const job = jobs.find((other) => other.id === effect.jobId);
          const track = rand() < 0.1 || !job ? null : {
            id: `discover:${effect.jobId}`, uri: `file:///discover/${effect.jobId}.opus`, title: effect.jobId, artist: null, album: null,
            artworkUri: job.artworkUri ?? null, durationSec: 200, trackNumber: null, filename: `${effect.jobId}.opus`, folder: null,
          };
          return send({ type: 'track', id: effect.id, jobId: effect.jobId, track });
        }
        case 'cancel':
          jobs = jobs.map((job) => (job.id === effect.jobId && !['done', 'failed', 'missing'].includes(job.status) ? { ...job, status: 'cancelled' } : job));
          return send({ type: 'jobs', jobs, paused });
        case 'build': {
          if (rand() < 0.15) return send({ type: 'buildFailed', code: pick(['offline', 'unreachable', 'nothing', 'timedOut', 'noTaste']) });
          const from = Math.floor(rand() * 40);
          return send({ type: 'built', refresh: effect.refresh, pool: Array.from({ length: 30 + Math.floor(rand() * 50) }, (_, n) => madeSong(from + n)) });
        }
        case 'keep':
          return send(rand() < 0.85 ? { type: 'kept', id: effect.id } : { type: 'keepFailed', id: effect.id, code: 'ERR_DOWNLOAD_NOT_HERE' });
        case 'mend':
          if (rand() < 0.8) jobs = jobs.filter((job) => job.id !== effect.jobId);
          return send({ type: 'mended', id: effect.id, jobId: effect.jobId, removed: !jobs.some((job) => job.id === effect.jobId) });
        case 'preview':
          return send({ type: 'previewed', id: effect.id, state: pick(['playing', 'playing', 'none', 'failed']) });
        case 'clean':
          jobs = jobs.filter((job) => !effect.ids.includes(job.id) || rand() < 0.3);
          return send({ type: 'cleaned', removed: effect.ids.filter((id) => !jobs.some((job) => job.id === id)) });
        case 'network':
          return send({ type: 'network', network });
        case 'play':
          return send({ type: 'player', currentId: effect.tracks[0]?.id ?? null, queue: effect.tracks.map((track) => track.id), playing: true });
        case 'append':
          return send({ type: 'player', currentId: state.player.currentId, queue: [...state.player.queue, ...effect.tracks.map((track) => track.id)], playing: state.player.playing });
        default:
          return undefined;
      }
    };
    /** A job of the queue's moves on a step, as the phone's would. */
    const advance = () => {
      const live = jobs.filter((job) => !['done', 'failed', 'cancelled', 'missing'].includes(job.status));
      if (!live.length) return;
      const job = pick(live);
      let next;
      if (job.hold) {
        next = job.status === 'queued' ? { status: 'finding' }
          : job.status === 'finding' ? (rand() < 0.75 ? { status: 'found', video: video({ id: `v-${job.id}` }) } : { status: 'failed', errorCode: pick(CODES) })
            : null;
      } else {
        const order = ['queued', 'finding', 'preparing', 'downloading', 'converting', 'saving', 'done'];
        const at = Math.max(0, order.indexOf(job.status));
        if (rand() < 0.1) {
          const errorCode = pick(CODES);
          next = { status: 'failed', errorCode, ...(errorCode === 'ERR_DOWNLOAD_FAILED' ? { error: pick(['HTTP Error 403', 'boom', null]) } : {}) };
        } else if (job.status === 'queued' && rand() < 0.2) next = { retrying: true };
        else if (job.status === 'downloading' && rand() < 0.6) next = { progress: Math.min(99, job.progress + 1 + Math.floor(rand() * 40)) };
        else {
          const status = order[Math.min(order.length - 1, at + 1)];
          next = { status, video: status === 'finding' ? job.video : video({ id: `v-${job.id}` }), ...(status === 'done' && rand() < 0.3 ? { artworkUri: `file:///art/${job.id}.jpg` } : {}) };
        }
      }
      if (next) jobs = jobs.map((other) => (other === job ? { ...other, ...next } : other));
      send({ type: 'jobs', jobs, paused });
    };
    send({ type: 'jobs', jobs, paused });
    send({ type: 'maintain', network, away: state.away, hidden: new Set() });
    for (let step = 0; step < steps; step++) {
      const roll = rand();
      if (roll < 0.3 && owed.length) answer(owed.splice(Math.floor(rand() * Math.min(3, owed.length)), 1)[0]);
      else if (roll < 0.5) advance();
      else if (roll < 0.62) {
        const rows = seen();
        if (rows.length) send({ type: 'play', id: pick(rows).id });
      } else if (roll < 0.66) {
        const rows = seen();
        if (rows.length) send({ type: 'keep', id: pick(rows).id });
      } else if (roll < 0.7) {
        const rows = seen();
        if (rows.length) send({ type: 'exclude', id: pick(rows).id, artist: rand() < 0.3 || undefined });
      } else if (roll < 0.72) send({ type: 'undo' });
      else if (roll < 0.74) send({ type: pick(['refresh', 'findMore']) });
      else if (roll < 0.75) send({ type: 'dismiss', what: pick(['problem', 'notice']) });
      else if (roll < 0.77) {
        network = pick([{ connected: true, wifi: true }, { connected: true, wifi: false }, { connected: false, wifi: false }]);
        send({ type: 'network', network });
      } else if (roll < 0.79) {
        const value = { ...state.settings };
        const what = pick(['count', 'ready', 'wifiOnly', 'refreshDays', 'preview']);
        if (what === 'count') value.count = pick([10, 12, 20]);
        if (what === 'ready') value.ready = pick([0, 1, 3]);
        if (what === 'wifiOnly') value.wifiOnly = !value.wifiOnly;
        if (what === 'refreshDays') value.refreshDays = pick([0, 1, 7]);
        if (what === 'preview') value.preview = value.preview === false ? undefined : false;
        if (value.preview === undefined) delete value.preview;
        send({ type: 'settings', value });
      } else if (roll < 0.82) {
        const files = state.list.filter((item) => item.track).map((item) => item.track.id);
        const currentId = rand() < 0.3 ? 'library:7' : files.length ? pick(files) : null;
        send({ type: 'player', currentId, queue: currentId ? [currentId, ...files.filter((id) => id !== currentId).slice(0, 2)] : [], playing: rand() < 0.8 });
      } else if (roll < 0.84) {
        const some = Array.from({ length: 1 + Math.floor(rand() * 3) }, () => madeSong(Math.floor(rand() * 90)));
        send({ type: 'call', songs: some });
      } else if (roll < 0.85) {
        const files = state.list.filter((item) => item.track).map((item) => item.track.id);
        send({ type: 'lend', trackIds: files.length ? [pick(files)] : [] });
      } else if (roll < 0.86) send({ type: 'grown', pool: Array.from({ length: 5 }, () => madeSong(60 + Math.floor(rand() * 60))) });
      else if (roll < 0.87) send({ type: 'background' });
      else if (roll < 0.88) {
        paused = !paused;
        send({ type: 'jobs', jobs, paused });
      } else if (roll < 0.9) send({ type: 'maintain', network, away: state.away, hidden: state.hidden });
      else if (roll < 0.91) send({ type: 'buildProgress', label: rand() < 0.5 ? '' : 'Listening around Walker 3', done: Math.floor(rand() * 5), total: rand() < 0.5 ? 12 : undefined });
      else if (roll < 0.92 && state.list.length) {
        const item = pick(state.list);
        send({ type: 'allow', id: item.id, key: policy.songKey(item.song) });
      } else {
        now += pick([1_000, 5_000, 30_000, 60_000, 10 * 60_000, 15 * 60_000, 4 * 60_000, DAY]);
        send({ type: 'tick' });
      }
    }
  }
  walk(7, { ready: 3 }, 700);
  walk(11, { ready: 0 }, 700);
  walk(23, { ready: 2, wifiOnly: false }, 700);
  walk(42, { ready: 1, refreshDays: 1, count: 12 }, 700);
  walk(1234, { ready: 5, preview: false }, 700);

  finish();
  write('core.json', { songs: tables.s, items: tables.i, jobs: tables.j, scenarios, views, failures, migrations, faults }, 'data/discover', true);
}
