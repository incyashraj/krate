//! The design size an app pins, read from its code without running it
//! (IC-1015, K-1455).
//!
//! An app that calls `canvas2d::set_design_size(canvas, Size { width: W,
//! height: H })` draws in those numbers forever, and every screen scales
//! them to fit. check-app measures what that does on a phone by running the
//! app; the hub's publish door cannot run anything, so it reads the same
//! fact from the component: a compiled call with constant numbers is two
//! `f32.const` immediates just before the call to the imported
//! `set-design-size`. The phones' index lists an app only when that design
//! still reads on a phone (see `phone_scale`).

use wasmparser::{Operator, Parser, Payload, TypeRef};

/// What the code says about a pinned design.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Design {
    /// The pinned sizes found, `(width, height)` in points, in code order.
    pub pinned: Vec<(f32, f32)>,
    /// A call whose numbers are not constants in the code: the size is
    /// worked out while the app runs, so this reading cannot say it.
    pub unread: bool,
}

/// The phone check-app judges an upright app on, in points.
pub const PHONE: (f32, f32) = (390.0, 844.0);

/// Below this scale on [`PHONE`], a pinned layout is too small to read:
/// check-app's rule, "a fixed layout fails a screen it must shrink below
/// 75% of its size to fit".
pub const PHONE_MIN_SCALE: f32 = 0.75;

impl Design {
    /// The smallest scale any pinned design is drawn at on [`PHONE`], or
    /// None when the app pins none (it lays itself out for the screen).
    pub fn phone_scale(&self) -> Option<f32> {
        self.pinned
            .iter()
            .filter(|(w, h)| *w > 0.0 && *h > 0.0)
            .map(|(w, h)| (PHONE.0 / w).min(PHONE.1 / h))
            .reduce(f32::min)
    }

    /// Whether the app reads on a phone: it pins no design, or every one it
    /// pins scales to [`PHONE_MIN_SCALE`] or more. A design this reading
    /// cannot see is given the benefit of the doubt; the app still opens
    /// from its link either way.
    pub fn fits_phone(&self) -> bool {
        self.phone_scale().is_none_or(|k| k >= PHONE_MIN_SCALE)
    }
}

/// Read every pinned design from `component`'s core modules.
pub fn read(component: &[u8]) -> Design {
    let mut out = Design {
        pinned: Vec::new(),
        unread: false,
    };
    // Per core module: how many functions it imports so far, and which of
    // them is `set-design-size`.
    let mut imported = 0u32;
    let mut target: Option<u32> = None;
    for payload in Parser::new(0).parse_all(component) {
        let Ok(payload) = payload else {
            break;
        };
        match payload {
            Payload::Version {
                encoding: wasmparser::Encoding::Module,
                ..
            } => {
                imported = 0;
                target = None;
            }
            Payload::ImportSection(reader) => {
                for import in reader.into_imports().flatten() {
                    if let TypeRef::Func(_) | TypeRef::FuncExact(_) = import.ty {
                        if import.name == "set-design-size" && import.module.contains("canvas2d") {
                            target = Some(imported);
                        }
                        imported += 1;
                    }
                }
            }
            Payload::CodeSectionEntry(body) => {
                let Some(target) = target else {
                    continue;
                };
                let Ok(mut ops) = body.get_operators_reader() else {
                    continue;
                };
                // The f32 constants since the last call or branch. The
                // canonical ABI passes the size as two f32 values and then a
                // return pointer, so integer work may sit between them and
                // the call; float arithmetic means the size is worked out.
                let mut consts: Vec<f32> = Vec::new();
                while !ops.eof() {
                    let Ok(op) = ops.read() else {
                        break;
                    };
                    match op {
                        Operator::Call { function_index } if function_index == target => {
                            match consts.as_slice() {
                                [.., w, h] => out.pinned.push((*w, *h)),
                                _ => out.unread = true,
                            }
                            consts.clear();
                        }
                        Operator::F32Const { value } => consts.push(f32::from_bits(value.bits())),
                        Operator::Call { .. }
                        | Operator::CallIndirect { .. }
                        | Operator::Block { .. }
                        | Operator::Loop { .. }
                        | Operator::If { .. }
                        | Operator::Else
                        | Operator::End
                        | Operator::Br { .. }
                        | Operator::BrIf { .. }
                        | Operator::BrTable { .. }
                        | Operator::Return => consts.clear(),
                        ref other if !consts.is_empty() && float_work(other) => consts.clear(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// An operator that makes or changes a float: after one, the constants
/// seen before it are not the size handed to the call.
fn float_work(op: &Operator) -> bool {
    let name = format!("{op:?}");
    (name.starts_with("F32") || name.starts_with("F64")) && !name.starts_with("F32Const")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A core module that imports `set-design-size` from canvas2d and calls
    /// it with the numbers given, or with a value from a local.
    fn module(call: &str) -> Vec<u8> {
        wat::parse_str(format!(
            r#"(module
                 (import "krate:gfx/canvas2d@0.2.0" "bind" (func (param i64 i64) (result i64)))
                 (import "krate:gfx/canvas2d@0.2.0" "set-design-size" (func $pin (param i64 f32 f32 i32)))
                 (func (param f32) (local i32) {call}))"#
        ))
        .expect("wat")
    }

    #[test]
    fn constant_numbers_are_read_and_judged_on_a_phone() {
        // JWT Decoder's desktop layout: 390/920 = 42%, too small on a phone.
        let jwt = read(&module(
            "i64.const 1 f32.const 920 f32.const 680 local.get 1 i32.const 144 i32.add call $pin",
        ));
        assert_eq!(jwt.pinned, vec![(920.0, 680.0)]);
        assert!(!jwt.fits_phone());
        // A board made for a phone: 390/400 = 97.5%.
        let board = read(&module(
            "i64.const 1 f32.const 400 f32.const 700 i32.const 8 call $pin",
        ));
        assert!(board.fits_phone(), "{:?}", board.phone_scale());
    }

    #[test]
    fn an_app_that_pins_nothing_fits_and_an_unread_size_is_not_held_against_it() {
        let none = read(&wat::parse_str("(module (func))").unwrap());
        assert_eq!(none.phone_scale(), None);
        assert!(none.fits_phone());
        let worked_out = read(&module(
            "i64.const 1 local.get 0 f32.const 680 i32.const 8 call $pin",
        ));
        assert!(worked_out.unread);
        assert!(worked_out.pinned.is_empty());
        assert!(worked_out.fits_phone());
        // Two constants multiplied: the size is worked out, not pinned.
        let scaled = read(&module(
            "i64.const 1 f32.const 2 f32.const 460 f32.mul f32.const 680 i32.const 8 call $pin",
        ));
        assert!(scaled.unread, "{scaled:?}");
    }
}
