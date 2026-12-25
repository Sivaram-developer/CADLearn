// Provenance: Claude Sonnet 5.5 (claude-sonnet-5-5) · first drafted 2026-11-27 15:40 IST · last edited 2026-11-27 21:10 IST by Claude Sonnet 5.5 (claude-sonnet-5-5)
// Modified 2026-12-21 for CADL Phase 2.5 (Apache-2.0 §4(b)): added $DIMLFAC header var, Layer and
// EntityStyle attributes, HATCH 97/330 source handles and pattern metadata, extra DIMENSION fields,
// and budgeted additive ELLIPSE/SPLINE/MTEXT preservation into Drawing::extended_entities().
// See NOTICE-CIVKIT.md.

//! CivKit's DXF reader (D-27, ADR 0015): ASCII DXF R12–R2018 into a [`Drawing`], under a [`Budget`].
//!
//! The reader is iterative (no recursion), reads the input in place, and stores nothing without reserving it from the
//! budget first. A structural problem is an error naming its line; content 0.1 does not interpret is counted or noted,
//! never silently dropped.

use crate::ReadError;
use crate::budget::{BIndex, BStr, BVec, Budget, Scratch};
use crate::decode::{Encoding, decode, decoded_len};
use crate::model::{
    Block, Boundary, Dimension, Drawing, Edge, EdgeKind, Ellipse, Entity, EntityKind, EntityStyle,
    ExtendedEntity, ExtendedEntityKind, Hatch, HatchPath, Header, Insert, Layer, Mtext, NameId,
    Note, Point2, Point3, Polyline, PolylineSource, Spline, Text, Vertex, Where,
};
use crate::pairs::{Pair, Pairs};

/// Limits on what one read may contain (ADR 0015, Q-D). The heap itself is bounded by the [`Budget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The largest input accepted, in bytes; checked before reading.
    pub max_input_bytes: usize,
    /// The most vertices (or edges) in one polyline or hatch path.
    pub max_vertices: usize,
    /// The longest string kept (text, names), in bytes as written in the file.
    pub max_string_bytes: usize,
    /// The longest entity type name counted, in bytes.
    pub max_type_name_bytes: usize,
}

impl Limits {
    /// The default maximum DXF input size in bytes: 256 MiB.
    pub const DEFAULT_MAX_INPUT_BYTES: usize = 256 << 20;

    /// The default heap budget for reading a drawing and analysing it: 512 MiB.
    pub const DEFAULT_BUDGET_BYTES: usize = 512 << 20;
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: Self::DEFAULT_MAX_INPUT_BYTES,
            max_vertices: 1_000_000,
            max_string_bytes: 64 << 10,
            max_type_name_bytes: 256,
        }
    }
}

/// Reads an ASCII DXF file with the default [`Limits`]. The drawing's storage is reserved from `budget`, which later
/// analysis of the same drawing shares.
pub fn read_dxf(input: &[u8], budget: &Budget) -> Result<Drawing, ReadError> {
    read_dxf_with(input, budget, &Limits::default())
}

/// Reads an ASCII DXF file with the given limits.
pub fn read_dxf_with(input: &[u8], budget: &Budget, limits: &Limits) -> Result<Drawing, ReadError> {
    if input.len() > limits.max_input_bytes {
        return Err(ReadError::InputTooLarge {
            size: input.len(),
            limit: limits.max_input_bytes,
        });
    }
    if input.starts_with(b"AutoCAD Binary DXF") {
        return Err(ReadError::BinaryNotSupported);
    }
    let input = input.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(input);
    let mut reader = Reader::new(input, budget, limits)?;
    reader.read()?;
    reader.finish()
}

/// Group codes every entity states at most once: handle, linetype, layer, color, paper space,
/// extrusion, lineweight, true color, transparency.
const COMMON_ONCE: &[i32] = &[5, 6, 8, 62, 67, 210, 220, 230, 370, 420, 440];

/// Group codes already seen in the current entity or record (codes 0–1023; others are never tracked).
#[derive(Default)]
struct Seen([u64; 16]);

impl Seen {
    /// Marks `code`; returns whether it was already marked.
    fn set(&mut self, code: i32) -> bool {
        let Ok(c) = usize::try_from(code) else {
            return false;
        };
        let Some(word) = self.0.get_mut(c / 64) else {
            return false;
        };
        let bit = 1u64 << (c % 64);
        let was = *word & bit != 0;
        *word |= bit;
        was
    }
}

/// A layer or block name defined a second time.
fn defined_twice(line: u64) -> ReadError {
    ReadError::Malformed {
        line,
        expected: "each layer and block defined once",
    }
}

/// The position of the next list entry, as an index id.
fn position(len: usize, budget: &Budget) -> Result<u32, ReadError> {
    u32::try_from(len).map_err(|_| ReadError::BudgetExhausted {
        requested: 0,
        limit: budget.limit(),
    })
}

fn repeated(p: &Pair) -> ReadError {
    ReadError::Malformed {
        line: p.line,
        expected: "one value for each group code of this entity",
    }
}

/// Fields every entity has.
struct Common {
    layer: NameId,
    handle: Option<u64>,
    paper_space: bool,
    extrusion: Point3,
    style: EntityStyle,
}

impl Common {
    fn entity(self, kind: EntityKind) -> Entity {
        Entity {
            layer: self.layer,
            handle: self.handle,
            paper_space: self.paper_space,
            extrusion: self.extrusion,
            style: self.style,
            kind,
        }
    }
}

struct Reader<'a, 'l> {
    pairs: Pairs<'a>,
    budget: Budget,
    limits: &'l Limits,
    drawing: Drawing,
    encoding: Encoding,
    scratch: Scratch,
    undecodable: u64,
    layer0: NameId,
    /// Lookup of `drawing.names` by text, while reading only.
    name_index: BIndex,
    /// Lookup of `drawing.unsupported` by (type, layer, where), while reading only.
    unsupported_index: BIndex,
    /// The block whose entities are being read, if any.
    current_block: Option<NameId>,
    /// Layers and blocks defined so far, by name, so a second definition is refused.
    layer_index: BIndex,
    block_index: BIndex,
}

/// Header variables read.
#[derive(Clone, Copy)]
enum Var {
    AcadVer = 1,
    InsUnits = 2,
    Measurement = 3,
    CodePage = 4,
    DimLFac = 5,
    Other = 0,
}

impl<'a, 'l> Reader<'a, 'l> {
    fn new(input: &'a [u8], budget: &Budget, limits: &'l Limits) -> Result<Self, ReadError> {
        let drawing = Drawing {
            header: Header::default(),
            layers: BVec::new(budget),
            blocks: BVec::new(budget),
            entities: BVec::new(budget),
            extended_entities: BVec::new(budget),
            unsupported: BVec::new(budget),
            notes: BVec::new(budget),
            names: BVec::new(budget),
        };
        let mut reader = Self {
            pairs: Pairs::new(input),
            budget: budget.clone(),
            limits,
            drawing,
            encoding: Encoding::AsciiOnly,
            scratch: Scratch::new(budget),
            undecodable: 0,
            layer0: NameId(0),
            name_index: BIndex::new(budget),
            unsupported_index: BIndex::new(budget),
            current_block: None,
            layer_index: BIndex::new(budget),
            block_index: BIndex::new(budget),
        };
        reader.layer0 = reader.intern_str("0")?;
        Ok(reader)
    }

