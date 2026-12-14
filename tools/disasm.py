"""CDL-guided recursive-descent disassembler for the cotd ROM (mapper 147, two 32K PRG banks at $8000).

usage: python -I tools/disasm.py [--cdl FILE ...] [--out DIR] [--labels tools/labels.txt]

Inputs
  ROM          .game_data/rom/cotd.nes
  CDL files    Mesen code/data logs (one flag byte per PRG byte: 1 code, 2 data, 4 jump target,
               8 sub entry). Default: every out/*/prg.cdl plus .game_data/cdl/*.cdl.
               The merge is saved to .game_data/cdl/merged.cdl.
  labels       optional "BANK:ADDR name" lines (committed; our own names).

Method
  1. Seeds: RESET/NMI vectors of each bank, CDL jump targets / sub entries, and the first byte of
     every run of CDL code bytes (this catches code that continues after a bank switch).
  2. Recursive descent follows fall-through, branches, JSR and JMP abs within the same bank.
     Calls into $8000-$80BF (the cross-bank trampolines) are followed in the same bank only.
  3. A statically found block (not executed in any CDL) is rejected when it would decode an
     invalid opcode, overlap CDL data-only bytes, or overlap the middle of a known instruction.
  4. Every remaining byte is emitted as .byte, so the ca65 output always rebuilds the ROM.

Output (all under --out, default .game_data/asm, never committed)
  bank0.s, bank1.s   ca65 source (.org $8000); abs-mode operands below $100 use the a: prefix
  rebuild check      ca65/ld65 from $CC65_BIN (or PATH); prints MATCH or the first diff
  report.txt         coverage, indirect JMP sites, rejected blocks
"""
import argparse
import glob
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from opcodes import OPCODES  # noqa: E402

CC65 = os.environ.get('CC65_BIN', '')
BRANCHES = {'BPL', 'BMI', 'BVC', 'BVS', 'BCC', 'BCS', 'BNE', 'BEQ'}
ENDS = {'RTS', 'RTI', 'JMP', 'BRK'}


def load_rom(path):
    b = open(path, 'rb').read()
    hdr = b[:16]
    prg = b[16:16 + b[4] * 0x4000]
    chr_ = b[16 + len(prg):]
    return hdr, [prg[i:i + 0x8000] for i in range(0, len(prg), 0x8000)], chr_


def merged_cdl(paths, size):
    m = bytearray(size)
    for p in paths:
        d = open(p, 'rb').read()[:size]
        for i, v in enumerate(d):
            m[i] |= v
    return m


def decode(bank, pc):
    o = pc - 0x8000
    if o < 0 or o >= 0x8000:
        return None
    op = bank[o]
    if op not in OPCODES:
        return None
    name, mode, ln = OPCODES[op]
    if o + ln > 0x8000:
        return None
    raw = bank[o:o + ln]
    val = raw[1] if ln == 2 else (raw[1] | raw[2] << 8 if ln == 3 else None)
    return name, mode, ln, val


def target_of(name, mode, pc, val):
    if mode == 'rel':
        off = val - 256 if val >= 128 else val
        return (pc + 2 + off) & 0xFFFF
    if name in ('JSR', 'JMP') and mode == 'abs':
        return val
    return None


