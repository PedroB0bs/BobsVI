//! tools/live_prompt_glyphs.py: the button prompt movie that follows the device in use during play, a pad set and
//! the keyboard set in one movie, and a few lines of ActionScript that show the one the runtime asks for.
//!
//! Each `Main_Button_<N>` sprite places one invisible rectangle of the Xbox glyph's bounds, the keyboard picture
//! (`pc`), then the PlayStation picture (`ps`) on top, its first piece named `p`. The title's own ActionScript block
//! is kept and extended: five static `Number` slots on `Main` (`lnLo`, `lnFamily`, `lnHi`, `lnMade`, `lnShown`),
//! four static methods that show one set or the other, and a call to `Main.lnInit(this)` in each symbol class's
//! constructor. The runtime (leonida-hle, `modules/glyphs.rs` and `glyphs/live.rs`) finds `lnLo, lnFamily, lnHi` in
//! the title's memory by the sentinels, which `Main`'s static initialiser makes from their halves, so they are
//! never in the file.

use std::collections::HashMap;
use std::path::Path;

use crate::abc::{self, Abc, Body, Trait};
use crate::args::{Opt, Parser};
use crate::error::{self, Error, Result, value};
use crate::pc::{self, GlyphSet};
use crate::ps::{self, Tag};
use crate::swf::{self, Bits, Item, Movie};
use crate::out;

pub const MOVIE_SIZE: usize = 28148;

// The bits of the three doubles; glyphs.rs has the same numbers.
/// "LEONIDA1".
pub const SENTINEL_LOW: u64 = 0x4C45_4F4E_4944_4131;
/// "LEONIDA2".
pub const SENTINEL_HIGH: u64 = 0x4C45_4F4E_4944_4132;
/// "LEONIDAF": `lnFamily`'s default in the file, which the runtime replaces with the family in use.
pub const FAMILY_UNSET: u64 = 0x4C45_4F4E_4944_4146;
/// `Family::KeyboardMouse`.
pub const KEYBOARD: i64 = 2;

pub const MAIN: &str = "platform_xbsx.input_icons:Main";
pub const ASSET: &str = "mx.core:SpriteAsset";
pub const BUTTON: &str = "platform_xbsx.input_icons:Main_Button_";
/// The name of the first pad piece in each sprite (drawn over the keyboard pieces).
pub const FIRST_PAD: &str = "p";

/// The title's symbol class constructor: getlocal0, pushscope, getlocal0, constructsuper 0, returnvoid.
pub const PLAIN_CONSTRUCTOR: [u8; 6] = [0xD0, 0x30, 0xD0, 0x49, 0x00, 0x47];

// ---------------------------------------------------------------- AVM2 instructions used here

const GETLOCAL0: u8 = 0xD0;
const GETLOCAL1: u8 = 0xD1;
const GETLOCAL2: u8 = 0xD2;
const GETLOCAL3: u8 = 0xD3;
const SETLOCAL2: u8 = 0xD6;
const SETLOCAL3: u8 = 0xD7;
const GETLOCAL: u8 = 0x62;
const SETLOCAL: u8 = 0x63;
const INCLOCAL_I: u8 = 0xC2;
const PUSHSCOPE: u8 = 0x30;
const CONSTRUCTSUPER: u8 = 0x49;
const RETURNVOID: u8 = 0x47;
const POP: u8 = 0x29;
const LABEL: u8 = 0x09;
const GETLEX: u8 = 0x60;
const GETPROPERTY: u8 = 0x66;
const SETPROPERTY: u8 = 0x61;
const CALLPROPERTY: u8 = 0x46;
const CALLPROPVOID: u8 = 0x4F;
const PUSHBYTE: u8 = 0x24;
const PUSHSTRING: u8 = 0x2C;
const EQUALS: u8 = 0xAB;
const GREATEREQUALS: u8 = 0xB0;
const NOT: u8 = 0x96;
const PUSHDOUBLE: u8 = 0x2F;
const MULTIPLY: u8 = 0xA2;
const INCREMENT: u8 = 0x91;
const JUMP: u8 = 0x10;
const IFTRUE: u8 = 0x11;
const IFFALSE: u8 = 0x12;
const IFEQ: u8 = 0x13;
const IFNE: u8 = 0x14;
const IFLT: u8 = 0x15;

/// An instruction's operands ("u" a u30, "b" a byte, "s" an s24 branch offset), its stack change (None when it
/// depends on an argument count) and its scope change.
fn ops(opcode: u8) -> Option<(&'static str, Option<i64>, i64)> {
    Some(match opcode {
        GETLOCAL0 | GETLOCAL1 | GETLOCAL2 | GETLOCAL3 => ("", Some(1), 0),
        SETLOCAL2 | SETLOCAL3 => ("", Some(-1), 0),
        GETLOCAL => ("u", Some(1), 0),
        SETLOCAL => ("u", Some(-1), 0),
        INCLOCAL_I => ("u", Some(0), 0),
        PUSHSCOPE => ("", Some(-1), 1),
        CONSTRUCTSUPER => ("u", None, 0),
        RETURNVOID | LABEL | NOT | INCREMENT => ("", Some(0), 0),
        POP | EQUALS | GREATEREQUALS | MULTIPLY => ("", Some(-1), 0),
        GETLEX => ("u", Some(1), 0),
        GETPROPERTY => ("u", Some(0), 0),
        SETPROPERTY => ("u", Some(-2), 0),
        CALLPROPERTY | CALLPROPVOID => ("uu", None, 0),
        PUSHBYTE => ("b", Some(1), 0),
        PUSHSTRING | PUSHDOUBLE => ("u", Some(1), 0),
        JUMP => ("s", Some(0), 0),
        IFTRUE | IFFALSE => ("s", Some(-1), 0),
        IFEQ | IFNE | IFLT => ("s", Some(-2), 0),
        _ => return None,
    })
}