    // ---------------------------------------------------------------- names and strings

    /// Interns the scratch buffer's text.
    fn intern_scratch(&mut self) -> Result<NameId, ReadError> {
        let Self {
            scratch,
            drawing,
            budget,
            name_index,
            ..
        } = self;
        let text = scratch.as_str();
        let names = &mut drawing.names;
        let hash = name_index.hash(text);
        if let Some(id) = name_index.find(hash, |id| &*names[id as usize] == text) {
            return Ok(NameId(id));
        }
        let id = u32::try_from(names.len()).map_err(|_| ReadError::BudgetExhausted {
            requested: 0,
            limit: budget.limit(),
        })?;
        names.push(BStr::build(budget, text.len(), |s| s.push_str(text))?)?;
        let names = &*names;
        name_index.insert(hash, id, |h, old| {
            use std::hash::BuildHasher;
            h.hash_one(&*names[old as usize])
        })?;
        Ok(NameId(id))
    }

    fn intern_str(&mut self, text: &str) -> Result<NameId, ReadError> {
        self.scratch.prepare(text.len())?.push_str(text);
        self.intern_scratch()
    }

    /// Interns a value's bytes, decoded, refusing values longer than `limit`.
    fn intern_bytes(&mut self, bytes: &[u8], line: u64, limit: usize) -> Result<NameId, ReadError> {
        if bytes.len() > limit {
            return Err(ReadError::StringTooLong { line, limit });
        }
        let (len, replaced) = decoded_len(bytes, self.encoding);
        let encoding = self.encoding;
        let buffer = self.scratch.prepare(len)?;
        decode(bytes, encoding, |c| buffer.push(c));
        if replaced {
            self.undecodable += 1;
        }
        self.intern_scratch()
    }

    /// A name from a value (layer, block, pattern), with the string limit.
    fn name(&mut self, p: &Pair) -> Result<NameId, ReadError> {
        self.intern_bytes(p.value, p.line, self.limits.max_string_bytes)
    }

    /// A string value kept as text (TEXT, dimension override).
    fn text(&mut self, p: &Pair) -> Result<BStr, ReadError> {
        let limit = self.limits.max_string_bytes;
        if p.value.len() > limit {
            return Err(ReadError::StringTooLong {
                line: p.line,
                limit,
            });
        }
        let (len, replaced) = decoded_len(p.value, self.encoding);
        if replaced {
            self.undecodable += 1;
        }
        let encoding = self.encoding;
        BStr::build(&self.budget, len, |s| {
            decode(p.value, encoding, |c| s.push(c));
        })
    }

    // ---------------------------------------------------------------- sections

