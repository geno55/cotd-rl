"""Generate Rust routines from the cotd disassembly (static translation; nothing is interpreted at run time).

usage: python -I tools/gen_rust.py [--out .game_data/gen/game.rs]

Each routine (JSR target, RTS-dispatch target, NMI, RESET, trampoline stub) becomes
`fn f_<bank>_<ADDR>(c: &mut Machine)`. Its body is a loop over basic blocks keyed by
(c.bank, pc), so code that switches PRG banks mid-routine (the cross-bank trampolines) runs the
right bytes. Every instruction is translated to Rust with its exact base cycle count (plus page
crossings and taken branches at run time).

Special cases
  * JSR: pushes the return address like the CPU, calls the target's function for the bank mapped
    at that moment, then checks that the callee's RTS popped exactly that address (otherwise the
    routine plays stack tricks the translation does not model: c.fault is set).
  * RTS preceded in its block by two PHA (RTS dispatch): the popped address + 1 is dispatched to the
    function with that entry (tail call), then the routine returns.
  * Spin loops on $2002 (`LDA $2002 / AND #m / Bxx self`, `LDA|BIT $2002 / BPL|BMI self`) call
    Machine::spin2002, which advances time in whole loop iterations.
  * The main loop's idle spin at $8175 (`LDA $71 / BEQ $8175`) returns to the caller (Sim::step).
  * Main-thread routines (reachable from RESET) poll for NMIs before every instruction.
  * Generated code never reads ROM opcodes; ROM reads by the routines (tables) go through c.rom().
"""
import argparse
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import disasm  # noqa: E402

IDLE_PC = 0x8175
SWITCH_SUBS = {0x809D, 0x807B, 0x80A7, 0x8085}   # routines that change the PRG bank
READ_OPS = {'LDA', 'LDX', 'LDY', 'ORA', 'AND', 'EOR', 'ADC', 'SBC', 'CMP', 'CPX', 'CPY', 'BIT'}
RMW_OPS = {'ASL', 'LSR', 'ROL', 'ROR', 'INC', 'DEC'}
BRANCH = {'BPL': '!c.fn_', 'BMI': 'c.fn_', 'BVC': '!c.fv', 'BVS': 'c.fv',
          'BCC': '!c.fc', 'BCS': 'c.fc', 'BNE': '!c.fz', 'BEQ': 'c.fz'}


def base_cycles(name, mode):
    if name in BRANCH:
        return 2
    if name == 'JSR' or name == 'RTS' or name == 'RTI':
        return 6
    if name == 'JMP':
        return 3 if mode == 'abs' else 5
    if name in ('PHA', 'PHP'):
        return 3
    if name in ('PLA', 'PLP'):
        return 4
    if name == 'BRK':
        return 7
    if mode in ('imp', 'acc', 'imm'):
        return 2
    if name in RMW_OPS:
        return {'zp': 5, 'zpx': 6, 'abs': 6, 'abx': 7}[mode]
    if name in ('STA', 'STX', 'STY'):
        return {'zp': 3, 'zpx': 4, 'zpy': 4, 'abs': 4, 'abx': 5, 'aby': 5, 'izx': 6, 'izy': 6}[mode]
    return {'zp': 3, 'zpx': 4, 'zpy': 4, 'abs': 4, 'abx': 4, 'aby': 4, 'izx': 6, 'izy': 5}[mode]


def build_banks():
    hdr, banks, chr_ = disasm.load_rom(os.path.join(ROOT, '.game_data', 'rom', 'cotd.nes'))
    cdl = open(os.path.join(ROOT, '.game_data', 'cdl', 'merged.cdl'), 'rb').read()
    return [disasm.analyse(i, data, cdl[i * 0x8000:(i + 1) * 0x8000]) for i, data in enumerate(banks)]


