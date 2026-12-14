"""Summarise arch5_census_s*/slots.tsv: per kind, which actions ($03B7) occur, at what |dx|,|dy| they start,
how long they last, and which actions are running when the player loses HP ($56 drops)."""
import collections, glob, os
root = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), 'out')
for d in sorted(glob.glob(os.path.join(root, 'arch5_census_s*'))):
    rows = [l.split('\t') for l in open(os.path.join(d, 'slots.tsv')).read().splitlines()]
    hdr = rows[0]; rows = [dict(zip(hdr, map(int, r))) for r in rows[1:]]
    print('=====', os.path.basename(d), 'rows', len(rows))
    bykind = collections.defaultdict(collections.Counter)
    starts = collections.defaultdict(list)
    last = {}
    byt = collections.defaultdict(list)
    for r in rows:
        byt[r['t']].append(r)
        k = r['kind']; a = r['act']
        bykind[k][a] += 1
        prev = last.get(r['x'])
        if prev is not None and prev['act'] != a and a != 0 and prev['t'] == r['t'] - 1:
            starts[(k, a)].append((abs(r['ex'] - r['px']), abs(r['ey'] - r['py'])))
        last[r['x']] = r
    for k in sorted(bykind):
        print(' kind %2d actions(frames): %s' % (k, ' '.join('%02X:%d' % (a, c) for a, c in sorted(bykind[k].items()))))
    for (k, a), v in sorted(starts.items()):
        dx = sorted(x for x, _ in v); dy = sorted(y for _, y in v)
        print('   start kind %2d act %02X n=%3d |dx| med %3d [%3d..%3d] |dy| med %3d' % (k, a, len(v), dx[len(dx) // 2], dx[0], dx[-1], dy[len(dy) // 2]))
    # HP drops
    ts = sorted(byt)
    hp_prev = None; blame = collections.Counter()
    for t in ts:
        hp = byt[t][0]['php']
        if hp_prev is not None and hp < hp_prev:
            acts = ['k%d:%02X' % (r['kind'], r['act']) for r in byt[t] if r['act'] not in (0,)]
            near = min(byt[t], key=lambda r: abs(r['ex'] - r['px']) + abs(r['ey'] - r['py']))
            blame['near k%d act %02X' % (near['kind'], near['act'])] += 1
        hp_prev = hp
    print('  player HP drops attributed to nearest enemy:', dict(blame))