    fn read(&mut self) -> Result<(), ReadError> {
        loop {
            let p = self.pairs.expect()?;
            if p.code == 999 {
                continue;
            }
            if p.code != 0 {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 SECTION or 0 EOF",
                });
            }
            if p.is("EOF") {
                return Ok(());
            }
            if !p.is("SECTION") {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 SECTION or 0 EOF",
                });
            }
            let name = self.pairs.expect()?;
            if name.code != 2 {
                return Err(ReadError::Malformed {
                    line: name.line,
                    expected: "2 and a section name",
                });
            }
            match name.trimmed() {
                b"HEADER" => {
                    self.header()?;
                    self.encoding = self.encoding_from_header();
                }
                b"TABLES" => self.tables()?,
                b"BLOCKS" => self.blocks()?,
                b"ENTITIES" => {
                    let mut list =
                        std::mem::replace(&mut self.drawing.entities, BVec::new(&self.budget));
                    let r = self.entities(b"ENDSEC", &mut list);
                    self.drawing.entities = list;
                    r?;
                }
                _ => self.skip_section()?,
            }
        }
    }

    fn skip_section(&mut self) -> Result<(), ReadError> {
        loop {
            let p = self.pairs.expect()?;
            if p.code == 0 && p.is("ENDSEC") {
                return Ok(());
            }
        }
    }

    fn header(&mut self) -> Result<(), ReadError> {
        let mut var = Var::Other;
        let mut seen = Seen::default();
        loop {
            let p = self.pairs.expect()?;
            match p.code {
                0 if p.is("ENDSEC") => return Ok(()),
                0 => {
                    return Err(ReadError::Malformed {
                        line: p.line,
                        expected: "0 ENDSEC",
                    });
                }
                9 => {
                    var = match p.trimmed() {
                        b"$ACADVER" => Var::AcadVer,
                        b"$INSUNITS" => Var::InsUnits,
                        b"$MEASUREMENT" => Var::Measurement,
                        b"$DWGCODEPAGE" => Var::CodePage,
                        b"$DIMLFAC" => Var::DimLFac,
                        _ => Var::Other,
                    };
                    if !matches!(var, Var::Other) && seen.set(var as i32) {
                        return Err(repeated(&p));
                    }
                }
                // Each variable's name appears once (checked above), so a value already set here is a second value
                // for the same variable: ambiguous, refused.
                code => {
                    let h = &self.drawing.header;
                    let already = match (var, code) {
                        (Var::AcadVer, 1) => h.acadver.is_some(),
                        (Var::InsUnits, 70) => h.insunits.is_some(),
                        (Var::Measurement, 70) => h.measurement.is_some(),
                        (Var::CodePage, 3) => h.codepage.is_some(),
                        (Var::DimLFac, 40) => h.dimlfac.is_some(),
                        _ => false,
                    };
                    if already {
                        return Err(repeated(&p));
                    }
                    match (var, code) {
                        (Var::AcadVer, 1) => {
                            let v = self.intern_bytes(
                                p.trimmed(),
                                p.line,
                                self.limits.max_type_name_bytes,
                            )?;
                            self.drawing.header.acadver = Some(v);
                        }
                        (Var::InsUnits, 70) => self.drawing.header.insunits = Some(p.int()?),
                        (Var::Measurement, 70) => self.drawing.header.measurement = Some(p.int()?),
                        (Var::CodePage, 3) => {
                            let v = self.intern_bytes(
                                p.trimmed(),
                                p.line,
                                self.limits.max_type_name_bytes,
                            )?;
                            self.drawing.header.codepage = Some(v);
                        }
                        (Var::DimLFac, 40) => self.drawing.header.dimlfac = Some(p.f64()?),
                        _ => {}
                    }
                }
            }
        }
    }

    fn encoding_from_header(&self) -> Encoding {
        let version = self
            .drawing
            .acadver()
            .and_then(|v| v.strip_prefix("AC"))
            .and_then(|n| n.parse::<u32>().ok());
        if version.is_some_and(|v| v >= 1021) {
            return Encoding::Utf8;
        }
        match self.drawing.codepage() {
            Some(cp) if cp.eq_ignore_ascii_case("ANSI_1252") => Encoding::Ansi1252,
            _ => Encoding::AsciiOnly,
        }
    }

    fn tables(&mut self) -> Result<(), ReadError> {
        loop {
            let p = self.pairs.expect()?;
            if p.code != 0 {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 TABLE or 0 ENDSEC",
                });
            }
            if p.is("ENDSEC") {
                return Ok(());
            }
            if !p.is("TABLE") {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 TABLE or 0 ENDSEC",
                });
            }
            let name = self.pairs.expect()?;
            if name.code != 2 {
                return Err(ReadError::Malformed {
                    line: name.line,
                    expected: "2 and a table name",
                });
            }
            let layers = name.is("LAYER");
            self.pairs.skip_fields()?;
            loop {
                let p = self.pairs.expect()?;
                if p.code != 0 {
                    return Err(ReadError::Malformed {
                        line: p.line,
                        expected: "0 and a table record",
                    });
                }
                if p.is("ENDTAB") {
                    self.pairs.skip_fields()?;
                    break;
                }
                if p.is("ENDSEC") {
                    return Err(ReadError::Malformed {
                        line: p.line,
                        expected: "0 ENDTAB",
                    });
                }
                if layers && p.is("LAYER") {
                    self.layer_record()?;
                } else {
                    self.pairs.skip_fields()?;
                }
            }
        }
    }

    fn layer_record(&mut self) -> Result<(), ReadError> {
        let (mut name, mut flags, mut color_raw, mut linetype, mut lineweight) =
            (None, 0i32, None, None, None);
        let mut seen = Seen::default();
        while let Some(p) = self.field_once(&mut seen, &[2, 6, 70, 62, 370])? {
            match p.code {
                2 => name = Some((self.name(&p)?, p.line)),
                6 => linetype = Some(self.name(&p)?),
                70 => flags = p.int()?,
                62 => color_raw = Some(p.int::<i16>()?),
                370 => lineweight = Some(p.int::<i32>()?),
                _ => {}
            }
        }
        if let Some((name, line)) = name {
            let layers = &self.drawing.layers;
            let hash = self.layer_index.hash(&name.0);
            if self
                .layer_index
                .find(hash, |i| layers[i as usize].name == name)
                .is_some()
            {
                return Err(defined_twice(line));
            }
            let id = position(layers.len(), &self.budget)?;
            self.layer_index.insert(hash, id, |h, old| {
                use std::hash::BuildHasher;
                h.hash_one(layers[old as usize].name.0)
            })?;
            self.drawing.layers.push(Layer {
                name,
                frozen: flags & 1 != 0,
                off: color_raw.is_some_and(|c| c < 0),
                color_raw,
                linetype,
                lineweight,
            })?;
        }
        Ok(())
    }

    fn blocks(&mut self) -> Result<(), ReadError> {
        loop {
            let p = self.pairs.expect()?;
            if p.code == 999 {
                continue;
            }
            if p.code != 0 {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 BLOCK or 0 ENDSEC",
                });
            }
            if p.is("ENDSEC") {
                return Ok(());
            }
            if !p.is("BLOCK") {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 BLOCK or 0 ENDSEC",
                });
            }
            let (mut name, mut base) = (None, Point3::default());
            let mut seen = Seen::default();
            while let Some(f) = self.field_once(&mut seen, &[2, 10, 20, 30])? {
                match f.code {
                    2 if name.is_none() => name = Some((self.name(&f)?, f.line)),
                    10 => base.x = f.f64()?,
                    20 => base.y = f.f64()?,
                    30 => base.z = f.f64()?,
                    _ => {}
                }
            }
            let (name, line) = match name {
                Some(n) => n,
                None => (self.intern_str("")?, p.line),
            };
            let blocks = &self.drawing.blocks;
            let hash = self.block_index.hash(&name.0);
            if self
                .block_index
                .find(hash, |i| blocks[i as usize].name == name)
                .is_some()
            {
                return Err(defined_twice(line));
            }
            let id = position(blocks.len(), &self.budget)?;
            self.block_index.insert(hash, id, |h, old| {
                use std::hash::BuildHasher;
                h.hash_one(blocks[old as usize].name.0)
            })?;
            let mut entities = BVec::new(&self.budget);
            self.current_block = Some(name);
            self.entities(b"ENDBLK", &mut entities)?;
            self.current_block = None;
            self.drawing.blocks.push(Block {
                name,
                base,
                entities,
            })?;
        }
    }

    /// Reads entities until `0 <stop>` (`ENDSEC` or `ENDBLK`), which it consumes.
    fn entities(&mut self, stop: &[u8], list: &mut BVec<Entity>) -> Result<(), ReadError> {
        let expected = if stop == b"ENDBLK" {
            "0 ENDBLK"
        } else {
            "0 ENDSEC"
        };
        loop {
            let p = self.pairs.expect()?;
            if p.code == 999 {
                continue;
            }
            if p.code != 0 {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected: "0 and an entity type",
                });
            }
            let kw = p.trimmed();
            if kw == stop {
                self.pairs.skip_fields()?;
                return Ok(());
            }
            if matches!(kw, b"ENDSEC" | b"ENDBLK" | b"EOF" | b"BLOCK" | b"SECTION") {
                return Err(ReadError::Malformed {
                    line: p.line,
                    expected,
                });
            }
            self.entity(kw, p.line, list)?;
        }
    }

    // ---------------------------------------------------------------- entities

    fn common(&mut self, c: &mut Common, p: &Pair) -> Result<bool, ReadError> {
        match p.code {
            8 => c.layer = self.name(p)?,
            5 => c.handle = p.handle(),
            6 => c.style.linetype = Some(self.name(p)?),
            62 => c.style.color_aci = Some(p.int::<i16>()?),
            67 => c.paper_space = p.int::<i32>()? == 1,
            210 => c.extrusion.x = p.f64()?,
            220 => c.extrusion.y = p.f64()?,
            230 => c.extrusion.z = p.f64()?,
            370 => c.style.lineweight = Some(p.int::<i32>()?),
            420 => c.style.true_color = Some(p.int::<u32>()?),
            440 => c.style.transparency = Some(p.int::<i32>()?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn new_common(&self) -> Common {
        Common {
            layer: self.layer0,
            handle: None,
            paper_space: false,
            extrusion: Point3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            style: EntityStyle::default(),
        }
    }

    fn current_place(&self, paper_space: bool) -> Where {
        match self.current_block {
            Some(b) => Where::Block(b),
            None if paper_space => Where::PaperSpace,
            None => Where::ModelSpace,
        }
    }

    fn count_unsupported(
        &mut self,
        kind: NameId,
        layer: NameId,
        paper_space: bool,
    ) -> Result<(), ReadError> {
        let place = match self.current_block {
            Some(b) => Where::Block(b),
            None if paper_space => Where::PaperSpace,
            None => Where::ModelSpace,
        };
        let counts = &mut self.drawing.unsupported;
        let key = (kind.0, layer.0, place);
        let hash = self.unsupported_index.hash(&key);
        if let Some(i) = self
            .unsupported_index
            .find(hash, |i| counts[i as usize].0 == (kind, layer, place))
        {
            counts[i as usize].1 += 1;
            return Ok(());
        }
        let id = u32::try_from(counts.len()).map_err(|_| ReadError::BudgetExhausted {
            requested: 0,
            limit: self.budget.limit(),
        })?;
        counts.push(((kind, layer, place), 1))?;
        let counts = &*counts;
        self.unsupported_index.insert(hash, id, |h, old| {
            use std::hash::BuildHasher;
            let ((k, l, w), _) = counts[old as usize];
            h.hash_one((k.0, l.0, w))
        })
    }

    fn vertex_cap(&self, count: usize, line: u64) -> Result<(), ReadError> {
        if count >= self.limits.max_vertices {
            return Err(ReadError::TooManyVertices {
                line,
                limit: self.limits.max_vertices,
            });
        }
        Ok(())
    }

    fn entity(&mut self, kw: &[u8], line: u64, list: &mut BVec<Entity>) -> Result<(), ReadError> {
        let mut c = self.new_common();
        let kind = match kw {
            b"LINE" => {
                let (mut s, mut e) = (Point3::default(), Point3::default());
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(&mut seen, &[10, 20, 30, 11, 21, 31])? {
                    if self.common(&mut c, &p)? {
                        continue;
                    }
                    match p.code {
                        10 => s.x = p.f64()?,
                        20 => s.y = p.f64()?,
                        30 => s.z = p.f64()?,
                        11 => e.x = p.f64()?,
                        21 => e.y = p.f64()?,
                        31 => e.z = p.f64()?,
                        _ => {}
                    }
                }
                EntityKind::Line { start: s, end: e }
            }
            b"CIRCLE" | b"ARC" => {
                let (mut center, mut radius, mut start_deg, mut end_deg) =
                    (Point3::default(), 0.0, 0.0, 0.0);
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(&mut seen, &[10, 20, 30, 40, 50, 51])? {
                    if self.common(&mut c, &p)? {
                        continue;
                    }
                    match p.code {
                        10 => center.x = p.f64()?,
                        20 => center.y = p.f64()?,
                        30 => center.z = p.f64()?,
                        40 => radius = p.f64()?,
                        50 => start_deg = p.f64()?,
                        51 => end_deg = p.f64()?,
                        _ => {}
                    }
                }
                if kw == b"CIRCLE" {
                    EntityKind::Circle { center, radius }
                } else {
                    EntityKind::Arc {
                        center,
                        radius,
                        start_deg,
                        end_deg,
                    }
                }
            }
            b"LWPOLYLINE" => {
                let (mut vertices, mut flags, mut elevation) = (BVec::new(&self.budget), 0i32, 0.0);
                // Whether the current vertex already has its y (20) and its bulge (42).
                let (mut has_y, mut has_bulge) = (true, true);
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(&mut seen, &[70, 38])? {
                    if self.common(&mut c, &p)? {
                        continue;
                    }
                    match p.code {
                        10 => {
                            self.vertex_cap(vertices.len(), p.line)?;
                            vertices.push(Vertex {
                                x: p.f64()?,
                                y: 0.0,
                                bulge: 0.0,
                            })?;
                            (has_y, has_bulge) = (false, false);
                        }
                        20 => {
                            let y = p.f64()?;
                            match vertices.last_mut() {
                                Some(v) if !has_y => v.y = y,
                                _ => return Err(repeated(&p)),
                            }
                            has_y = true;
                        }
                        42 => {
                            let b = p.f64()?;
                            match vertices.last_mut() {
                                Some(v) if !has_bulge => v.bulge = b,
                                _ => return Err(repeated(&p)),
                            }
                            has_bulge = true;
                        }
                        70 => flags = p.int()?,
                        38 => elevation = p.f64()?,
                        _ => {}
                    }
                }
                EntityKind::Polyline(Polyline {
                    vertices,
                    closed: flags & 1 != 0,
                    elevation,
                    source: PolylineSource::Lightweight,
                })
            }
            b"POLYLINE" => match self.old_polyline(&mut c)? {
                Some(kind) => kind,
                None => return Ok(()),
            },
            b"TEXT" => {
                let (mut point, mut height, mut rotation_deg, mut value) =
                    (Point3::default(), 0.0, 0.0, None);
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(&mut seen, &[10, 20, 30, 40, 50, 1])? {
                    if self.common(&mut c, &p)? {
                        continue;
                    }
                    match p.code {
                        10 => point.x = p.f64()?,
                        20 => point.y = p.f64()?,
                        30 => point.z = p.f64()?,
                        40 => height = p.f64()?,
                        50 => rotation_deg = p.f64()?,
                        1 => value = Some(self.text(&p)?),
                        _ => {}
                    }
                }
                let value = match value {
                    Some(v) => v,
                    None => BStr::build(&self.budget, 0, |_| {})?,
                };
                EntityKind::Text(Text {
                    point,
                    height,
                    rotation_deg,
                    value,
                })
            }
            b"INSERT" => return self.insert(c, list),
            b"HATCH" => self.hatch(&mut c)?,
            b"DIMENSION" => {
                let mut d = Dimension {
                    dim_type: 0,
                    measurement: None,
                    text: None,
                    def_point: None,
                    text_midpoint: None,
                    first_point: Point3::default(),
                    second_point: Point3::default(),
                    third_point: None,
                    fourth_point: None,
                    rotation_deg: None,
                    dim_style: None,
                    block: None,
                };
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(
                    &mut seen,
                    &[
                        2, 3, 70, 42, 50, 1, 10, 20, 30, 11, 21, 31, 13, 23, 33, 14, 24, 34, 15,
                        25, 35, 16, 26, 36,
                    ],
                )? {
                    if self.common(&mut c, &p)? {
                        continue;
                    }
                    match p.code {
                        2 => d.block = Some(self.name(&p)?),
                        3 => d.dim_style = Some(self.name(&p)?),
                        70 => d.dim_type = (p.int::<i32>()? & 7) as u8,
                        42 => d.measurement = Some(p.f64()?),
                        50 => d.rotation_deg = Some(p.f64()?),
                        1 => d.text = Some(self.text(&p)?),
                        10 => d.def_point.get_or_insert_with(Point3::default).x = p.f64()?,
                        20 => d.def_point.get_or_insert_with(Point3::default).y = p.f64()?,
                        30 => d.def_point.get_or_insert_with(Point3::default).z = p.f64()?,
                        11 => d.text_midpoint.get_or_insert_with(Point3::default).x = p.f64()?,
                        21 => d.text_midpoint.get_or_insert_with(Point3::default).y = p.f64()?,
                        31 => d.text_midpoint.get_or_insert_with(Point3::default).z = p.f64()?,
                        13 => d.first_point.x = p.f64()?,
                        23 => d.first_point.y = p.f64()?,
                        33 => d.first_point.z = p.f64()?,
                        14 => d.second_point.x = p.f64()?,
                        24 => d.second_point.y = p.f64()?,
                        34 => d.second_point.z = p.f64()?,
                        15 => d.third_point.get_or_insert_with(Point3::default).x = p.f64()?,
                        25 => d.third_point.get_or_insert_with(Point3::default).y = p.f64()?,
                        35 => d.third_point.get_or_insert_with(Point3::default).z = p.f64()?,
                        16 => d.fourth_point.get_or_insert_with(Point3::default).x = p.f64()?,
                        26 => d.fourth_point.get_or_insert_with(Point3::default).y = p.f64()?,
                        36 => d.fourth_point.get_or_insert_with(Point3::default).z = p.f64()?,
                        _ => {}
                    }
                }
                EntityKind::Dimension(d)
            }
            b"ELLIPSE" => return self.parse_ellipse(c),
            b"SPLINE" => return self.parse_spline(c),
            b"MTEXT" => return self.parse_mtext(c),
            other => {
                let kind = self.intern_bytes(other, line, self.limits.max_type_name_bytes)?;
                let mut seen = Seen::default();
                while let Some(p) = self.field_once(&mut seen, &[])? {
                    self.common(&mut c, &p)?;
                }
                return self.count_unsupported(kind, c.layer, c.paper_space);
            }
        };
        list.push(c.entity(kind))
    }

    /// An old POLYLINE with its VERTEX entities and SEQEND. 3D polylines, meshes, polyface meshes and curve- or
    /// spline-fitted polylines are counted as unsupported (their vertices consumed, not kept).
    fn old_polyline(&mut self, c: &mut Common) -> Result<Option<EntityKind>, ReadError> {
        let (mut flags, mut elevation) = (0i32, 0.0);
        let mut seen = Seen::default();
        while let Some(p) = self.field_once(&mut seen, &[70, 30])? {
            if self.common(c, &p)? {
                continue;
            }
            match p.code {
                70 => flags = p.int()?,
                30 => elevation = p.f64()?,
                _ => {}
            }
        }
        let unsupported = if flags & 8 != 0 {
            Some("POLYLINE (3D)")
        } else if flags & 16 != 0 {
            Some("POLYLINE (mesh)")
        } else if flags & 64 != 0 {
            Some("POLYLINE (polyface)")
        } else if flags & 6 != 0 {
            Some("POLYLINE (fitted)")
        } else {
            None
        };
        let mut vertices = BVec::new(&self.budget);
        loop {
            match self.pairs.peek()? {
                Some(p) if p.code == 0 && p.is("VERTEX") => {
                    self.pairs.next()?;
                    let (mut v, mut vflags) = (Vertex::default(), 0i32);
                    let mut seen = Seen::default();
                    while let Some(f) = self.field_once(&mut seen, &[10, 20, 42, 70])? {
                        match f.code {
                            10 => v.x = f.f64()?,
                            20 => v.y = f.f64()?,
                            42 => v.bulge = f.f64()?,
                            70 => vflags = f.int()?,
                            _ => {}
                        }
                    }
                    // Flag 16 marks a spline frame control point, not a vertex of the shape.
                    if unsupported.is_none() && vflags & 16 == 0 {
                        self.vertex_cap(vertices.len(), p.line)?;
                        vertices.push(v)?;
                    }
                }
                Some(p) if p.code == 0 && p.is("SEQEND") => {
                    self.pairs.next()?;
                    self.pairs.skip_fields()?;
                    break;
                }
                _ => break,
            }
        }
        if let Some(name) = unsupported {
            let kind = self.intern_str(name)?;
            self.count_unsupported(kind, c.layer, c.paper_space)?;
            return Ok(None);
        }
        Ok(Some(EntityKind::Polyline(Polyline {
            vertices,
            closed: flags & 1 != 0,
            elevation,
            source: PolylineSource::Old,
        })))
    }

    /// INSERT (and MINSERT arrays), then its ATTRIB entities and SEQEND when group 66 says they follow. Attributes
    /// are not interpreted in 0.1: they are counted.
    fn insert(&mut self, mut c: Common, list: &mut BVec<Entity>) -> Result<(), ReadError> {
        let mut i = Insert {
            block: self.layer0,
            point: Point3::default(),
            scale: Point3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            rotation_deg: 0.0,
            columns: 1,
            rows: 1,
            column_spacing: 0.0,
            row_spacing: 0.0,
        };
        let (mut block, mut attributes) = (None, false);
        let mut seen = Seen::default();
        while let Some(p) = self.field_once(
            &mut seen,
            &[2, 10, 20, 30, 41, 42, 43, 50, 70, 71, 44, 45, 66],
        )? {
            if self.common(&mut c, &p)? {
                continue;
            }
            match p.code {
                2 => block = Some(self.name(&p)?),
                10 => i.point.x = p.f64()?,
                20 => i.point.y = p.f64()?,
                30 => i.point.z = p.f64()?,
                41 => i.scale.x = p.f64()?,
                42 => i.scale.y = p.f64()?,
                43 => i.scale.z = p.f64()?,
                50 => i.rotation_deg = p.f64()?,
                70 => i.columns = p.int::<i32>()?.max(1).unsigned_abs(),
                71 => i.rows = p.int::<i32>()?.max(1).unsigned_abs(),
                44 => i.column_spacing = p.f64()?,
                45 => i.row_spacing = p.f64()?,
                66 => attributes = p.int::<i32>()? == 1,
                _ => {}
            }
        }
        i.block = match block {
            Some(b) => b,
            None => self.intern_str("")?,
        };
        list.push(c.entity(EntityKind::Insert(i)))?;
        if attributes {
            let attrib = self.intern_str("ATTRIB")?;
            loop {
                match self.pairs.peek()? {
                    Some(p) if p.code == 0 && p.is("ATTRIB") => {
                        self.pairs.next()?;
                        let mut a = self.new_common();
                        let mut seen = Seen::default();
                        while let Some(f) = self.field_once(&mut seen, &[])? {
                            self.common(&mut a, &f)?;
                        }
                        self.count_unsupported(attrib, a.layer, a.paper_space)?;
                    }
                    Some(p) if p.code == 0 && p.is("SEQEND") => {
                        self.pairs.next()?;
                        self.pairs.skip_fields()?;
                        break;
                    }
                    _ => break,
                }
            }
        }
        Ok(())
    }

    fn parse_ellipse(&mut self, mut c: Common) -> Result<(), ReadError> {
        let mut e = Ellipse {
            center: None,
            major_axis: None,
            ratio: None,
            start_param: None,
            end_param: None,
        };
        let mut seen = Seen::default();
        while let Some(p) = self.field_once(&mut seen, &[10, 20, 30, 11, 21, 31, 40, 41, 42])? {
            if self.common(&mut c, &p)? {
                continue;
            }
            match p.code {
                10 => e.center.get_or_insert_with(Point3::default).x = p.f64()?,
                20 => e.center.get_or_insert_with(Point3::default).y = p.f64()?,
                30 => e.center.get_or_insert_with(Point3::default).z = p.f64()?,
                11 => e.major_axis.get_or_insert_with(Point3::default).x = p.f64()?,
                21 => e.major_axis.get_or_insert_with(Point3::default).y = p.f64()?,
                31 => e.major_axis.get_or_insert_with(Point3::default).z = p.f64()?,
                40 => e.ratio = Some(p.f64()?),
                41 => e.start_param = Some(p.f64()?),
                42 => e.end_param = Some(p.f64()?),
                _ => {}
            }
        }
        let kind_name = self.intern_str("ELLIPSE")?;
        let place = self.current_place(c.paper_space);
        self.drawing.extended_entities.push(ExtendedEntity {
            place,
            layer: c.layer,
            handle: c.handle,
            paper_space: c.paper_space,
            extrusion: c.extrusion,
            style: c.style,
            kind: ExtendedEntityKind::Ellipse(e),
        })?;
        // Keep Drawing::unsupported() and drawing.analyze backward-compatible.
        self.count_unsupported(kind_name, c.layer, c.paper_space)
    }

    fn parse_spline(&mut self, mut c: Common) -> Result<(), ReadError> {
        let mut flags = None;
        let mut degree = None;
        let mut declared_knots = None;
        let mut declared_control_points = None;
        let mut declared_fit_points = None;
        let mut start_tangent: Option<Point3> = None;
        let mut end_tangent: Option<Point3> = None;
        let mut knots = BVec::new(&self.budget);
        let mut weights = BVec::new(&self.budget);
        let mut control_points = BVec::new(&self.budget);
        let mut fit_points = BVec::new(&self.budget);
        let mut malformed_counts = false;
        let (mut has_cy, mut has_cz) = (true, true);
        let (mut has_fy, mut has_fz) = (true, true);
        let mut seen = Seen::default();

        while let Some(p) =
            self.field_once(&mut seen, &[70, 71, 72, 73, 74, 12, 22, 32, 13, 23, 33])?
        {
            if self.common(&mut c, &p)? {
                continue;
            }
            match p.code {
                70 => flags = Some(p.int::<i32>()?),
                71 => degree = Some(p.int::<i32>()?),
                72 => match self.optional_declared_count(&p)? {
                    Some(n) => declared_knots = Some(n),
                    None => malformed_counts = true,
                },
                73 => match self.optional_declared_count(&p)? {
                    Some(n) => declared_control_points = Some(n),
                    None => malformed_counts = true,
                },
                74 => match self.optional_declared_count(&p)? {
                    Some(n) => declared_fit_points = Some(n),
                    None => malformed_counts = true,
                },
                40 => {
                    self.vertex_cap(knots.len(), p.line)?;
                    knots.push(p.f64()?)?;
                }
                41 => {
                    self.vertex_cap(weights.len(), p.line)?;
                    weights.push(p.f64()?)?;
                }
                10 => {
                    self.vertex_cap(control_points.len(), p.line)?;
                    control_points.push(Point3 {
                        x: p.f64()?,
                        y: 0.0,
                        z: 0.0,
                    })?;
                    (has_cy, has_cz) = (false, false);
                }
                20 => {
                    let y = p.f64()?;
                    match control_points.last_mut() {
                        Some(pt) if !has_cy => pt.y = y,
                        _ => return Err(repeated(&p)),
                    }
                    has_cy = true;
                }
                30 => {
                    let z = p.f64()?;
                    match control_points.last_mut() {
                        Some(pt) if !has_cz => pt.z = z,
                        _ => return Err(repeated(&p)),
                    }
                    has_cz = true;
                }
                11 => {
                    self.vertex_cap(fit_points.len(), p.line)?;
                    fit_points.push(Point3 {
                        x: p.f64()?,
                        y: 0.0,
                        z: 0.0,
                    })?;
                    (has_fy, has_fz) = (false, false);
                }
                21 => {
                    let y = p.f64()?;
                    match fit_points.last_mut() {
                        Some(pt) if !has_fy => pt.y = y,
                        _ => return Err(repeated(&p)),
                    }
                    has_fy = true;
                }
                31 => {
                    let z = p.f64()?;
                    match fit_points.last_mut() {
                        Some(pt) if !has_fz => pt.z = z,
                        _ => return Err(repeated(&p)),
                    }
                    has_fz = true;
                }
                12 => start_tangent.get_or_insert_with(Point3::default).x = p.f64()?,
                22 => start_tangent.get_or_insert_with(Point3::default).y = p.f64()?,
                32 => start_tangent.get_or_insert_with(Point3::default).z = p.f64()?,
                13 => end_tangent.get_or_insert_with(Point3::default).x = p.f64()?,
                23 => end_tangent.get_or_insert_with(Point3::default).y = p.f64()?,
                33 => end_tangent.get_or_insert_with(Point3::default).z = p.f64()?,
                _ => {}
            }
        }

        if declared_knots.is_some_and(|n| n != knots.len())
            || declared_control_points.is_some_and(|n| n != control_points.len())
            || declared_fit_points.is_some_and(|n| n != fit_points.len())
            || (!weights.is_empty() && weights.len() != control_points.len())
        {
            malformed_counts = true;
        }
        if malformed_counts {
            self.drawing
                .notes
                .push(Note::SplineCountMismatch { handle: c.handle })?;
        }

        let kind_name = self.intern_str("SPLINE")?;
        let place = self.current_place(c.paper_space);
        self.drawing.extended_entities.push(ExtendedEntity {
            place,
            layer: c.layer,
            handle: c.handle,
            paper_space: c.paper_space,
            extrusion: c.extrusion,
            style: c.style,
            kind: ExtendedEntityKind::Spline(Spline {
                flags,
                degree,
                declared_knots,
                declared_control_points,
                declared_fit_points,
                knots,
                weights,
                control_points,
                fit_points,
                start_tangent,
                end_tangent,
                malformed_counts,
            }),
        })?;
        // Keep Drawing::unsupported() and drawing.analyze backward-compatible.
        self.count_unsupported(kind_name, c.layer, c.paper_space)
    }

    fn optional_declared_count(&self, p: &Pair) -> Result<Option<usize>, ReadError> {
        let n: i64 = p.int()?;
        if n < 0 {
            return Ok(None);
        }
        let n = usize::try_from(n).map_err(|_| ReadError::InvalidNumber {
            line: p.line,
            code: p.code,
        })?;
        if n > self.limits.max_vertices {
            return Err(ReadError::TooManyVertices {
                line: p.line,
                limit: self.limits.max_vertices,
            });
        }
        Ok(Some(n))
    }

    fn parse_mtext(&mut self, mut c: Common) -> Result<(), ReadError> {
        let mut point: Option<Point3> = None;
        let mut height = None;
        let mut reference_width = None;
        let mut attachment_point = None;
        let mut drawing_direction = None;
        let mut text_style = None;
        let mut rotation_raw = None;
        let mut x_axis_dir: Option<Point3> = None;
        let mut raw_text = BVec::new(&self.budget);
        let mut saw_text = false;
        let mut seen = Seen::default();

        const MTEXT_ONCE: &[i32] = &[1, 7, 10, 20, 30, 11, 21, 31, 40, 41, 50, 71, 72];
        while let Some(p) = self.pairs.field()? {
            if p.code == 101 {
                // AutoCAD 2018+ emits trailing `101 Embedded Object` reusing group codes 10/11/40/71/72.
                while self.pairs.field()?.is_some() {}
                break;
            }
            if (COMMON_ONCE.contains(&p.code) || MTEXT_ONCE.contains(&p.code)) && seen.set(p.code) {
                return Err(repeated(&p));
            }
            if self.common(&mut c, &p)? {
                continue;
            }
            match p.code {
                10 => point.get_or_insert_with(Point3::default).x = p.f64()?,
                20 => point.get_or_insert_with(Point3::default).y = p.f64()?,
                30 => point.get_or_insert_with(Point3::default).z = p.f64()?,
                11 => x_axis_dir.get_or_insert_with(Point3::default).x = p.f64()?,
                21 => x_axis_dir.get_or_insert_with(Point3::default).y = p.f64()?,
                31 => x_axis_dir.get_or_insert_with(Point3::default).z = p.f64()?,
                40 => height = Some(p.f64()?),
                41 => reference_width = Some(p.f64()?),
                50 => rotation_raw = Some(p.f64()?),
                71 => attachment_point = Some(p.int::<i32>()?),
                72 => drawing_direction = Some(p.int::<i32>()?),
                7 => text_style = Some(self.name(&p)?),
                3 | 1 => {
                    let limit = self.limits.max_string_bytes;
                    if raw_text
                        .len()
                        .checked_add(p.value.len())
                        .is_none_or(|total| total > limit)
                    {
                        return Err(ReadError::StringTooLong {
                            line: p.line,
                            limit,
                        });
                    }
                    raw_text.extend_from_slice(p.value)?;
                    saw_text = true;
                }
                _ => {}
            }
        }

        let value = if saw_text {
            let (len, replaced) = decoded_len(&raw_text, self.encoding);
            if replaced {
                self.undecodable += 1;
            }
            let encoding = self.encoding;
            let raw_slice = &raw_text;
            Some(BStr::build(&self.budget, len, |s| {
                decode(raw_slice, encoding, |ch| s.push(ch));
            })?)
        } else {
            None
        };

        let kind_name = self.intern_str("MTEXT")?;
        let place = self.current_place(c.paper_space);
        self.drawing.extended_entities.push(ExtendedEntity {
            place,
            layer: c.layer,
            handle: c.handle,
            paper_space: c.paper_space,
            extrusion: c.extrusion,
            style: c.style,
            kind: ExtendedEntityKind::Mtext(Mtext {
                point,
                height,
                reference_width,
                attachment_point,
                drawing_direction,
                text_style,
                rotation_raw,
                x_axis_dir,
                value,
            }),
        })?;
        // Keep Drawing::unsupported() and drawing.analyze backward-compatible.
        self.count_unsupported(kind_name, c.layer, c.paper_space)
    }

    // ---------------------------------------------------------------- HATCH

    fn hatch(&mut self, c: &mut Common) -> Result<EntityKind, ReadError> {
        let (mut pattern, mut solid, mut elevation) = (None, false, 0.0);
        let mut associativity = None;
        let mut style = 0;
        let mut style_seen = false;
        let mut pattern_type = None;
        let mut pattern_scale = None;
        let mut pattern_angle_deg = None;
        let mut paths = BVec::new(&self.budget);
        let mut stated_paths = None;
        let mut seen = Seen::default();
        while let Some(p) = self.field_once(&mut seen, &[2, 70, 71, 30, 75])? {
            if self.common(c, &p)? {
                continue;
            }
            match p.code {
                2 => pattern = Some(self.name(&p)?),
                70 => solid = p.int::<i32>()? == 1,
                71 => associativity = Some(p.int::<i32>()? != 0),
                30 => elevation = p.f64()?,
                75 => {
                    style = p.int()?;
                    style_seen = true;
                }
                91 => {
                    stated_paths = Some(p.int::<i64>()?);
                    break;
                }
                _ => {}
            }
        }
        if let Some(n) = stated_paths
            && !self.hatch_paths(n, &mut paths, c.handle)?
        {
            self.drawing
                .notes
                .push(Note::HatchNotRead { handle: c.handle })?;
            paths = BVec::new(&self.budget);
        }
        let mut in_pattern_def = false;
        while let Some(p) = self.pairs.field()? {
            match p.code {
                78 => in_pattern_def = true,
                75 if !in_pattern_def => {
                    if style_seen {
                        return Err(repeated(&p));
                    }
                    style = p.int()?;
                    style_seen = true;
                }
                76 if !in_pattern_def => {
                    if pattern_type.is_some() {
                        return Err(repeated(&p));
                    }
                    pattern_type = Some(p.int::<i32>()?);
                }
                52 if !in_pattern_def => {
                    if pattern_angle_deg.is_some() {
                        return Err(repeated(&p));
                    }
                    pattern_angle_deg = Some(p.f64()?);
                }
                41 if !in_pattern_def => {
                    if pattern_scale.is_some() {
                        return Err(repeated(&p));
                    }
                    pattern_scale = Some(p.f64()?);
                }
                _ => {}
            }
            // Pattern definition lines, seed points, gradient and other trailing fields are skipped.
        }
        let pattern = match pattern {
            Some(p) => p,
            None => self.intern_str("")?,
        };
        Ok(EntityKind::Hatch(Hatch {
            pattern,
            solid,
            associativity,
            style,
            pattern_type,
            pattern_scale,
            pattern_angle_deg,
            elevation,
            paths,
        }))
    }

    /// The next field of the current entity or record. A repeat of a common code (handle, layer, paper space,
    /// extrusion) or of one of `once` is refused: two values would be ambiguous, and CivKit does not choose.
    fn field_once(&mut self, seen: &mut Seen, once: &[i32]) -> Result<Option<Pair<'a>>, ReadError> {
        let Some(p) = self.pairs.field()? else {
            return Ok(None);
        };
        if (COMMON_ONCE.contains(&p.code) || once.contains(&p.code)) && seen.set(p.code) {
            return Err(repeated(&p));
        }
        Ok(Some(p))
    }

    /// The next field if it has `code`; `None` (and the field consumed) otherwise.
    fn want(&mut self, code: i32) -> Result<Option<Pair<'a>>, ReadError> {
        Ok(self.pairs.field()?.filter(|p| p.code == code))
    }

    /// Reads `n` boundary paths. `Ok(false)` when the structure is not as DXF describes it (the caller notes it and
    /// skips the rest of the hatch).
    fn hatch_paths(
        &mut self,
        n: i64,
        paths: &mut BVec<HatchPath>,
        handle: Option<u64>,
    ) -> Result<bool, ReadError> {
        macro_rules! want {
            ($code:expr) => {
                match self.want($code)? {
                    Some(p) => p,
                    None => return Ok(false),
                }
            };
        }
        for _ in 0..n.max(0) {
            let flags: i32 = want!(92).int()?;
            let boundary = if flags & 2 != 0 {
                let has_bulge = want!(72).int::<i32>()? != 0;
                let closed = want!(73).int::<i32>()? != 0;
                let count = want!(93);
                let n_vertices = self.stated_count(&count)?;
                let mut vertices = BVec::new(&self.budget);
                for _ in 0..n_vertices {
                    let x = want!(10).f64()?;
                    let y = want!(20).f64()?;
                    let mut bulge = 0.0;
                    if has_bulge && self.pairs.peek()?.is_some_and(|p| p.code == 42) {
                        bulge = want!(42).f64()?;
                    }
                    vertices.push(Vertex { x, y, bulge })?;
                }
                Boundary::Polyline { vertices, closed }
            } else {
                let count = want!(93);
                let n_edges = self.stated_count(&count)?;
                let mut edges = BVec::new(&self.budget);
                let mut not_supported = None;
                for _ in 0..n_edges {
                    match want!(72).int::<i32>()? {
                        1 => {
                            let (x0, y0, x1, y1) = (
                                want!(10).f64()?,
                                want!(20).f64()?,
                                want!(11).f64()?,
                                want!(21).f64()?,
                            );
                            edges.push(Edge::Line {
                                start: Point2 { x: x0, y: y0 },
                                end: Point2 { x: x1, y: y1 },
                            })?;
                        }
                        2 => {
                            let (x, y, r) = (want!(10).f64()?, want!(20).f64()?, want!(40).f64()?);
                            let (s, e) = (want!(50).f64()?, want!(51).f64()?);
                            let ccw = want!(73).int::<i32>()? != 0;
                            edges.push(Edge::Arc {
                                center: Point2 { x, y },
                                radius: r,
                                start_deg: s,
                                end_deg: e,
                                counter_clockwise: ccw,
                            })?;
                        }
                        3 => {
                            for code in [10, 20, 11, 21, 40, 50, 51, 73] {
                                want!(code);
                            }
                            not_supported.get_or_insert(EdgeKind::Ellipse);
                        }
                        4 => {
                            if !self.skip_spline_edge()? {
                                return Ok(false);
                            }
                            not_supported.get_or_insert(EdgeKind::Spline);
                        }
                        _ => return Ok(false),
                    }
                }
                match not_supported {
                    Some(edge) => {
                        self.drawing
                            .notes
                            .push(Note::HatchEdgeNotSupported { handle, edge })?;
                        Boundary::NotSupported { edge }
                    }
                    None => Boundary::Edges(edges),
                }
            };
            // Source boundary objects (groups 97/330): distinguish absent (None) from explicitly empty (Some([])).
            let mut source_handles_declared = None;
            let mut source_handles = None;
            let mut source_handles_malformed = false;
            if self.pairs.peek()?.is_some_and(|p| p.code == 97) {
                let count_pair = want!(97);
                let declared_raw: i64 = count_pair.int()?;
                if declared_raw < 0 {
                    source_handles_malformed = true;
                    let mut consumed = 0usize;
                    while self.pairs.peek()?.is_some_and(|p| p.code == 330) {
                        self.vertex_cap(consumed, count_pair.line)?;
                        self.pairs.next()?;
                        consumed += 1;
                    }
                    self.drawing
                        .notes
                        .push(Note::HatchSourceHandlesMalformed { handle })?;
                } else {
                    let declared =
                        usize::try_from(declared_raw).map_err(|_| ReadError::InvalidNumber {
                            line: count_pair.line,
                            code: count_pair.code,
                        })?;
                    if declared > self.limits.max_vertices {
                        return Err(ReadError::TooManyVertices {
                            line: count_pair.line,
                            limit: self.limits.max_vertices,
                        });
                    }
                    source_handles_declared = Some(declared);
                    let mut list = BVec::new(&self.budget);
                    let mut seen_330 = 0usize;
                    while self.pairs.peek()?.is_some_and(|p| p.code == 330) {
                        self.vertex_cap(seen_330, count_pair.line)?;
                        let Some(ref_pair) = self.pairs.next()? else {
                            break;
                        };
                        seen_330 += 1;
                        match ref_pair.handle() {
                            Some(h) => list.push(h)?,
                            None => source_handles_malformed = true,
                        }
                    }
                    if seen_330 != declared || list.len() != declared {
                        source_handles_malformed = true;
                    }
                    if source_handles_malformed {
                        self.drawing
                            .notes
                            .push(Note::HatchSourceHandlesMalformed { handle })?;
                    }
                    source_handles = Some(list);
                }
            }
            paths.push(HatchPath {
                flags,
                boundary,
                source_handles_declared,
                source_handles,
                source_handles_malformed,
            })?;
        }
        Ok(true)
    }

    /// A stated vertex or edge count (group 93), refused above the limit before anything is allocated for it.
    fn stated_count(&self, p: &Pair) -> Result<usize, ReadError> {
        let n: i64 = p.int()?;
        let n = usize::try_from(n).map_err(|_| ReadError::InvalidNumber {
            line: p.line,
            code: p.code,
        })?;
        if n > self.limits.max_vertices {
            return Err(ReadError::TooManyVertices {
                line: p.line,
                limit: self.limits.max_vertices,
            });
        }
        Ok(n)
    }

    /// Consumes a spline edge: degree, flags, knots, control points (with weights if rational), fit points and
    /// optional tangents. `Ok(false)` when its structure does not match.
    fn skip_spline_edge(&mut self) -> Result<bool, ReadError> {
        macro_rules! want {
            ($code:expr) => {
                match self.want($code)? {
                    Some(p) => p,
                    None => return Ok(false),
                }
            };
        }
        want!(94);
        let rational = want!(73).int::<i32>()? != 0;
        want!(74);
        let knots: i64 = want!(95).int()?;
        let controls: i64 = want!(96).int()?;
        for _ in 0..knots.max(0) {
            want!(40);
        }
        for _ in 0..controls.max(0) {
            want!(10);
            want!(20);
            if rational {
                want!(42);
            }
        }
        if self.pairs.peek()?.is_some_and(|p| p.code == 97) {
            let fits: i64 = want!(97).int()?;
            for _ in 0..fits.max(0) {
                want!(11);
                want!(21);
            }
            if self.pairs.peek()?.is_some_and(|p| p.code == 12) {
                for code in [12, 22, 13, 23] {
                    want!(code);
                }
            }
        }
        Ok(true)
    }

    fn finish(mut self) -> Result<Drawing, ReadError> {
        if self.undecodable > 0 {
            let note = Note::TextNotDecoded {
                codepage: self.drawing.header.codepage,
                count: self.undecodable,
            };
            self.drawing.notes.push(note)?;
        }
        Ok(self.drawing)
    }
}
