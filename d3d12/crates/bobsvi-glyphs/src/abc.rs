//! tools/abc_file.py: ActionScript 3 byte code files (ABC, the body of a SWF/GFX DoABC tag), read and written back
//! byte for byte (`parse(data).serialize() == data` for a file written with the shortest variable-length numbers,
//! as compilers write them). Entries added at the end of a list keep every index the file already uses, which is
//! how the live movie adds code to a movie built on the player's PC. Only the layout is handled here (AVM2
//! overview, chapter 4); instructions are bytes the caller writes.

use crate::error::{Error, Result, value};
use crate::out;

pub const TYPENAME: u8 = 0x1D; // a parameterised type: name, count, parameters

pub const HAS_OPTIONAL: u8 = 0x08;
pub const HAS_PARAM_NAMES: u8 = 0x80;
pub const INSTANCE_PROTECTED_NS: u8 = 0x08;
pub const ATTR_METADATA: u8 = 0x4;

pub const TRAIT_SLOT: u8 = 0;
pub const TRAIT_METHOD: u8 = 1;
pub const TRAIT_GETTER: u8 = 2;
pub const TRAIT_SETTER: u8 = 3;
pub const TRAIT_CLASS: u8 = 4;
pub const TRAIT_FUNCTION: u8 = 5;
pub const TRAIT_CONST: u8 = 6;

pub const CONST_DOUBLE: u64 = 0x06;

pub const NS_PACKAGE: u8 = 0x16;
pub const NS_PRIVATE: u8 = 0x05;

/// The u30 fields of each multiname kind.
fn multiname_fields(kind: u8) -> Option<usize> {
    match kind {
        0x07 | 0x0D => Some(2), // QName(A): namespace, name
        0x0F | 0x10 => Some(1), // RTQName(A): name
        0x11 | 0x12 => Some(0), // RTQNameL(A)
        0x09 | 0x0E => Some(2), // Multiname(A): name, namespace set
        0x1B | 0x1C => Some(1), // MultinameL(A): namespace set
        _ => None,
    }
}

/// A variable-length unsigned number (u30, also u32 and the bits of an s32), shortest form.
pub fn u30(v: i64) -> Vec<u8> {
    let v = if v < 0 { (v & 0xFFFF_FFFF) as u64 } else { v as u64 };
    crate::ps::u30(v)
}

fn put(out: &mut Vec<u8>, v: u64) {
    out.extend(crate::ps::u30(v));
}

pub struct Reader<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }

    pub fn u8(&mut self) -> Result<u8> {
        let b = *self.data.get(self.at).ok_or_else(|| Error::Other("index out of range".into()))?;
        self.at += 1;
        Ok(b)
    }

    pub fn u16(&mut self) -> Result<u16> {
        let v = crate::error::u16_at(self.data, self.at)?;
        self.at += 2;
        Ok(v)
    }

    pub fn u30(&mut self) -> Result<u64> {
        let (mut value, mut shift) = (0u64, 0);
        for _ in 0..5 {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Ok(value)
    }

    pub fn raw(&mut self, n: usize) -> Result<Vec<u8>> {
        if self.at + n > self.data.len() {
            return Err(value(format!(
                "ABC: {n} bytes asked for at {}, past the end ({})",
                self.at,
                self.data.len()
            )));
        }
        self.at += n;
        Ok(self.data[self.at - n..self.at].to_vec())
    }

    pub fn u30s(&mut self, n: u64) -> Result<Vec<u64>> {
        (0..n).map(|_| self.u30()).collect()
    }
}

/// One trait: `name` (multiname), `kind` (low 4 bits), `attrs` (high 4), `data` (the kind's u30 fields, and for a
/// slot or constant with a value its value kind as the last entry), `metadata` (indices).
#[derive(Clone, Debug, PartialEq)]
pub struct Trait {
    pub name: u64,
    pub kind: u8,
    pub data: Vec<u64>,
    pub attrs: u8,
    pub metadata: Vec<u64>,
}

impl Trait {
    pub fn new(name: u64, kind: u8, data: Vec<u64>) -> Self {
        Trait { name, kind, data, attrs: 0, metadata: Vec::new() }
    }