class Bank:
    def __init__(self, idx, data, cdl):
        self.idx, self.data, self.cdl = idx, data, cdl
        self.insn = {}          # pc -> (name, mode, ln, val)
        self.tables = []        # RTS dispatch tables (addr, [targets])
        self.alt = {}           # executed instructions overlapping primary ones (BIT-skip style tricks)
        self.owner = {}         # pc of every byte in an instruction -> instruction start
        self.labels = {}
        self.calls = set()
        self.indirect = []
        self.rejected = []

    def executed(self, pc):
        return bool(self.cdl[pc - 0x8000] & 1)

    def data_only(self, pc):
        f = self.cdl[pc - 0x8000]
        return bool(f & 2) and not f & 1

    def block(self, start, overlap=False):
        """Decode a straight-line block from start. Returns (list of (pc, insn, is_alt), successors) or None.

        With overlap=True (executed code only), an instruction that overlaps already decoded code is
        kept as an alternate decoding (is_alt) instead of rejecting the block.
        """
        out, succ = [], []
        pc = start
        while True:
            if pc in self.insn or pc in self.alt:
                break
            if overlap and not self.executed(pc):
                # phase 1 stops where execution never went (e.g. after a BNE used as an always-taken
                # branch); the fall-through is tried again statically in phase 2
                succ.append(pc)
                break
            d = decode(self.data, pc)
            if d is None:
                return None
            name, mode, ln, val = d
            clash = pc in self.owner
            for k in range(ln):
                q = pc + k
                if q > 0xFFFF or self.data_only(q):
                    return None
                if q in self.owner and (k or q in self.insn):
                    clash = True
            if clash and not overlap:
                return None
            out.append((pc, d, clash))
            t = target_of(name, mode, pc, val)
            if t is not None and 0x8000 <= t <= 0xFFFF:
                succ.append(t)
                if name == 'JSR':
                    self.calls.add(t)
            if name == 'JMP' and mode == 'ind':
                self.indirect.append(pc)
            if name in ENDS:
                break
            # `LDA/LDX/LDY #imm` (optionally followed by STA/STX/STY which leave Z unchanged)
            # then BNE (imm != 0) or BEQ (imm == 0) is an always-taken branch (e.g. 1:FD91, 1:E9F6)
            if name in ('BNE', 'BEQ') and len(out) >= 2:
                k = len(out) - 2
                while k > 0 and out[k][1][0] in ('STA', 'STX', 'STY'):
                    k -= 1
                pn, pm, _, pv = out[k][1]
                if pn in ('LDA', 'LDX', 'LDY') and pm == 'imm' and (pv != 0) == (name == 'BNE'):
                    break
            # Complementary branch pair (e.g. BCS then BCC at 1:EEF3/EEF5): one always takes,
            # so fall-through is unreachable and bytes after it are data/padding
            if name in BRANCHES and len(out) >= 2:
                pn = out[-2][1][0]
                if (pn, name) in (('BCS', 'BCC'), ('BCC', 'BCS'), ('BEQ', 'BNE'), ('BNE', 'BEQ'),
                                  ('BPL', 'BMI'), ('BMI', 'BPL'), ('BVC', 'BVS'), ('BVS', 'BVC')):
                    break
            pc += ln
            if pc > 0xFFFF:
                return None
        return out, succ

    def run(self, seeds):
        # phase 1: executed code only (CDL), overlaps kept as alternates
        # phase 2: static code reachable from it, never overlapping
        later = []
        for phase in (1, 2):
            todo = [s for s in (seeds if phase == 1 else later)]
            seen = set()
            while todo:
                pc = todo.pop()
                if pc in seen or pc in self.insn or pc in self.alt or not 0x8000 <= pc <= 0xFFFF:
                    continue
                seen.add(pc)
                if phase == 1 and not self.executed(pc):
                    later.append(pc)
                    continue
                r = self.block(pc, overlap=(phase == 1))
                if r is None:
                    self.rejected.append((pc, 'executed-but-undecodable' if self.executed(pc) else 'static'))
                    continue
                insns, succ = r
                if phase == 2 and any(d[0] == 'BRK' for _, d, _ in insns):
                    self.rejected.append((pc, 'static-brk'))
                    continue
                for p, d, is_alt in insns:
                    if is_alt:
                        self.alt[p] = d
                        continue
                    self.insn[p] = d
                    for k in range(d[2]):
                        self.owner[p + k] = p
                todo.extend(succ)


def find_rts_tables(bk, max_entries=64):
    """RTS dispatch: `lda T+1,r / pha / lda T,r / pha / rts`. Returns [(T, [targets])].

    Entries are read until one points outside $8000-$FFFF, at CDL data-only bytes, or the table runs
    into decoded code. Each entry is (target - 1).
    """
    pcs = sorted(bk.insn)
    found = []
    for i in range(len(pcs) - 4):
        seq = [bk.insn[p] for p in pcs[i:i + 5]]
        if [s[0] for s in seq] != ['LDA', 'PHA', 'LDA', 'PHA', 'RTS']:
            continue
        if seq[0][1] not in ('abx', 'aby') or seq[2][1] != seq[0][1] or seq[0][3] != seq[2][3] + 1:
            continue
        t = seq[2][3]
        ents = []
        for k in range(max_entries):
            a = t + 2 * k
            if a + 1 > 0xFFFF or a in bk.owner or (a + 1) in bk.owner:
                break
            w = bk.data[a - 0x8000] | bk.data[a + 1 - 0x8000] << 8
            tgt = w + 1
            if not 0x8000 <= tgt <= 0xFFFF or bk.data_only(tgt) or decode(bk.data, tgt) is None:
                break
            ents.append(tgt)
        found.append((t, ents))
        bk.tables.append((t, ents))
    return found