/// No fall-through.
const ENDS: [u8; 2] = [RETURNVOID, JUMP];

/// Writes instructions; branches name labels, resolved by `code`.
#[derive(Default)]
struct Asm {
    out: Vec<u8>,
    labels: HashMap<&'static str, usize>,
    fixups: Vec<(usize, &'static str)>,
}

impl Asm {
    /// An instruction without operands.
    fn o(&mut self, opcode: u8) -> &mut Self {
        self.out.push(opcode);
        self
    }

    /// An instruction with a u30.
    fn u(&mut self, opcode: u8, v: u64) -> &mut Self {
        self.out.push(opcode);
        self.out.extend(abc::u30(v as i64));
        self
    }

    /// An instruction with two u30s.
    fn uu(&mut self, opcode: u8, a: u64, b: u64) -> &mut Self {
        self.u(opcode, a);
        self.out.extend(abc::u30(b as i64));
        self
    }

    /// An instruction with a byte.
    fn b(&mut self, opcode: u8, v: i64) -> &mut Self {
        self.out.push(opcode);
        self.out.push((v & 0xFF) as u8);
        self
    }

    /// A branch to a label.
    fn s(&mut self, opcode: u8, label: &'static str) -> &mut Self {
        self.out.push(opcode);
        self.fixups.push((self.out.len(), label));
        self.out.extend_from_slice(&[0; 3]);
        self
    }

    /// `name` is here; `mark` writes the `label` instruction a backward branch must land on.
    fn label(&mut self, name: &'static str, mark: bool) -> &mut Self {
        self.labels.insert(name, self.out.len());
        if mark {
            self.out.push(LABEL);
        }
        self
    }

    fn here(&self) -> u64 {
        self.out.len() as u64
    }

