"""Align a sim call trace (parity --trace, "<cyc> <addr>") with an oracle routine-entry trace
(oracle/trace_window.lua, "<cyc> <addr>" plus NMI/RTI markers). The oracle logs every execution of a
routine's first address (loop back-edges too), so sim calls are matched as a subsequence. Prints the
cycle drift (sim - oracle) where it changes and the first sim call with no match nearby.

usage: python tools/trace_align.py ORACLE_TRACE SIM_TRACE [--look 12]
"""
import sys


def load(p, keep_markers=False):
    out = []
    for line in open(p):
        f = line.split()
        if len(f) < 2:
            continue
        if f[1] in ('NMI', 'RTI'):
            if keep_markers:
                out.append((int(f[0]), ' '.join(f[1:])))
            continue
        out.append((int(f[0]), f[1]))
    return out


def main():
    a = sys.argv[1:]
    look = int(a[a.index('--look') + 1]) if '--look' in a else 12
    o_all = load(a[0], keep_markers=True)
    o = [e for e in o_all if not e[1].startswith(('NMI', 'RTI'))]
    s = load(a[1])
    j = 0
    last_d = None
    for i, (sc, sa) in enumerate(s):
        k = j
        while k < len(o) and k < j + look and o[k][1] != sa:
            k += 1
        if k >= len(o) or o[k][1] != sa:
            print('UNMATCHED sim call %d: %s at cyc %d (drift %s)' % (i, sa, sc, last_d))
            print('  oracle next:', ' '.join('%s@%d' % (x[1], x[0]) for x in o[j:j + look]))
            print('  sim next:   ', ' '.join('%s@%d' % (x[1], x[0]) for x in s[i:i + look]))
            marks = [m for m in o_all if m[1].startswith(('NMI', 'RTI')) and abs(m[0] - sc) < 40000]
            print('  oracle markers near:', marks)
            return
        d = sc - o[k][0]
        if last_d is None or d != last_d:
            print('call %5d %s cyc %d drift %+d' % (i, sa, sc, d))
            last_d = d
        j = k + 1
    print('all %d sim calls matched' % len(s))


if __name__ == '__main__':
    main()
