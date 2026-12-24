// Where Discover's songs come from (src/discover/listenbrainz.rs, identity.rs): the phone's own
// readings of the answers ListenBrainz, MusicBrainz and Deezer really gave (its tests' answers.ts,
// built.ts and named.ts), what its client asked of ListenBrainz for each question and made of
// the answers, refusals and waits among them, and how it settled names, every request it put.
// Written to data/discover/sources.json.

export default async function (android, write) {
  const lib = `${android}/src/lib`;
  const lb = await import(`${lib}/discover/listenbrainz.ts`);
  const identity = await import(`${lib}/discover/identity.ts`);
  const http = await import(`${lib}/metadata/http.ts`);
  const answers = await import(`${lib}/discover/__tests__/answers.ts`);
  const built = await import(`${lib}/discover/__tests__/built.ts`);
  const named = await import(`${lib}/discover/__tests__/named.ts`);

  const mapped = (map) => Object.fromEntries(map);

  // The readers, over every recorded answer and the shapes the phone's tests try them with.
  const nearness = [answers.similar, ...Object.values(built.similar), '<!doctype html><title>400 Bad Request</title>', null,
    [{ artist_mbid: 'a', name: 'A', score: 5, reference_mbid: 'x' }, { artist_mbid: 'a', name: 'A', score: 9, reference_mbid: 'y' },
      { artist_mbid: 'b', name: 'B', reference_mbid: 'x' }, { artist_mbid: 'c', name: '', score: 3, reference_mbid: 'x' },
      { artist_mbid: 'd', name: 'D', score: 0, reference_mbid: 'z' }, { name: 'E', score: 2 }]];
  const row = { recording_mbid: 'r', similar_artist_mbid: 'a', similar_artist_name: 'A', total_listen_count: 5 };
  const radio = [answers.radio, ...Object.values(built.radio), null, [], { code: 400, error: 'Argument max_similar_artists must be specified.' },
    { someone: [] }, { a: [row, row] }, { a: [{ recording_mbid: 'x' }, { ...row, similar_artist_name: 'Late' }], b: 'no' }];
  const tagged = [answers.tagged, { code: 400, error: 'tag must be specified' }, [{ recording_mbid: 'x' }, { recording_mbid: 'x', percent: 3 }, { percent: 1 }]];
  const details = [answers.details, ...Object.values(built.details), { gone: null, nameless: { recording: {}, artist: { name: 'A' } } },
    { bare: { recording: { name: 'T', length: 0 }, artist: { name: 'A' }, release: null } }, []];
  const popularity = [[...built.popularity, { artist_mbid: 'never', total_listen_count: null, total_user_count: null },
    { artist_mbid: 'zero', total_user_count: 0 }, { artist_mbid: 'text', total_user_count: '5' }], { code: 401 }];
  const links = ['https://www.deezer.com/artist/652', 'https://www.deezer.com/fr/artist/652', 'https://www.deezer.com/album/652',
    'https://deezer.com/us/artist/7699874?x=1'];
  const facts = [built.facts, ...links.map((link) => [{ artist_mbid: 'a', rels: { streaming: link } }]), 'refused',
    [{ artist_mbid: 'b', tag: { artist: [{ tag: 'pop', count: 1, genre_mbid: 'g' }, { tag: 'rock', count: 3, genre_mbid: 'g' },
      { tag: 'pop', count: 2, genre_mbid: 'g' }, { tag: 'seen live', count: 9 }] } }]];
  const recordings = [...lb.readDetails(answers.details).values()];
  const covers = [...recordings, { ...recordings[0], caaId: null }, { ...recordings[0], caaReleaseMbid: '' }]
    .map((recording) => [recording, lb.coverUrl(recording)]);
  const readers = {
    nearness: nearness.map((body) => [body, mapped(lb.readNearness(body))]),
    radio: radio.map((body) => [body, lb.readRadio(body)]),
    tagged: tagged.map((body) => [body, lb.readTagRadio(body)]),
    details: details.map((body) => [body, mapped(lb.readDetails(body))]),
    popularity: popularity.map((body) => [body, mapped(lb.readPopularity(body))]),
    facts: facts.map((body) => [body, mapped(lb.readFacts(body))]),
    covers,
  };

  // The client itself, each question answered by a table of answers in turn as fetch would give
  // them: what it asked, what it waited, and what came of it. Time stands still, so that the
  // pacer's waits are its whole gap (400) and are left out; the request's own deadline never
  // falls due.
  const realNow = Date.now;
  const frozen = realNow();
  Date.now = () => frozen;
  let waits = [];
  http.scheduleWith((ms, then) => {
    if (new Error().stack.includes(' at request ')) return () => {};
    if (ms !== 400) waits.push(ms);
    queueMicrotask(then);
    return () => {};
  });
  const realFetch = globalThis.fetch;
  async function asking(call, args, given) {
    const asked = [];
    let next = 0;
    waits = [];
    globalThis.fetch = async (url, init = {}) => {
      asked.push({ url, method: init.method ?? 'GET', body: init.body === undefined ? null : JSON.parse(init.body) });
      const answer = given[Math.min(next++, given.length - 1)];
      return new Response(JSON.stringify(answer.body ?? null), { status: answer.status ?? 200, headers: answer.headers ?? {} });
    };
    let result = null;
    let failed = null;
    try {
      const made = await lb[call](...args);
      result = made instanceof Map ? mapped(made) : made;
    } catch (error) {
      failed = http.statusOf(error);
    }
    return { call, args, answers: given, asked, waits, result, failed };
  }
  const ok = (body) => ({ status: 200, body });
  const many = (count, from = 0) => Array.from({ length: count }, (_, at) => `id-${from + at}`);
  const radioOf = Object.values(built.radio)[0];
  const clients = [
    await asking('similarArtists', [answers.SEED], [ok(Object.values(built.similar)[0])]),
    await asking('similarArtists', ['a/b'], [ok([{ artist_mbid: 'x', name: 'X' }, { artist_mbid: 'y' }, { name: 'Z', score: 3 }])]),
    await asking('similarArtists', ['a'], [ok('<!doctype html>')]),
    await asking('nearnessTo', [[]], [ok([])]),
    await asking('nearnessTo', [[answers.SEED, 'b6b2bb8d-54a9-491f-9607-7b546023b433']], [ok(answers.similar)]),
    await asking('artistRadio', [answers.SEED, { begin: 85, end: 100 }, { artists: 0, recordings: 12 }], [ok(answers.radio)]),
    await asking('artistRadio', ['a b/c', { begin: 65, end: 100 }, { artists: 12, recordings: 30 }], [ok(radioOf)]),
    await asking('tagRadio', [['j-pop', 'symphonic metal'], 'and', { begin: 50, end: 100 }, 40], [ok(answers.tagged)]),
    await asking('tagRadio', [['rock & roll'], 'or', { begin: 80, end: 100 }, 40], [ok([])]),
    await asking('tagRadio', [[], 'or', { begin: 80, end: 100 }, 40], [ok([])]),
    await asking('recordingDetails', [Object.keys(answers.details)], [ok(answers.details)]),
    await asking('recordingDetails', [[]], [ok({})]),
    await asking('topRecordings', ['someone', 2], [ok([
      { recording_mbid: 'r1', recording_name: 'One', artist_name: 'A', artist_credit_name: 'A feat. B', release_name: 'Rec', caa_id: 5,
        caa_release_mbid: 'rel', length: 201000, tags: [{ tag: 'rock', genre_mbid: 'g' }, { tag: 'seen live' }] },
      { recording_mbid: 'r2' },
      { recording_mbid: 'r3', recording_name: 'Three', artist_name: 'A', length: 0 },
      { recording_mbid: 'r4', recording_name: 'Four' },
    ])]),
    await asking('topRecordings', ['someone', 5], [ok({ code: 401 })]),
    await asking('artistPopularity', [many(1001)], [ok(built.popularity), ok([]), ok([{ artist_mbid: 'id-1000', total_user_count: 7 }])]),
    await asking('artistFacts', [many(30)], [ok(built.facts), ok([{ artist_mbid: 'id-29', rels: { x: 'https://www.deezer.com/artist/9' } }])]),
    // Told to slow down: waited out as long as the refusal said, at most a quarter of a minute,
    // two seconds where it said nothing that is a number; a second refusal is the answer.
    await asking('artistFacts', [['a']], [{ status: 429, headers: { 'X-RateLimit-Reset-In': '3' } }, ok(built.facts)]),
    await asking('artistFacts', [['a']], [{ status: 429, headers: { 'X-RateLimit-Reset-In': '0.25' } }, { status: 429 }]),
    await asking('nearnessTo', [['a']], [{ status: 429, headers: { 'X-RateLimit-Reset-In': '60' } }, ok(answers.similar)]),
    await asking('recordingDetails', [['a']], [{ status: 429, headers: { 'X-RateLimit-Reset-In': 'soon' } }, ok(answers.details)]),
    await asking('artistRadio', ['a', { begin: 1, end: 2 }, { artists: 1, recordings: 1 }], [{ status: 429, headers: { 'X-RateLimit-Reset-In': '-4' } }, ok({})]),
    await asking('artistRadio', ['a', { begin: 1, end: 2 }, { artists: 1, recordings: 1 }], [{ status: 401, body: { code: 401 } }]),
    await asking('artistPopularity', [['a']], [{ status: 503 }]),
  ];
  globalThis.fetch = realFetch;
  http.scheduleWith(null);
  Date.now = realNow;

  // Which titles are evidence, and of what.
  const TITLES = ['Kül Olana Kadar (Remastered 2011)', 'Kül Olana Kadar', 'Numb (feat. Jay-Z)', 'Numb', 'Kin Tutar (Live)', 'Hey', 'Intro',
    'Outro', 'Interlude', 'Untitled', 'Home', 'Love', 'X', '250', '2502', 'Hey Ya', '残響', '夜', 'Ёлка', 'Ωμέγα', 'Ωμ', 'ab cd',
    'Rain (Acoustic)', '', '   ', 'Bonus Track', 'Love (Demo)', '東京 2', 'Second - Kin Tutar (Official Video)'];
  const telling = [
    ...TITLES.map((title) => [title, null, identity.telling(title)]),
    ['Second - Kin Tutar (Official Video)', 'Second', identity.telling('Second - Kin Tutar (Official Video)', 'Second')],
    ['Queen - Bohemian Rhapsody', 'Queen', identity.telling('Queen - Bohemian Rhapsody', 'Queen')],
  ];
  const TURKISH = ['Kin Tutar', 'Kül Olana Kadar (Remastered 2011)', 'Second - Aklımda Bi Kördüğüm (Official Video)'];
  const SPANISH = ['Rincón Exquisito', 'Nivel Inexperto', 'Más Suerte'];
  const evidenceCases = [
    [['Hey', 'Kin Tutar', 'Kin Tutar (Remastered)', 'Intro', 'A Song', 'B Song', 'C Song', 'D Song'], 'Second', null],
    [['Hey', 'Intro'], 'Second', null], [TURKISH, 'Second', null], [SPANISH, 'Second', null],
    [['A Song', 'B Song', 'C Song', 'D Song', 'E Song', 'F Song'], 'X', 'all'], [['A Song', 'B Song', 'C Song'], 'X', 2],
  ].map(([titles, artist, most]) => [titles, artist, most, identity.evidence(titles, artist, most === 'all' ? Infinity : most ?? undefined)]);
  const LIBRARY = [
    { id: 'a', title: 'Seldom Played', artist: 'Second' }, { id: 'b', title: 'Most Played', artist: 'Second' },
    { id: 'c', title: 'A Guest Spot', artist: 'Somebody feat. Second' }, { id: 'd', title: 'Runaway', artist: 'AURORA' },
    { id: 'e', title: '', artist: 'Second' }, { id: 'f', title: 'Nobody’s', artist: null }, { id: 'g', title: 'Duet', artist: 'AURORA & Second' },
    { id: 'h', title: 'Same Count', artist: 'Second' },
  ];
  const titlesCases = [
    [LIBRARY, [['b', 900], ['a', 10], ['c', 5000], ['h', 10], ['g', 12.5]], [{ title: 'Kept From Discover', artist: 'Second' }]],
    [[], [], [{ title: 'Volver', artist: 'Shinova' }]],
  ].map(([tracks, played, kept]) => [tracks, played, kept, mapped(identity.titlesByArtist(tracks, new Map(played), kept))]);
  const paths = [
    ['Second', identity.evidence(SPANISH, 'Second')], ['Second', []], ['AC/DC', [{ title: 'T.N.T. (Live) "x"' }]], ['!!', [{ title: 'A' }]],
    ['Sigur Rós', [{ title: 'Hoppípolla' }, { title: '()' }]],
  ].map(([name, proof]) => [name, proof, identity.recordingsPath(name, proof)]);
  const namesakesPaths = ['Second', 'AC/DC', '', '&&', 'Guns N’ Roses'].map((name) => [name, identity.namesakesPath(name)]);
  const TURKISH_RECORDINGS = {
    recordings: [
      { id: 'r1', score: 100, title: 'Kin Tutar', 'artist-credit': [{ name: 'Second', artist: { id: named.TURKISH, name: 'Second', disambiguation: 'Turkish pop-punk band' } }] },
      { id: 'r2', score: 90, title: 'Kül Olana Kadar', 'artist-credit': [{ name: 'Second', artist: { id: named.TURKISH, name: 'Second' } }] },
    ],
  };
  const credit = (id, name = 'Second') => [{ name, artist: { id, name } }];
  const both = { recordings: [
    { title: 'Kin Tutar', 'artist-credit': credit('one') }, { title: 'Kül Olana Kadar', 'artist-credit': credit('one') },
    { title: 'Kin Tutar', 'artist-credit': credit('two') }] };
  const byRecordings = [
    [named.recordings, 'Second', SPANISH], [named.recordings, 'Second', TURKISH], [named.noRecordings, 'Second', TURKISH],
    [TURKISH_RECORDINGS, 'Second', TURKISH],
    [{ recordings: [{ title: 'Kin Tutar', 'artist-credit': [{ name: 'Second Sun', artist: { id: 'x', name: 'Second Sun' } }] }] }, 'Second', TURKISH],
    [both, 'Second', TURKISH], [{ recordings: both.recordings.slice(1) }, 'Second', TURKISH],
    [{ recordings: [{ title: 'Kin Tutar', 'artist-credit': [{ name: 'Second', artist: { id: 'v', name: 'Second (TR)' } }] }] }, 'Second', TURKISH],
    [null, 'Second', TURKISH], [{ recordings: 'no' }, 'Second', TURKISH],
  ].map(([body, name, titles]) => {
    const proof = identity.evidence(titles, name);
    return [body, name, proof, identity.artistByRecordings(body, name, proof)];
  });
  const lone = [[named.artists, 'Second'], [named.loneArtists, 'Agnes Obel'], [named.loneArtists, 'agnes obel'], [named.artists, 'Nobody Of This Name'],
    [null, 'Second'], [named.loneArtists, '']].map(([body, name]) => [body, name, identity.loneNamesake(body, name)]);
  // Telling Deezer's artists of one name apart, by their most played.
  const deezer = await import(`${lib}/discover/deezer.ts`);
  const found = deezer.readArtists(named.find);
  const looked = (ids) => ids.map((id) => ({ artist: found.find((artist) => artist.id === id), tracks: deezer.readTracks(named.top[String(id)]) }));
  const shops = [named.SPANISH_SHOP, named.TURKISH_SHOP];
  const guest = { ...looked([named.TURKISH_SHOP])[0], tracks: looked([named.TURKISH_SHOP])[0].tracks.map((track) => ({ ...track, artistId: 1 })) };
  const deezerNames = {
    found,
    namesakes: [['Second', found], ['second sun', found], ['Nobody', found], ['', found],
      ['Nova', [{ id: 9, name: 'Nova', fans: null }, { id: 3, name: 'NOVA', fans: null }, { id: 5, name: 'Nova', fans: 2 }]]]
      .map(([name, among]) => [name, among, identity.namesakes(among, name)]),
    bySongs: [[shops, TURKISH], [shops, SPANISH], [shops, ['A Song Neither Has']], [shops, ['Kin Tutar', 'Nivel Inexperto']], [shops, []],
      [[named.TURKISH_SHOP], TURKISH]].map(([ids, titles]) => {
      const candidates = looked(ids);
      const proof = identity.evidence(titles, 'Second');
      return [candidates, proof, identity.artistBySongs(candidates, proof)?.id ?? null];
    }).concat([[[guest], identity.evidence(TURKISH, 'Second'), identity.artistBySongs([guest], identity.evidence(TURKISH, 'Second'))?.id ?? null]]),
    lookedAt: identity.NAMESAKES_LOOKED_AT,
  };
  const keys = [['songs', 'Second'], ['name', 'Second'], ['name', 'Sigur Rós']].map(([how, name]) => [how, name, identity.identityKey(how, name)]);

  // Settling names, one run of the app after another: what each call asked and settled, and
  // what the table of names held at the end.
  async function settling(start, recordingsBody, artistsBody, steps) {
    const kept = new Map(Object.entries(start));
    const store = {
      get: (how, name) => kept.get(identity.identityKey(how, name)),
      put: (how, name, id) => void kept.set(identity.identityKey(how, name), id),
    };
    const sessions = [];
    const done = [];
    for (const [name, titles, run] of steps) {
      const asked = [];
      const ask = async (path) => {
        asked.push(path);
        return path.startsWith('/recording/') ? recordingsBody : artistsBody;
      };
      sessions[run] ??= new Map();
      const settled = await identity.identify(name, titles, ask, store, sessions[run]);
      done.push({ name, titles, run, asked, settled });
    }
    return { start, recordings: recordingsBody, artists: artistsBody, steps: done, kept: [...kept] };
  }
  const settle = [
    await settling({}, named.recordings, named.artists, [['Second', SPANISH, 0], ['Second', [], 1]]),
    await settling({}, named.noRecordings, named.artists, [['Second', TURKISH, 0], ['Second', TURKISH, 0], ['Second', TURKISH, 1]]),
    await settling({}, TURKISH_RECORDINGS, named.artists, [['Second', TURKISH, 0]]),
    await settling({}, { recordings: [] }, named.loneArtists, [['Agnes Obel', ['A Song Not In The Catalogue'], 0], ['Agnes Obel', [], 1]]),
    await settling({}, named.recordings, named.artists, [['Second', ['Hey', 'Intro'], 0]]),
    await settling({ Second: named.SPANISH }, named.noRecordings, named.artists, [['Second', TURKISH, 0]]),
    await settling({}, { recordings: [] }, named.loneArtists, [['Agnes Obel', ['First Song'], 0], ['Agnes Obel', ['First Song'], 0],
      ['Agnes Obel', ['First Song', 'Second Song'], 0]]),
    await settling({}, named.noRecordings, named.artists, [['!!', ['A Song'], 0], ['', [], 0]]),
  ];

  await gathering(lib, http, built, named, answers, identity, write);

  write('sources.json', {
    readers,
    clients,
    identity: {
      telling, evidence: evidenceCases, deezer: deezerNames, titles: titlesCases, paths, namesakesPaths, byRecordings, lone, keys, settle,
      titlesAsked: identity.TITLES_ASKED,
    },
  }, 'data/discover', true);
}

