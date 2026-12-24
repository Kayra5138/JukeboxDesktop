// A playlist downloaded from YouTube made into a list (src/youtube/playlists.rs): what the
// phone's reconcilePlaylist (youtube/playlistSync.ts) makes of the cases of its own tests and a
// few more, for the desktop's to be held to.

export default async function (android, write) {
  const { reconcilePlaylist } = await import(`${android}/src/lib/youtube/playlistSync.ts`);
  const job = (id, trackId, status = 'done') => ({
    id, video: { id, title: id, url: '', channel: '', thumbnail: null, duration: null },
    trackId, status, format: 'mp3', folder: 'Music', progress: 100, error: null, described: false,
  });
  const cases = [];
  const ask = (name, items, current, jobs) => {
    const result = reconcilePlaylist(items, current, jobs);
    cases.push({ name, items, current, jobs, result });
    return result;
  };
  ask('in source order', [{ videoId: 'a' }, { videoId: 'b' }], [], [job('b', '2'), job('a', '1')]);
  const late = ask('late, first part', [{ videoId: 'a' }, { videoId: 'b' }], [], [job('a', null, 'downloading'), job('b', '2')]);
  ask('late, before what came', late.receipts, late.order, [job('a', '1'), job('b', '2')]);
  const once = ask('once', [{ videoId: 'a' }], [], [job('a', '1')]);
  ask('read again', once.receipts, once.order, [job('a', '1')]);
  ask('taken out stays out', once.receipts, [], [job('a', '1')]);
  const failed = ask('failed waits', [{ videoId: 'a' }, { videoId: 'b' }], ['manual', '1'], [job('a', '1'), job('b', null, 'failed')]);
  ask('retried comes', failed.receipts, failed.order, [job('a', '1'), job('b', '2')]);
  ask('middle one late', [{ videoId: 'a' }, { videoId: 'b', trackId: null }, { videoId: 'c', trackId: '3' }].map((i) => (i.trackId == null ? { videoId: i.videoId } : i)), ['3'], [job('a', '1'), job('b', '2'), job('c', '3')]);
  ask('another file now', [{ videoId: 'a', trackId: '1' }], ['1'], [job('a', '9')]);
  ask('nothing in', [{ videoId: 'a' }], ['x'], []);
  write('playlists.json', { reconcile: cases }, 'data/discover');
}
