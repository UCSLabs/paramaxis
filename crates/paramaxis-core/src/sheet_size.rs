//! How large sheets are, which can be as large as what is drawn round them.

use serde::{Deserialize, Serialize};

use crate::{Document, ImportedDrawing, ImportedPicture, PaperSize, Point2, Sheet};

/// Which way round a sheet is, or what it is as large as instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SheetShape {
    /// With its long side across.
    #[default]
    Wide,
    /// With its long side up.
    Upright,
    /// As large as its title block, if that could be a sheet, whatever size of
    /// paper it has.
    AsBlock,
}

/// How far from the edge of the paper a border can be, for its title block to
/// be one for paper of that size.
const MOST_MARGIN: f64 = 40.0;
/// How far out a title block that is for a size of paper can be.
const SLACK: f64 = 2.0;
/// The sides of the smallest and largest sheets.
const SIDES: [f64; 2] = [100.0, 5000.0];

impl PaperSize {
    /// Width and height in millimetres, one way round or the other.
    pub fn turned(self, shape: SheetShape) -> (f64, f64) {
        let (long, short) = self.size();
        match shape {
            SheetShape::Upright => (short, long),
            _ => (long, short),
        }
    }

    /// Every size both ways round, with the smallest first.
    fn all_ways() -> impl Iterator<Item = (Self, SheetShape)> {
        let all = Self::ALL.into_iter().rev();
        all.flat_map(|size| [SheetShape::Wide, SheetShape::Upright].map(|shape| (size, shape)))
    }
}

impl ImportedDrawing {
    /// Opposite corners of what is drawn in it, whatever is written.
    pub fn border(&self) -> Option<[Point2; 2]> {
        let paths = self.paths.iter().flat_map(|p| p.lines());
        let paths = paths.flat_map(|l| l.points());
        let fills = self.fills.iter().flat_map(|f| f.loops.iter().flatten());
        let pictures = self.pictures.iter().flat_map(ImportedPicture::corners);
        let all = paths.chain(fills.copied()).chain(pictures);
        let pairs = all.map(|p| [p, p]);
        pairs.reduce(|[a, b], [p, _]| {
            [
                Point2::new(a.x.min(p.x), a.y.min(p.y)),
                Point2::new(b.x.max(p.x), b.y.max(p.y)),
            ]
        })
    }

    /// How large a sheet is that is as large as this, if it could be one.
    pub fn as_sheet(&self) -> Option<(f64, f64)> {
        let [a, b] = self.border()?;
        let (w, h) = (b.x - a.x, b.y - a.y);
        let [least, most] = SIDES;
        ([w, h].iter().all(|s| (least..=most).contains(s))).then_some((w, h))
    }

    /// What paper this is drawn for, as a title block. Nothing, if it only goes
    /// on part of a sheet.
    pub fn drawn_for(&self) -> Option<(PaperSize, SheetShape)> {
        let [a, b] = self.border()?;
        let (w, h) = self.as_sheet()?;
        let mut all = PaperSize::all_ways();
        let exact = all.find(|(size, shape)| {
            let (x, y) = size.turned(*shape);
            (x - w).abs() <= SLACK && (y - h).abs() <= SLACK
        });
        // A border some way in from the edges of the paper, whose corner is at
        // the origin.
        let within = |(size, shape): &(PaperSize, SheetShape)| {
            let (x, y) = size.turned(*shape);
            let margins = [a.x, a.y, x - b.x, y - b.y];
            let near = -SLACK..=MOST_MARGIN;
            margins.iter().all(|m| near.contains(m))
        };
        let inset = || PaperSize::all_ways().find(within);
        Some(
            exact
                .or_else(inset)
                .unwrap_or((PaperSize::default(), SheetShape::AsBlock)),
        )
    }
}

impl Sheet {
    /// Has another title block, and the size of paper that is drawn for.
    pub fn framed(self, doc: &Document, block: Option<String>) -> Self {
        let was_as_block = self.shape == SheetShape::AsBlock;
        let mut new = Self {
            title_block: block,
            ..self
        };
        match doc.title_block_of(&new).and_then(|b| b.drawn_for()) {
            Some((size, shape)) => {
                new.shape = shape;
                if shape != SheetShape::AsBlock {
                    new.size = size;
                }
            }
            None if was_as_block => new.shape = SheetShape::Wide,
            None => {}
        }
        new
    }
}

impl Document {
    /// How wide and high a sheet is, in millimetres.
    pub fn sheet_size(&self, sheet: &Sheet) -> (f64, f64) {
        let block = || self.title_block_of(sheet)?.as_sheet();
        match sheet.shape {
            SheetShape::AsBlock => block().unwrap_or(sheet.size.size()),
            shape => sheet.size.turned(shape),
        }
    }

    /// What to call that, such as "A3" or "900 x 600 mm".
    pub fn sheet_size_name(&self, sheet: &Sheet) -> String {
        let (w, h) = self.sheet_size(sheet);
        paper_name(w, h)
    }
}

/// What to call paper so wide and high.
pub fn paper_name(w: f64, h: f64) -> String {
    let near = |(x, y): (f64, f64)| (x - w).abs() <= SLACK && (y - h).abs() <= SLACK;
    let mut all = PaperSize::all_ways();
    match all.find(|(size, shape)| near(size.turned(*shape))) {
        Some((size, SheetShape::Upright)) => format!("{} upright", size.name()),
        Some((size, _)) => size.name().into(),
        None => format!("{w:.0} x {h:.0} mm"),
    }
}