    fn code(&self) -> Result<Vec<u8>> {
        let mut out = self.out.clone();
        for &(at, name) in &self.fixups {
            let target = *self.labels.get(name).ok_or_else(|| Error::Other(format!("'{name}'")))?;
            let offset = target as i64 - (at as i64 + 3);
            out[at..at + 3].copy_from_slice(&(offset as i32).to_le_bytes()[..3]);
        }
        Ok(out)
    }
}

/// One instruction: (offset, opcode, operands, next offset).
type Step = (usize, u8, Vec<i64>, usize);

/// The instructions of a body's code; refuses one not in `ops`.
fn walk(code: &[u8]) -> Result<Vec<Step>> {
    let mut r = abc::Reader::new(code);
    let mut out = Vec::new();
    while r.at < code.len() {
        let at = r.at;
        let opcode = r.u8()?;
        let Some((kinds, _, _)) = ops(opcode) else {
            return Err(value(format!("instruction {opcode:#x} at {at} is not one this tool writes")));
        };
        let mut args = Vec::new();
        for kind in kinds.bytes() {
            args.push(match kind {
                b'u' => r.u30()? as i64,
                b'b' => i64::from(r.u8()?),
                _ => {
                    let raw = r.raw(3)?;
                    let fill = if raw[2] & 0x80 != 0 { 0xFF } else { 0 };
                    i64::from(i32::from_le_bytes([raw[0], raw[1], raw[2], fill]))
                }
            });
        }
        out.push((at, opcode, args, r.at));
    }
    Ok(out)
}

/// Follows every path through a body written here, with the stack and scope depth on each, as the AVM2 verifier
/// does: the same depth wherever paths meet, never below zero, at most `max_stack` and `max_scope - init_scope`,
/// branches onto instructions (backward ones onto a `label`), locals below `locals`, operands in their pools, and
/// no path running off the end. Returns the (stack, scope) high-water marks.
fn check_body(abc: &Abc, body: &Body) -> Result<(i64, i64)> {
    let steps = walk(&body.code)?;
    let index: HashMap<i64, usize> = steps.iter().enumerate().map(|(i, s)| (s.0 as i64, i)).collect();
    let mut depth: HashMap<i64, (i64, i64)> = HashMap::from([(0, (0, 0))]);
    let mut work = vec![0i64];
    for handler in &body.exceptions {
        let target = handler[2] as i64;
        if depth.insert(target, (1, 0)).is_none() {
            work.push(target);
        }
    }
    let locals = body.locals as i64;
    let mut high = (0i64, 0i64);
    while let Some(at) = work.pop() {
        let Some(&i) = index.get(&at) else {
            return Err(value(format!("a path reaches {at}, not an instruction")));
        };
        let (mut stack, mut scope) = depth[&at];
        let (_, opcode, ref args, nxt) = steps[i];
        let Some((kinds, change, scope_change)) = ops(opcode) else { continue };
        let change = match (change, opcode) {
            (Some(change), _) => change,
            (None, CONSTRUCTSUPER) => -(args[0] + 1),
            (None, CALLPROPERTY) => -args[1],
            (None, _) => -(args[1] + 1),
        };
        let need = match opcode {
            CONSTRUCTSUPER | CALLPROPERTY | CALLPROPVOID => args[args.len() - 1] + 1, // the receiver and the arguments
            SETPROPERTY | IFEQ | IFNE | IFLT | EQUALS | GREATEREQUALS | MULTIPLY => 2,
            IFTRUE | IFFALSE | POP | PUSHSCOPE | SETLOCAL2 | SETLOCAL3 | SETLOCAL | GETPROPERTY | NOT | INCREMENT => 1,
            _ => 0,
        };
        if stack < need {
            return Err(value(format!("stack underflow at {at}")));
        }
        (stack, scope) = (stack + change, scope + scope_change);
        high = (high.0.max(stack), high.1.max(scope));
        if matches!(opcode, GETLOCAL | SETLOCAL | INCLOCAL_I) && args[0] >= locals {
            return Err(value(format!("local {} at {at}, the body has {locals}", args[0])));
        }
        if (matches!(opcode, GETLOCAL2 | SETLOCAL2) && locals < 3) || (matches!(opcode, GETLOCAL3 | SETLOCAL3) && locals < 4)
        {
            return Err(value(format!("a local the body does not have at {at}")));
        }
        let within = |v: i64, len: usize| 0 < v && (v as u64) < len as u64;
        if matches!(opcode, GETLEX | GETPROPERTY | SETPROPERTY | CALLPROPERTY | CALLPROPVOID)
            && !within(args[0], abc.multinames.len())
        {
            return Err(value(format!("multiname {} at {at}", args[0])));
        }
        if opcode == PUSHSTRING && !within(args[0], abc.strings.len()) {
            return Err(value(format!("string {} at {at}", args[0])));
        }
        if opcode == PUSHDOUBLE && !within(args[0], abc.doubles.len()) {
            return Err(value(format!("double {} at {at}", args[0])));
        }
        let mut nexts = Vec::new();
        if !ENDS.contains(&opcode) {
            nexts.push(nxt as i64);
        }
        if kinds.contains('s') {
            let target = nxt as i64 + args[args.len() - 1];
            if target <= at && index.get(&target).is_none_or(|&j| steps[j].1 != LABEL) {
                return Err(value(format!("a backward branch at {at} lands on {target}, not a label")));
            }
            nexts.push(target);
        }
        for n in nexts {
            if n >= body.code.len() as i64 {
                return Err(value(format!("a path runs off the end after {at}")));
            }
            match depth.get(&n) {
                Some(&(s, c)) if (s, c) != (stack, scope) => {
                    return Err(value(format!("paths meet at {n} with depths ({s}, {c}) and ({stack}, {scope})")));
                }
                Some(_) => {}
                None => {
                    depth.insert(n, (stack, scope));
                    work.push(n);
                }
            }
        }
    }
    if high.0 > body.max_stack as i64 {
        return Err(value(format!("stack reaches {}, max_stack is {}", high.0, body.max_stack)));
    }
    let allowed = body.max_scope as i64 - body.init_scope as i64;
    if high.1 > allowed {
        return Err(value(format!("scope reaches {}, the body allows {allowed}", high.1)));
    }
    Ok(high)
}

// ---------------------------------------------------------------- the ActionScript added to the title's block

/// What `hook` added: the bodies checked, the slots and the code put in front of `Main`'s static initialiser.
#[derive(Debug, Default)]
pub struct Hooked {
    /// Indices into the block's bodies.
    pub bodies: Vec<usize>,
    pub slots: Vec<(&'static str, u64)>,
    pub cinit_added: Vec<u8>,
}

/// The bits of half the double `bits` (exact: one less in the exponent).
pub fn half(bits: u64) -> Result<u64> {
    let out = (f64::from_bits(bits) / 2.0).to_bits();
    if f64::from_bits(out) * 2.0 != f64::from_bits(bits) {
        return Err(Error::Other("AssertionError".into()));
    }
    Ok(out)
}

/// A static method on `Main` taking one argument: its body is `write`'s code in a try block that drops whatever
/// was thrown. The method's index.
#[allow(clippy::too_many_arguments)]
fn add_method(
    abc: &mut Abc,
    main: usize,
    scope: u64,
    hooked: &mut Hooked,
    trait_mn: u64,
    locals: u64,
    max_stack: u64,
    write: impl FnOnce(&mut Abc, &mut Asm),
) -> Result<u64> {
    let text = abc.text(abc.multinames[trait_mn as usize][2]);
    let name = abc.string(text.as_bytes());
    let index = abc.method(1, name, 0);
    let mut a = Asm::default();
    a.o(GETLOCAL0).o(PUSHSCOPE);
    write(abc, &mut a);
    let end = a.here();
    a.o(POP).o(RETURNVOID); // the catch: whatever was thrown is dropped
    let body = Body::new(index, max_stack, locals, scope, scope + 1, a.code()?, vec![[0, end, end, 0, 0]]);
    abc.bodies.push(body);
    abc.classes[main].1.push(Trait::new(trait_mn, abc::TRAIT_METHOD, vec![0, index]));
    hooked.bodies.push(abc.bodies.len() - 1);
    Ok(index)
}

/// Adds the slots, the four methods and the constructor call to the title's ABC, in place. Refuses a block that
/// is not the one measured: the classes, their base and the plain constructor must be there.
pub fn hook(abc: &mut Abc) -> Result<Hooked> {
    let main = abc.find_class(MAIN)?;
    let asset = abc.find_class(ASSET)?;
    let buttons: Vec<usize> =
        (0..abc.instances.len()).filter(|&i| abc.name(abc.instances[i].name).starts_with(BUTTON)).collect();
    let base = abc.instances[asset].name;
    let subclasses: Vec<usize> = (0..abc.instances.len()).filter(|&i| abc.instances[i].super_name == base).collect();
    if buttons.is_empty() || buttons != subclasses {
        return Err(value(format!("the symbol classes are not exactly the subclasses of {ASSET}")));
    }
    for name in [&b"lnFamily"[..], &b"lnShow"[..]] {
        if abc.strings[1..].iter().any(|s| s == name) {
            return Err(value("the block already has the live prompt code"));
        }
    }
    let mut ctors = Vec::new();
    for &i in &buttons {
        ctors.push(abc.body_of(abc.instances[i].iinit)?);
    }
    if ctors.iter().any(|&c| abc.bodies[c].code != PLAIN_CONSTRUCTOR || !abc.bodies[c].exceptions.is_empty()) {
        return Err(value("a symbol class's constructor is not the plain one this tool extends"));
    }
    for raw in [SENTINEL_LOW, SENTINEL_HIGH, FAMILY_UNSET] {
        if abc.doubles[1..].iter().any(|d| *d == raw.to_le_bytes()) {
            return Err(value("the block already holds a sentinel"));
        }
    }

    let public = abc.namespace(abc::NS_PACKAGE, b"");
    let mn = |abc: &mut Abc, name: &str| abc.qname(public, name.as_bytes());
    let main_mn = abc.instances[main].name;
    let cinit = abc.body_of(abc.classes[main].0)?;
    let scope = abc.bodies[cinit].init_scope;

    let code = &abc.bodies[cinit].code;
    if code.get(..2) != Some(&[GETLOCAL0, PUSHSCOPE][..]) || error::byte_at(code, 2)? == LABEL {
        return Err(value("Main's static initialiser does not start as this tool expects"));
    }
    // The unset family, and half of each sentinel (the sentinels themselves are made at run time).
    let mut pool = [0u64; 3];
    for (k, bits) in [FAMILY_UNSET, half(SENTINEL_LOW)?, half(SENTINEL_HIGH)?].into_iter().enumerate() {
        abc.doubles.push(bits.to_le_bytes().to_vec());
        pool[k] = abc.doubles.len() as u64 - 1;
    }
    let [unset, low_half, high_half] = pool;

    let traits = &abc.classes[main].1;
    let mut slot = 1 + traits
        .iter()
        .filter(|t| t.kind == abc::TRAIT_SLOT || t.kind == abc::TRAIT_CONST)
        .map(|t| t.data[0])
        .fold(0, u64::max);
    let number = mn(abc, "Number");
    let mut out = Hooked::default();
    let zero = abc.double(0.0, false);
    for (name, value) in [("lnLo", 0), ("lnFamily", unset), ("lnHi", 0), ("lnMade", zero), ("lnShown", zero)] {
        let data = if value != 0 { vec![slot, number, value, abc::CONST_DOUBLE] } else { vec![slot, number, 0] };
        let trait_mn = mn(abc, name);
        abc.classes[main].1.push(Trait::new(trait_mn, abc::TRAIT_SLOT, data));
        out.slots.push((name, slot));
        slot += 1;
    }
    for name in ["lnTickFn", "lnAddedFn"] {
        let trait_mn = mn(abc, name);
        abc.classes[main].1.push(Trait::new(trait_mn, abc::TRAIT_SLOT, vec![slot, 0, 0]));
        out.slots.push((name, slot));
        slot += 1;
    }

    let (family, tick_fn, added_fn) = (mn(abc, "lnFamily"), mn(abc, "lnTickFn"), mn(abc, "lnAddedFn"));
    let (made, shown) = (mn(abc, "lnMade"), mn(abc, "lnShown"));
    let (show, init, tick, added) = (mn(abc, "lnShow"), mn(abc, "lnInit"), mn(abc, "lnTick"), mn(abc, "lnAdded"));
    let (visible, child_at) = (mn(abc, "visible"), mn(abc, "getChildAt"));
    let (enter_frame, added_to_stage) = (abc.string(b"enterFrame"), abc.string(b"addedToStage"));

    // locals: 0 Main, 1 the sprite, 2 the first pad piece then its index, 3 pad wanted?, 4 i, 5 children
    add_method(abc, main, scope, &mut out, show, 6, 4, |abc, a| {
        let first = abc.string(FIRST_PAD.as_bytes());
        let by_name = mn(abc, "getChildByName");
        a.o(GETLOCAL1).u(PUSHSTRING, first).uu(CALLPROPERTY, by_name, 1);
        a.o(SETLOCAL2).o(GETLOCAL2).s(IFFALSE, "end");
        a.o(GETLOCAL0).u(GETPROPERTY, family).b(PUSHBYTE, KEYBOARD).o(EQUALS).o(NOT).o(SETLOCAL3);
        // Nothing to do when the first key piece is hidden exactly when the pad shows, and the pad shows.
        a.o(GETLOCAL1).b(PUSHBYTE, 1).uu(CALLPROPERTY, child_at, 1).u(GETPROPERTY, visible);
        a.o(GETLOCAL3).s(IFEQ, "pass");
        a.o(GETLOCAL2).u(GETPROPERTY, visible).o(GETLOCAL3).s(IFNE, "pass");
        a.o(RETURNVOID);
        a.label("pass", false);
        a.o(GETLOCAL0).o(GETLOCAL0).u(GETPROPERTY, shown).o(INCREMENT).u(SETPROPERTY, shown);
        let child_index = mn(abc, "getChildIndex");
        a.o(GETLOCAL1).o(GETLOCAL2).uu(CALLPROPERTY, child_index, 1).o(SETLOCAL2);
        let children = mn(abc, "numChildren");
        a.o(GETLOCAL1).u(GETPROPERTY, children).u(SETLOCAL, 5);
        a.b(PUSHBYTE, 1).u(SETLOCAL, 4).s(JUMP, "test");
        a.label("loop", true);
        a.o(GETLOCAL1).u(GETLOCAL, 4).uu(CALLPROPERTY, child_at, 1);
        a.u(GETLOCAL, 4).o(GETLOCAL2).o(GREATEREQUALS).o(GETLOCAL3).o(EQUALS).u(SETPROPERTY, visible);
        a.u(INCLOCAL_I, 4);
        a.label("test", false);
        a.u(GETLOCAL, 4).u(GETLOCAL, 5).s(IFLT, "loop");
        a.label("end", false);
        a.o(RETURNVOID);
    })?;
    add_method(abc, main, scope, &mut out, init, 2, 4, |abc, a| {
        a.o(GETLOCAL0).o(GETLOCAL0).u(GETPROPERTY, made).o(INCREMENT).u(SETPROPERTY, made);
        a.o(GETLOCAL0).o(GETLOCAL1).uu(CALLPROPVOID, show, 1);
        a.o(GETLOCAL0).u(GETPROPERTY, tick_fn).s(IFTRUE, "have");
        a.o(GETLOCAL0).o(GETLOCAL0).u(GETPROPERTY, tick).u(SETPROPERTY, tick_fn);
        a.o(GETLOCAL0).o(GETLOCAL0).u(GETPROPERTY, added).u(SETPROPERTY, added_fn);
        a.label("have", false);
        a.o(GETLOCAL1).u(PUSHSTRING, enter_frame).o(GETLOCAL0).u(GETPROPERTY, tick_fn);
        let listen = mn(abc, "addEventListener");
        a.uu(CALLPROPVOID, listen, 2);
        a.o(RETURNVOID);
    })?;
    add_method(abc, main, scope, &mut out, tick, 3, 4, |abc, a| {
        let target = mn(abc, "currentTarget");
        a.o(GETLOCAL1).u(GETPROPERTY, target).o(SETLOCAL2);
        let stage = mn(abc, "stage");
        a.o(GETLOCAL2).u(GETPROPERTY, stage).s(IFTRUE, "live");
        a.o(GETLOCAL2).u(PUSHSTRING, enter_frame).o(GETLOCAL0).u(GETPROPERTY, tick_fn);
        let unlisten = mn(abc, "removeEventListener");
        a.uu(CALLPROPVOID, unlisten, 2);
        a.o(GETLOCAL2).u(PUSHSTRING, added_to_stage).o(GETLOCAL0).u(GETPROPERTY, added_fn);
        let listen = mn(abc, "addEventListener");
        a.uu(CALLPROPVOID, listen, 2);
        a.o(RETURNVOID);
        a.label("live", false);
        a.o(GETLOCAL0).o(GETLOCAL2).uu(CALLPROPVOID, show, 1);
        a.o(RETURNVOID);
    })?;
    add_method(abc, main, scope, &mut out, added, 3, 4, |abc, a| {
        let target = mn(abc, "currentTarget");
        a.o(GETLOCAL1).u(GETPROPERTY, target).o(SETLOCAL2);
        a.o(GETLOCAL2).u(PUSHSTRING, added_to_stage).o(GETLOCAL0).u(GETPROPERTY, added_fn);
        let unlisten = mn(abc, "removeEventListener");
        a.uu(CALLPROPVOID, unlisten, 2);
        a.o(GETLOCAL0).o(GETLOCAL2).uu(CALLPROPVOID, init, 1);
        a.o(RETURNVOID);
    })?;

    // Each symbol class's constructor: its own work, then Main.lnInit(this) in a try block.
    let mut a = Asm::default();
    a.out.extend_from_slice(&PLAIN_CONSTRUCTOR[..PLAIN_CONSTRUCTOR.len() - 1]);
    let start = a.here();
    a.u(GETLEX, main_mn).o(GETLOCAL0).uu(CALLPROPVOID, init, 1);
    let end = a.here();
    a.o(RETURNVOID);
    let handler = a.here();
    a.o(POP).o(RETURNVOID);
    let code = a.code()?;
    for &c in &ctors {
        let ctor = &mut abc.bodies[c];
        ctor.code = code.clone();
        ctor.exceptions = vec![[start, end, handler, 0, 0]];
        ctor.max_stack = ctor.max_stack.max(2);
        out.bodies.push(c);
    }

    // Main's static initialiser: the sentinels first, made from their halves, then the title's own code.
    let mut a = Asm::default();
    for (name, half) in [("lnLo", low_half), ("lnHi", high_half)] {
        let slot_mn = mn(abc, name);
        a.o(GETLOCAL0).u(PUSHDOUBLE, half).b(PUSHBYTE, 2).o(MULTIPLY).u(SETPROPERTY, slot_mn);
    }
    let added_code = a.code()?;
    let mut alone = vec![GETLOCAL0, PUSHSCOPE];
    alone.extend_from_slice(&added_code);
    alone.push(RETURNVOID);
    check_body(abc, &Body::new(0, 3, 1, 0, 1, alone, Vec::new()))?;
    let grow = added_code.len() as u64;
    let body = &mut abc.bodies[cinit];
    let mut code = body.code[..2].to_vec();
    code.extend_from_slice(&added_code);
    code.extend_from_slice(&body.code[2..]);
    body.code = code;
    for e in &mut body.exceptions {
        *e = [if e[0] >= 2 { e[0] + grow } else { e[0] }, e[1] + grow, e[2] + grow, e[3], e[4]];
    }
    body.max_stack = body.max_stack.max(3);
    out.cinit_added = added_code;
    for &b in &out.bodies {
        check_body(abc, &abc.bodies[b])?;
    }
    Ok(out)
}

/// A DoABC tag body (flags, name, ABC) with the live prompt code added.
pub fn hook_block(body: &[u8]) -> Result<Vec<u8>> {
    let end = ps::nul_after(body, 4)?;
    let mut abc = abc::parse(&body[end + 1..])?;
    hook(&mut abc)?;
    let mut out = body[..end + 1].to_vec();
    out.extend(abc.serialize());
    Ok(out)
}

// ---------------------------------------------------------------- the sprites

/// PlaceObject2 of a shape at a translation, with a name if given.
fn place(depth: usize, cid: u16, tx: i64, ty: i64, name: Option<&str>) -> Vec<u8> {
    let mut b = Bits::new();
    b.ub(0, 2); // no scale, no rotate
    let nb = swf::sbits(&[tx, ty]);
    b.ub(i64::from(nb), 5);
    b.sb(tx, nb);
    b.sb(ty, nb);
    let mut body = vec![0x06 | if name.is_some() { 0x20 } else { 0 }];
    body.extend_from_slice(&(depth as u16).to_le_bytes());
    body.extend_from_slice(&cid.to_le_bytes());
    body.extend(b.bytes());
    if let Some(name) = name {
        body.extend(swf::cstr(name));
    }
    swf::tag(26, &body)
}

/// DefineSprite `sid`: the bounds rectangle (the pad's first item), the keyboard pieces, then the other pad pieces
/// on top, the first of them named.
fn sprite_tag(sid: u16, pad_items: &[Item], key_items: &[Item]) -> Vec<u8> {
    let mut body = sid.to_le_bytes().to_vec();
    body.extend_from_slice(&1u16.to_le_bytes());
    let items = pad_items.iter().take(1).chain(key_items).chain(pad_items.iter().skip(1));
    for (i, &(cid, tx, ty)) in items.enumerate() {
        let depth = i + 1;
        let name = (depth == key_items.len() + 2).then_some(FIRST_PAD);
        body.extend(place(depth, cid, tx, ty, name));
    }
    body.extend(swf::tag(1, b""));
    body.extend(swf::tag(0, b""));
    swf::tag(39, &body)
}

fn corners(n: u32) -> [(f64, f64); 4] {
    let (x0, y0, x1, y1) = swf::bounds(n);
    let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// The bounds rectangle as tools/ps_prompt_glyphs.py writes it.
fn bounds_shape(movie: &mut Movie, n: u32) -> Item {
    movie.shape(&[swf::poly_contour(&swf::clockwise(&corners(n)))], swf::CLEAR)
}

/// The rectangle as tools/pc_prompt_glyphs.py writes it (its corners in the other order).
fn bounds_shape_pc(movie: &mut Movie, n: u32) -> Item {
    movie.shape(&[swf::poly_contour(&corners(n))], swf::CLEAR)
}

/// (character id, DefineSprite tag) of both sets, sharing `movie`'s shapes.
fn sprites(movie: &mut Movie, ids: &[(u16, i64)], glyphs: &mut GlyphSet) -> Result<Vec<(u16, Vec<u8>)>> {
    let mut out = Vec::new();
    for &(cid, n) in ids {
        let n = n as u32;
        let pad = ps::build_sprite(movie, n, &ps::COLOUR)?;
        let bounds = bounds_shape(movie, n);
        if pad.first() != Some(&bounds) {
            return Err(value(format!("the pad picture of {n} does not start with its bounds")));
        }
        let mut keys = Vec::new();
        for item in glyphs.sprite(movie, n)? {
            if item != bounds_shape_pc(movie, n) {
                keys.push(item);
            }
        }
        if keys.is_empty() {
            return Err(value(format!("the keyboard picture of {n} is empty")));
        }
        out.push((cid, sprite_tag(cid, &pad, &keys)));
    }
    Ok(out)
}

// ---------------------------------------------------------------- the movie

/// How many times `needle` is in `data`, not overlapping (`bytes.count`).
fn count(data: &[u8], needle: &[u8]) -> usize {
    let (mut n, mut at) = (0, 0);
    while let Some(i) = data.get(at..).and_then(|rest| rest.windows(needle.len()).position(|w| w == needle)) {
        n += 1;
        at += i + needle.len();
    }
    n
}

/// The title's movie `base` with both sets drawn into its sprites and the live code in its ActionScript block,
/// padded to its length. `glyphs` is a traced keyboard set (`pc::trace`), the built-in one if None. A
/// `ValueError` when something does not match or the two sets do not fit.
pub fn build_over(base: &[u8], glyphs: Option<&mut GlyphSet>) -> Result<Vec<u8>> {
    if !(base.starts_with(b"GFX") || base.starts_with(b"FWS")) {
        return Err(value("not an uncompressed movie"));
    }
    let (tags, start) = ps::read_tags(base)?;
    let ids = ps::exports_of(&tags)?;
    let mut unknown: Vec<i64> = ids.iter().map(|e| e.1).filter(|&n| !swf::is_glyph(n)).collect();
    unknown.sort_unstable();
    let mut numbers: Vec<i64> = ids.iter().map(|e| e.1).collect();
    numbers.sort_unstable();
    if !unknown.is_empty() || !numbers.iter().copied().eq(swf::glyph_numbers().map(i64::from)) {
        let what = if unknown.is_empty() { &numbers } else { &unknown };
        return Err(value(format!("the movie's exports are not the 38 this tool draws: {}", ps::list_repr(what))));
    }
    if tags.iter().filter(|t| t.0 == 82).count() != 1 {
        return Err(value("the movie does not have exactly one ActionScript block"));
    }
    let mut own;
    let glyphs = match glyphs {
        Some(glyphs) => glyphs,
        None => {
            own = pc::trace(&pc::builtin::builtin(4), pc::TOLERANCE)?;
            &mut own
        }
    };
    let mut movie = Movie::new(true);
    movie.next_id = ps::next_free_id(&tags)?;
    let drawn = sprites(&mut movie, &ids, glyphs)?;
    if let Some(why) = &movie.overflow {
        return Err(Error::Other(why.clone()));
    }
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut placed = false;
    for &(code, body) in &tags {
        if (code == 32 || code == 39) && !placed {
            out.extend(movie.shapes.iter().map(|(_, shape)| swf::tag(32, shape)));
            placed = true;
        }
        if code == 32 || code == 77 {
            continue; // the title's shapes, and any padding, give their room to ours
        }
        if code == 39 {
            let cid = error::u16_at(body, 0)?;
            match drawn.iter().find(|d| d.0 == cid) {
                Some(d) => out.push(d.1.clone()),
                None => return Err(value(format!("a sprite ({cid}) that is not one of the exports"))),
            }
            continue;
        }
        if code == 82 {
            out.push(swf::tag(code, &hook_block(body)?));
        } else {
            out.push(swf::tag(code, body));
        }
    }
    let mut data = base[..4].to_vec();
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(error::slice(base, 8, start));
    data.extend(out.concat());
    if data.len() > base.len() {
        return Err(value(format!(
            "both sets and the code take {} bytes, {} over the title's {}",
            data.len(),
            data.len() - base.len(),
            base.len()
        )));
    }
    let data = ps::pad_movie(&data, base.len())?;
    if count(&data, &FAMILY_UNSET.to_le_bytes()) != 1 {
        return Err(value("the unset family is not in the movie exactly once"));
    }
    for bits in [SENTINEL_LOW, SENTINEL_HIGH] {
        if count(&data, &bits.to_le_bytes()) != 0 {
            return Err(value("a sentinel is in the movie's bytes"));
        }
    }
    Ok(data)
}

/// Where the runtime writes the family in use into the served movie: the one copy of `FAMILY_UNSET`.
pub fn family_offset(movie: &[u8]) -> Result<usize> {
    let raw = FAMILY_UNSET.to_le_bytes();
    let found: Vec<usize> = movie.windows(raw.len()).enumerate().filter(|(_, w)| *w == raw).map(|(i, _)| i).collect();
    match found[..] {
        [at] => Ok(at),
        _ => Err(value("the movie does not hold the unset family exactly once")),
    }
}

/// (bytes the sets and code took beyond the title's own tags, bytes left as padding) of a built movie.
pub fn room(data: &[u8], base: &[u8]) -> Result<(i64, usize)> {
    let (tags, _) = ps::read_tags(data)?;
    let pad: usize =
        tags.iter().filter(|t| t.0 == 77).map(|t| if t.1.len() < 63 { 2 } else { 6 } + t.1.len()).sum();
    Ok((base.len() as i64 - pad as i64, pad))
}

/// Names, counts and sizes of the title's movie and its ActionScript block: nothing of their content.
pub fn describe(base: &[u8]) -> Result<()> {
    let (tags, _): (Vec<Tag>, usize) = ps::read_tags(base)?;
    let mut counts: std::collections::BTreeMap<u16, (usize, usize)> = std::collections::BTreeMap::new();
    for &(code, body) in &tags {
        let entry = counts.entry(code).or_default();
        *entry = (entry.0 + 1, entry.1 + body.len());
    }
    let list: Vec<String> = counts.iter().map(|(c, (n, s))| format!("{c} x{n} ({s} bytes)")).collect();
    out::write_text(&format!("tags: {}\n", list.join(", ")));
    for &(code, body) in &tags {
        if code == 82 {
            let end = ps::nul_after(body, 4)?;
            abc::describe(&abc::parse(&body[end + 1..])?)?;
        }
    }
    Ok(())
}

const DESCRIPTION: &str = "Builds the button prompt movie that follows the device in use during play: a pad set and the keyboard set in one movie, and a few lines of ActionScript that show the one the runtime asks for. Standard library only.";

/// `python tools/live_prompt_glyphs.py` with these arguments: the exit code.
pub fn main(argv: &[String]) -> i32 {
    let parser = Parser::new("live_prompt_glyphs.py", DESCRIPTION, vec![
        Opt::value("--from-archive", "the title's movie from this data.rpf (read-only)"),
        Opt::value("--base", "the title's movie from this inflated file instead"),
        Opt::value("--pc-glyphs", "your own keyboard pictures (see tools/pc_prompt_glyphs.py); default built-in"),
        Opt::value("--out", "write the movie here"),
        Opt::flag("--describe", "print names, counts and sizes of the title's movie"),
    ]);
    let args = match parser.parse(argv) {
        Ok(args) => args,
        Err(code) => return code,
    };
    if args.text("--from-archive").is_none() && args.text("--base").is_none() {
        return parser.error("name the title's movie: --from-archive or --base");
    }
    let result = (|| -> Result<i32> {
        let base = match args.text("--base") {
            Some(base) => out::read(Path::new(base))?,
            None => ps::read_archive_movie(args.text("--from-archive").map(Path::new))?,
        };
        if args.flag("--describe") {
            describe(&base)?;
        }
        if let Some(path) = args.text("--out") {
            let pictures = match args.text("--pc-glyphs") {
                Some(folder) => pc::read_folder(Path::new(folder))?,
                None => pc::builtin::builtin(4),
            };
            let mut glyphs = pc::trace(&pictures, pc::TOLERANCE)?;
            let data = match build_over(&base, Some(&mut glyphs)) {
                Ok(data) => data,
                Err(Error::Value(why)) => {
                    out::complain(&format!("the live movie was not built: {why}"));
                    return Ok(1);
                }
                Err(other) => return Err(other),
            };
            let (_, spare) = room(&data, &base)?;
            out::say(&format!(
                "{} bytes, {spare} to spare; the family is written at {}",
                data.len(),
                family_offset(&data)?
            ));
            out::write(Path::new(path), &data)?;
        } else if !args.flag("--describe") {
            parser.print_help();
        }
        Ok(0)
    })();
    out::finish(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_exact() {
        for bits in [SENTINEL_LOW, SENTINEL_HIGH] {
            let h = half(bits).unwrap();
            assert_eq!(h, bits - (1 << 52));
        }
    }

    #[test]
    fn branches_resolve_to_labels() {
        let mut a = Asm::default();
        a.label("top", true).o(GETLOCAL0).s(IFTRUE, "top").o(RETURNVOID);
        // label, getlocal0, iftrue -6 (back to the label from the end of the branch), returnvoid
        assert_eq!(a.code().unwrap(), vec![LABEL, GETLOCAL0, IFTRUE, 0xFA, 0xFF, 0xFF, RETURNVOID]);
        let steps = walk(&a.code().unwrap()).unwrap();
        assert_eq!(steps[2], (2, IFTRUE, vec![-6], 6));
    }

    #[test]
    fn counts_do_not_overlap() {
        assert_eq!(count(b"aaaa", b"aa"), 2);
        assert_eq!(count(b"abc", b"x"), 0);
    }
}
