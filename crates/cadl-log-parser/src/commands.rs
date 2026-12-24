//! Extensible AutoCAD command and alias registry.
//!
//! Covers core drafting, modification, annotation, layer/block, and navigation/system commands.
//! Aliases reflect standard default AutoCAD command aliases (custom `acad.pgp` overrides are not
//! yet ingested and remain an explicit limitation until real sessions or `.pgp` files are added).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Broad functional category for a recognised command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandCategory {
    /// Creates primary drawing geometry (`LINE`, `PLINE`, `CIRCLE`, `HATCH`, ...).
    Draw,
    /// Modifies existing geometry (`OFFSET`, `TRIM`, `FILLET`, `MOVE`, ...).
    Modify,
    /// Adds dimensions, text, or leaders.
    Annotation,
    /// Manages layers, blocks, properties, or drawing setup.
    OrganizeOrSetup,
    /// Navigation, display refresh, save, logging, or inquiry commands.
    NavigationOrSystem,
    /// Command token not present in the active registry.
    Unknown,
}

/// Metadata for a registered command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDef {
    /// Canonical uppercase command name (e.g. `"LINE"`).
    pub canonical_name: String,
    /// Functional category.
    pub category: CommandCategory,
}

/// Resolution outcome for a raw command token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResolution {
    /// Original token verbatim (trimmed of surrounding whitespace).
    pub raw_token: String,
    /// Normalised uppercase command name (with leading `_`, `.`, `-` prefixes stripped).
    pub normalized_name: String,
    /// Whether the normalised command existed in the registry.
    pub known: bool,
    /// Whether a registered alias was mapped to a canonical name.
    pub alias_applied: bool,
    /// Whether a prefix (`_`, `.`, or `-`) was stripped during normalisation.
    pub prefix_stripped: bool,
    /// Category of the resolved command.
    pub category: CommandCategory,
}

/// Extensible case-insensitive command and alias registry.
#[derive(Debug, Clone)]
pub struct CommandRegistry {
    commands: BTreeMap<String, CommandDef>,
    aliases: BTreeMap<String, String>,
}

