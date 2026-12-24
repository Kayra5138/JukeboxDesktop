// Discover's foundation (src/discover: variants, taste, nearness, policy, why, verify, video,
// rank, songs, deezer, preview, and chance and placement under them) as the phone's own code
// answers it: the cases of the phone's own tests in src/lib/discover/__tests__, taken whole, and
// more that reach the branches they do not, each with what the phone made of it, into
// data/discover/foundation-<part>.json for src/discover/tests/foundation.rs to hold the desktop to.
// The answers the phone's tests were built from (built.ts: ListenBrainz's and Deezer's own words
// about AURORA) are read through the phone's readers and written as the desktop reads them.
//
//   node --no-warnings scripts/discover/run.mjs foundation [path to the Android repo]

export default async function (android, write) {
  const lib = (file) => import(`${android}/src/lib/${file}`);
  const variants = await lib('discover/variants.ts');
  const taste = await lib('discover/taste.ts');
  const nearness = await lib('discover/nearness.ts');
  const policy = await lib('discover/policy.ts');
  const why = await lib('discover/why.ts');
  const verify = await lib('discover/verify.ts');
  const video = await lib('discover/video.ts');
  const rank = await lib('discover/rank.ts');
  const songs = await lib('discover/songs.ts');
  const deezer = await lib('discover/deezer.ts');
  const preview = await lib('discover/preview.ts');
  const listenbrainz = await lib('discover/listenbrainz.ts');
  const placement = await lib('album/placement.ts');
  const { LANGUAGES } = await lib('i18n/languages.ts');
  const built = await lib('discover/__tests__/built.ts');
  const DAY = 86_400_000;
  const entries = (map) => [...map.entries()];

  /* variants.ts */
  const TITLES = [
    'Numb (Live in Texas)', 'Alive - Live', 'Creep [Demo]', 'Paranoid Android (acoustic)', 'Glory Box (Alex C Adventure) (Alex C remix)',
    'Hallelujah (Leonard Cohen cover)', '復讐 -Instrumental-', '色彩 (Instrumental)', 'Xtreme Vibes off vocal', 'Tsumibito Karaoke',
    'メルト (カラオケ)', 'Danger Danger (anime size)', 'ヒメムラサキ (TVサイズ)', 'Hikaru Nara - TV Size', 'Bad Habits (Sped Up)',
    'Bad Habits - Nightcore', '2+2=5 (2003‐07‐03 Belfort)', '1979', 'Live and Let Die', 'Demons', '(I Can’t Get No) Satisfaction',
    'ライフ', 'Numb (feat. Jay-Z)', 'Numb (2011 Remaster)', 'Q? (Music Video)', 'Heroes - 2017 Remaster',
    "Ribs (Let's Have a Sleepover version)", 'Kiss It Better (Kaytranada edition)', 'Running with the Wolves (WolfWalkers Version)',
    'Twenty‐Four (Tyler Joseph From Twenty One Pilots version)', 'Numb (Album Version)', 'I Want It All (Single Version)',
    'Numb (2011 Remastered Version)', 'Numb (feat. Jay-Z) (Album Version)', 'Love Story (Taylor’s Version)', 'Version of Me',
    'Deluxe Edition', 'Hunting Shadows (Assassin’s Creed)', 'Lilith (Diablo IV anthem)', 'The Love (interlude)', 'Know the Way (outro)',
    'Intro', 'Interlude', 'Intro to Love', 'Song (ライブ)', 'Song 〜インスト〜', 'Song - Speed Up', 'Song (A Cappella)', 'Song ~tv edit~',
    'Song 「game size」', 'Song【Short Ver.】', 'Song (Live 1999.12.31)', 'Song -2003/07/03-', 'Song -Remix', 'Song - Dub Mix',
    'Song (ver. 2)', 'Song (Ver.)', 'Song (2 version)', 'Song (Original Mix)', 'Song (Rehearsal)', 'Song (Mono)', 'Untitled', 'Prelude',
    'Song (Vocal Only)', 'Song（オフボーカル）', 'Song（アニメ サイズ）', 'Song — Outtake', '', '   ', 'Song (Taylor Swift version)',
    'Song (from the film)', 'Song – Slowed + Reverb', 'Medley', 'Song (MTV Unplugged)', 'A-ha', 'Song -Medley', 'Remixed Heart',
  ];
  const RECORDS = [
    'Roseland NYC Live', 'Live at Leeds', 'MTV Unplugged in New York', 'Today Is A Beautiful Day 〜カラオケ集〜', 'Portishead Remixed: Dumb',
    'Live Through This', 'Alive 2007 Deluxe', 'OK Computer', null, '', '   ', '2022-06-10: Primavera Sound Festival, Barcelona, Spain',
    'Across the Universe (triple j Like A Version)', 'Demo & Unreleased', 'Spaced Out (Demos and Outtakes)',
    'American Idiot: The Original Broadway Cast Recording', 'Happy Hippie Presents: Backyard Sessions', 'Melodrama',
    'Celeste (Original Soundtrack)', 'Demon Days', 'The Gods We Can Touch', '1989', 'Session Man Blues', 'In Concert', 'Songs Live',
    'Live in Tokyo', 'Off Vocal Collection', 'The Instrumentals', 'B-Sides & Rarities', 'Radio Broadcast 1971', 'A Tribute to Queen',
    '1999.12.31 New Year', 'Live From the Moon', 'Liveforever',
  ];
  const TAGS = [['pop', 'Interview'], ['spoken word'], ['pop', 'art pop'], [], ['COMEDY'], ['Stand-Up'], ['radio play', 'x']];
  const ARTISTS = ['[unknown]', '<information not found>', '!!!', 'Mew', '  [no artist]', '', 'a [b]'];
  const CREDITS = ['supercell feat. 初音ミク', null, '', '  ', 'Halsey & SUGA', 'Simon & Garfunkel', 'A, B', 'Linkin Park feat. Jay-Z'];
  const KEYED = [
    ['Numb', 'Linkin Park'], ['Numb [2011 Remaster]', 'Linkin Park'], ['Numb (feat. Jay-Z)', 'Linkin Park feat. Jay-Z'],
    ['Linkin Park - Numb (Official Video)', 'LINKIN PARK'], ['Numb (Live)', 'Linkin Park'], ['RUNAWAY (2016 Remaster)', 'Aurora'],
    ['Song', null], ['Song', ''], ['Şımarık', 'Tarkan'],
  ];
  const FOLDED = [
    'linkin park|numb 2011 remaster', 'linkin park|numb remastered 2011', 'linkin park|numb feat jay z', 'somebody|version',
    'a-recording-id', 'halsey feat suga of bts|lilith diablo iv anthem official audio', 'halsey|lilith', 'miley cyrus with joan jett|bad karma',
    'not a key', 'florence and the machine|shake it out', 'florence and the machine|shake it out 2011 remaster', 'x|', '|numb',
    'and|song', 'a x b|song official video hd', 'artist:sigur ros',
  ];
  const LENGTHS = [41, 74.9, 75, 226, 600, 600.5, 1300, null, 0];
  const PLAIN = [
    ['Numb (2011 Remaster)', 'Linkin Park'], ['Q? (Music Video)', 'Reol'], ['Heroes - 2017 Remaster', 'David Bowie'],
    ['Numb (feat. Jay-Z)', 'Linkin Park'], ['Reol - No title', 'Reol'], ['(Official Video)', null],
  ];
  write('foundation-variants.json', {
    anotherTake: TITLES.map((title) => [title, variants.anotherTake(title)]),
    records: RECORDS.map((record) => [record, variants.recordOfTakes(record), variants.doubtfulRecord(record)]),
    talk: TAGS.map((tags) => [tags, variants.isTalk(tags)]),
    nobody: ARTISTS.map((artist) => [artist, variants.isNobody(artist)]),
    lead: CREDITS.map((credit) => [credit, variants.leadArtist(credit)]),
    looseKeys: KEYED.map(([title, artist]) => [title, artist, variants.looseSongKey({ title, artist })]),
    folded: FOLDED.map((key) => [key, variants.loosenFolded(key), variants.leadOfFolded(key)]),
    lengths: LENGTHS.map((seconds) => [seconds, variants.isSongLength(seconds)]),
    plain: PLAIN.map(([title, artist]) => [title, artist, variants.plainTitle(title, artist)]),
  }, 'data/discover');

  /* taste.ts, and chance.ts under it */
  const NOW = 400 * DAY;
  const said = (kind, artist, daysAgo = 0) => ({ kind, artist, at: daysAgo == null ? null : NOW - daysAgo * DAY });
  const many = (count, kind, artist, daysAgo = 0) => Array.from({ length: count }, () => said(kind, artist, daysAgo));
  const standingCases = [
    [[said('excluded', 'Band')], NOW], [many(2, 'excluded', 'Band'), NOW], [many(3, 'excluded', 'Band'), NOW],
    [[...many(3, 'excluded', 'Band'), said('kept', 'Band')], NOW], [[...many(2, 'excluded', 'Band', 200), said('excluded', 'Band', 10)], NOW],
    [many(12, 'excluded', 'Band', null), NOW], [many(3, 'kept', 'Band', null), NOW], [[...many(2, 'excluded', 'Band', null), said('excluded', 'Band')], NOW],
    [many(3, 'excluded', 'Band', 10), NOW], [many(3, 'excluded', 'Band', 10), NOW + 200 * DAY], [[said('blocked', 'Band', null)], NOW],
    [[said('blocked', 'Band', 5000)], NOW], [[said('kept', 'Band')], NOW], [many(9, 'kept', 'Band'), NOW], [many(2, 'skipped', 'Stranger', 1), NOW],
    [[...many(2, 'skipped', 'Band', 1), ...many(4, 'finished', 'Band', 1)], NOW], [many(2, 'finished', 'Band', 1), NOW], [many(30, 'skipped', 'Band', 1), NOW],
    [many(3, 'skipped', 'Band', 45), NOW], [[said('excluded', 'Sigur Rós feat. Somebody')], NOW], [[said('blocked', 'Band'), ...many(5, 'kept', 'Band')], NOW],
    [[said('excluded', 'Band', -1), said('kept', '  '), said('skipped', 'Band', 3), said('finished', 'Other', 2), said('kept', 'Other', 179), said('kept', 'Other', 181)], NOW],
    [[...many(3, 'skipped', 'Band', 1), said('finished', 'Band', 1)], NOW], [[...many(9, 'finished', 'Band', 1), said('skipped', 'Band', 1)], NOW],
  ];
  const standingsOut = standingCases.map(([feedback, now]) => ({ feedback, now, standings: Object.fromEntries(taste.standings(feedback, now)) }));
  const ofCases = [
    [[said('excluded', 'Sigur Rós feat. Somebody')], ['SIGUR ROS']], [[said('excluded', 'Sigur Rós feat. Somebody')], ['Somebody', null]],
    [[said('excluded', 'A'), said('kept', 'B'), ...many(3, 'excluded', 'C')], ['A', 'B', 'a', 'C feat. A', null, '']],
  ];
  const standingOf = ofCases.map(([feedback, credits]) => ({ feedback, now: NOW, credits, counted: taste.standingOf(taste.standings(feedback, NOW), ...credits) }));

  // The table, as the phone's test keeps one, and what each step leaves in it.
  const table = (rows = []) => {
    const kept = { rows, all: () => [...kept.rows], put: (row) => { kept.rows = [...kept.rows.filter((one) => one.id !== row.id), row]; }, remove: (id) => { kept.rows = kept.rows.filter((one) => one.id !== id); } };
    return kept;
  };
  const songRow = (id, artist, reason) => ({ id, song_key: `${artist.toLowerCase()}|${id}`, title: id, artist, reason, until_at: null });
  const steps = [
    ['block', 'Sigur Rós feat. Somebody', 'mbid-1'], ['block', 'SIGUR ROS', null], ['block', 'Zed', null], ['block', 'Abel', 'mbid-a'],
    ['block', '   ', null], ['block', 'Empty Id', ''], ['unblock', 'ABEL'], ['unblock', 'artist:zed'], ['unblock', 'artist:one'], ['unblock', 'nobody'],
  ];
  const kept = table([songRow('one', 'Band', 'blocked'), songRow('artist:zed', 'Zed', 'blocked')]);
  const start = kept.all();
  const ledger = steps.map(([what, name, mbid]) => {
    if (what === 'block') taste.blockArtistIn(kept, name, mbid ?? undefined);
    else taste.unblockArtistIn(kept, name);
    return { step: [what, name, mbid ?? null], rows: kept.all(), blocked: taste.blockedArtistsIn(kept) };
  });
  const feedbackRows = [
    songRow('a', 'Kept', 'saved'), songRow('b', 'Gone', 'blocked'), songRow('c', 'Shown', 'expired'), songRow('d', 'Lost', 'unmatched'),
    { ...songRow('artist:never', 'Never', 'artist'), title: '' }, { ...songRow('e', 'Dated', 'saved'), created_at: 5 }, songRow('f', '', 'saved'),
  ];
  const skips = [[10, 200], [40, 200], [20, 60], [29, null], [31, null], [14, 0], [15, 60], [0, 1]];

  const recent = Array.from({ length: 20 }, (_, index) => ({ name: `Played ${index}`, score: 1000 - index * 40 }));
  const library = Array.from({ length: 30 }, (_, index) => ({ name: `Shelf ${index}`, tracks: 60 - index }));
  const base = { recent, kept: [], allTime: [], library: [], feedback: [], limit: 6, edition: 1 };
  const seedCases = [
    ...[1, 2, 3, 4, 5, 6].map((edition) => ({ ...base, edition })),
    { ...base, recent: [{ name: 'A', score: 400 }, { name: 'B', score: 100 }] },
    { ...base, feedback: ['A', 'B', 'C'].flatMap((artist) => many(8, 'finished', artist)), recent: [{ name: 'A', score: 400 }, { name: 'B', score: 100 }, { name: 'C', score: 64 }] },
    { ...base, feedback: many(8, 'finished', 'B'), recent: [{ name: 'A', score: 100 }, { name: 'B', score: 81 }] },
    { ...base, recent: [{ name: 'This Week', score: 50 }], allTime: [{ name: 'Old Favourite', seconds: 9000 }, { name: 'This Week', seconds: 100 }] },
    { ...base, recent: [], library: [{ name: 'Two Tracks', tracks: 2 }, { name: 'Forty Tracks', tracks: 40 }, { name: 'Ten Tracks', tracks: 10 }] },
    { ...base, allTime: [{ name: 'Old Favourite', seconds: 1e9 }] },
    { ...base, recent: recent.slice(0, 2), kept: ['Found Here'] },
    { ...base, feedback: many(3, 'excluded', 'Played 0') },
    { ...base, recent: [] },
    { ...base, recent: [], library },
    { ...base, recent: [{ name: 'First Song', score: 30 }], library },
    { ...base, recent: Array.from({ length: 12 }, (_, index) => ({ name: `Played ${index}`, score: 100 - index })), library },
    { ...base, recent: [{ name: 'Same', score: 10 }, { name: 'Also Same', score: 10 }, { name: 'Zero', score: 0 }, { name: '', score: 5 }], kept: ['same', 'New'], limit: 3, edition: 'text' },
    { ...base, recent: recent.slice(0, 9), limit: 7, edition: 'seven', feedback: [...many(5, 'kept', 'Played 3'), ...many(4, 'skipped', 'Played 1', 1)] },
    { ...base, recent: [{ name: 'Lone', score: 5 }], limit: 1 },
  ];
  const seeds = seedCases.map((input) => ({
    input,
    seeds: taste.chooseSeeds({
      recent: input.recent, kept: input.kept,
      allTime: input.allTime, library: input.library,
      standings: taste.standings(input.feedback, NOW), limit: input.limit, edition: input.edition,
    }),
  }));
  const byRows = [{ artist: 'A, B', seconds: 100 }, { artist: 'a', seconds: 50 }, { artist: null, seconds: 10 }, { artist: 'C, , c', seconds: 9 }];
  const split = (credit) => (credit ?? '').split(', ').filter(Boolean);
  const CHANCES = [[1, 'a'], [2, 'a'], [1, 'b'], ['edition', 'recording-0'], ['edition', 'recording-1'], [1733400000000, 'x'], ['', ''], ['é', '😀'], [0.5, 'half']];
  write('foundation-taste.json', {
    now: NOW,
    standings: standingsOut,
    standingOf,
    table: { start, ledger },
    feedbackFrom: { rows: feedbackRows, said: taste.feedbackFrom(feedbackRows) },
    earlySkips: skips.map(([played, length]) => [played, length, taste.isEarlySkip({ seconds_played: played, duration_sec: length })]),
    seeds,
    byArtist: { rows: byRows, totals: taste.byArtist(byRows, (row) => row.artist, (row) => row.seconds, split) },
    chance: CHANCES.map(([edition, key]) => [edition, key, taste.chance(edition, key)]),
    seeded: [42, 43, 'edition', 0, ''].map((edition) => { const next = taste.seededRandom(edition); return [edition, [next(), next(), next(), next(), next()]]; }),
  }, 'data/discover');

  /* nearness.ts and rank.ts */
  const rowsOf = (mbid) => (built.similar[mbid] ?? []).map((row) => ({ mbid: row.artist_mbid, name: row.name, score: row.score }));
  const users = listenbrainz.readPopularity(built.popularity);
  const aurora = rowsOf(built.IDS.AURORA);
  const made = [{ mbid: 'a', name: 'Near', score: 100 }, { mbid: 'b', name: 'Once or twice', score: 11 }, { mbid: 'c', name: 'Three people', score: 60 }, { mbid: 'd', name: 'A producer', score: 90 }];
  const heard = new Map([['a', 5000], ['b', 5000], ['c', 299]]);
  const listened = [];
  for (const [name, rows] of Object.entries(built.IDS).map(([name, id]) => [name, rowsOf(id)])) {
    for (const popularity of ['known', 'any', 'deep']) listened.push({ name, popularity, rows, users: 'built', near: nearness.listenedNear(rows, users, popularity) });
  }
  listened.push({ name: 'made', popularity: 'any', rows: made, users: entries(heard), near: nearness.listenedNear(made, heard, 'any') });
  listened.push({ name: 'blind', popularity: 'any', rows: aurora, users: [], near: nearness.listenedNear(aurora, new Map(), 'any') });
  listened.push({ name: 'none', popularity: 'any', rows: [], users: 'built', near: nearness.listenedNear([], users, 'any') });
  listened.push({ name: 'zero', popularity: 'any', rows: [{ mbid: 'z', name: 'Z', score: 0 }], users: [], near: nearness.listenedNear([{ mbid: 'z', name: 'Z', score: 0 }], new Map(), 'any') });
  const related = deezer.readArtists(built.related['7699874']);
  const PLACES = [
    [[1, 0.72, 0.69, 0.57, 0.54, 0.47], 10], [[1, 0.45, 0.37, 0.36, 0.34, 0.3], 10], [[1, 0.69, 0.47], 5], [[1], 7], [[1, 0], 3], [[0, 0], 3],
    [[1, 1], 0], [[], 4], [[1, 1, 1], 2], [[0.5, -1, 0.5], 3], [[3, 2, 1], 1], [[1, 1, 1, 1], 6],
  ];
  const candidate = (name, score = 100) => ({ mbid: `mbid:${name}`, name, score });
  const from = (seed, names, weight = 1) => ({ seed, weight, candidates: names.map((name) => candidate(name)) });
  const rankCases = [
    [[from('A', ['Shared', 'Only A']), from('B', ['Only B', 'Shared'])], [], 10], [[from('A', ['Owned', 'New'])], ['owned'], 10],
    [[from('A', ['Sigur Rós'])], [...rank.ownedArtists([{ artist: 'Sigur Ros' }])], 10], [[from('Played a lot', ['Zed'], 1), from('Played once', ['Abel'], 0.2)], [], 10],
    [[from('A', ['Zed', 'Mona', 'Abel'])], [], 10], [[from('A', ['a', 'b', 'c', 'd'])], [], 2],
    [[{ seed: 'A', weight: 1, candidates: [{ mbid: '', name: 'No id', score: 1 }, { mbid: 'x', name: '  ', score: 1 }, { mbid: 'y', name: 'Fine', score: 1 }] }], [], 10],
    [[from('A', ['X', 'Y']), from('a', ['Y', 'X']), from('A', ['Y'], 0.5)], [], 10], [[from('Ä', ['b', 'a']), from('Z', ['a', 'b'])], [], 1],
  ];
  const OWNED = [[{ artist: null }, { artist: '' }, { artist: 'Real' }], [{ artist: 'Halsey & SUGA' }, { artist: 'A, B feat. C' }, { artist: 'Sigur Rós' }]];
  write('foundation-nearness.json', {
    users: entries(users),
    listened,
    related: { body: built.related['7699874'], filed: nearness.filedNear(related) },
    together: [[1, 0], [0, 1], [1, 1], [0, 0], [0.9, 0.2], [0.9, 0], [0.3, 0.7]].map(([l, f]) => [l, f, nearness.together(l, f)]),
    places: PLACES.map(([weights, places]) => [weights, places, nearness.sharePlaces(weights, places)]),
    rank: rankCases.map(([suggested, owned, limit]) => ({ suggested, owned, limit, ranked: rank.rankSuggestions(suggested, new Set(owned), limit) })),
    owned: OWNED.map((tracks) => [tracks.map((track) => track.artist), [...rank.ownedArtists(tracks)].sort()]),
    weighed: [[400, 100], [0, 0], [9, 4, 1, 0], []].map((totals) => [totals, rank.weighSeeds(totals.map((totalSeconds) => ({ totalSeconds }))).map((seed) => seed.weight)]),
  }, 'data/discover', true);

  /* policy.ts */
  const SETTINGS = [
    { count: 50000, refreshDays: -1, ready: 400, wifiOnly: 0 }, 'nonsense', [1, 2], null, {}, { count: 30, refreshDays: 7, ready: 0, wifiOnly: false },
    { count: 20, refreshDays: 0, autoDownload: true, wifiOnly: true }, { count: 20, refreshDays: 0, autoDownload: false, wifiOnly: false },
    { autoDownload: true, ready: 5 }, { ready: 5, popularity: 'deep' }, { count: '25', refreshDays: ' 7 ', ready: '', wifiOnly: 'yes' },
    { count: 12.5, refreshDays: '0x1e', ready: '1e1', preview: false, other: { kept: [1, 2] } }, { preview: true, count: 10, refreshDays: 30, ready: 10 },
    { preview: 'no', count: 9, refreshDays: 31, ready: -0 }, 7,
  ];
  const settings = SETTINGS.map((stored) => {
    const read = policy.settingsFrom(stored);
    return [stored, read, policy.previewsOn(read), policy.popularityOf(read)];
  });
  const POPULARITY = [{ popularity: 'deep' }, { popularity: 'known' }, { popularity: 'obscure' }, {}, null, { popularity: 'any' }, 'deep', { popularity: 3 }];
  const KEYS = [['Numb (2011 Remaster)', 'Linkin Park'], ['Song', null], ['Şımarık!', 'TARKAN'], ['', ''], ['Comforting Sounds (feat. Somebody)', 'Mew']];
  const MIXES = [
    [[['j-pop', 'rock'], 300], [['rock', 'j-pop', 'anime'], 200], [['hip hop'], 400], [['video game music', 'electronic'], 250], [['rock'], 50], [['ignored'], 0]],
    [[['a', 'b', 'a'], 1], [['b', 'a'], 1]], [[['1', '2', '3', '4', '5'], 1]], [], [[['z', 'y'], 1], [['y', 'x'], 1], [['x', 'z'], 1], [['w'], -3]],
  ];
  const mixOut = (mix) => ({ tags: mix.tags, weights: entries(mix.weights), pairs: mix.pairs });
  const FITS = [
    [['rock', 'j-pop', 'jazz'], [['rock', 1], ['j-pop', 0.5], ['anime', 0.25]]], [['rock', 'rock'], [['rock', 1], ['j-pop', 0.5]]], [['jazz'], [['rock', 1]]],
    [['a', 'b', 'c', 'd'], [['a', 1], ['b', 1], ['c', 1], ['d', 1]]],
  ];
  const play = (artist, age, completed = 0, seconds = 200, track = artist) => ({ artist, track_id: track, started_at: NOW - age * DAY, seconds_played: seconds, completed });
  const PROFILES = [
    {
      plays: [play('Recent', 1), play('Old', 25), play('Outside', 31), play('Complete', 1, 1), play('Skipped', 1)],
      skips: [{ artist: 'Skipped', started_at: NOW, seconds_played: 5, duration_sec: 200 }], tags: [['Recent', ['rock']]],
    },
    {
      plays: [play('A & B', 0.5, 1, 900, 't1'), play('a', 13, 0, -5, 't2'), play(null, 2, 0, 100, 't3'), play('C', -1, 0, 100, 't4'), play('A', 3, 0, 300, 't1')],
      skips: [{ artist: 'A', started_at: NOW - DAY, seconds_played: 1, duration_sec: null }, { artist: 'B', started_at: NOW - 40 * DAY, seconds_played: 1, duration_sec: 100 }, { artist: 'Nobody', started_at: NOW, seconds_played: 1, duration_sec: 100 }],
      tags: [['t1', ['pop', 'rock', 'pop']], ['t3', ['jazz']]],
    },
  ];
  const profiles = PROFILES.map((input) => {
    const profile = policy.tasteProfile(input.plays, input.skips, new Map(input.tags), NOW);
    return { input, artists: profile.artists, mix: mixOut(profile) };
  });
  const ERRORS = [policy.NO_MATCH, 'A matching studio recording could not be found. Tap to retry later.', 'Download stopped. Tap to retry.', 'Waiting for Wi-Fi', undefined, ''];
  const WIFI = [
    { error: 'Wi-Fi bekleniyor. Otomatik indirme daha sonra sürecek.', errorCode: 'ERR_DOWNLOAD_WAITING_WIFI' }, { error: 'İndirme başarısız oldu.', errorCode: 'ERR_YOUTUBE_NETWORK' },
    { error: 'Waiting for Wi-Fi', errorCode: 'ERR_DOWNLOAD_FAILED' }, { errorCode: 'ERR_DOWNLOAD_WAITING_WIFI' }, { error: 'Waiting for Wi-Fi. Automatic download will resume later.' },
    { error: 'Waiting for Wi-Fi. Automatic download will resume later.', errorCode: null }, { error: 'Download failed. Please retry.' }, {},
    { error: 'Waiting for Wi-Fi', errorCode: '' },
  ];
  write('foundation-policy.json', {
    settings,
    popularity: POPULARITY.map((stored) => [stored, policy.popularityOf(stored)]),
    keys: KEYS.map(([title, artist]) => [title, artist, policy.songKey({ title, artist })]),
    mixes: MIXES.map((items) => [items, mixOut(policy.tagMix(items))]),
    fits: FITS.map(([tags, weights]) => [tags, weights, policy.tagFit(tags, new Map(weights))]),
    profiles,
    noMatch: ERRORS.map((error) => [error ?? null, policy.isNoMatch(error)]),
    wifi: WIFI.map((entry) => [entry.error ?? null, entry.errorCode ?? null, policy.isWaitingWifi(entry)]),
  }, 'data/discover');

  /* selectSongs, on the phone's tests' pools */
  const song = (i, familiar = i % 2 === 0) => ({ recordingMbid: `recording-${i}`, title: `Song ${i}`, artist: `Artist ${Math.floor(i / 2)}`, artistMbid: `artist-${Math.floor(i / 2)}`, familiar, score: 100 - i });
  const pooled = (n, edition) => Array.from({ length: n }, (_, i) => ({
    recordingMbid: `pooled-${String(i).padStart(4, '0')}`, title: `Pooled ${i}`, artist: `Pooled Artist ${i}`, artistMbid: `pooled-artist-${i}`,
    familiar: i % 2 === 0, score: 1000 - i, because: `Seed ${i}`, ...(edition == null ? {} : { edition }),
  }));
  const planned = (artist, n, familiar, because, share, score = 1) => ({ recordingMbid: `shop-${artist}-${n}`, title: `${artist} song ${n}`, artist, artistMbid: `id-${artist}`, familiar, score, because, share, edition: 'e' });
  const SHARES = [['Aurora', 1], ['Billie', 0.72], ['Metallica', 0.69], ['Dragons', 0.57], ['Ellie', 0.54], ['Eminem', 0.47]];
  const plannedPool = () => [
    ...SHARES.flatMap(([seed, share]) => Array.from({ length: 8 }, (_, n) => planned(seed, n, true, seed, share, share))),
    ...SHARES.flatMap(([seed, share]) => [0, 1, 2, 3].flatMap((k) => Array.from({ length: 3 }, (_, n) => planned(`${seed} neighbour ${k}`, n, false, seed, share, share * (1 - k / 10))))),
  ];
  // Each pool written once, however many cases choose from it.
  const selections = [];
  const pools = [];
  const written = new Map();
  const poolOf = (list) => {
    const text = JSON.stringify(list);
    if (!written.has(text)) {
      written.set(text, pools.length);
      pools.push(list);
    }
    return written.get(text);
  };
  const select = (name, pool, retained, count, excluded, options) => {
    const chosen = policy.selectSongs(pool, retained, count, new Set(excluded), options);
    selections.push({ name, pool: poolOf(pool), retained: poolOf(retained), count, excluded: [...excluded], edition: options?.edition ?? null, chosen: chosen.map((one) => one.recordingMbid) });
    return chosen;
  };
  {
    const pool = Array.from({ length: 60 }, (_, i) => song(i));
    select('quotas', pool, [], 20, [pool[0].recordingMbid, policy.songKey(pool[1])]);
    const eighty = Array.from({ length: 80 }, (_, i) => song(i));
    const before = select('before', eighty, [], 20, []);
    select('refilled', eighty, before.slice(1), 20, [before[0].recordingMbid]);
    select('all familiar', Array.from({ length: 25 }, (_, i) => song(i, true)), [], 20, []);
    select('few new', [...Array.from({ length: 40 }, (_, i) => song(i, true)), ...Array.from({ length: 3 }, (_, i) => song(100 + i, false))], [], 20, []);
    const original = song(0);
    select('duplicates', [original, { ...original, recordingMbid: 'alternate-upload', title: original.title.toUpperCase() }, ...Array.from({ length: 30 }, (_, i) => song(i + 1))], [], 20, []);
    select('diversity', Array.from({ length: 40 }, (_, i) => ({ ...song(i), artistMbid: `artist-${i % 10}`, artist: `Artist ${i % 10}` })), [], 20, []);
    select('only one', Array.from({ length: 15 }, (_, i) => ({ ...song(i, true), artistMbid: 'one', artist: 'One' })), [], 20, []);
    const two = pooled(200);
    select('edition 1', two, [], 20, [], { edition: 1 });
    select('edition 1 reversed', [...two].reverse(), [], 20, [], { edition: 1 });
    select('edition 2', two, [], 20, [], { edition: 2 });
    select('stamped', pooled(200, 7), [], 20, []);
    select('unstamped', pooled(200), [], 20, []);
    const strong = pooled(40).map((one) => ({ ...one, score: 10 }));
    const weak = pooled(200).slice(40).map((one) => ({ ...one, score: 1 }));
    for (const edition of [1, 2, 3]) select(`strong ${edition}`, [...weak, ...strong], [], 20, [], { edition });
    const quarter = pooled(200).map((one, i) => ({ ...one, familiar: false, because: i < 100 ? 'Favourite · Other' : `Seed ${i % 5}` }));
    select('quarter', quarter, [], 20, [], { edition: 3 });
    select('quarter given up', quarter.slice(0, 100), [], 20, [], { edition: 3 });
    const tens = Array.from({ length: 80 }, (_, i) => ({ ...song(i), artistMbid: `artist-${i % 20}`, artist: `Artist ${i % 20}` }));
    select('ten', tens, [], 10, [], { edition: 1 });
    select('twenty', tens, [], 20, [], { edition: 1 });
    const familiar = Array.from({ length: 20 }, (_, i) => ({ ...song(i * 2), artistMbid: `own-${i % 2}`, artist: `Own ${i % 2}`, title: `Own song ${i}` }));
    const fresh = Array.from({ length: 30 }, (_, i) => ({ ...song(i * 2 + 1), artistMbid: `new-${i}`, artist: `New ${i}`, title: `New song ${i}`, because: `Seed ${i}` }));
    select('limit kept', [...familiar, ...fresh], [], 20, []);
    select('limit given up', familiar, [], 20, []);
    select('looser', [{ ...song(1), artist: 'Linkin Park', title: 'Numb' }, { ...song(3), artist: 'Mew', title: 'Comforting Sounds' }, { ...song(5), artist: 'Mew', title: 'Snow Brigade' }], [], 20,
      [policy.songKey({ artist: 'Linkin Park', title: 'Numb (2011 Remaster)' }), policy.songKey({ artist: 'Mew', title: 'Comforting Sounds (feat. Somebody)' })]);
    select('twice', [{ ...song(1), title: 'Numb' }, { ...song(1), recordingMbid: 'other', title: 'Numb - Remastered' }], [], 20, []);
    select('blocked', [{ ...song(1), artist: 'Sigur Rós feat. Somebody', artistMbid: 'a' }, { ...song(3), artist: 'Spelled Otherwise', artistMbid: 'b' }, { ...song(5), artist: 'Fine', artistMbid: 'c' }], [], 20, ['artist:sigur ros', 'artist-mbid:b']);
    const shared = select('shared', plannedPool(), [], 20, []);
    select('shared one', plannedPool(), [], 20, [], { edition: 'one' });
    select('shared two', plannedPool(), [], 20, [], { edition: 'two' });
    select('fewer neighbours', plannedPool().filter((one) => one.familiar || !one.artist.startsWith('Aurora neighbour') || one.artist.endsWith(' 0')), [], 20, []);
    const removed = shared.find((one) => !one.familiar && one.because === 'Aurora');
    select('refilled from its artist', plannedPool(), shared.filter((one) => one !== removed), 20, [removed.recordingMbid, policy.songKey(removed)]);
    const fromDeezer = { ...planned('Halsey', 0, false, 'Billie', 0.72, 5), title: 'Lilith (Diablo IV Anthem)' };
    select('from deezer', [fromDeezer, ...plannedPool()], [], 20, []);
    for (const shown of [
      { title: 'Lilith (Diablo IV anthem) (Official Audio)', artist: 'Halsey feat. SUGA of BTS' }, { title: 'Lilith (Diablo IV anthem)', artist: 'Halsey featuring SUGA' },
      { title: 'LILITH (DIABLO IV ANTHEM)', artist: 'halsey' },
    ]) select(`shown as ${shown.artist}`, [fromDeezer, ...plannedPool()], [], 20, ['some-recording-mbid', policy.songKey(shown)]);
    for (const artist of ['Halsey feat. SUGA', 'Halsey & SUGA']) {
      select(`listened as ${artist}`, [{ ...fromDeezer, recordingMbid: '0e1c3a52-0000-4000-8000-000000000000', artist }, ...plannedPool()], [], 20, [fromDeezer.recordingMbid, policy.songKey(fromDeezer)]);
    }
    select('by its own id', [fromDeezer, ...plannedPool()], [], 20, [fromDeezer.recordingMbid]);
    select('two catalogues', [fromDeezer, { ...fromDeezer, recordingMbid: 'mbid-of-the-same', artist: 'Halsey feat. SUGA' }, ...plannedPool()], [], 20, []);
    select('old pool', pool, [], 20, []);
    select('odd count', pooled(30), [], 7, [], { edition: 'odd' });
    select('retained past count', pooled(30), pooled(12), 10, []);
    select('nothing asked', pooled(5), [], 0, []);
    select('shared ten', plannedPool(), [], 10, [], { edition: 'ten' });
  }
  write('foundation-select.json', { pools, selections }, 'data/discover', true);

  /* why.ts, in every language */
  const base_why = { kind: 'near', seeds: ['Slowdive'], searched: [], tags: ['dream pop', 'shoegaze'], similarity: 0.7, fresh: true };
  const WHYS = [
    { seeds: ['Slowdive', 'Ride', 'Lush'] }, {}, { tags: [] }, { kind: 'yours', fresh: false },
    { kind: 'yours', seeds: ['Pomme'], via: ['AURORA'], fresh: false, tags: [], witness: 'both' }, { witness: 'listenbrainz' }, { witness: 'deezer' },
    { kind: 'tags', seeds: [], searched: ['dream pop', 'shoegaze'] }, { kind: 'tags', seeds: [], tags: [] }, { kind: 'tags', seeds: [], tags: ['a', 'b', 'c'] },
    { seeds: ['Slowdive', 'Ride'] }, { seeds: [] }, { tags: ['', 'x'] }, { seeds: ['{genre} & {line}'], tags: ['{artist}'] }, { kind: 'yours', seeds: ['A', 'B'] },
    // French joins « de » to a name as the name begins (fr/grammar.ts).
    { seeds: ['Adele'] }, { kind: 'yours', seeds: ['Élodie'], tags: [] }, { seeds: ['Les Rita Mitsouko'] }, { kind: 'yours', seeds: ['le Grand Orchestre'] },
    { seeds: ['Les'] }, { seeds: ['Lesley'] }, { kind: 'yours', seeds: ['Hozier'] }, { seeds: ['ÆON'], tags: [] }, { seeds: ['Les\u00a0Nuits'] },
  ].map((over) => ({ ...base_why, ...over }));
  const ENTRIES = [
    { because: 'Slowdive', familiar: false }, { because: 'Slowdive', familiar: true }, { because: '', familiar: false },
    { because: 'Slowdive', familiar: false, why: WHYS[1] },
  ];
  write('foundation-why.json', {
    whys: WHYS,
    entries: ENTRIES,
    near: [0.9, 0.6, 0.59, 0.25, 0.1, 0, null],
    said: Object.fromEntries(LANGUAGES.map(({ id, strings }) => [id, {
      explain: WHYS.map((one) => why.explain(one, strings)),
      entries: ENTRIES.map((one) => why.explainEntry(one, strings)),
      near: [0.9, 0.6, 0.59, 0.25, 0.1, 0, null].map((one) => why.nearnessWord(one, strings)),
    }])),
  }, 'data/discover');

  /* verify.ts and video.ts, and placement.ts under them */
  const vid = (title, channel, extra = {}) => ({ id: 'abcdefghijk', url: '', title, channel, thumbnail: null, duration: 200, ...extra });
  const job = (v, extra = {}) => ({ id: 'job1', video: v, format: 'mp3', folder: 'Music', status: 'done', progress: 100, trackId: '42', error: null, described: true, finishedAt: 1, ...extra });
  const place = (title, artist = 'Linkin Park') => ({ album: 'Meteora', title, artist, track: 3, disc: null, year: 2003, genre: null });
  const twilight = vid('bôa - Twilight', 'bôa', { discoveryTitle: 'Frozen', discoveryArtist: 'bôa' });
  const frozen = vid('bôa - Frozen (Official Audio)', 'bôa', { discoveryTitle: 'Frozen', discoveryArtist: 'bôa' });
  const finding = { query: 'bôa Frozen', artist: 'bôa', title: 'Frozen', durationSec: null };
  const JOBS = [
    job(twilight), job(frozen), job(vid('ヒグチアイ / いってらっしゃい', 'Ai Higuchi - Topic', { discoveryTitle: 'Itterasshai', discoveryArtist: 'Ai Higuchi' })),
    job(vid('Linkin Park - Faint (Official Audio)', 'Linkin Park', { placement: place('Faint') })), job(vid('Linkin Park - Numb (Official Audio)', 'Linkin Park', { placement: place('Faint') })),
    job(vid('bôa - Twilight', 'bôa')), job(vid('bôa - Twilight', 'bôa', { discoveryTitle: 'Frozen' }), { status: 'failed' }),
    job(twilight, { id: 'd', discoverKey: 'mbid', trackId: 'discover:d' }), job(twilight, { id: 'h', discoverKey: 'mbid2', status: 'found', trackId: null }),
    job({ ...twilight, id: '', title: 'Frozen', find: finding }, { id: 'l', discoverKey: 'mbid3', status: 'found' }), job(twilight, { id: 'm' }),
    job(twilight, { id: 'f', discoverKey: 'mbid4', status: 'failed', trackId: null }), job(twilight, { id: 'g', discoverKey: 'mbid5', status: 'downloading', trackId: null }),
    job(twilight, { status: 'downloading' }), job({ ...twilight, id: '', find: finding }, { status: 'queued' }),
    job(vid('Song', 'x', { discoveryTitle: '  ', placement: { album: 'R', title: 'Other', track: 1 } })), job(vid('Song', 'x', { placement: { album: 'R', title: 'Other', track: 0 } })),
    job(vid('Something Else', 'x', { placement: { album: ' R ', albumArtist: ' ', title: ' Other ', artist: '', track: 2, disc: 1.5, year: 1999, genre: ' Rock ' } })),
    job(twilight, { id: 'c2', discoverKey: '', status: 'cancelled' }), job(vid('', 'x', { discoveryTitle: 'Frozen' })),
  ];
  const tracks = [{ id: '42', title: 'Frozen', artist: 'bôa', durationSec: 200 }, { id: '43', title: 'Twilight', artist: 'bôa', durationSec: 200 }, { id: '44', title: 'Faint', artist: null, durationSec: 1 }];
  const mistakeJobs = [
    job(twilight, { id: 'a', trackId: '42' }), job(twilight, { id: 'b', trackId: '43' }), job(twilight, { id: 'c', trackId: 'discover:c', discoverKey: 'k' }),
    job(twilight, { id: 'd', trackId: '99' }), job(vid('Linkin Park - Numb', 'Linkin Park', { placement: place('Faint') }), { id: 'n', trackId: '44', finishedAt: null, createdAt: 3 }),
  ];
  const MISTAKES = [
    [mistakeJobs, []], [mistakeJobs, [verify.rightKey('42', 'abcdefghijk')]],
    [[...mistakeJobs, job(vid('bôa - Frozen', 'bôa'), { id: 'e', trackId: '42', finishedAt: 5 })], []],
    [[job(vid('bôa - Frozen', 'bôa'), { id: 'e', trackId: '42', finishedAt: 0 }), ...mistakeJobs], []],
  ];
  const NAMES = [
    ['Frozen', 'bôa - Frozen (Official Audio)'], ['Numb (feat. Jay-Z)', 'Linkin Park - Numb [Official Music Video]'], ['Numb (Remastered 2011)', 'Numb'],
    ['Señorita', 'Shawn Mendes, Camila Cabello - Senorita (Lyrics)'], ['The Line (from the series Arcane League of Legends)', 'Twenty One Pilots - The Line (from Arcane Season 2) [Official Music Video]'],
    ['Frozen', 'bôa - Twilight'], ['A', 'B'], ['いってらっしゃい', 'ヒグチアイ / いってらっしゃい'], ['(Official Video)', 'x official video'],
  ];
  const ANOTHER = [
    ['Frozen', 'bôa', 'bôa - Twilight'], ['Frozen', null, 'bôa - Twilight'], ['Itterasshai', 'Ai Higuchi', 'ヒグチアイ / いってらっしゃい'], ['  ', 'x', 'y'], ['x', 'y', ' '],
    ['Frozen', 'bôa', 'bôa - Frozen'], ['Frozen', 'bôa', 'bôa official video'], ['ありがとう', 'x', 'Thank You'],
  ];
  const VIDEO_NAMES = [
    ['bôa - Twilight (Official Audio)', 'bôa', 'bôa'], ['Twilight', 'bôa - Topic', null], ['Numb ft. Jay-Z [Lyrics]', '', 'Linkin Park'], ['Numb', '', null],
    ['Thriller', 'MichaelJacksonVEVO', null], ['Song', 'VEVO', null], ['Song', '', '  Spaced  '],
  ];
  const WRITINGS = [
    ['Itterasshai', 'ヒグチアイ / いってらっしゃい', 'Ai Higuchi'], ['Frozen', 'bôa - Twilight', 'bôa'], ['Frozen', 'Official Video', ''], ['いってらっしゃい', 'Itterasshai MV', ''],
    ['Song', 'bôa bôa', 'bôa'], ['Kelvin', 'Song 4K', ''], ['', '', ''],
  ];
  const faint = { title: 'Faint', artist: 'Linkin Park' };
  const fv = (title, channel = 'Linkin Park', duration = 162) => ({ id: 'abcdefghijk', url: '', title, channel, duration, thumbnail: null });
  const higuchi = { title: 'Itterasshai', artist: 'Ai Higuchi', durationSec: 235 };
  const loose = { ...higuchi, loose: true };
  const frozenSong = { title: 'Frozen', artist: 'bôa', durationSec: 228, loose: true };
  const lmhy = { title: 'Let Me Heal You (demo)', artist: 'AURORA', durationSec: 240, loose: true };
  const album = fv('AURORA - Let Me Heal You (Lyric Video)', 'AURORA', 240);
  const demo = fv('AURORA - Let Me Heal You (Demo)', 'AURORA', 238);
  const CHOICES = [
    [faint, [fv('Linkin Park - Numb'), fv('Linkin Park - Faint (Official Audio)')]], [faint, [fv('Faint live'), fv('Linkin Park Numb'), fv('Faint', 'Someone Else')]],
    [faint, [fv('Linkin Park Faint cover'), fv('Linkin Park Faint reaction'), fv('Linkin Park Faint', 'Linkin Park', 3600)]],
    [{ ...faint, durationSec: 162 }, [fv('Linkin Park Faint', 'Linkin Park', 300)]],
    [higuchi, [fv('some other song', 'Somebody', 235), fv('ヒグチアイ / いってらっしゃい', 'Ai Higuchi - Topic', 236)]], [higuchi, [fv('ぜんぜん別の曲', 'Somebody', 235)]],
    [higuchi, [fv('Ai Higuchi live', 'Ai Higuchi', 235)]],
    [loose, [fv('いってらっしゃい MV', 'ヒグチアイ', 250), fv('ヒグチアイ / いってらっしゃい', 'ヒグチアイ', 235)]], [loose, [fv('いってらっしゃい cover', 'x', 235), fv('いってらっしゃい MV', 'ヒグチアイ', 250)]],
    [loose, [fv('cover', 'x', 235), fv('full concert', 'x', 3600), fv('別の曲', 'x', 400)]], [{ title: 'Itterasshai', artist: 'Ai Higuchi', loose: true }, [fv('いってらっしゃい', 'ヒグチアイ', 235)]],
    [{ title: 'Itterasshai', artist: 'Ai Higuchi', loose: true }, [fv('Ai Higuchi いってらっしゃい', 'ヒグチアイ', 235)]],
    [{ ...faint, durationSec: 162, loose: true }, [fv('Something', 'Linkin Park', 162), fv('Linkin Park - Faint (Official Audio)', 'Linkin Park', 164)]],
    [frozenSong, [fv('bôa - Twilight (Official Audio)', 'bôa', 228)]], [{ ...frozenSong, loose: false }, [fv('bôa - Twilight (Official Audio)', 'bôa', 228)]],
    [frozenSong, [fv('bôa - Duvet', 'bôa - Topic', 230), fv('bôa - Twilight (Official Audio)', 'bôa', 228)]],
    [frozenSong, [fv('bôa - Twilight (Official Audio)', 'bôa', 228), fv('bôa - Frozen (Official Audio)', 'bôa', 229)]],
    [{ title: 'The Line (from the series Arcane League of Legends)', artist: 'Twenty One Pilots', durationSec: 211, loose: true }, [fv('Twenty One Pilots - The Line (from Arcane Season 2) [Official Music Video]', 'Twenty One Pilots', 212)]],
    [lmhy, [album]], [lmhy, [album, demo]], [{ title: 'Let Me Heal You (from the album A Different Kind of Human)', artist: 'AURORA', durationSec: 240 }, [album]],
    [{ title: '1979', artist: 'The Smashing Pumpkins', durationSec: 0 }, [fv('The Smashing Pumpkins - 1979 (Official Video)', 'SmashingPumpkinsVEVO', 266), fv('1979', 'x', 0)]],
    [{ title: 'Faint', artist: '', loose: true }, [fv('Faint', 'x', 100)]], [{ title: 'Live Forever', artist: 'Oasis' }, [fv('Oasis - Live Forever (Official Video)', 'Oasis', 280)]],
  ];
  write('foundation-verify.json', {
    jobs: JOBS.map((one) => ({
      job: one, placement: placement.placementOf(one.video), tagged: verify.taggedAs(one.video), suspect: verify.isSuspect(one), foundAnother: verify.foundAnother(one),
    })),
    wrongFinds: verify.wrongFinds(JOBS).map((one) => JOBS.indexOf(one)),
    tracks,
    mistakes: MISTAKES.map(([jobs, right]) => ({ jobs, right, found: verify.libraryMistakes(jobs, tracks, new Set(right)).map((one) => [one.track.id, one.job.id]) })),
    names: NAMES.map(([songTitle, videoTitle]) => [songTitle, videoTitle, verify.namesSong(songTitle, videoTitle)]),
    another: ANOTHER.map(([title, artist, videoTitle]) => [title, artist, videoTitle, verify.namesAnother({ title, artist }, videoTitle)]),
    videoNames: VIDEO_NAMES.map(([title, channel, fallback]) => [title, channel, fallback, verify.nameOfVideo({ title, channel }, fallback)]),
    rightKey: verify.rightKey('42', 'abc'),
    writings: WRITINGS.map(([songTitle, videoTitle, artist]) => [songTitle, videoTitle, artist, video.inOtherWriting(songTitle, videoTitle, artist)]),
    choices: CHOICES.map(([wanted, videos]) => ({ song: wanted, videos, chosen: videos.indexOf(video.chooseVideo(wanted, videos)) })),
    queries: [['Linkin Park', 'Numb'], ['', 'Numb'], ['  ', '  ']].map(([artist, title]) => [artist, title, video.findQuery(artist, title)]),
  }, 'data/discover');

  /* songs.ts, deezer.ts and preview.ts */
  const hers = deezer.readTracks(built.top['7699874']);
  const AURORA = { id: 7699874, name: 'AURORA', fans: 560226 };
  const track = (over) => ({ id: 1, title: 'Song', short: 'Song', version: '', durationSec: 200, rank: 1, artistId: 1, artistName: 'Band', album: 'Record', cover: null, ...over });
  const SHOP_TRACKS = [
    track({ title: 'Let Me Heal You (Demo)', short: 'Let Me Heal You', version: '(Demo)' }), track({ title: 'Laymelli (Edit)', short: 'Laymelli', version: '(Edit)' }),
    track({ title: 'Big in Japan (Ivan Spell Radio Mix)', short: 'Big in Japan', version: '(Ivan Spell Radio Mix)' }), track({ title: 'Strangers (Acoustic)', short: 'Strangers', version: '(Acoustic)' }),
    track({ title: 'Nothing Else Matters (Remastered 2021)', short: 'Nothing Else Matters', version: '(Remastered 2021)' }),
    track({ title: 'Where Have You Been (Album Version)', short: 'Where Have You Been', version: '(Album Version)' }),
    track({ title: 'Enemy (from the series Arcane League of Legends)', short: 'Enemy', version: '(from the series Arcane League of Legends)' }),
    track({ title: 'Hide and Seek (Nightcore)' }), track({ title: 'Song', album: 'Live at Leeds' }), track({ title: 'Jingle', durationSec: 40 }), track({ durationSec: null }),
    track({ title: 'Song', short: 'Song', version: '(Sped Up Version)' }), track({ title: 'Song', short: 'Song', version: '(Pianoforte)' }), track({ title: 'Song', short: 'Song', version: '(PIANO)' }),
    track({ title: 'Song (Instrumental)', short: 'Song', version: '' }), track({ title: 'Song', short: 'Song', version: 'Live', album: null }),
  ];
  const ten = Array.from({ length: 12 }, (_, index) => `song ${index + 1}`);
  const stretchCases = [];
  for (const popularity of ['known', 'any', 'deep']) {
    for (const megastar of [false, true]) {
      stretchCases.push({ popularity, megastar, stretch: songs.firstStretch(popularity, megastar), first: [ten, ['a', 'b'], [], ten.slice(0, 4)].map((list) => songs.firstSongs(list, popularity, megastar)) });
    }
  }
  const eight = Array.from({ length: 8 }, (_, index) => track({ id: index + 1, title: `Song ${index + 1}`, short: `Song ${index + 1}` }));
  const offerCases = [
    [eight, { id: 1, name: 'Band', fans: 999_999 }, [], false, 'any'], [eight, { id: 1, name: 'Band', fans: 1_000_000 }, [], false, 'any'],
    [eight, { id: 1, name: 'Band', fans: null }, [], false, 'any'], [hers, AURORA, [], false, 'any'], [hers, AURORA, [], true, 'known'],
    [[...hers, ...hers], AURORA, [variants.looseSongKey({ title: 'RUNAWAY (2016 Remaster)', artist: 'Aurora' })], true, 'deep'], [hers, AURORA, [], false, 'deep'],
  ];
  const on = (status, primary, ...secondary) => ({ status, 'release-group': { 'primary-type': primary, 'secondary-types': secondary } });
  const ISSUED = [
    { recordings: [{ id: 'a', releases: [on('Official', 'Album')] }, { id: 'b', releases: [on('Bootleg', 'Album', 'Live'), on('Official', 'Single')] }, { id: 'c', releases: [on('Official', 'EP')] }] },
    { recordings: [{ id: 'd', releases: [on('Bootleg', 'Album')] }, { id: 'e', releases: [on('Official', 'Album', 'Live')] }, { id: 'f', releases: [on('Official', 'Album', 'Compilation', 'Remix')] }, { id: 'g', releases: [on('Withdrawn', 'Single', 'Demo'), on('Promotion', 'Single')] }, { id: 'h', releases: [on('Official', 'Other')] }, { id: 'i', releases: [] }] },
    { recordings: [{ id: 'j', releases: [on('Official', 'Album', 'Soundtrack')] }, { id: 'k', releases: [on('Official', 'Album', 'Soundtrack', 'Live')] }, { id: '' }, null, { id: 'l' }, { id: 'm', releases: [{ status: 'Official' }] }] },
    { recordings: built.issued }, null, { recordings: 'x' },
  ];
  const ME = 'artist-1';
  const recording = (over) => ({ mbid: 'r', title: 'Song', artist: 'Band', release: 'Record', caaId: null, caaReleaseMbid: null, durationSec: 200, tags: [], artists: [{ mbid: ME, name: 'Band' }], ...over });
  const TAKES = [
    [{}, undefined], [{}, true], [{ title: 'Hunting Shadows (Assassin’s Creed)', release: 'The Gods We Can Touch' }, true],
    [{ title: 'Across the Universe', release: 'Across the Universe (triple j Like A Version)' }], [{ title: 'Cruel Summer', release: '2022-06-10: Primavera Sound Festival, Barcelona, Spain' }],
    [{ title: 'Mucho más allá', artist: 'Carmen Sarahí & AURORA', release: 'Frozen II (deluxe edition)', artists: [{ mbid: 'other', name: 'Carmen Sarahí' }, { mbid: ME, name: 'AURORA' }] }],
    [{ title: 'Kiss It Better (Kaytranada edition)' }], [{ title: 'Ribs (Let’s Have a Sleepover version)' }], [{ title: 'Passionate', release: 'The Profile', tags: ['interview', 'pop'] }],
    [{ title: 'Believer', release: null }], [{ title: 'Oooh Baby', release: 'Demo & Unreleased' }], [{ title: 'Damage, Inc. (1985, from James’ Riff Tapes)', release: 'Master of Puppets' }, false],
    [{ title: 'Changing Skies', release: 'Mother Monster' }, false], [{ title: 'The Love (interlude)' }], [{ title: 'Intro' }], [{ durationSec: 30 }], [{ title: 'Changing Skies', release: 'Mother Monster' }],
    [{ artists: undefined }], [{ artists: [] }], [{ artists: [{ mbid: '', name: 'x' }] }],
  ].map(([over, studio]) => ({ recording: recording(over), issued: studio === undefined ? null : { studio } }));
  const details = listenbrainz.readDetails(built.details);
  const issuedBuilt = songs.readIssued({ recordings: built.issued });
  const mbid = built.IDS.AURORA;
  const radio = built.radio[mbid][mbid].map((row) => ({ mbid: row.recording_mbid, listens: row.total_listen_count }));
  // A recording hardly played beside the most played, whose details are a real one's.
  const described = radio.find((row) => details.has(row.mbid));
  const lint = [...radio, { mbid: described.mbid.replace(/^.{8}/, '00000000'), listens: 21 }];
  const known = new Map(details).set(lint.at(-1).mbid, { ...details.get(described.mbid), mbid: lint.at(-1).mbid, title: 'Hardly Played' });
  const firstOwned = songs.listenedOffers(radio, details, issuedBuilt, { mbid, name: 'AURORA' }, new Set(), true, 'any', () => 'cover')[0];
  const LISTENED = [
    [radio, true, [], 'any'], [radio, false, [], 'any'], [radio, false, [], 'deep'], [radio, true, [], 'known'], [lint, false, [], 'any'],
    [radio, true, [variants.looseSongKey({ title: firstOwned.title, artist: 'AURORA' })], 'any'], [[], false, [], 'any'],
  ];
  const shopIds = [3135556, 1, 130892874, 4293650372, 0, -5, 2.9, 2 ** 48 + 3];
  const PREVIEW = 'https://cdnt-preview.dzcdn.net/api/1/1/6/a/2/0/6a2c0a56.mp3?hdnea=exp=1~hmac=2';
  const pt = (over = {}) => ({
    id: 3135556, title: 'Harder, Better, Faster, Stronger', short: 'Harder, Better, Faster, Stronger', version: '', durationSec: 226, rank: 1, artistId: 27,
    artistName: 'Daft Punk', album: 'Discovery', cover: null, preview: PREVIEW, ...over,
  });
  const hbfs = { artist: 'Daft Punk', title: 'Harder, Better, Faster, Stronger', durationSec: 224 };
  const medley = pt({ id: 2, title: 'Around the World / Harder, Better, Faster, Stronger', short: 'Around the World / Harder, Better, Faster, Stronger', durationSec: 342 });
  const edit = pt({ id: 3, title: 'Harder, Better, Faster, Stronger (Alive Radio Edit 2007)', version: '(Alive Radio Edit 2007)', durationSec: 204 });
  const PICKS = [
    [hbfs, [pt()]], [hbfs, [medley, edit, pt()]], [hbfs, [medley, edit]], [hbfs, [pt({ artistName: 'Pomplamoose' })]], [hbfs, [pt({ durationSec: 231 })]],
    [hbfs, [pt({ preview: null })]], [hbfs, []], [{ artist: 'Sigur Rós', title: 'Hoppípolla', durationSec: 268 }, [pt({ title: 'Hoppipolla', short: 'Hoppipolla', artistName: 'Sigur Ros', durationSec: 270 })]],
    [{ artist: 'AURORA feat. Somebody', title: 'Runaway', durationSec: 249 }, [pt({ title: 'Runaway', short: 'Runaway', artistName: 'AURORA', durationSec: 249 })]],
    [{ artist: 'Daft Punk', title: 'One More Time', durationSec: 320 }, [pt({ title: 'One More Time (Remastered)', short: 'One More Time', version: '(Remastered)', durationSec: 321 })]],
    [{ artist: 'Daft Punk', title: 'One More Time', durationSec: null }, [pt({ title: 'One More Time (Live)', short: 'One More Time', version: '(Live)' })]],
    [{ artist: 'Daft Punk', title: 'One More Time', durationSec: null }, [pt({ title: 'One More Time', short: 'One More Time' })]],
    [{ artist: 'Daft Punk', title: 'One More Time', durationSec: 100 }, [pt({ title: 'One More Time', short: 'One More Time', durationSec: null, version: 'x' }), pt({ id: 9, title: 'One More Time', short: 'One More Time', durationSec: 0 })]],
    [{ artist: '', title: 'x' }, [pt()]], [{ artist: 'x', title: '!!' }, [pt()]], [hbfs, [pt({ preview: '' }), pt({ id: 5, durationSec: 228 })]],
  ];
  const ADDRESSES = [
    PREVIEW, 'https://cdns-preview-d.dzcdn.net/stream/c-deda-10.mp3', null, '', 'http://cdnt-preview.dzcdn.net/a.mp3', 'https://cdn-images.dzcdn.net/a.jpg',
    'https://cdnt-preview.dzcdn.net.example.com/a.mp3', 'https://example.com/?https://cdnt-preview.dzcdn.net/a.mp3', 'file:///data/a.mp3',
    'HTTPS://CDN-PREVIEW-AB.DZCDN.NET/x', 'https://cdn-preview-abc.dzcdn.net/x', `https://cdn-preview.dzcdn.net/${'a'.repeat(1990)}`, `https://cdn-preview.dzcdn.net/${'a'.repeat(1960)}`,
    'https://cdnſ-preview.dzcdn.net/x',
  ];
  const BODIES = [
    built.related['7699874'], { error: { type: 'Exception', message: 'Quota limit exceeded', code: 4 } }, null, { data: [{ name: 'no id' }, { id: 3 }] },
    { data: [{ id: 1, title: 'A', duration: 200, artist: { id: 2, name: 'B' }, preview: PREVIEW }, { id: 3, title: 'C', artist: { name: 'D' }, preview: '' }, { id: 5, title: 'E' }] },
    { data: [{ id: 7, title: 'T', title_short: '', title_version: null, duration: 0, rank: 5, album: { title: '', cover_medium: null, cover: 'c' } }, { id: '8', title: 'S' }, { id: 9, title: '' }, { id: 10, title: 'U', album: { cover_medium: '', cover: 'c' }, nb_fan: 12, name: 'N' }] },
    built.top['7699874'], { error: { code: 800 } }, undefined, { data: 'x' },
  ];
  const QUERIES = [['AURORA feat. Somebody', '  Runaway '], ['Daft Punk', 'One  More\tTime'], ['', ''], ['A, B', 'x'.repeat(250)], ['A', '😀'.repeat(120)]];
  const SHOP_SONG_IDS = [...shopIds.filter((id) => id > 0 && Number.isInteger(id)).map(songs.shopSongId), '0f8fad5b-d9cb-469f-a165-70867728950e', 'dee2e500-0000-4000-8000-00000000zzzz', 'dee2e500-0000-4000-8000-000000000000', 'dee2e500-0000-4000-8000-', 'dee2e500-0000-4000-8000-0000000000FF', 'dee2e500-0000-4000-8000-1000000000000'];
  write('foundation-songs.json', {
    shopTakes: SHOP_TRACKS.map((one) => [one, songs.shopTake(one)]),
    hers,
    shopSongs: [[hers, []], [[...hers, ...hers], [variants.looseSongKey({ title: 'RUNAWAY (2016 Remaster)', artist: 'Aurora' })]]].map(([list, owned]) => ({ tracks: list === hers ? 'hers' : 'twice', owned, songs: songs.shopSongs(list, AURORA, new Set(owned)).map((one) => list.indexOf(one)) })),
    stretches: stretchCases,
    more: ['known', 'any', 'deep'].map((popularity) => [popularity, songs.moreSongs(Array.from({ length: 30 }, (_, index) => index), popularity)]),
    offers: offerCases.map(([list, artist, owned, familiar, popularity]) => ({ tracks: list === hers ? 'hers' : list === eight ? 'eight' : 'twice', artist, owned, familiar, popularity, offers: songs.shopOffers(list, artist, new Set(owned), familiar, popularity) })),
    eight,
    shopIds: shopIds.map((id) => [id, songs.shopSongId(id)]),
    isShop: [songs.shopSongId(1), '1c4dc3c8-2a89-425b-90ab-52b6a785d503', ''].map((id) => [id, songs.isShopSong(id)]),
    issued: ISSUED.map((body) => [body ?? null, Object.fromEntries(songs.readIssued(body))]),
    takes: TAKES.map(({ recording: one, issued }) => [one, issued, songs.recordingTake(one, ME, issued ?? undefined)]),
    details: entries(known),
    issuedBuilt: Object.fromEntries(issuedBuilt),
    listened: LISTENED.map(([rows, familiar, owned, popularity]) => ({
      rows, familiar, owned, popularity, offers: songs.listenedOffers(rows, rows === lint ? known : details, issuedBuilt, { mbid, name: 'AURORA' }, new Set(owned), familiar, popularity, (one) => (one.caaId ? `cover:${one.caaId}` : null)),
    })),
    artistMbid: mbid,
    artistNames: ['Florence + the Machine', 'blink‐182', 'Sigur Rós'].map((name) => [name, songs.artistName(name)]),
    artists: BODIES.map((body) => [body ?? null, deezer.readArtists(body)]),
    tracks: BODIES.map((body) => [body ?? null, deezer.readTracks(body)]),
    shopTrackOf: SHOP_SONG_IDS.map((id) => [id, preview.shopTrackOf(id)]),
    previewQueries: QUERIES.map(([artist, title]) => [artist, title, preview.previewQuery({ artist, title })]),
    picks: PICKS.map(([wanted, list]) => ({ song: wanted, tracks: list, picked: list.indexOf(preview.pickPreview(wanted, list)) })),
    addresses: ADDRESSES.map((address) => [address, preview.isPreviewAddress(address)]),
  }, 'data/discover', true);
}