// Gathering the pool (pool.ts), as the phone's pool.test.ts and identity.test.ts do it: from the
// answers the three services gave on the day (built.ts, named.ts), and as each test bends them.
// Every question each build put is logged with the answer it was given, in the order asked, so
// that the desktop's build is answered the same and asked the same; and what the build made of
// them: the pool, the report, the steps, or which fault it came to. Written to
// data/discover/pool.json.
async function gathering(lib, http, built, named, old, identity, write) {
  const pool = await import(`${lib}/discover/pool.ts`);
  const deezer = await import(`${lib}/discover/deezer.ts`);
  const lb = await import(`${lib}/discover/listenbrainz.ts`);
  const songs = await import(`${lib}/discover/songs.ts`);
  const taste = await import(`${lib}/discover/taste.ts`);
  const variants = await import(`${lib}/discover/variants.ts`);
  const { foldForMatch } = await import(`${lib}/metadata/text.ts`);

  const similarTo = (mbid) => (built.similar[mbid] ?? []).map((row) => ({ mbid: row.artist_mbid, name: row.name, score: row.score }));
  const users = lb.readPopularity(built.popularity);
  const facts = lb.readFacts(built.facts);
  const details = lb.readDetails(built.details);
  const issued = songs.readIssued({ recordings: built.issued });
  const AURORA_FOUND = { data: [{ id: 7699874, name: 'AURORA', nb_fan: 560226 }] };
  const some = (map, ids) => new Map(ids.flatMap((id) => (map.has(id) ? [[id, map.get(id)]] : [])));
  const real = {
    resolve: async (name) => built.IDS[name] ?? null,
    similar: async (mbid) => similarTo(mbid),
    popularity: async (mbids) => some(users, mbids),
    facts: async (mbids) => some(facts, mbids),
    find: async (name) => deezer.readArtists(built.find[name] ?? (name === 'AURORA' ? AURORA_FOUND : null)),
    related: async (id) => deezer.readArtists(built.related[String(id)]),
    top: async (id, limit) => deezer.readTracks(built.top[String(id)]).slice(0, limit),
    radio: async (mbid) => lb.readRadio(built.radio[mbid]),
    details: async (mbids) => some(details, mbids),
    issued: async (mbids) => some(issued, mbids),
    tagged: async () => [],
  };
  // Each answer written once, and named by its place among them wherever it was given: the same
  // most played are given to forty builds.
  const values = [];
  const placed = new Map();
  const once = (value) => {
    const text = JSON.stringify(value);
    if (!placed.has(text)) {
      placed.set(text, values.length);
      values.push(value);
    }
    return placed.get(text);
  };
  const ARITY = { resolve: 2, similar: 1, popularity: 1, facts: 1, find: 1, related: 1, top: 2, radio: 3, details: 1, issued: 1, tagged: 4 };
  const plain = (value) => (value instanceof Map ? Object.fromEntries(value) : value);
  const failure = (error) => (http.isAbortError(error) ? { abort: true }
    : { status: http.statusOf(error), network: http.isNetworkError(error), slow: http.isSlow(error), throttled: http.isThrottle(error) });
  /** The services as answered, every question logged with its answer. */
  function logged(answer, log) {
    return Object.fromEntries(Object.keys(ARITY).map((kind) => [kind, async (...args) => {
      const asked = args.slice(0, ARITY[kind]);
      try {
        const value = await answer[kind](...args);
        log.push({ kind, args: asked, value: once(plain(value)) });
        return value;
      } catch (error) {
        log.push({ kind, args: asked, error: failure(error) });
        throw error;
      }
    }]));
  }
  const gone = () => Promise.reject(http.networkError('no route'));
  const silent = () => Promise.reject(http.networkError('no answer', true));
  const refused = (status) => () => Promise.reject(http.httpError('X', status));
  const seed = (name, weight, titles) => (titles === undefined ? { name, weight, source: 'recent' } : { name, weight, source: 'recent', titles });
  const THREE = [seed('AURORA', 1), seed('Metallica', 0.69), seed('Eminem', 0.47)];
  const TWO = [seed('AURORA', 1), seed('Metallica', 0.69)];
  const HAS = [
    ...['Runaway', 'Cure For Me', 'The Seed', 'Running With The Wolves'].map((title) => variants.looseSongKey({ title, artist: 'AURORA' })),
    ...['Enter Sandman', 'Nothing Else Matters'].map((title) => variants.looseSongKey({ title, artist: 'Metallica' })),
  ];
  // The input as the desktop reads it: the standings as the feedback and the time they are
  // worked out from, sets as lists.
  const input = (over = {}) => ({
    seeds: THREE, searches: [], weights: [], owned: ['aurora', 'metallica', 'eminem'], ownedSongs: HAS, feedback: [], now: 2,
    blockedIds: [], popularity: 'any', edition: 'fixture', count: 10, ...over,
  });
  const phoneInput = (given) => ({
    seeds: given.seeds, searches: given.searches, weights: new Map(given.weights), owned: new Set(given.owned),
    ownedSongs: new Set(given.ownedSongs), standings: taste.standings(given.feedback, given.now), blockedIds: new Set(given.blockedIds),
    popularity: given.popularity, edition: given.edition, count: given.count,
  });
  async function gather(name, given, answer, signal) {
    const log = [];
    const steps = [];
    let naming = 0;
    let report = null;
    let made = null;
    let fault = null;
    try {
      made = await pool.gatherPool(phoneInput(given), logged(answer, log), {
        signal, onStep: (step) => steps.push(step), onNaming: () => naming++, onReport: (said) => (report = said),
      });
    } catch (error) {
      fault = http.isAbortError(error) ? 'stopped' : pool.buildFaultOf(error);
      if (!fault) throw error;
    }
    return { name, input: given, log, pool: made, fault, report, steps, naming };
  }
  const builds = [];
  const add = async (name, given, over = {}, signal) => {
    const made = await gather(name, given, { ...real, ...over }, signal);
    builds.push(made);
    return made;
  };

  const whole = await add('whole', input());
  for (const popularity of ['known', 'deep']) await add(`popularity ${popularity}`, input({ popularity }));
  await add('twenty', input({ count: 20, edition: 1760000000000 }));
  for (const edition of ['one', 'two']) await add(`edition ${edition}`, input({ edition }));

  const florence = similarTo(built.IDS.AURORA).find((row) => /^Florence/.test(row.name));
  await add('a seed near another', input({ seeds: [seed('AURORA', 1), seed(florence.name, 0.3)], owned: ['aurora', foldForMatch(florence.name)] }), {
    resolve: async (name) => (name === florence.name ? florence.mbid : (built.IDS[name] ?? null)),
    find: async (name) => (name === florence.name ? [{ id: 183716, name: 'Florence + The Machine', fans: 1_700_000 }] : deezer.readArtists(built.find[name])),
  });
  await add('an artist somebody has', input({ owned: ['aurora', 'metallica', 'eminem', 'hozier'] }));
  const both = { id: 999, name: 'Near Both', fans: 1000 };
  const nearBoth = {
    similar: async () => [],
    related: async () => [both],
    top: async (id, limit) => (id === 999 ? deezer.readTracks(built.top['5062414']).map((track) => ({ ...track, artistId: 999 })) : deezer.readTracks(built.top[String(id)]).slice(0, limit)),
  };
  await add('a second far', input({ seeds: [seed('AURORA', 1), seed('Eminem', 0.47)] }), nearBoth);
  await add('a second near', input({ seeds: [seed('AURORA', 1), seed('Eminem', 0.7)] }), nearBoth);
  const first = [...new Set(whole.pool.filter((song) => !song.familiar && song.because.split(' · ')[0] === 'AURORA').map((song) => song.artist))];
  const emptied = new Set(deezer.readArtists(built.related['7699874']).filter((artist) => first.includes(artist.name)).map((artist) => artist.id));
  await add('neighbours with nothing', input(), { top: async (id, limit) => (emptied.has(id) ? [] : deezer.readTracks(built.top[String(id)]).slice(0, limit)) });
  const covered = (limit) => [
    { ...deezer.readTracks(built.top['663'])[0], id: 1, title: 'Enter Sandman', short: 'Enter Sandman' },
    ...deezer.readTracks(built.top['663']).slice(0, limit - 1),
  ];
  await add('a cover', input(), { top: async (id, limit) => (id === 663 ? covered(limit) : deezer.readTracks(built.top[String(id)]).slice(0, limit)) });
  const sentAway = whole.pool.find((song) => !song.familiar).artist;
  await add('sent away once', input({ feedback: [{ kind: 'excluded', artist: sentAway, at: 1 }] }));
  await add('sent away thrice', input({ feedback: Array.from({ length: 3 }, () => ({ kind: 'excluded', artist: sentAway, at: 1 })) }));
  const known = whole.pool.find((song) => !song.familiar && !song.artistMbid.startsWith('dz:'));
  const only = whole.pool.find((song) => !song.familiar && song.artistMbid.startsWith('dz:artist:'));
  await add('blocked', input({ blockedIds: [known.artistMbid, only.artistMbid] }));
  await add('two spellings', input({ seeds: [seed('AURORA', 1), seed('Aurora', 0.9)] }), { resolve: async () => built.IDS.AURORA });

  const NO_SHOP = { find: gone, related: gone, top: gone };
  const NO_LISTENS = { similar: refused(503), popularity: refused(503), facts: refused(503), radio: refused(503), details: refused(503) };
  await add('no shop', input({ seeds: TWO }), NO_SHOP);
  await add('no listens', input(), NO_LISTENS);
  await add('no ids', input(), { resolve: gone });
  await add('no popularity', input(), { popularity: refused(500) });
  await add('radio wants a login', input({ seeds: TWO }), { ...NO_SHOP, radio: refused(401) });
  await add('no songs of hers on Deezer', input(), { top: async (id, limit) => (id === 7699874 ? [] : deezer.readTracks(built.top[String(id)]).slice(0, limit)) });
  const ALL = (how) => Object.fromEntries(Object.keys(ARITY).map((kind) => [kind, how]));
  await add('all gone', input(), ALL(gone));
  await add('all silent', input(), ALL(silent));
  await add('all broken', input(), ALL(refused(503)));
  await add('all throttled', input(), ALL(refused(429)));
  await add('all empty', input(), { similar: async () => [], related: async () => [], top: async () => [], radio: async () => [] });
  {
    const stop = new AbortController();
    await add('stopped', input(), { similar: async () => { stop.abort(); throw http.abortError(); } }, stop.signal);
  }
  const tagOnly = {
    tagged: async () => lb.readTagRadio(Object.keys(old.details).map((mbid, index) => ({ recording_mbid: mbid, percent: 50 + index }))),
    details: async (mbids) => some(lb.readDetails(old.details), mbids),
  };
  const search = { label: 'j-pop + rock', tags: ['j-pop', 'rock'], operator: 'and' };
  await add('tags alone', input({ seeds: [], searches: [search], owned: [] }), tagOnly);
  await add('tags alone, known', input({ seeds: [], searches: [search, { label: 'j-pop', tags: ['j-pop'], operator: 'or' }], owned: [], popularity: 'known',
    weights: [['j-pop', 1], ['rock', 0.5]] }), tagOnly);
  await add('tags not needed', input({ searches: [search] }), tagOnly);

  // A build for somebody who listens to a band that shares its name (identity.test.ts).
  const TURKISH_SONGS = ['Kin Tutar', 'Kül Olana Kadar (Remastered 2011)', 'Second - Aklımda Bi Kördüğüm (Official Video)'];
  const SPANISH_SONGS = ['Rincón Exquisito', 'Nivel Inexperto', 'Más Suerte'];
  const TURKISH_RECORDINGS = {
    recordings: [
      { id: 'r1', score: 100, title: 'Kin Tutar', 'artist-credit': [{ name: 'Second', artist: { id: named.TURKISH, name: 'Second' } }] },
      { id: 'r2', score: 90, title: 'Kül Olana Kadar', 'artist-credit': [{ name: 'Second', artist: { id: named.TURKISH, name: 'Second' } }] },
    ],
  };
  const invented = (artist) => Array.from({ length: 10 }, (_, index) => ({
    id: artist.id * 100 + index, title: `${artist.name} song ${index + 1}`, short: `${artist.name} song ${index + 1}`, version: '',
    durationSec: 200, rank: 1000 - index, artistId: artist.id, artistName: artist.name, album: 'A Record', cover: null,
  }));
  const everyone = [...deezer.readArtists(named.related[String(named.SPANISH_SHOP)]), ...deezer.readArtists(named.related[String(named.TURKISH_SHOP)])];
  const second = (recordings) => {
    const kept = new Map();
    const store = { get: (how, name) => kept.get(identity.identityKey(how, name)), put: (how, name, id) => void kept.set(identity.identityKey(how, name), id) };
    const session = new Map();
    const ask = async (path) => (path.startsWith('/recording/') ? recordings : named.artists);
    return {
      resolve: async (name, titles) => (name === 'Second' ? (await identity.identify(name, titles, ask, store, session)).id : (built.IDS[name] ?? null)),
      find: async (name) => (name === 'Second' ? deezer.readArtists(named.find) : deezer.readArtists(built.find[name])),
      related: async (id) => deezer.readArtists(named.related[String(id)] ?? built.related[String(id)]),
      top: async (id, limit) => {
        const found = deezer.readTracks(named.top[String(id)] ?? built.top[String(id)]);
        const neighbour = everyone.find((artist) => artist.id === id);
        return (found.length ? found : neighbour ? invented(neighbour) : []).slice(0, limit);
      },
      radio: async () => [],
      details: async () => new Map(),
      issued: async () => new Map(),
    };
  };
  const named2 = (seeds, over = {}) => input({ seeds, owned: ['second', 'aurora'], ownedSongs: [], edition: 'second', ...over });
  await add('second by its songs', named2([seed('Second', 1, TURKISH_SONGS)]), second(named.noRecordings));
  for (const [at, titles] of [undefined, [], ['Hey', 'Intro'], ['A Song Neither Has']].entries()) {
    await add(`second untold ${at}`, named2([seed('Second', 1, titles)]), second(named.noRecordings));
  }
  await add('second untold beside AURORA', named2([seed('Second', 1), seed('AURORA', 0.8, ['Runaway'])]), second(named.noRecordings));
  await add('second the other band', named2([seed('Second', 1, SPANISH_SONGS)]), second(named.recordings));
  await add('second known to MusicBrainz', named2([seed('Second', 1, TURKISH_SONGS)]), second(TURKISH_RECORDINGS));

  // Answers kept: one cache and one clock across builds, as the app keeps them.
  const sequences = [];
  async function sequence(name, steps) {
    const cache = pool.memoryCache();
    const clock = { at: 1_000 };
    const done = [];
    for (const step of steps) {
      clock.at += step.later ?? 0;
      const log = [];
      const sources = pool.remembering(logged({ ...real, ...(step.over ?? {}) }, log), cache, () => clock.at);
      let made = null;
      let fault = null;
      try {
        made = await pool.gatherPool(phoneInput(input()), sources);
      } catch (error) {
        fault = pool.buildFaultOf(error);
      }
      done.push({ later: step.later ?? 0, fail: step.fail ?? null, log, pool: made, fault });
    }
    sequences.push({ name, steps: done });
  }
  const DAY = 86_400_000;
  await sequence('the same day twice', [{}, {}]);
  await sequence('a day and a month later', [{}, { later: DAY + 1 }, { later: 31 * DAY }]);
  await sequence('a failure is not kept', [{ over: { related: refused(500) }, fail: 'related' }, {}]);
  const seen = [];
  {
    const sources = pool.remembering({ ...real, popularity: async (mbids) => {
      seen.push(mbids);
      return new Map(mbids.filter((mbid) => mbid !== 'nobody').map((mbid) => [mbid, 7]));
    } }, pool.memoryCache(), () => 1);
    seen.push(Object.fromEntries(await sources.popularity(['a', 'nobody'])));
    seen.push(Object.fromEntries(await sources.popularity(['a', 'b', 'nobody'])));
  }
  const small = pool.memoryCache(2);
  small.set('a', { at: 1, value: 1 });
  small.set('b', { at: 1, value: 2 });
  small.set('a', { at: 1, value: 4 });
  small.set('c', { at: 1, value: 3 });
  const evicted = ['a', 'b', 'c'].map((key) => small.get(key)?.value ?? null);
  // The radio's door, closed by its first refusal for want of a login and kept closed.
  const door = { closed: false };
  const knocked = await pool.closing({ ...real, radio: refused(401) }, door).radio('x', { begin: 0, end: 100 }, { artists: 0, recordings: 1 }).catch(failure);
  const after = await pool.closing(real, door).tagged(['a'], 'or', { begin: 0, end: 100 }, 1).catch(failure);
  const closed = await gather('a closed door', input(), pool.closing(real, door));

  write('pool.json', {
    values, builds, sequences, closed, door: { knocked, after, closed: door.closed }, remembered: seen, evicted,
    named: [['Florence + The Machine', [[1, 'Florence + The Machine', 5]], 'Florence + the Machine'], ['a', [[1, 'Aurora Olivas', 5]], 'AURORA'],
      ['b', [[1, 'Ado', 137582], [2, 'ADO', 40]], 'Ado'], ['c', [[1, 'Nova', 900], [2, 'Nova', 700]], 'Nova'], ['d', [], 'Nobody'],
      ['e', [[1, 'Nova', 7000], [2, 'Nova', null]], 'Nova'], ['f', [[1, 'X', null]], '']]
      .map(([, rows, name]) => {
        const found = rows.map(([id, artist, fans]) => ({ id, name: artist, fans }));
        return [found, name, pool.sameArtist(found, name)?.id ?? null];
      }),
    tilt: ['known', 'any', 'deep'].flatMap((popularity) => [0, 0.25, 1].map((place) => [popularity, place, pool.popularityTilt(popularity, place)])),
    bands: pool.BANDS,
  }, 'data/discover', true);
}