impl CommandRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            commands: BTreeMap::new(),
            aliases: BTreeMap::new(),
        }
    }

    /// Creates a registry populated with standard AutoCAD command names and common aliases.
    #[must_use]
    pub fn with_defaults() -> Self {
        let mut r = Self::empty();
        // Draw
        for (name, aliases) in [
            ("LINE", &["L"][..]),
            ("PLINE", &["PL"]),
            ("CIRCLE", &["C"]),
            ("ARC", &["A"]),
            ("RECTANG", &["REC", "RECTANGLE"]),
            ("POLYGON", &["POL"]),
            ("ELLIPSE", &["EL"]),
            ("SPLINE", &["SPL"]),
            ("POINT", &["PO"]),
            ("XLINE", &["XL"]),
            ("RAY", &[]),
            ("HATCH", &["H", "BHATCH", "BH"]),
            ("TEXT", &["DT", "DTEXT"]),
            ("MTEXT", &["T", "MT"]),
            ("DONUT", &["DO"]),
        ] {
            r.register_with_aliases(name, CommandCategory::Draw, aliases);
        }
        // Modify
        for (name, aliases) in [
            ("OFFSET", &["O"][..]),
            ("TRIM", &["TR"]),
            ("EXTEND", &["EX"]),
            ("FILLET", &["F"]),
            ("CHAMFER", &["CHA"]),
            ("COPY", &["CO", "CP"]),
            ("MOVE", &["M"]),
            ("MIRROR", &["MI"]),
            ("ROTATE", &["RO"]),
            ("SCALE", &["SC"]),
            ("ARRAY", &["AR"]),
            ("ARRAYRECT", &[]),
            ("ARRAYPOLAR", &[]),
            ("ARRAYPATH", &[]),
            ("ERASE", &["E"]),
            ("BREAK", &["BR"]),
            ("JOIN", &["J"]),
            ("EXPLODE", &["X"]),
            ("STRETCH", &["S"]),
            ("MATCHPROP", &["MA"]),
            ("PEDIT", &["PE"]),
            ("UNDO", &["U"]),
            ("OOPS", &[]),
            ("REDO", &[]),
        ] {
            r.register_with_aliases(name, CommandCategory::Modify, aliases);
        }
        // Annotation
        for (name, aliases) in [
            ("DIMENSION", &["DIM"][..]),
            ("DIMLINEAR", &["DLI"]),
            ("DIMALIGNED", &["DAL"]),
            ("DIMRADIUS", &["DRA"]),
            ("DIMDIAMETER", &["DDI"]),
            ("DIMANGULAR", &["DAN"]),
            ("DIMORDINATE", &["DOR"]),
            ("MLEADER", &["MLD"]),
            ("LEADER", &["LE"]),
        ] {
            r.register_with_aliases(name, CommandCategory::Annotation, aliases);
        }
        // Organize / Setup
        for (name, aliases) in [
            ("LAYER", &["LA"][..]),
            ("CLAYER", &[]),
            ("BLOCK", &["B"]),
            ("INSERT", &["I"]),
            ("MINSERT", &[]),
            ("WBLOCK", &["W"]),
            ("PROPERTIES", &["PR", "CH"]),
            ("UNITS", &["UN"]),
            ("LIMITS", &[]),
            ("LINETYPE", &["LT"]),
            ("STYLE", &["ST"]),
            ("DIMSTYLE", &["D"]),
        ] {
            r.register_with_aliases(name, CommandCategory::OrganizeOrSetup, aliases);
        }
        // Navigation / System
        for (name, aliases) in [
            ("ZOOM", &["Z"][..]),
            ("PAN", &["P"]),
            ("REGEN", &["RE"]),
            ("REGENALL", &["REA"]),
            ("REDRAW", &["R"]),
            ("VIEW", &["V"]),
            ("SAVE", &[]),
            ("QSAVE", &[]),
            ("SAVEAS", &[]),
            ("OPEN", &[]),
            ("CLOSE", &[]),
            ("NEW", &[]),
            ("EXIT", &["QUIT"]),
            ("LOGFILEON", &[]),
            ("LOGFILEOFF", &[]),
            ("LOGFILENAME", &[]),
            ("PLOT", &["PRINT"]),
            ("DXFOUT", &[]),
            ("DXFIN", &[]),
            ("OSNAP", &["OS"]),
            ("ORTHO", &[]),
            ("GRID", &[]),
            ("SNAP", &[]),
            ("DIST", &["DI"]),
            ("AREA", &["AA"]),
            ("LIST", &["LI", "LS"]),
            ("ID", &[]),
            ("STATUS", &[]),
            ("HELP", &[]),
            ("OPTIONS", &["OP"]),
            ("SCRIPT", &["SCR"]),
            ("FILEDIA", &[]),
        ] {
            r.register_with_aliases(name, CommandCategory::NavigationOrSystem, aliases);
        }
        r
    }

    /// Registers a canonical command and its aliases.
    pub fn register_with_aliases(
        &mut self,
        canonical_name: &str,
        category: CommandCategory,
        aliases: &[&str],
    ) {
        let key = canonical_name.trim().to_ascii_uppercase();
        if key.is_empty() {
            return;
        }
        self.commands.insert(
            key.clone(),
            CommandDef {
                canonical_name: key.clone(),
                category,
            },
        );
        for alias in aliases {
            self.register_alias(alias, &key);
        }
    }

    /// Registers or overrides an alias mapping to `canonical_name`.
    pub fn register_alias(&mut self, alias: &str, canonical_name: &str) {
        let a = alias.trim().to_ascii_uppercase();
        let c = canonical_name.trim().to_ascii_uppercase();
        if !a.is_empty() && !c.is_empty() {
            self.aliases.insert(a, c);
        }
    }

    /// Normalises and resolves a raw command token without discarding the original spelling.
    ///
    /// Strips leading AutoCAD command prefixes (`'`, `_`, `.`, `-`) during lookup only.
    #[must_use]
    pub fn resolve(&self, raw_token: &str) -> CommandResolution {
        let trimmed = raw_token.trim();
        let stripped = strip_autocad_prefixes(trimmed);
        let prefix_stripped = stripped.len() != trimmed.len();
        let upper = stripped.to_ascii_uppercase();

        if let Some(def) = self.commands.get(&upper) {
            return CommandResolution {
                raw_token: trimmed.to_owned(),
                normalized_name: def.canonical_name.clone(),
                known: true,
                alias_applied: false,
                prefix_stripped,
                category: def.category,
            };
        }

        if let Some(canonical) = self.aliases.get(&upper) {
            let category = self
                .commands
                .get(canonical)
                .map_or(CommandCategory::Unknown, |d| d.category);
            return CommandResolution {
                raw_token: trimmed.to_owned(),
                normalized_name: canonical.clone(),
                known: true,
                alias_applied: true,
                prefix_stripped,
                category,
            };
        }

        CommandResolution {
            raw_token: trimmed.to_owned(),
            normalized_name: upper,
            known: false,
            alias_applied: false,
            prefix_stripped,
            category: CommandCategory::Unknown,
        }
    }
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

fn strip_autocad_prefixes(token: &str) -> &str {
    token.trim_start_matches(['\'', '_', '.', '-'])
}