def analyse(i, data, cdl, names=None):
    """Full analysis of one bank: CDL seeds, recursive descent, RTS-dispatch fixpoint, dispatch tables."""
    bk = Bank(i, data, cdl)
    seeds = [data[0x7FFC] | data[0x7FFD] << 8, data[0x7FFA] | data[0x7FFB] << 8]
    for o in range(0x8000):
        f = bk.cdl[o]
        if f & 0x0C and f & 1:
            seeds.append(0x8000 + o)
        if f & 1 and (o == 0 or not bk.cdl[o - 1] & 1):
            seeds.append(0x8000 + o)
    seeds += [a for (b, a) in (names or {}) if b == i]
    # cross-bank trampolines ($8000-$809C, same layout in both banks: JSR $809D/$8085 first): a stub
    # runs its first JSR in one bank and continues in the other, so every stub is code in both banks
    # even where coverage only executed one copy
    for o in range(0, 0x9D - 2):
        if data[o] == 0x20 and data[o + 2] == 0x80 and data[o + 1] in (0x9D, 0x85):
            seeds.append(0x8000 + o)
    bk.run(seeds)
    # executed code reached only through RTS dispatch (pushed address - 1) or similar: seed the
    # first undecoded executed byte of each run and repeat until nothing changes
    while True:
        extra = [0x8000 + o for o in range(0x8000)
                 if bk.cdl[o] & 1 and (0x8000 + o) not in bk.owner and (0x8000 + o) not in bk.alt
                 and (o == 0 or (0x7FFF + o) in bk.owner or not bk.cdl[o - 1] & 1)]
        if not extra:
            break
        before = len(bk.owner) + len(bk.alt)
        bk.run(extra)
        if len(bk.owner) + len(bk.alt) == before:
            break
    for t, ents in find_rts_tables(bk):
        bk.run(ents)
    bk.all_insn = dict(bk.insn)
    bk.all_insn.update(bk.alt)
    return bk


def fmt_operand(name, mode, ln, val, pc, labels):
    def lab(a):
        return labels.get(a) or '$%04X' % a
    if mode == 'imp':
        return ''
    if mode == 'acc':
        return 'a'
    if mode == 'imm':
        return '#$%02X' % val
    if mode == 'rel':
        off = val - 256 if val >= 128 else val
        return lab((pc + 2 + off) & 0xFFFF)
    if mode in ('zp', 'zpx', 'zpy', 'izx', 'izy'):
        s = '$%02X' % val
        return {'zp': s, 'zpx': s + ',x', 'zpy': s + ',y', 'izx': '(%s,x)' % s, 'izy': '(%s),y' % s}[mode]
    s = lab(val) if val >= 0x8000 else ('a:$%04X' % val if val < 0x100 else '$%04X' % val)
    return {'abs': s, 'abx': s + ',x', 'aby': s + ',y', 'ind': '(%s)' % s}[mode]


def emit(bank, names):
    labels = {}
    for pc in bank.insn:
        if pc in bank.calls:
            labels[pc] = names.get((bank.idx, pc)) or 'sub_%X_%04X' % (bank.idx, pc)
    for pc in bank.insn:
        for (b, a), n in names.items():
            if b == bank.idx and a == pc:
                labels[pc] = n
    # branch/jump targets get local labels
    for pc, d in bank.insn.items():
        t = target_of(d[0], d[1], pc, d[3])
        if t is not None and t in bank.insn and t not in labels:
            labels[t] = 'L_%X_%04X' % (bank.idx, t)
    lines = ['; bank %d, generated by tools/disasm.py' % bank.idx, '.setcpu "6502"', '.org $8000', '']
    pc = 0x8000
    pending = []

    def flush():
        while pending:
            chunk = pending[:16]
            del pending[:16]
            lines.append('    .byte ' + ','.join('$%02X' % x for x in chunk))
    while pc <= 0xFFFF:
        if pc in bank.insn:
            flush()
            name, mode, ln, val = bank.insn[pc]
            if pc in labels:
                lines.append('%s:' % labels[pc])
            for q in range(pc + 1, pc + ln):
                if q in bank.alt:
                    an, am, al, av = bank.alt[q]
                    lines.append('    ; ALT %04X: %s %s  (overlapping entry, executed)'
                                 % (q, an.lower(), fmt_operand(an, am, al, av, q, labels)))
            opnd = fmt_operand(name, mode, ln, val, pc, labels)
            tag = '' if bank.executed(pc) else '  ; static'
            lines.append('    %-4s %-24s; %04X%s' % (name.lower(), opnd, pc, tag))
            pc += ln
        else:
            if pc in labels:
                flush()
                lines.append('%s:' % labels[pc])
            pending.append(bank.data[pc - 0x8000])
            if (pc + 1) in bank.insn or (pc + 1) % 16 == 0:
                flush()
            pc += 1
    flush()
    return '\n'.join(lines) + '\n', labels


