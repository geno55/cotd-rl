"""Linear 6502 disassembly of one 32K PRG bank of the cotd ROM (mapper 147: 32K banks at $8000).

usage: python -I tools/dis.py BANK START [COUNT] [--rom PATH]
  BANK   0 or 1
  START  hex CPU address ($8000-$FFFF)
  COUNT  number of instructions (default 40)
Stops early at RTS/RTI/JMP when --stop is given.
"""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from opcodes import OPCODES  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_ROM = os.path.join(HERE, '..', '.game_data', 'rom', 'cotd.nes')


def load_prg(path):
    b = open(path, 'rb').read()
    prg = b[16:16 + b[4] * 0x4000]
    return [prg[i:i + 0x8000] for i in range(0, len(prg), 0x8000)]


def fmt(mode, op, pc, length):
    if mode == 'imp':
        return ''
    if mode == 'acc':
        return 'A'
    if mode == 'imm':
        return '#$%02X' % op
    if mode == 'rel':
        off = op - 256 if op >= 128 else op
        return '$%04X' % ((pc + 2 + off) & 0xFFFF)
    if mode in ('zp', 'zpx', 'zpy', 'izx', 'izy'):
        s = '$%02X' % op
        return {'zp': s, 'zpx': s + ',X', 'zpy': s + ',Y', 'izx': '(%s,X)' % s, 'izy': '(%s),Y' % s}[mode]
    s = '$%04X' % op
    return {'abs': s, 'abx': s + ',X', 'aby': s + ',Y', 'ind': '(%s)' % s}[mode]


def disasm(bank, start, count, stop=False):
    out = []
    pc = start
    for _ in range(count):
        o = pc - 0x8000
        if o < 0 or o >= 0x8000:
            break
        b = bank[o]
        if b not in OPCODES:
            out.append('%04X  %02X        .byte $%02X' % (pc, b, b))
            pc += 1
            continue
        name, mode, ln = OPCODES[b]
        raw = bank[o:o + ln]
        op = raw[1] if ln == 2 else (raw[1] | raw[2] << 8 if ln == 3 else 0)
        out.append('%04X  %-9s %s %s' % (pc, ' '.join('%02X' % x for x in raw), name, fmt(mode, op, pc, ln)))
        pc += ln
        if stop and name in ('RTS', 'RTI', 'JMP'):
            break
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('bank', type=int)
    ap.add_argument('start')
    ap.add_argument('count', type=int, nargs='?', default=40)
    ap.add_argument('--rom', default=DEFAULT_ROM)
    ap.add_argument('--stop', action='store_true')
    a = ap.parse_args()
    banks = load_prg(a.rom)
    print('\n'.join(disasm(banks[a.bank], int(a.start, 16), a.count, a.stop)))


if __name__ == '__main__':
    main()
