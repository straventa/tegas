//! A scan inside a PDF must be pictures and nothing else: a reader could show
//! text, a drawing, a note or a layer that the comparison does not draw, or
//! draws differently.

use hayro::hayro_syntax::content::ops::TypedInstruction as Op;
use hayro::hayro_syntax::content::TypedIter;
use hayro::hayro_syntax::object::{Array, Dict, Name, Object, Stream};
use hayro::hayro_syntax::page::{Page, Resources};

use crate::Limits;

/// Forms inside forms, operators and pictures drawn on one page, at most.
/// Scanners and text recognition stay far below.
const DEPTH: usize = 4;
const OPERATORS: usize = 200_000;
const PICTURES: usize = 500;
/// Render mode 3: text that is not drawn, as text recognition lays it under a
/// scan.
const INVISIBLE: i64 = 3;

type M = [f64; 6];

fn times(a: M, b: M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

struct Walk {
    operators: usize,
    pictures: usize,
    pixels: u64,
    /// The pixels in a point of the picture that covers most, and its area.
    main: (f64, f64),
}

impl Walk {
    fn picture(&mut self, dict: &Dict<'_>, ctm: M) -> Option<()> {
        if ["OC", "Alternates", "OPI"]
            .iter()
            .any(|k| dict.contains_key(k))
        {
            return None;
        }
        let side = |long, short| dict.get::<u32>(long).or_else(|| dict.get::<u32>(short));
        let (w, h) = (side("Width", "W")? as f64, side("Height", "H")? as f64);
        self.pictures = self.pictures.checked_sub(1)?;
        self.pixels = self.pixels.checked_sub((w * h) as u64)?;
        let (across, up) = (ctm[0].hypot(ctm[1]), ctm[2].hypot(ctm[3]));
        let area = (ctm[0] * ctm[3] - ctm[1] * ctm[2]).abs();
        let fine = (w / across).min(h / up);
        if area > self.main.1 && fine.is_finite() {
            self.main = (fine, area);
        }
        Some(())
    }

    /// `None` when something else than a picture or invisible text is drawn.
    fn ops(
        &mut self,
        mut ops: TypedIter<'_>,
        resources: &Resources<'_>,
        ctm: M,
        mode: i64,
        depth: usize,
    ) -> Option<()> {
        let mut state = (ctm, mode);
        let mut saved = Vec::new();
        while let Some(op) = ops.next() {
            self.operators = self.operators.checked_sub(1)?;
            match op {
                Op::SaveState(_) => saved.push(state),
                Op::RestoreState(_) => state = saved.pop().unwrap_or(state),
                Op::Transform(t) => {
                    let m = [t.0, t.1, t.2, t.3, t.4, t.5].map(|n| n.as_f64());
                    state.0 = times(m, state.0);
                }
                Op::TextRenderingMode(r) => state.1 = r.0.as_i64(),
                Op::ShowText(_)
                | Op::ShowTexts(_)
                | Op::NextLineAndShowText(_)
                | Op::ShowTextWithParameters(_) => {
                    if state.1 != INVISIBLE {
                        return None;
                    }
                }
                Op::FillPathEvenOdd(_)
                | Op::FillPathNonZero(_)
                | Op::FillPathNonZeroCompatibility(_)
                | Op::FillAndStrokeEvenOdd(_)
                | Op::FillAndStrokeNonZero(_)
                | Op::CloseAndStrokePath(_)
                | Op::CloseFillAndStrokeEvenOdd(_)
                | Op::CloseFillAndStrokeNonZero(_)
                | Op::StrokePath(_)
                | Op::Shading(_) => return None,
                Op::NonStrokeColorNamed(n) if n.1.is_some() => return None,
                Op::StrokeColorNamed(n) if n.1.is_some() => return None,
                Op::BeginMarkedContentWithProperties(p) if &**p.0 == b"OC" => return None,
                Op::SetGraphicsState(gs) => {
                    let set = resources.get_ext_g_state(gs.0)?;
                    let masked = set.contains_key("SMask")
                        && set.get::<Name<'_>>("SMask").is_none_or(|n| &*n != b"None");
                    if masked {
                        return None;
                    }
                }
                Op::InlineImage(i) => self.picture(i.0.dict(), state.0)?,
                Op::XObject(x) => {
                    let Some(object) = resources.get_x_object(x.0) else {
                        continue;
                    };
                    self.object(&object, resources, state, depth)?;
                }
                _ => {}
            }
        }
        Some(())
    }

    fn object(
        &mut self,
        object: &Stream<'_>,
        resources: &Resources<'_>,
        (ctm, mode): (M, i64),
        depth: usize,
    ) -> Option<()> {
        let dict = object.dict();
        match dict.get::<Name<'_>>("Subtype")?.as_ref() {
            b"Image" => self.picture(dict, ctm),
            b"Form" if depth < DEPTH && !dict.contains_key("OC") => {
                let data = object.decoded().ok()?;
                let mut matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                if let Some(a) = dict.get::<Array<'_>>("Matrix") {
                    for (m, v) in matrix.iter_mut().zip(a.iter::<f32>()) {
                        *m = f64::from(v);
                    }
                }
                let own = dict.get::<Dict<'_>>("Resources").unwrap_or_default();
                let resources = Resources::from_parent(own, resources.clone());
                let ctm = times(matrix, ctm);
                self.ops(TypedIter::new(&data), &resources, ctm, mode, depth + 1)
            }
            _ => None,
        }
    }
}

/// The pixels that the main picture of the page has in one point of the page, or
/// `None` when the page holds more than pictures.
pub fn only(page: &Page<'_>, limits: &Limits) -> Option<f64> {
    if page
        .raw()
        .get::<Array<'_>>("Annots")
        .is_some_and(|a| a.iter::<Object<'_>>().next().is_some())
    {
        return None;
    }
    let mut walk = Walk {
        operators: OPERATORS,
        pictures: PICTURES,
        pixels: limits.max_pixels.saturating_mul(4),
        main: (0.0, 0.0),
    };
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    walk.ops(page.typed_operations(), page.resources(), identity, 0, 0)?;
    (walk.main.1 > 0.0).then_some(walk.main.0)
}