def addr_expr(mode, val):
    """Rust expression for the effective address (u16), and whether it may cross a page."""
    if mode == 'zp':
        return '0x%04Xu16' % val, False
    if mode == 'zpx':
        return '(0x%02Xu8.wrapping_add(c.x) as u16)' % val, False
    if mode == 'zpy':
        return '(0x%02Xu8.wrapping_add(c.y) as u16)' % val, False
    if mode == 'abs':
        return '0x%04Xu16' % val, False
    if mode == 'abx':
        return '0x%04Xu16.wrapping_add(c.x as u16)' % val, True
    if mode == 'aby':
        return '0x%04Xu16.wrapping_add(c.y as u16)' % val, True
    if mode == 'izx':
        return ('{ let p = 0x%02Xu8.wrapping_add(c.x); (c.ram[p as usize] as u16) | (c.ram[p.wrapping_add(1) as usize] as u16) << 8 }'
                % val), False
    if mode == 'izy':
        return ('(c.ram[0x%02X] as u16 | (c.ram[0x%02X] as u16) << 8).wrapping_add(c.y as u16)'
                % (val, (val + 1) & 0xFF)), True
    raise ValueError(mode)


def read_expr(mode, val):
    if mode == 'imm':
        return '0x%02Xu8' % val, ''
    if mode == 'zp':
        return 'c.ram[0x%02X]' % val, ''
    if mode == 'zpx':
        return 'c.ram[0x%02Xu8.wrapping_add(c.x) as usize]' % val, ''
    if mode == 'zpy':
        return 'c.ram[0x%02Xu8.wrapping_add(c.y) as usize]' % val, ''
    if mode == 'abs':
        if val < 0x2000:
            return 'c.ram[0x%03X]' % (val & 0x7FF), ''
        if val >= 0x8000:
            return 'c.rom(0x%04X)' % val, ''
        return 'c.rd(0x%04X)' % val, ''
    ea, cross = addr_expr(mode, val)
    pre = 'let ea: u16 = %s; ' % ea
    if mode in ('abx', 'aby'):
        pre += 'if (ea & 0xFF00) != 0x%04X {{ c.cyc += 1; }} ' % (val & 0xFF00)
        if val + 0xFF < 0x1F00:
            return 'c.ram[(ea & 0x7FF) as usize]', pre
        if val >= 0x8000 and val + 0xFF <= 0xFFFF:
            return 'c.rom(ea)', pre
        return 'c.rd(ea)', pre
    if mode == 'izy':
        pre += 'if (ea & 0xFF00) != (ea.wrapping_sub(c.y as u16) & 0xFF00) { c.cyc += 1; } '
    return 'c.rd(ea)', pre


def write_stmt(mode, val, vexpr):
    if mode == 'zp':
        return 'c.ram[0x%02X] = %s;' % (val, vexpr)
    if mode == 'zpx':
        return 'c.ram[0x%02Xu8.wrapping_add(c.x) as usize] = %s;' % (val, vexpr)
    if mode == 'zpy':
        return 'c.ram[0x%02Xu8.wrapping_add(c.y) as usize] = %s;' % (val, vexpr)
    if mode == 'abs':
        if val < 0x2000:
            return 'c.ram[0x%03X] = %s;' % (val & 0x7FF, vexpr)
        return 'c.wr(0x%04X, %s);' % (val, vexpr)
    ea, _ = addr_expr(mode, val)
    if mode in ('abx', 'aby') and val + 0xFF < 0x1F00:
        return '{ let ea: u16 = %s; c.ram[(ea & 0x7FF) as usize] = %s; }' % (ea, vexpr)
    return '{ let ea: u16 = %s; let v = %s; c.wr(ea, v); }' % (ea, vexpr)


def is_hw_write(mode, val):
    """A store that may hit the mapper register (bank switch) or PPU control (NMI enable)."""
    if mode in ('zp', 'zpx', 'zpy'):
        return False
    if mode == 'abs':
        return 0x2000 <= val < 0x6000
    if mode in ('abx', 'aby'):
        return val < 0x6000 and val + 0xFF >= 0x2000
    return True  # indirect: unknown target