    fn read(r: &mut Reader) -> Result<Trait> {
        let name = r.u30()?;
        let byte = r.u8()?;
        let (kind, attrs) = (byte & 0x0F, byte >> 4);
        let data = match kind {
            TRAIT_SLOT | TRAIT_CONST => {
                let mut data = r.u30s(3)?; // slot id, type name, value index
                if data[2] != 0 {
                    data.push(u64::from(r.u8()?));
                }
                data
            }
            TRAIT_METHOD | TRAIT_GETTER | TRAIT_SETTER | TRAIT_CLASS | TRAIT_FUNCTION => r.u30s(2)?,
            _ => return Err(value(format!("ABC: trait kind {kind}"))),
        };
        let metadata = if attrs & ATTR_METADATA != 0 {
            let n = r.u30()?;
            r.u30s(n)?
        } else {
            Vec::new()
        };
        Ok(Trait { name, kind, data, attrs, metadata })
    }

    fn write(&self, out: &mut Vec<u8>) {
        put(out, self.name);
        out.push(self.kind | (self.attrs << 4));
        if self.kind == TRAIT_SLOT || self.kind == TRAIT_CONST {
            for &v in self.data.iter().take(3) {
                put(out, v);
            }
            if self.data.get(2).copied().unwrap_or(0) != 0 {
                out.push(self.data.get(3).copied().unwrap_or(0) as u8);
            }
        } else {
            for &v in &self.data {
                put(out, v);
            }
        }
        if self.attrs & ATTR_METADATA != 0 {
            put(out, self.metadata.len() as u64);
            for &v in &self.metadata {
                put(out, v);
            }
        }
    }
}

fn read_traits(r: &mut Reader) -> Result<Vec<Trait>> {
    let n = r.u30()?;
    (0..n).map(|_| Trait::read(r)).collect()
}

