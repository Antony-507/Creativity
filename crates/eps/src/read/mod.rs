//! Reading EPS: a PostScript interpreter that runs the program and writes what it paints as a
//! one-page PDF the size of its bounding box, in vector form with its colours kept (CMYK stays
//! CMYK), so an app can show and print it as a placed PDF.
//!
//! Written from the PostScript Language Reference (third edition), the EPS specification, the
//! Type 1 Font Format and Adobe Technical Notes 5012 (Type 42), 5176 (CFF) and 5177 (Type 2
//! charstrings).
//! Covered: the language (Level 3 operators EPS files use), paths, painting, clipping, device and
//! Separation/DeviceN/Indexed colour, sampled images with the standard filters, smooth shadings
//! (axial, radial, function-based, triangle and patch meshes), shading and tiling patterns, and
//! text in Type 1, Type 3, Type 42 and CFF fonts (`StartData`), CIDFonts and composite fonts
//! through CMaps, written horizontally or vertically.

mod cff;
mod cff_strings;
mod composite;
mod encodings;
mod font;
mod gstate;
mod interp;
pub mod lex;
mod obj;
mod ops;
pub mod out;
mod scan;
mod source;
mod type1;
mod type42;

use crate::container::{Comments, Kind, MAX_EXTENDED_HEADER, postscript_section as shared_postscript_section};

pub use interp::{FallbackFont, Limits};

/// What an EPS draws.
#[derive(Debug)]
pub struct Drawing {
    /// Everything painted, in the order painted, in points (y up).
    pub items: Vec<out::Painted>,
    /// The bounding box in points (x0, y0, x1, y1).
    pub bbox: [f64; 4],
    /// Things the program did that weren't drawn (unsupported features).
    pub warnings: Vec<String>,
    /// Shadings and patterns shown as one flat colour.
    pub flattened: usize,
}

/// The PostScript part of an EPS (inside a DOS EPS binary header, when there is one).
pub fn postscript_section(bytes: &[u8]) -> &[u8] {
    shared_postscript_section(bytes).unwrap_or(&[])
}

/// The bounding box from the DSC comments: the high-resolution one when it is valid.
pub fn bounding_box(ps: &[u8]) -> Option<[f64; 4]> {
    Comments::read_with_header_limit(ps, MAX_EXTENDED_HEADER).page_box()
}

/// An EPS file (plain, or DOS EPS with a binary header)?
pub fn is_eps(bytes: &[u8]) -> bool {
    crate::container::sniff(bytes).is_some_and(|file| file.kind == Kind::Eps)
}

/// Runs an EPS and keeps what it paints. `Err` when it isn't PostScript with a
/// bounding box, or when it fails before painting anything.
pub fn run(bytes: &[u8], limits: Limits) -> Result<Drawing, String> {
    let ps = postscript_section(bytes);
    if !ps.starts_with(b"%!") {
        return Err("not PostScript".into());
    }
    let bbox = bounding_box(ps).ok_or("the EPS has no bounding box")?;
    let mut ip = interp::Interp::new(ps.to_vec(), (bbox[0], bbox[1]), limits);
    let result = ip.run();
    let mut warnings = std::mem::take(&mut ip.warnings);
    warnings.dedup();
    if let Err(e) = result {
        // What was painted before an error is kept, as on a printer.
        if !ip.out.painted && !limits.keep_unpainted {
            return Err(e);
        }
        warnings.push(e);
    }
    let flattened = ip.out.flattened;
    Ok(Drawing { items: std::mem::take(&mut ip.out.items), bbox, warnings, flattened })
}