def translate(name, mode, ln, val, pc):
    """Rust statements for one non-control-flow instruction (cycles added by the caller)."""
    if name in ('LDA', 'LDX', 'LDY'):
        r = name[2].lower()
        e, pre = read_expr(mode, val)
        return '%s{ let v = %s; c.%s = v; c.nz(v); }' % (pre, e, r)
    if name in ('STA', 'STX', 'STY'):
        return write_stmt(mode, val, 'c.%s' % name[2].lower())
    if name in ('ORA', 'AND', 'EOR'):
        op = {'ORA': '|', 'AND': '&', 'EOR': '^'}[name]
        e, pre = read_expr(mode, val)
        return '%s{ let v = %s; c.a = c.a %s v; let a = c.a; c.nz(a); }' % (pre, e, op)
    if name in ('ADC', 'SBC'):
        e, pre = read_expr(mode, val)
        return '%s{ let v = %s; c.%s(v); }' % (pre, e, name.lower())
    if name in ('CMP', 'CPX', 'CPY'):
        r = {'CMP': 'a', 'CPX': 'x', 'CPY': 'y'}[name]
        e, pre = read_expr(mode, val)
        return '%s{ let v = %s; let r = c.%s; c.cmp(r, v); }' % (pre, e, r)
    if name == 'BIT':
        e, pre = read_expr(mode, val)
        return '%s{ let v = %s; c.bit(v); }' % (pre, e)
    if name in RMW_OPS:
        if mode == 'acc':
            f = {'ASL': 'c.asl(a)', 'LSR': 'c.lsr(a)', 'ROL': 'c.rol(a)', 'ROR': 'c.ror(a)'}[name]
            return '{ let a = c.a; c.a = %s; }' % f
        e, pre = read_expr(mode, val)
        if name == 'INC':
            f = '{ let r = v.wrapping_add(1); c.nz(r); r }'
        elif name == 'DEC':
            f = '{ let r = v.wrapping_sub(1); c.nz(r); r }'
        else:
            f = 'c.%s(v)' % name.lower()
        # page-cross penalty does not apply to RMW: strip it
        pre = pre.split('if (ea')[0]
        return '%s{ let v = %s; let r = %s; %s }' % (pre, e, f, write_stmt(mode, val, 'r'))
    simple = {
        'TAX': '{ let v = c.a; c.x = v; c.nz(v); }', 'TAY': '{ let v = c.a; c.y = v; c.nz(v); }',
        'TXA': '{ let v = c.x; c.a = v; c.nz(v); }', 'TYA': '{ let v = c.y; c.a = v; c.nz(v); }',
        'TSX': '{ let v = c.sp; c.x = v; c.nz(v); }', 'TXS': 'c.sp = c.x;',
        'INX': '{ let v = c.x.wrapping_add(1); c.x = v; c.nz(v); }',
        'INY': '{ let v = c.y.wrapping_add(1); c.y = v; c.nz(v); }',
        'DEX': '{ let v = c.x.wrapping_sub(1); c.x = v; c.nz(v); }',
        'DEY': '{ let v = c.y.wrapping_sub(1); c.y = v; c.nz(v); }',
        'CLC': 'c.fc = false;', 'SEC': 'c.fc = true;', 'CLI': 'c.fi = false;', 'SEI': 'c.fi = true;',
        'CLV': 'c.fv = false;', 'CLD': 'c.fd = false;', 'SED': 'c.fd = true;', 'NOP': '',
        'PHA': '{ let v = c.a; c.push(v); }', 'PHP': '{ let p = c.get_p(true); c.push(p); }',
        'PLA': '{ let v = c.pop(); c.a = v; c.nz(v); }', 'PLP': '{ let p = c.pop(); c.set_p(p); }',
    }
    if name in simple:
        return simple[name]
    raise ValueError('untranslated %s %s at %04X' % (name, mode, pc))