def rebuild(outdir, hdr, chr_, rom_path):
    cfg = os.path.join(outdir, 'bank.cfg')
    with open(cfg, 'w') as f:
        f.write('MEMORY { PRG: start = $8000, size = $8000, fill = yes; }\nSEGMENTS { CODE: load = PRG; }\n')
    parts = [hdr]
    for i in (0, 1):
        s = os.path.join(outdir, 'bank%d.s' % i)
        o = os.path.join(outdir, 'bank%d.o' % i)
        b = os.path.join(outdir, 'bank%d.bin' % i)
        subprocess.run([CC65 + '/ca65.exe', s, '-o', o], check=True)
        subprocess.run([CC65 + '/ld65.exe', '-C', cfg, o, '-o', b], check=True)
        parts.append(open(b, 'rb').read())
    parts.append(chr_)
    built = b''.join(parts)
    orig = open(rom_path, 'rb').read()
    if built == orig:
        return 'MATCH: rebuilt ROM matches %d bytes byte for byte' % len(orig)
    for i, (a, b) in enumerate(zip(built, orig)):
        if a != b:
            return 'MISMATCH at file offset %X: %02X vs %02X (len %d vs %d)' % (i, a, b, len(built), len(orig))
    return 'MISMATCH: length %d vs %d' % (len(built), len(orig))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--rom', default=os.path.join(ROOT, '.game_data', 'rom', 'cotd.nes'))
    ap.add_argument('--cdl', nargs='*')
    ap.add_argument('--out', default=os.path.join(ROOT, '.game_data', 'asm'))
    ap.add_argument('--labels', default=os.path.join(HERE, 'labels.txt'))
    a = ap.parse_args()
    hdr, banks, chr_ = load_rom(a.rom)
    cdls = a.cdl or (glob.glob(os.path.join(ROOT, 'out', '*', 'prg.cdl'))
                     + glob.glob(os.path.join(ROOT, '.game_data', 'cdl', '*.cdl')))
    cdls = [c for c in cdls if not c.endswith('merged.cdl')]
    cdl = merged_cdl(cdls, 0x10000)
    os.makedirs(os.path.join(ROOT, '.game_data', 'cdl'), exist_ok=True)
    open(os.path.join(ROOT, '.game_data', 'cdl', 'merged.cdl'), 'wb').write(cdl)
    names = {}
    if os.path.exists(a.labels):
        for line in open(a.labels):
            line = line.split('#')[0].strip()
            if line:
                ba, n = line.split()
                b, ad = ba.split(':')
                names[(int(b), int(ad, 16))] = n
    os.makedirs(a.out, exist_ok=True)
    rep = ['cdl files: %d' % len(cdls)]
    for i, data in enumerate(banks):
        bk = analyse(i, data, cdl[i * 0x8000:(i + 1) * 0x8000], names)
        src, labels = emit(bk, names)
        open(os.path.join(a.out, 'bank%d.s' % i), 'w').write(src)
        code_bytes = len(bk.owner)
        exec_bytes = sum(1 for o in range(0x8000) if bk.cdl[o] & 1)
        static_bytes = sum(1 for p in bk.owner if not bk.executed(p))
        data_bytes = sum(1 for o in range(0x8000) if bk.cdl[o] & 2 and (0x8000 + o) not in bk.owner)
        unknown = 0x8000 - code_bytes - data_bytes
        missed = sum(1 for o in range(0x8000) if bk.cdl[o] & 1 and (0x8000 + o) not in bk.owner)
        rep.append('bank %d: code %d (executed %d, static %d), CDL code not decoded %d, data %d, unknown %d, '
                   'subs %d, indirect JMP at %s' % (i, code_bytes, exec_bytes, static_bytes, missed, data_bytes,
                                                     unknown, len(bk.calls),
                                                     ' '.join('%04X' % p for p in bk.indirect) or '-'))
        for t, ents in bk.tables:
            rep.append('  RTS table %04X: %d entries -> %s' % (t, len(ents), ' '.join('%04X' % e for e in ents)))
        ex = [r for r in bk.rejected if r[1] == 'executed-but-undecodable']
        if ex:
            rep.append('  executed but undecodable seeds: ' + ' '.join('%04X' % p for p, _ in ex[:30]))
        rep.append('  rejected static seeds: %d' % sum(1 for r in bk.rejected if r[1] != 'executed-but-undecodable'))
    rep.append(rebuild(a.out, hdr, chr_, a.rom))
    txt = '\n'.join(rep)
    open(os.path.join(a.out, 'report.txt'), 'w').write(txt + '\n')
    print(txt)


if __name__ == '__main__':
    main()