fn write_traits(out: &mut Vec<u8>, traits: &[Trait]) {
    put(out, traits.len() as u64);
    for t in traits {
        t.write(out);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub params: Vec<u64>,
    pub returns: u64,
    pub name: u64,
    pub flags: u8,
    pub options: Vec<(u64, u8)>,
    pub param_names: Vec<u64>,
}

impl Method {
    fn read(r: &mut Reader) -> Result<Method> {
        let count = r.u30()?;
        let returns = r.u30()?;
        let params = r.u30s(count)?;
        let name = r.u30()?;
        let flags = r.u8()?;
        let options = if flags & HAS_OPTIONAL != 0 {
            let n = r.u30()?;
            let mut options = Vec::new();
            for _ in 0..n {
                let v = r.u30()?;
                options.push((v, r.u8()?));
            }
            options
        } else {
            Vec::new()
        };
        let param_names = if flags & HAS_PARAM_NAMES != 0 { r.u30s(count)? } else { Vec::new() };
        Ok(Method { params, returns, name, flags, options, param_names })
    }

    fn write(&self, out: &mut Vec<u8>) {
        put(out, self.params.len() as u64);
        put(out, self.returns);
        for &p in &self.params {
            put(out, p);
        }
        put(out, self.name);
        out.push(self.flags);
        if self.flags & HAS_OPTIONAL != 0 {
            put(out, self.options.len() as u64);
            for &(v, k) in &self.options {
                put(out, v);
                out.push(k);
            }
        }
        if self.flags & HAS_PARAM_NAMES != 0 {
            for &n in &self.param_names {
                put(out, n);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub name: u64,
    pub super_name: u64,
    pub flags: u8,
    pub protected_ns: u64,
    pub interfaces: Vec<u64>,
    pub iinit: u64,
    pub traits: Vec<Trait>,
}

impl Instance {
    fn read(r: &mut Reader) -> Result<Instance> {
        let (name, super_name, flags) = (r.u30()?, r.u30()?, r.u8()?);
        let protected_ns = if flags & INSTANCE_PROTECTED_NS != 0 { r.u30()? } else { 0 };
        let n = r.u30()?;
        let interfaces = r.u30s(n)?;
        let iinit = r.u30()?;
        let traits = read_traits(r)?;
        Ok(Instance { name, super_name, flags, protected_ns, interfaces, iinit, traits })
    }

    fn write(&self, out: &mut Vec<u8>) {
        put(out, self.name);
        put(out, self.super_name);
        out.push(self.flags);
        if self.flags & INSTANCE_PROTECTED_NS != 0 {
            put(out, self.protected_ns);
        }
        put(out, self.interfaces.len() as u64);
        for &i in &self.interfaces {
            put(out, i);
        }
        put(out, self.iinit);
        write_traits(out, &self.traits);
    }
}

/// An exception handler: from, to, target, type, name.
pub type Handler = [u64; 5];

#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub method: u64,
    pub max_stack: u64,
    pub locals: u64,
    pub init_scope: u64,
    pub max_scope: u64,
    pub code: Vec<u8>,
    pub exceptions: Vec<Handler>,
    pub traits: Vec<Trait>,
}

impl Body {
    pub fn new(
        method: u64,
        max_stack: u64,
        locals: u64,
        init_scope: u64,
        max_scope: u64,
        code: Vec<u8>,
        exceptions: Vec<Handler>,
    ) -> Self {
        Body { method, max_stack, locals, init_scope, max_scope, code, exceptions, traits: Vec::new() }
    }

    fn read(r: &mut Reader) -> Result<Body> {
        let head = r.u30s(5)?;
        let n = r.u30()?;
        let code = r.raw(n as usize)?;
        let count = r.u30()?;
        let mut exceptions = Vec::new();
        for _ in 0..count {
            let e = r.u30s(5)?;
            exceptions.push([e[0], e[1], e[2], e[3], e[4]]);
        }
        let traits = read_traits(r)?;
        Ok(Body {
            method: head[0],
            max_stack: head[1],
            locals: head[2],
            init_scope: head[3],
            max_scope: head[4],
            code,
            exceptions,
            traits,
        })
    }

    fn write(&self, out: &mut Vec<u8>) {
        for v in [self.method, self.max_stack, self.locals, self.init_scope, self.max_scope] {
            put(out, v);
        }
        put(out, self.code.len() as u64);
        out.extend_from_slice(&self.code);
        put(out, self.exceptions.len() as u64);
        for e in &self.exceptions {
            for &v in e {
                put(out, v);
            }
        }
        write_traits(out, &self.traits);
    }
}

/// A pool that had no entries: its count as the file wrote it, 0 or 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct EmptyAsOne {
    ints: bool,
    uints: bool,
    doubles: bool,
    strings: bool,
    namespaces: bool,
    nssets: bool,
    multinames: bool,
}

/// An ABC file. Pool lists hold entry 0 too (the implicit "none" every pool starts with, empty here), so a list
/// index is the index the code uses: `ints`, `uints` (the encoded bytes of each), `doubles` (8 raw bytes each),
/// `strings` (bytes), `namespaces` ((kind, string)), `nssets` ([namespace, ...]), `multinames` ([kind, field, ...]).
#[derive(Clone, Debug, PartialEq)]
pub struct Abc {
    pub minor: u16,
    pub major: u16,
    pub ints: Vec<Vec<u8>>,
    pub uints: Vec<Vec<u8>>,
    pub doubles: Vec<Vec<u8>>,
    pub strings: Vec<Vec<u8>>,
    pub namespaces: Vec<(u8, u64)>,
    pub nssets: Vec<Vec<u64>>,
    pub multinames: Vec<Vec<u64>>,
    pub methods: Vec<Method>,
    pub metadata: Vec<(u64, Vec<u64>, Vec<u64>)>,
    pub instances: Vec<Instance>,
    pub classes: Vec<(u64, Vec<Trait>)>,
    pub scripts: Vec<(u64, Vec<Trait>)>,
    pub bodies: Vec<Body>,
    empty_as_one: EmptyAsOne,
}

/// Reads one pool: entry 0, then the count less one entries.
fn pool<T>(r: &mut Reader, empty: &mut bool, zero: T, mut read: impl FnMut(&mut Reader) -> Result<T>) -> Result<Vec<T>> {
    let n = r.u30()?;
    if n == 1 {
        *empty = true;
    }
    let mut out = vec![zero];
    for _ in 0..n.saturating_sub(1) {
        out.push(read(r)?);
    }
    Ok(out)
}

fn write_pool<T>(out: &mut Vec<u8>, items: &[T], empty_as_one: bool, mut write: impl FnMut(&mut Vec<u8>, &T)) {
    let rest = &items[1.min(items.len())..];
    put(out, if !rest.is_empty() || empty_as_one { rest.len() as u64 + 1 } else { 0 });
    for item in rest {
        write(out, item);
    }
}

pub fn parse(data: &[u8]) -> Result<Abc> {
    let mut r = Reader::new(data);
    let mut e = EmptyAsOne::default();
    let (minor, major) = (r.u16()?, r.u16()?);
    let number = |r: &mut Reader| -> Result<Vec<u8>> {
        let start = r.at;
        r.u30()?;
        Ok(r.data[start..r.at].to_vec())
    };
    let ints = pool(&mut r, &mut e.ints, Vec::new(), number)?;
    let uints = pool(&mut r, &mut e.uints, Vec::new(), number)?;
    let doubles = pool(&mut r, &mut e.doubles, Vec::new(), |r| r.raw(8))?;
    let strings = pool(&mut r, &mut e.strings, Vec::new(), |r| {
        let n = r.u30()?;
        r.raw(n as usize)
    })?;
    let namespaces = pool(&mut r, &mut e.namespaces, (0, 0), |r| Ok((r.u8()?, r.u30()?)))?;
    let nssets = pool(&mut r, &mut e.nssets, Vec::new(), |r| {
        let n = r.u30()?;
        r.u30s(n)
    })?;
    let multinames = pool(&mut r, &mut e.multinames, Vec::new(), |r| {
        let kind = r.u8()?;
        let mut m = vec![u64::from(kind)];
        if kind == TYPENAME {
            let (name, count) = (r.u30()?, r.u30()?);
            m.extend([name, count]);
            m.extend(r.u30s(count)?);
            return Ok(m);
        }
        let Some(fields) = multiname_fields(kind) else {
            return Err(value(format!("ABC: multiname kind {kind:#x}")));
        };
        m.extend(r.u30s(fields as u64)?);
        Ok(m)
    })?;
    let n = r.u30()?;
    let methods = (0..n).map(|_| Method::read(&mut r)).collect::<Result<Vec<_>>>()?;
    let mut metadata = Vec::new();
    for _ in 0..r.u30()? {
        let (name, count) = (r.u30()?, r.u30()?);
        let keys = r.u30s(count)?;
        let values = r.u30s(count)?;
        metadata.push((name, keys, values));
    }
    let count = r.u30()?;
    let instances = (0..count).map(|_| Instance::read(&mut r)).collect::<Result<Vec<_>>>()?;
    let mut classes = Vec::new();
    for _ in 0..count {
        let cinit = r.u30()?;
        classes.push((cinit, read_traits(&mut r)?));
    }
    let mut scripts = Vec::new();
    for _ in 0..r.u30()? {
        let init = r.u30()?;
        scripts.push((init, read_traits(&mut r)?));
    }
    let n = r.u30()?;
    let bodies = (0..n).map(|_| Body::read(&mut r)).collect::<Result<Vec<_>>>()?;
    if r.at != data.len() {
        return Err(value(format!("ABC: {} bytes after the method bodies", data.len() - r.at)));
    }
    Ok(Abc {
        minor,
        major,
        ints,
        uints,
        doubles,
        strings,
        namespaces,
        nssets,
        multinames,
        methods,
        metadata,
        instances,
        classes,
        scripts,
        bodies,
        empty_as_one: e,
    })
}

impl Abc {
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.minor.to_le_bytes());
        out.extend_from_slice(&self.major.to_le_bytes());
        let e = self.empty_as_one;
        write_pool(&mut out, &self.ints, e.ints, |o, b| o.extend_from_slice(b));
        write_pool(&mut out, &self.uints, e.uints, |o, b| o.extend_from_slice(b));
        write_pool(&mut out, &self.doubles, e.doubles, |o, b| o.extend_from_slice(b));
        write_pool(&mut out, &self.strings, e.strings, |o, s| {
            put(o, s.len() as u64);
            o.extend_from_slice(s);
        });
        write_pool(&mut out, &self.namespaces, e.namespaces, |o, ns| {
            o.push(ns.0);
            put(o, ns.1);
        });
        write_pool(&mut out, &self.nssets, e.nssets, |o, s| {
            put(o, s.len() as u64);
            for &v in s {
                put(o, v);
            }
        });
        write_pool(&mut out, &self.multinames, e.multinames, |o, m| {
            o.push(m[0] as u8);
            for &v in &m[1..] {
                put(o, v);
            }
        });
        put(&mut out, self.methods.len() as u64);
        for m in &self.methods {
            m.write(&mut out);
        }
        put(&mut out, self.metadata.len() as u64);
        for (name, keys, values) in &self.metadata {
            put(&mut out, *name);
            put(&mut out, keys.len() as u64);
            for &k in keys {
                put(&mut out, k);
            }
            for &v in values {
                put(&mut out, v);
            }
        }
        put(&mut out, self.instances.len() as u64);
        for i in &self.instances {
            i.write(&mut out);
        }
        for (cinit, traits) in &self.classes {
            put(&mut out, *cinit);
            write_traits(&mut out, traits);
        }
        put(&mut out, self.scripts.len() as u64);
        for (init, traits) in &self.scripts {
            put(&mut out, *init);
            write_traits(&mut out, traits);
        }
        put(&mut out, self.bodies.len() as u64);
        for b in &self.bodies {
            b.write(&mut out);
        }
        out
    }

    // ---- adding (at the end of each list, so the indices already used stay)

    pub fn string(&mut self, text: &[u8]) -> u64 {
        if let Some(i) = self.strings.iter().skip(1).position(|s| s == text) {
            return i as u64 + 1;
        }
        self.strings.push(text.to_vec());
        self.strings.len() as u64 - 1
    }

    pub fn namespace(&mut self, kind: u8, name: &[u8]) -> u64 {
        let entry = (kind, self.string(name));
        // Each private namespace is its own.
        if kind != NS_PRIVATE
            && let Some(i) = self.namespaces.iter().skip(1).position(|n| *n == entry)
        {
            return i as u64 + 1;
        }
        self.namespaces.push(entry);
        self.namespaces.len() as u64 - 1
    }

    pub fn qname(&mut self, ns: u64, name: &[u8]) -> u64 {
        let entry = vec![0x07, ns, self.string(name)];
        if let Some(i) = self.multinames.iter().skip(1).position(|m| *m == entry) {
            return i as u64 + 1;
        }
        self.multinames.push(entry);
        self.multinames.len() as u64 - 1
    }

    pub fn double(&mut self, v: f64, unique: bool) -> u64 {
        let raw = v.to_le_bytes().to_vec();
        if !unique && let Some(i) = self.doubles.iter().skip(1).position(|d| *d == raw) {
            return i as u64 + 1;
        }
        self.doubles.push(raw);
        self.doubles.len() as u64 - 1
    }

    pub fn method(&mut self, params: usize, name: u64, flags: u8) -> u64 {
        self.methods.push(Method {
            params: vec![0; params],
            returns: 0,
            name,
            flags,
            options: Vec::new(),
            param_names: Vec::new(),
        });
        self.methods.len() as u64 - 1
    }

    /// The index of the first body of `method`.
    pub fn body_of(&self, method: u64) -> Result<usize> {
        self.bodies
            .iter()
            .position(|b| b.method == method)
            .ok_or_else(|| Error::Other(format!("'no body for method {method}'")))
    }

    // ---- names

    pub fn text(&self, index: u64) -> String {
        if index == 0 {
            return "*".into();
        }
        match self.strings.get(index as usize) {
            Some(s) => String::from_utf8_lossy(s).into_owned(),
            None => "?".into(),
        }
    }

    /// `package:name` of a QName, the name alone for the others.
    pub fn name(&self, multiname: u64) -> String {
        if multiname == 0 {
            return "*".into();
        }
        let Some(m) = self.multinames.get(multiname as usize) else { return "?".into() };
        match m[0] as u8 {
            0x07 | 0x0D => {
                let ns = if m[1] != 0 {
                    self.namespaces.get(m[1] as usize).map_or("?".into(), |n| self.text(n.1))
                } else {
                    String::new()
                };
                if ns.is_empty() { self.text(m[2]) } else { format!("{ns}:{}", self.text(m[2])) }
            }
            0x09 | 0x0E | 0x0F | 0x10 => self.text(m[1]),
            TYPENAME => {
                let params: Vec<String> = m[3..].iter().map(|&p| self.name(p)).collect();
                format!("{}.<{}>", self.name(m[1]), params.join(","))
            }
            _ => "?".into(),
        }
    }

    /// The class index of a class named `name` (`package:Class`, or the bare class name).
    pub fn find_class(&self, name: &str) -> Result<usize> {
        for (i, inst) in self.instances.iter().enumerate() {
            let full = self.name(inst.name);
            if full == name || full.rsplit(':').next() == Some(name) {
                return Ok(i);
            }
        }
        Err(Error::Other(format!("'{name}'")))
    }
}