class Gen:
    def __init__(self, banks):
        self.banks = banks
        self.funcs = {}       # (bank, entry) -> name
        self.main_funcs = set()
        self.lines = []
        self.missing = []

    def has(self, b, pc):
        return pc in self.banks[b].all_insn

    def entries(self):
        ent = set()
        for b, bk in enumerate(self.banks):
            for pc, (name, mode, ln, val) in bk.all_insn.items():
                if name == 'JSR':
                    for tb in self.target_banks(b, pc, val):
                        ent.add((tb, val))
            for t, ents in bk.tables:
                for e in ents:
                    ent.add((b, e))
            ent.add((b, bk.data[0x7FFA] | bk.data[0x7FFB] << 8))
            ent.add((b, bk.data[0x7FFC] | bk.data[0x7FFD] << 8))
        return {e for e in ent if self.has(*e)}

    def target_banks(self, b, pc, target):
        """Banks a JSR at (b, pc) to target can land in."""
        if 0x8000 <= target < 0x80C0:
            return [0, 1]
        # a JSR right after a bank switch runs in the other bank's copy of the stub
        return [b]

    def blocks_of(self, b0, entry):
        """Basic blocks (bank, pc) -> list of pcs, for the routine starting at (b0, entry)."""
        todo = [(b0, entry)]
        reach = []
        seen = set()
        leaders = {(b0, entry)}
        while todo:
            b, pc = todo.pop()
            if (b, pc) in seen:
                continue
            seen.add((b, pc))
            if not self.has(b, pc):
                self.missing.append((b, pc, entry))
                continue
            reach.append((b, pc))
            name, mode, ln, val = self.banks[b].all_insn[pc]
            nxt = pc + ln
            if pc == IDLE_PC:
                continue
            if name in BRANCH:
                t = disasm.target_of(name, mode, pc, val)
                todo += [(b, t), (b, nxt)]
                leaders.update([(b, t), (b, nxt)])
            elif name == 'JMP':
                if mode == 'abs':
                    todo.append((b, val))
                    leaders.add((b, val))
            elif name in ('RTS', 'RTI', 'BRK'):
                pass
            elif name == 'JSR':
                cont = [(bb, nxt) for bb in ((0, 1) if val in SWITCH_SUBS or 0x8000 <= nxt < 0x80C0 else (b,))
                        if self.has(bb, nxt)]
                if not cont:
                    cont = [(b, nxt)]
                todo += cont
                leaders.update(cont)
            elif name in ('STA', 'STX', 'STY') and is_hw_write(mode, val):
                cont = [(bb, nxt) for bb in (0, 1) if self.has(bb, nxt)] or [(b, nxt)]
                todo += cont
                leaders.update(cont)
            else:
                todo.append((b, nxt))
        # split into blocks at leaders
        blocks = {}
        rset = set(reach)
        for (b, pc) in sorted(rset):
            if (b, pc) not in leaders:
                continue
            seq = []
            p = pc
            while True:
                seq.append(p)
                name, mode, ln, val = self.banks[b].all_insn[p]
                if name in BRANCH or name in ('JMP', 'RTS', 'RTI', 'BRK', 'JSR') or p == IDLE_PC:
                    break
                if name in ('STA', 'STX', 'STY') and is_hw_write(mode, val):
                    break
                q = p + ln
                if (b, q) in leaders or (b, q) not in rset:
                    break
                p = q
            blocks[(b, pc)] = seq
        return blocks

    def fname(self, b, pc):
        return 'f_%d_%04X' % (b, pc)

    def call_expr(self, b, pc, target):
        """Statements for a JSR at (b, pc)."""
        ret = (pc + 2) & 0xFFFF
        opts = [tb for tb in (0, 1) if (tb, target) in self.funcs]
        if not opts:
            return 'c.set_fault(format!("JSR to unknown routine %04X from %d:%04X")); return;' % (target, b, pc)
        arms = ' '.join('%d => %s(c),' % (tb, self.fname(tb, target)) for tb in opts)
        call = ('c.push16(0x%04X); let sp0 = c.sp.wrapping_add(2); match c.bank { %s _ => { c.set_fault(format!("JSR %04X in bank {} from %d:%04X", c.bank)); return; } } '
                'if c.fault.is_some() { return; } ' % (ret, arms, target, b, pc))
        # RTS used as a jump (pushed address popped by an RTS in a later block): the callee
        # returned with our return address still on the stack; continue at the popped target.
        rts_jump = ('while c.sp == sp0.wrapping_sub(2) && c.ret_addr != 0x%04X { let t = c.ret_addr.wrapping_add(1); '
                    'dispatch(c, t); if c.fault.is_some() { return; } } ' % ret)
        check = ('if c.sp != sp0 || c.ret_addr != 0x%04X { c.set_fault(format!("stack trick after JSR %04X at %d:%04X: sp {:02X} ret {:04X}", c.sp, c.ret_addr)); return; }'
                 % (ret, target, b, pc))
        return call + rts_jump + check

    def dispatch_fn(self):
        arms = []
        for (b, e), n in sorted(self.funcs.items()):
            arms.append('        (%d, 0x%04X) => %s(c),' % (b, e, n))
        return ('pub fn dispatch(c: &mut Machine, t: u16) {\n    match (c.bank, t) {\n' + '\n'.join(arms) +
                '\n        (b, t) => c.set_fault(format!("RTS dispatch to unknown routine {}:{:04X}", b, t)),\n    }\n}\n')

    def spin(self, b, seq):
        """Recognise a $2002 spin loop block; returns Rust or None."""
        ins = [self.banks[b].all_insn[p] for p in seq]
        names = [i[0] for i in ins]
        start = seq[0]
        last = ins[-1]
        if last[0] not in BRANCH or disasm.target_of(last[0], last[1], seq[-1], last[3]) != start:
            return None
        first = ins[0]
        if first[1] != 'abs' or first[3] not in (0x2002, 0x2002 | 0x08) or first[0] not in ('LDA', 'BIT'):
            return None
        if names == ['LDA', 'AND', last[0]] and last[0] in ('BNE', 'BEQ') and ins[1][1] == 'imm':
            mask = ins[1][3]
            exit_nonzero = last[0] == 'BEQ'      # BEQ loops while zero: exits when nonzero
            return ('{ let v = c.spin2002(0x%02X, %s, 4, 2); let a = v & 0x%02X; c.a = a; c.nz(a); }'
                    % (mask, 'true' if exit_nonzero else 'false', mask))
        if len(names) == 2 and last[0] in ('BPL', 'BMI'):
            exit_set = last[0] == 'BPL'          # BPL loops while bit7 clear: exits when set
            post = '{ c.a = v; c.nz(v); }' if first[0] == 'LDA' else '{ c.bit(v); }'
            return '{ let v = c.spin2002(0x80, %s, 4, 0); %s }' % ('true' if exit_set else 'false', post)
        return None

    def gen_func(self, b0, entry, main):
        blocks = self.blocks_of(b0, entry)
        nm = self.fname(b0, entry)
        L = ['#[allow(unused_mut, unused_variables, unreachable_code, clippy::all)]',
             'pub fn %s(c: &mut Machine) {' % nm,
             '    if c.tracing { c.trace_call(%d, 0x%04X); }' % (b0, entry),
             '    let mut pc: u16 = 0x%04X;' % entry, '    loop {', '        match (c.bank, pc) {']
        for (b, pc), seq in sorted(blocks.items()):
            body = []
            sp = self.spin(b, seq)
            ins = [self.banks[b].all_insn[p] for p in seq]
            lastpc = seq[-1]
            name, mode, ln, val = ins[-1]
            if sp is not None:
                body.append(sp)
                nxt = lastpc + ln
                body.append('pc = 0x%04X; continue;' % nxt)
                L.append('            (%d, 0x%04X) => { %s }' % (b, pc, ' '.join(body)))
                continue
            pha_count = 0
            for p, (n, m, l, v) in zip(seq, ins):
                cyc = base_cycles(n, m)
                body.append('if c.cyc >= c.nmi_at { c.poll_nmi(); }')
                if p == IDLE_PC:
                    body.append('c.cyc += %d; return;' % cyc)
                    break
                body.append('c.cyc += %d;' % cyc)
                if n in BRANCH:
                    t = disasm.target_of(n, m, p, v)
                    extra = 2 if (t & 0xFF00) != ((p + 2) & 0xFF00) else 1
                    body.append('if %s { c.cyc += %d; pc = 0x%04X; } else { pc = 0x%04X; } continue;'
                                % (BRANCH[n], extra, t, p + 2))
                elif n == 'JMP':
                    if m == 'abs':
                        body.append('pc = 0x%04X; continue;' % v)
                    else:
                        body.append('{ let lo = c.rd(0x%04X) as u16; let hi = c.rd(0x%04X) as u16; let t = hi << 8 | lo; dispatch(c, t); return; }'
                                    % (v, (v & 0xFF00) | ((v + 1) & 0xFF)))
                elif n == 'RTS':
                    if pha_count >= 2:
                        body.append('{ let t = c.pop16().wrapping_add(1); dispatch(c, t); return; }')
                    else:
                        body.append('c.ret_addr = c.pop16(); return;')
                elif n == 'RTI':
                    body.append('{ let p = c.pop(); c.set_p(p); c.ret_addr = c.pop16(); return; }')
                elif n == 'BRK':
                    body.append('c.set_fault(format!("BRK at %d:%04X")); return;' % (b, p))
                elif n == 'JSR':
                    body.append(self.call_expr(b, p, v))
                    body.append('pc = 0x%04X; continue;' % (p + 3))
                else:
                    body.append(translate(n, m, l, v, p))
                    if n == 'PHA':
                        pha_count += 1
                    if n in ('PLA', 'PLP'):
                        pha_count = 0
                    if n in ('STA', 'STX', 'STY') and is_hw_write(m, v):
                        body.append('pc = 0x%04X; continue;' % (p + l))
            else:
                if name not in BRANCH and name not in ('JMP', 'RTS', 'RTI', 'BRK', 'JSR') and not (
                        name in ('STA', 'STX', 'STY') and is_hw_write(mode, val)):
                    body.append('pc = 0x%04X; continue;' % (lastpc + ln))
            L.append('            (%d, 0x%04X) => { %s }' % (b, pc, ' '.join(body)))
        L.append('            (b, p) => { c.set_fault(format!("%s: no block at {}:{:04X}", b, p)); return; }' % nm)
        L += ['        }', '    }', '}', '']
        return L

    def main_reachable(self, reset):
        """Routines reachable by JSR from RESET (main-thread context)."""
        seen = set()
        todo = [reset]
        while todo:
            f = todo.pop()
            if f in seen:
                continue
            seen.add(f)
            for (b, pc), seq in self.blocks_of(*f).items():
                for p in seq:
                    n, m, l, v = self.banks[b].all_insn[p]
                    if n == 'JSR':
                        for tb in (0, 1):
                            if (tb, v) in self.funcs:
                                todo.append((tb, v))
        return seen

    def run(self):
        for e in sorted(self.entries()):
            self.funcs[e] = self.fname(*e)
        # power-on runs bank 0's RESET (mapper register is 0); a soft reset (JMP $80BF) runs bank 1's
        reset0 = (0, self.banks[0].data[0x7FFC] | self.banks[0].data[0x7FFD] << 8)
        reset1 = (1, self.banks[1].data[0x7FFC] | self.banks[1].data[0x7FFD] << 8)
        nmi = (1, self.banks[1].data[0x7FFA] | self.banks[1].data[0x7FFB] << 8)
        self.main_funcs = self.main_reachable(reset0) | self.main_reachable(reset1)
        self.main_funcs.discard(nmi)
        out = ['// Generated by tools/gen_rust.py from the disassembly of the user\'s ROM. Do not edit.',
               '// Routines: %d. Main-thread routines (NMI polling): %d.' % (len(self.funcs), len(self.main_funcs)),
               'use crate::machine::Machine;', '',
               'pub const POWER_ON_RESET: fn(&mut Machine) = %s;' % self.fname(*reset0),
               'pub const SOFT_RESET: fn(&mut Machine) = %s;' % self.fname(*reset1),
               'pub const NMI: fn(&mut Machine) = %s;' % self.fname(*nmi), '']
        for e in sorted(self.funcs):
            out += self.gen_func(e[0], e[1], e in self.main_funcs)
        out.append(self.dispatch_fn())
        return '\n'.join(out) + '\n'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', default=os.path.join(ROOT, '.game_data', 'gen', 'game.rs'))
    a = ap.parse_args()
    g = Gen(build_banks())
    src = g.run()
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    open(a.out, 'w').write(src)
    miss = sorted(set(g.missing))
    print('routines %d, main-thread %d, lines %d' % (len(g.funcs), len(g.main_funcs), src.count('\n')))
    if miss:
        print('blocks reachable but not decoded (%d):' % len(miss),
              ' '.join('%d:%04X(from %04X)' % m for m in miss[:20]))


if __name__ == '__main__':
    main()