/// Counts and the names of classes, their bases and traits: no code, no strings beyond names.
pub fn describe(abc: &Abc) -> Result<()> {
    let mut text = format!(
        "ABC {}.{}: {} ints, {} uints, {} doubles, {} strings, {} namespaces, {} multinames\n",
        abc.major,
        abc.minor,
        abc.ints.len() - 1,
        abc.uints.len() - 1,
        abc.doubles.len() - 1,
        abc.strings.len() - 1,
        abc.namespaces.len() - 1,
        abc.multinames.len() - 1
    );
    text += &format!(
        "{} methods, {} bodies ({} bytes of code), {} classes, {} scripts\n",
        abc.methods.len(),
        abc.bodies.len(),
        abc.bodies.iter().map(|b| b.code.len()).sum::<usize>(),
        abc.instances.len(),
        abc.scripts.len()
    );
    out::write_text(&text);
    for (i, inst) in abc.instances.iter().enumerate() {
        let body = &abc.bodies[abc.body_of(inst.iinit)?];
        out::write_text(&format!(
            "class {i} {} : {}  iinit {} ({} bytes)  {} instance traits, {} class traits\n",
            abc.name(inst.name),
            abc.name(inst.super_name),
            inst.iinit,
            body.code.len(),
            inst.traits.len(),
            abc.classes[i].1.len()
        ));
    }
    for (i, (init, traits)) in abc.scripts.iter().enumerate() {
        let names: Vec<String> = traits.iter().map(|t| abc.name(t.name)).collect();
        out::write_text(&format!("script {i} init {init}: {}\n", names.join(", ")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u30_of_negatives_is_their_32_bits() {
        assert_eq!(u30(-1), vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(u30(5), vec![5]);
    }

    #[test]
    fn the_standalone_block_reads_back_byte_for_byte() {
        let names: Vec<String> = (4..8).map(|n| format!("Main_Button_{n}")).collect();
        let data = crate::ps::build_abc(&names);
        let abc = parse(&data).unwrap();
        assert_eq!(abc.serialize(), data);
        assert_eq!(abc.instances.len(), 5);
        assert_eq!(abc.name(abc.instances[1].name), "platform_xbsx.input_icons:Main_Button_4");
        assert_eq!(abc.name(abc.instances[1].super_name), "flash.display:MovieClip");
        assert_eq!(abc.find_class("Main").unwrap(), 0);
        assert!(abc.empty_as_one.ints && abc.empty_as_one.nssets);
    }

    #[test]
    fn added_entries_keep_the_indices() {
        let mut abc = parse(&crate::ps::build_abc(&["A".to_string()])).unwrap();
        let strings = abc.strings.len() as u64;
        assert_eq!(abc.string(b"A"), 5);
        assert_eq!(abc.string(b"new"), strings);
        let ns = abc.namespace(NS_PACKAGE, b"");
        assert_eq!(abc.namespace(NS_PACKAGE, b""), ns);
        assert_ne!(abc.namespace(NS_PRIVATE, b""), abc.namespace(NS_PRIVATE, b""));
        let q = abc.qname(ns, b"x");
        assert_eq!(abc.qname(ns, b"x"), q);
        assert_eq!(abc.double(0.0, false), abc.double(0.0, false));
        // The empty int and uint pools stay written as 1; the doubles grow from there.
        let mut out = parse(&abc.serialize()).unwrap();
        assert_eq!(out.serialize(), abc.serialize());
        out.double(2.0, false);
        assert_eq!(&out.serialize()[..7], &[0x10, 0x00, 0x2E, 0x00, 0x01, 0x01, 0x03]);
    }
}
