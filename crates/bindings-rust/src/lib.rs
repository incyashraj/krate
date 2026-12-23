#![doc = include_str!("../README.md")]
#![warn(rustdoc::broken_intra_doc_links)]
// A Krate guest links only `krate:*`. `std` on wasm32-wasip1 carries latent
// `wasi:*` imports (its runtime, panicking, and `std::io`) that dead-code
// elimination only sometimes strips, so a `std` guest leaks them intermittently.
// Building the SDK `no_std` means there is no std runtime to leak: every app is
// `krate:*`-only by construction. `alloc` (Vec/String) is still available.
#![no_std]

extern crate alloc;

// When the `std` feature is on (host builds, docs, unit tests) link std so the
// generated `impl std::error::Error` blocks — which wit-bindgen gates behind
// `cfg(feature = "std")` — resolve. A guest never enables this feature, so it
// stays `no_std`.
#[cfg(feature = "std")]
extern crate std;

// The SDK owns the guest's runtime essentials so no app has to write them: a
// global allocator (for `alloc`'s Vec/String) and a panic handler. These are
// provided only for a `no_std` wasm guest — the shape every Krate app now uses.
// A consumer that links `std` (or enables this crate's `std` feature) already
// gets std's own allocator and panic handler, so gating on `not(feature =
// "std")` avoids a duplicate-lang-item collision. `not(test)` keeps host unit
// tests on std's. An app just writes `#![no_std]` + `extern crate alloc;`.
#[cfg(all(target_arch = "wasm32", not(feature = "std"), not(test)))]
#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[cfg(all(target_arch = "wasm32", not(feature = "std"), not(test)))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

// The compiler emits calls to the C mem* intrinsics (e.g. `memcmp` for a byte
// slice comparison). `std` supplies these on wasm; a `no_std` guest must, or
// they surface as unresolved `env::mem*` imports that break componentization.
// These are the standard, straightforward implementations, provided once here
// so no app has to. Guest-only (no_std wasm); a std consumer uses std's.
#[cfg(all(target_arch = "wasm32", not(feature = "std"), not(test)))]
mod mem_intrinsics {
    #[no_mangle]
    pub unsafe extern "C" fn memcpy(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
        let mut i = 0;
        while i < n {
            *dest.add(i) = *src.add(i);
            i += 1;
        }
        dest
    }

    #[no_mangle]
    pub unsafe extern "C" fn memmove(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
        if (dest as usize) < (src as usize) {
            let mut i = 0;
            while i < n {
                *dest.add(i) = *src.add(i);
                i += 1;
            }
        } else {
            let mut i = n;
            while i > 0 {
                i -= 1;
                *dest.add(i) = *src.add(i);
            }
        }
        dest
    }

    #[no_mangle]
    pub unsafe extern "C" fn memset(dest: *mut u8, value: i32, n: usize) -> *mut u8 {
        let byte = value as u8;
        let mut i = 0;
        while i < n {
            *dest.add(i) = byte;
            i += 1;
        }
        dest
    }

    #[no_mangle]
    pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
        let mut i = 0;
        while i < n {
            let av = *a.add(i);
            let bv = *b.add(i);
            if av != bv {
                return av as i32 - bv as i32;
            }
            i += 1;
        }
        0
    }
}

// One crate, two worlds. The `gui` feature picks which generated binding
// set is compiled: the gui world imports everything the cli world does and
// more, so the Phase 2 helpers below compile against either, and the
// component-type section the bindings carry declares the world the app
// actually targets (IC-298, K-302).
#[cfg(not(feature = "gui"))]
#[allow(warnings)]
#[doc(hidden)]
pub mod bindings;

#[cfg(feature = "gui")]
#[allow(warnings)]
#[doc(hidden)]
#[path = "bindings_gui.rs"]
pub mod bindings;

#[cfg(feature = "gui")]
mod phase3;
#[cfg(feature = "gui")]
pub use phase3::{audio, camera, gfx, gpu, speech, ui};

pub use bindings::Guest;

/// Common imports for small Krate Rust components.
///
/// This keeps sample apps readable while the SDK is still thin:
///
/// ```no_run
/// use krate::prelude::*;
/// ```
/// Motion: the math that makes an app feel alive.
///
/// Everything here is pure `no_std` arithmetic -- no WIT, no host calls --
/// so it costs nothing at the sandbox boundary. The pattern every animated
/// app uses: measure `dt` from `time::clock::monotonic-nanos` each frame,
/// tick your springs and eases with it, draw, request the next frame.
///
/// Design rules that make motion read as polish rather than spectacle:
/// ease-out for things arriving (fast start, gentle landing), springs for
/// things that follow input, 150-300ms for interface moves, and nothing
/// that loops forever except ambient glow.
pub mod layout;

pub mod motion {
    /// Ease-out cubic: fast start, gentle landing. The default for anything
    /// entering the screen. `t` in 0..=1.
    pub fn ease_out(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        1.0 - inv * inv * inv
    }

    /// Ease-in-out cubic: gentle both ends. For things moving between two
    /// resting places, like a card sliding across.
    pub fn ease_in_out(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t < 0.5 {
            4.0 * t * t * t
        } else {
            let f = -2.0 * t + 2.0;
            1.0 - f * f * f / 2.0
        }
    }

    /// Smoothstep: the classic S-curve, cheap and shapeless enough for
    /// crossfades and glow pulses.
    pub fn smoothstep(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// A critically-damped spring: follows a moving target without
    /// overshoot, which is what a knob, a scroll position, or a follower
    /// card wants. Tick it once per frame with the frame's `dt` seconds.
    ///
    /// `stiffness` sets the speed; 10.0 is a calm follow, 30.0 is snappy.
    #[derive(Clone, Copy, Debug)]
    pub struct Spring {
        pub value: f32,
        pub velocity: f32,
        pub stiffness: f32,
    }

    impl Spring {
        /// A spring at rest on `value`.
        pub fn rest_at(value: f32, stiffness: f32) -> Self {
            Self {
                value,
                velocity: 0.0,
                stiffness,
            }
        }

        /// Advance toward `target` by `dt` seconds. Critically damped, so it
        /// settles without bouncing; call every frame and read `.value`.
        pub fn tick(&mut self, target: f32, dt: f32) {
            let dt = dt.clamp(0.0, 0.25);
            let omega = self.stiffness;
            // Semi-implicit Euler diverges once omega*dt passes ~2 -- one
            // stalled frame (app hidden, machine busy) fed a big dt and the
            // spring ran away instead of settling (found by the idle-CPU
            // battery). Substep so each step stays deep inside the stable
            // region whatever dt arrives.
            let mut remaining = dt;
            while remaining > 0.0 {
                let h = remaining.min(0.5 / omega.max(1.0));
                let to_target = target - self.value;
                let accel = omega * omega * to_target - 2.0 * omega * self.velocity;
                self.velocity += accel * h;
                self.value += self.velocity * h;
                remaining -= h;
            }
        }

        /// Whether the spring has effectively arrived, for stopping redraws.
        pub fn settled(&self, target: f32) -> bool {
            (self.value - target).abs() < 0.05 && self.velocity.abs() < 0.05
        }
    }

    /// A bouncy spring: overshoots and settles with a visible bounce -- the
    /// signature modern-app arrival. `bounce` is 0.0..=1.0: 0 is the
    /// critically-damped [`Spring`], 0.3 is a tasteful landing, 0.7 is
    /// playful. Tick once per frame with the frame's `dt` seconds.
    #[derive(Clone, Copy, Debug)]
    pub struct BouncySpring {
        pub value: f32,
        pub velocity: f32,
        pub stiffness: f32,
        pub bounce: f32,
    }

    impl BouncySpring {
        /// A bouncy spring at rest on `value`.
        pub fn rest_at(value: f32, stiffness: f32, bounce: f32) -> Self {
            Self {
                value,
                velocity: 0.0,
                stiffness,
                bounce: bounce.clamp(0.0, 1.0),
            }
        }

        /// Advance toward `target` by `dt` seconds. Underdamped by `bounce`,
        /// so it overshoots and rings down; call every frame, read `.value`.
        pub fn tick(&mut self, target: f32, dt: f32) {
            let dt = dt.clamp(0.0, 0.25);
            let omega = self.stiffness;
            // Damping ratio tuned so each step of `bounce` reads on
            // screen at interface stiffness and 60Hz: 0.3 lands with a
            // subtle wink (~4% overshoot), 0.5 clearly bounces (~18%),
            // 0.7 is playful (~40%). Floored so 1.0 still settles.
            let zeta = ((1.0 - self.bounce) * 0.85).max(0.12);
            // Substepped for unconditional stability, same as Spring.
            let mut remaining = dt;
            while remaining > 0.0 {
                let h = remaining.min(0.5 / omega.max(1.0));
                let to_target = target - self.value;
                let accel = omega * omega * to_target - 2.0 * zeta * omega * self.velocity;
                self.velocity += accel * h;
                self.value += self.velocity * h;
                remaining -= h;
            }
        }

        /// Whether the bounce has rung down, for stopping redraws.
        pub fn settled(&self, target: f32) -> bool {
            (self.value - target).abs() < 0.05 && self.velocity.abs() < 0.05
        }
    }

    /// Ease-out with overshoot: races past 1.0 and comes back -- a menu or
    /// card that lands with a wink. `t` in 0..=1; peaks around 1.1.
    pub fn ease_out_back(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        const C1: f32 = 1.70158;
        const C3: f32 = C1 + 1.0;
        let u = t - 1.0;
        1.0 + C3 * u * u * u + C1 * u * u
    }

    /// A 0..=1 sine pulse from a running clock, for ambient glow and
    /// breathing badges: 0 at rest, 1 at peak, `period_ms` per full cycle.
    pub fn pulse(now_ms: u64, period_ms: u64) -> f32 {
        if period_ms == 0 {
            return 0.0;
        }
        let phase = (now_ms % period_ms) as f32 / period_ms as f32;
        // Bhaskara's sine approximation: no_std has no sin, and animation
        // cannot tell the difference (max error under 0.2%).
        let x = phase * 2.0 - 1.0; // -1..1, one full cycle
        let ax = if x < 0.0 { -x } else { x };
        let half = 4.0 * ax * (1.0 - ax); // 0..1 sine half-wave
        if x < 0.0 {
            0.5 - half / 2.0
        } else {
            0.5 + half / 2.0
        }
    }

    /// Progress 0..=1 for item `index` in a staggered reveal: each item
    /// starts `step_ms` after the one before and takes `duration_ms`. Feed
    /// the result through [`ease_out`] or [`ease_out_back`].
    pub fn stagger(elapsed_ms: u64, index: usize, step_ms: u64, duration_ms: u64) -> f32 {
        let start = index as u64 * step_ms;
        if elapsed_ms <= start {
            return 0.0;
        }
        if duration_ms == 0 {
            return 1.0;
        }
        ((elapsed_ms - start) as f32 / duration_ms as f32).clamp(0.0, 1.0)
    }

    /// Mix two `0xAARRGGBB` colors: `t` 0 is `a`, 1 is `b`. The workhorse
    /// of flowing gradients -- move `t` with [`pulse`] and feed the result
    /// to the gradient stops.
    pub fn mix(a: u32, b: u32, t: f32) -> u32 {
        let t = t.clamp(0.0, 1.0);
        let ch = |shift: u32| -> u32 {
            let ca = (a >> shift) & 0xFF;
            let cb = (b >> shift) & 0xFF;
            (ca as f32 + (cb as f32 - ca as f32) * t) as u32
        };
        (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
    }
}

/// Allocating a lot without dying when there is not room.
///
/// An app gets a fixed memory budget -- 256 MB by default -- and running past
/// it is fatal in a way most Rust is not used to. `Vec::with_capacity`,
/// `String::push_str` and friends allocate INFALLIBLY: when the host refuses
/// the growth they call `handle_alloc_error`, which aborts. A `#![no_std]`
/// guest has no unwinding, so there is nothing to catch. The window simply
/// goes away, and the app never gets to say "that file is too big for the
/// memory I was given", offer to work at a smaller size, or save what the
/// person had already done.
///
/// Measured: three live strings under the default limit reach 90 MB and trap
/// at 120 MB -- about a third of the nominal 256, because a doubling buffer
/// holds the old copy and the new one at the same moment (K-416).
///
/// So for anything big, ask first. These return `None` instead of dying.
pub mod mem {
    use alloc::string::String;
    use alloc::vec::Vec;

    /// A `Vec` with room for `capacity` items, or `None` when the budget
    /// cannot cover it.
    ///
    /// Use this wherever the size comes from OUTSIDE the app -- a file's
    /// length, a pixel count, a row count -- because that is exactly where a
    /// number too large for the budget comes from.
    pub fn try_vec<T>(capacity: usize) -> Option<Vec<T>> {
        let mut v = Vec::new();
        v.try_reserve_exact(capacity).ok()?;
        Some(v)
    }

    /// A `String` with room for `capacity` bytes, or `None`.
    pub fn try_string(capacity: usize) -> Option<String> {
        let mut s = String::new();
        s.try_reserve_exact(capacity).ok()?;
        Some(s)
    }

    /// Grow `v` by `additional` items, answering whether there was room.
    ///
    /// `false` means nothing was allocated and the vector is untouched, so an
    /// app can stop cleanly, keep what it already has, and tell the person.
    #[must_use]
    pub fn try_grow<T>(v: &mut Vec<T>, additional: usize) -> bool {
        v.try_reserve(additional).is_ok()
    }

    /// Grow `s` by `additional` bytes, answering whether there was room.
    #[must_use]
    pub fn try_grow_string(s: &mut String, additional: usize) -> bool {
        s.try_reserve(additional).is_ok()
    }

    /// Whether a buffer of `bytes` can be allocated right now.
    ///
    /// Allocates and frees, so the answer is the real one rather than a guess
    /// from a remembered budget. Use it to decide BEFORE starting work a
    /// failure would have to unwind -- opening a photo, loading a document --
    /// rather than discovering it halfway through.
    ///
    /// Racy in principle and not in practice: a guest is single threaded, so
    /// nothing else allocates between the question and the answer.
    pub fn have_room_for(bytes: usize) -> bool {
        try_vec::<u8>(bytes).is_some()
    }
}

/// Floating-point maths that works in a `no_std` app.
///
/// `floor`, `sin`, `sqrt` and friends are `std` methods, so a guest built
/// without `std` -- every Krate app -- cannot call `x.floor()`. With
/// `use krate::prelude::*;` it can: these traits give `f32` and `f64` the
/// same methods, computed by `libm`, with the same names and meanings as
/// `std`'s. In a build that does have `std`, the inherent methods win and
/// these are never reached.
pub mod math {
    macro_rules! float_ext {
        (
            $(#[$doc:meta])* $name:ident for $t:ty;
            unary { $($f:ident => $lib:ident),* $(,)? }
            binary { $($bf:ident => $blib:ident),* $(,)? }
            trunc = $trunc:ident, pow = $pow:ident, fma = $fma:ident, fabs = $fabs:ident,
            sin = $sin:ident, cos = $cos:ident
        ) => {
            $(#[$doc])*
            pub trait $name: Sized {
                $(
                    #[doc = concat!("As `std`'s `", stringify!($t), "::", stringify!($f), "`.")]
                    fn $f(self) -> $t;
                )*
                $(
                    #[doc = concat!("As `std`'s `", stringify!($t), "::", stringify!($bf), "`.")]
                    fn $bf(self, other: $t) -> $t;
                )*
                /// The fractional part: `x - x.trunc()`.
                fn fract(self) -> $t;
                /// `self` raised to an integer power.
                fn powi(self, n: i32) -> $t;
                /// `(self.sin(), self.cos())`.
                fn sin_cos(self) -> ($t, $t);
                /// The least non-negative remainder of `self / rhs`.
                fn rem_euclid(self, rhs: $t) -> $t;
                /// `self * a + b`, rounded once.
                fn mul_add(self, a: $t, b: $t) -> $t;
            }

            impl $name for $t {
                $(#[inline] fn $f(self) -> $t { libm::$lib(self) })*
                $(#[inline] fn $bf(self, other: $t) -> $t { libm::$blib(self, other) })*
                #[inline]
                fn fract(self) -> $t {
                    self - libm::$trunc(self)
                }
                #[inline]
                fn powi(self, n: i32) -> $t {
                    libm::$pow(self, n as $t)
                }
                #[inline]
                fn sin_cos(self) -> ($t, $t) {
                    (libm::$sin(self), libm::$cos(self))
                }
                #[inline]
                fn rem_euclid(self, rhs: $t) -> $t {
                    let r = self % rhs;
                    if r < 0.0 {
                        r + libm::$fabs(rhs)
                    } else {
                        r
                    }
                }
                #[inline]
                fn mul_add(self, a: $t, b: $t) -> $t {
                    libm::$fma(self, a, b)
                }
            }
        };
    }

    float_ext! {
        /// `std`'s `f32` maths, for a `no_std` app: `x.floor()`, `a.atan2(b)`.
        F32Ext for f32;
        unary {
            floor => floorf, ceil => ceilf, round => roundf, trunc => truncf,
            abs => fabsf, sqrt => sqrtf, cbrt => cbrtf, exp => expf, exp2 => exp2f,
            ln => logf, log2 => log2f, log10 => log10f, sin => sinf, cos => cosf,
            tan => tanf, asin => asinf, acos => acosf, atan => atanf,
            sinh => sinhf, cosh => coshf, tanh => tanhf,
        }
        binary { powf => powf, atan2 => atan2f, hypot => hypotf, copysign => copysignf }
        trunc = truncf, pow = powf, fma = fmaf, fabs = fabsf, sin = sinf, cos = cosf
    }

    float_ext! {
        /// `std`'s `f64` maths, for a `no_std` app.
        F64Ext for f64;
        unary {
            floor => floor, ceil => ceil, round => round, trunc => trunc,
            abs => fabs, sqrt => sqrt, cbrt => cbrt, exp => exp, exp2 => exp2,
            ln => log, log2 => log2, log10 => log10, sin => sin, cos => cos,
            tan => tan, asin => asin, acos => acos, atan => atan,
            sinh => sinh, cosh => cosh, tanh => tanh,
        }
        binary { powf => pow, atan2 => atan2, hypot => hypot, copysign => copysign }
        trunc = trunc, pow = pow, fma = fma, fabs = fabs, sin = sin, cos = cos
    }
}

#[cfg(test)]
mod math_tests {
    use super::math::{F32Ext, F64Ext};

    /// Called through the trait: in this host build `f32` has `std`'s own
    /// methods, and `x.floor()` would test those instead.
    #[test]
    fn the_no_std_maths_answers_as_std_does() {
        // CP-E's terrain: truncation toward zero put half the map in the sky.
        assert_eq!(F32Ext::floor(-0.7f32), -1.0);
        assert_eq!(F32Ext::ceil(-0.7f32), -0.0);
        assert_eq!(F32Ext::round(2.5f32), 3.0);
        assert_eq!(F32Ext::fract(-1.25f32), -0.25);
        assert_eq!(F32Ext::rem_euclid(-1.0f32, 3.0), 2.0);
        assert_eq!(F32Ext::powi(2.0f32, 10), 1024.0);
        assert_eq!(F32Ext::sqrt(2.0f32), 2.0f32.sqrt());
        let (s, c) = F32Ext::sin_cos(1.0f32);
        assert!((s - 1.0f32.sin()).abs() < 1e-6 && (c - 1.0f32.cos()).abs() < 1e-6);
        assert!((F32Ext::atan2(1.0f32, -1.0) - 1.0f32.atan2(-1.0)).abs() < 1e-6);
        assert_eq!(F64Ext::floor(-2.5f64), -3.0);
        assert!((F64Ext::ln(core::f64::consts::E) - 1.0).abs() < 1e-12);
        assert_eq!(F64Ext::mul_add(2.0f64, 3.0, 1.0), 7.0);
    }
}

pub mod prelude {
    pub use crate::export;
    pub use crate::fs::{self, FileExt, OpenMode};
    pub use crate::io::{self, streams::OutputStreamExt, Guest};
    pub use crate::locale;
    pub use crate::math::{F32Ext as _, F64Ext as _};
    pub use crate::mem;
    pub use crate::motion::{ease_in_out, ease_out, smoothstep, Spring};
    pub use crate::net;
    pub use crate::time;
}

#[macro_export]
macro_rules! export {
    ($ty:ident) => {
        const _: () = {
            #[unsafe(export_name = "run")]
            unsafe extern "C" fn export_run() -> i32 {
                unsafe { $crate::bindings::_export_run_cabi::<$ty>() }
            }
        };
    };
}

/// Standard input, output, arguments, and structured logs.
pub mod io {
    pub use crate::bindings::krate::io::types::IoError;
    pub use crate::Guest;

    /// App arguments passed to `krate run app.wasm -- ...`.
    pub mod args {
        use alloc::string::{String, ToString};
        use alloc::vec::Vec;
        /// Return all app arguments as owned strings.
        ///
        /// This is the easiest helper for normal apps. It parses the current
        /// Phase 2 raw argument format and drops empty entries.
        #[inline]
        pub fn all() -> Vec<String> {
            split_raw(&raw()).map(str::to_string).collect()
        }

        /// Return the first app argument, if one was passed.
        #[inline]
        pub fn first() -> Option<String> {
            first_raw(&raw()).map(str::to_string)
        }

        /// Return raw app arguments passed after `--`.
        ///
        /// The current Phase 2 draft carries arguments as newline-separated
        /// text. `split_raw` and `first_raw` are the safer helpers for normal
        /// apps.
        #[inline]
        pub fn raw() -> String {
            crate::bindings::krate::io::args::raw()
        }

        /// Split a raw Phase 2 argument string into non-empty arguments.
        ///
        /// This accepts a borrowed raw string so tests and parsers can avoid an
        /// extra host call.
        #[inline]
        pub fn split_raw(raw: &str) -> impl Iterator<Item = &str> {
            raw.split('\n').filter(|arg| !arg.is_empty())
        }

        /// Return the first argument from a borrowed raw argument string.
        #[inline]
        pub fn first_raw(raw: &str) -> Option<&str> {
            split_raw(raw).next()
        }
    }

    /// Resource stream helpers for text and byte I/O.
    pub mod streams {
        pub use crate::bindings::krate::io::streams::{InputStream, OutputStream};
        pub use crate::bindings::krate::io::types::IoError;
        use alloc::string::String;
        use alloc::vec::Vec;

        /// Convenience methods for generated Krate input streams.
        pub trait InputStreamExt {
            /// Read until EOF and return every byte.
            fn read_to_end(&self) -> Result<Vec<u8>, IoError>;

            /// Read until EOF and decode the bytes as UTF-8 text.
            fn read_text(&self) -> Result<String, IoError>;
        }

        impl InputStreamExt for InputStream {
            fn read_to_end(&self) -> Result<Vec<u8>, IoError> {
                let mut out = Vec::new();

                loop {
                    // 1 MiB a call: a 14 MB file in 14 calls, not 1,700.
                    let chunk = self.read(1024 * 1024)?;
                    if chunk.is_empty() {
                        break;
                    }
                    out.extend_from_slice(&chunk);
                }

                Ok(out)
            }

            fn read_text(&self) -> Result<String, IoError> {
                String::from_utf8(self.read_to_end()?).map_err(|_| IoError::InvalidUtf8)
            }
        }

        /// Convenience methods for generated Krate output streams.
        pub trait OutputStreamExt {
            /// Write the complete byte slice.
            fn write_bytes(&self, bytes: &[u8]) -> Result<(), IoError>;

            /// Write text without adding a newline.
            fn write_text(&self, value: &str) -> Result<(), IoError>;

            /// Write text followed by `\n`.
            fn write_line(&self, value: &str) -> Result<(), IoError>;
        }

        impl OutputStreamExt for OutputStream {
            fn write_bytes(&self, bytes: &[u8]) -> Result<(), IoError> {
                self.write_all(bytes)
            }

            fn write_text(&self, value: &str) -> Result<(), IoError> {
                self.write_all(value.as_bytes())
            }

            fn write_line(&self, value: &str) -> Result<(), IoError> {
                self.write_all(value.as_bytes())?;
                self.write_all(b"\n")
            }
        }
    }

    /// Host standard streams.
    pub mod stdio {
        pub use crate::bindings::krate::io::stdio::{stderr, stdin, stdout};

        use super::streams::OutputStreamExt;
        use super::IoError;

        /// Write text to stdout.
        pub fn print(value: &str) -> Result<(), IoError> {
            stdout().write_text(value)
        }

        /// Write text plus a newline to stdout.
        pub fn println(value: &str) -> Result<(), IoError> {
            stdout().write_line(value)
        }

        /// Write text to stderr.
        pub fn eprint(value: &str) -> Result<(), IoError> {
            stderr().write_text(value)
        }

        /// Write text plus a newline to stderr.
        pub fn eprintln(value: &str) -> Result<(), IoError> {
            stderr().write_line(value)
        }

        /// Write raw bytes to stdout, with no newline and no UTF-8 requirement.
        ///
        /// Not every program's output is text. A hex viewer, an image filter, or
        /// anything piping binary through stdout needs this; the text helpers
        /// above cannot express it, because `&str` must be valid UTF-8.
        pub fn write(bytes: &[u8]) -> Result<(), IoError> {
            stdout().write_bytes(bytes)
        }

        /// Write raw bytes to stderr.
        pub fn ewrite(bytes: &[u8]) -> Result<(), IoError> {
            stderr().write_bytes(bytes)
        }
    }

    /// Structured log records emitted through the runtime.
    pub mod log {
        pub use crate::bindings::krate::io::log::{emit, Field};
        pub use crate::bindings::krate::io::types::LogLevel;
    }
}

/// An organisation's team data, for its own private app (IC-951).
///
/// Records in collections, kept in the organisation's store on its hub and
/// shared with everyone in the organisation who uses the app -- no server,
/// no database, no sign-in code. Requires `store.org`, and works only in an
/// app marked and signed for an organisation (`krate sign --org`) and
/// opened as its approved release; anything else is `NotAnOrgApp`.
///
/// Every call works on this device's copy and never waits for the network.
/// The runtime syncs every few seconds and on close; `sync` asks for one
/// now and says whether anything changed, so the app can redraw. Records
/// merge per field. Limits: names and ids up to 128 bytes, a record up to
/// 64 KiB, an app's data in an organisation up to 50 MiB by default. End to
/// end encrypted: the hub holds ciphertext, the members' devices the key.
pub mod org {
    pub use crate::bindings::krate::store::org::{
        Entry, Link, Member, OrgError, Page, Refusal, Standing, SyncState, Value,
    };
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    /// Write some fields of one record; the others keep their values. A
    /// field given `Value::Null` is removed.
    pub fn put(collection: &str, id: &str, fields: &[(&str, Value)]) -> Result<(), OrgError> {
        let fields: Vec<(String, Value)> = fields
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect();
        crate::bindings::krate::store::org::put(collection, id, &fields)
    }

    /// Write one text field of one record.
    pub fn put_text(collection: &str, id: &str, field: &str, text: &str) -> Result<(), OrgError> {
        put(collection, id, &[(field, Value::Text(text.to_string()))])
    }

    /// Read one record, or `None` when it was never written or was deleted.
    pub fn get(collection: &str, id: &str) -> Result<Option<Entry>, OrgError> {
        crate::bindings::krate::store::org::get(collection, id)
    }

    /// Delete one record everywhere.
    pub fn delete(collection: &str, id: &str) -> Result<(), OrgError> {
        crate::bindings::krate::store::org::delete(collection, id)
    }

    /// One page of a collection: from the start with `None`, or what changed
    /// after the `next` of an earlier page.
    pub fn records(collection: &str, since: Option<&str>) -> Result<Page, OrgError> {
        crate::bindings::krate::store::org::records(collection, since)
    }

    /// Every record in a collection, all pages.
    pub fn all(collection: &str) -> Result<Vec<Entry>, OrgError> {
        let mut out = Vec::new();
        let mut since: Option<String> = None;
        loop {
            let page = records(collection, since.as_deref())?;
            out.extend(page.entries);
            if !page.more {
                return Ok(out);
            }
            since = Some(page.next);
        }
    }

    /// Ask for a sync with the organisation now. In a windowed app it never
    /// waits: it answers at once, and a later call says `changed` once the
    /// sync brought something. Offline is not an error: `online` is false
    /// and the changes wait.
    pub fn sync() -> Result<SyncState, OrgError> {
        crate::bindings::krate::store::org::sync()
    }

    /// The signed-in person and their role, once a sync has reached the
    /// organisation with its key.
    pub fn who() -> Result<Option<Member>, OrgError> {
        crate::bindings::krate::store::org::who()
    }

    /// The people this release of the app reaches, sorted by name, each with
    /// their role: who to offer when the app asks who should do something
    /// (an approver, an owner, a host). Kept from the last sync, so it
    /// answers offline; empty before the first one.
    pub fn members() -> Result<alloc::vec::Vec<Member>, OrgError> {
        crate::bindings::krate::store::org::members()
    }

    /// Where this computer stands: synced, syncing, offline, or waiting for
    /// the team's key, with what is pending and the organisation's name. It
    /// never waits, so a status line can ask every frame.
    pub fn status() -> Result<Standing, OrgError> {
        crate::bindings::krate::store::org::status()
    }

    /// The calm words for a status line, in the person's terms.
    pub fn status_words(standing: &Standing) -> String {
        match standing.link {
            Link::Synced => String::from("Up to date"),
            Link::Syncing if standing.pending > 0 => String::from("Sending changes"),
            Link::Syncing => String::from("Syncing"),
            Link::Offline => String::from("Offline, saved here"),
            Link::WaitingForKey => alloc::format!(
                "Waiting for your team's key: someone in {} opens Krate and it arrives",
                standing.org
            ),
        }
    }

    /// One field of a record, by name.
    pub fn field<'a>(entry: &'a Entry, name: &str) -> Option<&'a Value> {
        entry
            .fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value)
    }

    /// One text field of a record, by name.
    pub fn text<'a>(entry: &'a Entry, name: &str) -> Option<&'a str> {
        match field(entry, name) {
            Some(Value::Text(text)) => Some(text.as_str()),
            _ => None,
        }
    }
}

/// Storage shared between the same publisher's apps, in a named group
/// (IC-738).
///
/// Requires `store.group:<name>` for each group, and more than that: the
/// publisher's signed list must name this app, or every call answers
/// `NotAMember`. Reads see what the other member apps wrote; the last write
/// of a key wins.
pub mod group {
    pub use crate::bindings::krate::store::group::GroupError;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Read one value from `group`. A key never set reads as `None`.
    pub fn get(group: &str, key: &str) -> Result<Option<Vec<u8>>, GroupError> {
        crate::bindings::krate::store::group::get(group, key)
    }

    /// Read one value as UTF-8 text.
    pub fn get_text(group: &str, key: &str) -> Result<Option<String>, GroupError> {
        match get(group, key)? {
            Some(bytes) => Ok(String::from_utf8(bytes).ok()),
            None => Ok(None),
        }
    }

    /// Write one value, replacing whatever was there.
    pub fn set(group: &str, key: &str, value: &[u8]) -> Result<(), GroupError> {
        crate::bindings::krate::store::group::set(group, key, value)
    }

    /// Write one value as UTF-8 text.
    pub fn set_text(group: &str, key: &str, value: &str) -> Result<(), GroupError> {
        set(group, key, value.as_bytes())
    }

    /// Remove one key. Removing a key that is not there succeeds.
    pub fn delete(group: &str, key: &str) -> Result<(), GroupError> {
        crate::bindings::krate::store::group::delete(group, key)
    }

    /// Every key in the group, sorted.
    pub fn keys(group: &str) -> Result<Vec<String>, GroupError> {
        crate::bindings::krate::store::group::keys(group)
    }
}

/// The app's own durable key-value store.
///
/// Keys, not paths: an app cannot name a location, so this can never widen into
/// reading the person's files. Requires the `store.kv` capability, and every
/// call refuses with `Denied` without it.
pub mod store {
    pub use crate::bindings::krate::store::kv::StoreError;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Read one value. A key that was never set reads as `None`, because
    /// "nothing saved yet" is the normal first run rather than a failure.
    pub fn get(key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        crate::bindings::krate::store::kv::get(key)
    }

    /// Read one value as UTF-8 text, which is what most settings are.
    pub fn get_text(key: &str) -> Result<Option<String>, StoreError> {
        match get(key)? {
            Some(bytes) => Ok(String::from_utf8(bytes).ok()),
            None => Ok(None),
        }
    }

    /// Write one value, replacing whatever was there.
    pub fn set(key: &str, value: &[u8]) -> Result<(), StoreError> {
        crate::bindings::krate::store::kv::set(key, value)
    }

    /// Write one value as UTF-8 text.
    pub fn set_text(key: &str, value: &str) -> Result<(), StoreError> {
        set(key, value.as_bytes())
    }

    /// Remove one key. Removing a key that is not there succeeds.
    pub fn delete(key: &str) -> Result<(), StoreError> {
        crate::bindings::krate::store::kv::delete(key)
    }

    /// Every key currently set, sorted, so a listing is stable between runs.
    pub fn keys() -> Result<Vec<String>, StoreError> {
        crate::bindings::krate::store::kv::keys()
    }

    /// Remove everything this app has saved.
    pub fn clear() -> Result<(), StoreError> {
        crate::bindings::krate::store::kv::clear()
    }
}

/// A store two people's copies of one app can both see (IC-298).
///
/// Separate from [`store`] on purpose: that one is private to this app on
/// this machine, and this one is explicitly shared with whoever holds the
/// code. Nothing moves between them, and nothing is shared until an app
/// calls `create` or `join` -- a store that synced by default would be a
/// decision made for the person rather than by them.
///
/// Requires the `store.shared` capability.
pub mod shared {
    pub use crate::bindings::krate::store::shared::SharedError;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// The code this app is currently joined to, or `None` when it is not
    /// sharing at all -- which is the normal state.
    pub fn code() -> Result<Option<String>, SharedError> {
        crate::bindings::krate::store::shared::code()
    }

    /// Start sharing and return the code to hand to somebody else.
    pub fn create() -> Result<String, SharedError> {
        crate::bindings::krate::store::shared::create()
    }

    /// Join the share that code names.
    pub fn join(code: &str) -> Result<(), SharedError> {
        crate::bindings::krate::store::shared::join(code)
    }

    /// Stop sharing. What was written stays in the share for whoever else
    /// is in it; this copy simply stops following it.
    pub fn leave() -> Result<(), SharedError> {
        crate::bindings::krate::store::shared::leave()
    }

    /// Read one shared value. A key nobody has set reads as `None`.
    pub fn get(key: &str) -> Result<Option<Vec<u8>>, SharedError> {
        crate::bindings::krate::store::shared::get(key)
    }

    /// Read one shared value as UTF-8 text.
    pub fn get_text(key: &str) -> Result<Option<String>, SharedError> {
        match get(key)? {
            Some(bytes) => Ok(String::from_utf8(bytes).ok()),
            None => Ok(None),
        }
    }

    /// Write one shared value.
    pub fn set(key: &str, value: &[u8]) -> Result<(), SharedError> {
        crate::bindings::krate::store::shared::set(key, value)
    }

    /// Write one shared value as UTF-8 text.
    pub fn set_text(key: &str, value: &str) -> Result<(), SharedError> {
        set(key, value.as_bytes())
    }

    /// Remove one shared key.
    pub fn delete(key: &str) -> Result<(), SharedError> {
        crate::bindings::krate::store::shared::delete(key)
    }

    /// Every shared key currently set, sorted.
    pub fn keys() -> Result<Vec<String>, SharedError> {
        crate::bindings::krate::store::shared::keys()
    }

    /// Exchange changes with the others now, returning whether anything
    /// arrived. Called when the app wants to, not on a timer the app
    /// cannot see.
    pub fn sync() -> Result<bool, SharedError> {
        crate::bindings::krate::store::shared::sync()
    }
}

/// Files the app ships inside its own bundle (IC-298).
///
/// Read-only and always available: these travel in the `.krate`, so an
/// icon or a data table an app needs to draw itself needs no capability
/// and no filesystem grant. Paths are relative to the bundle's `assets/`
/// directory and cannot escape it.
pub mod assets {
    pub use crate::bindings::krate::resources::assets::ResourceError;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Read one bundled asset.
    pub fn read(path: &str) -> Result<Vec<u8>, ResourceError> {
        crate::bindings::krate::resources::assets::read(path)
    }

    /// Read one bundled asset as UTF-8 text.
    pub fn read_text(path: &str) -> Result<String, ResourceError> {
        String::from_utf8(read(path)?)
            .map_err(|_| ResourceError::Io(String::from("asset is not valid UTF-8")))
    }

    /// The direct children below a relative directory.
    pub fn list(path: &str) -> Result<Vec<String>, ResourceError> {
        crate::bindings::krate::resources::assets::list(path)
    }
}

/// Secrets the app keeps for itself, such as a sign-in token.
///
/// Encrypted at rest with a key derived per machine and per app, so a copied
/// file does not carry usable secrets elsewhere and one app cannot read
/// another's. Requires the `store.secret` capability.
pub mod secret {
    pub use crate::bindings::krate::store::secret::SecretError;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Read one secret. A name never set reads as `None`.
    pub fn get(name: &str) -> Result<Option<Vec<u8>>, SecretError> {
        crate::bindings::krate::store::secret::get(name)
    }

    /// Read one secret as text, which is what a token usually is.
    pub fn get_text(name: &str) -> Result<Option<String>, SecretError> {
        match get(name)? {
            Some(bytes) => Ok(String::from_utf8(bytes).ok()),
            None => Ok(None),
        }
    }

    /// Store one secret, replacing whatever was there.
    pub fn set(name: &str, secret: &[u8]) -> Result<(), SecretError> {
        crate::bindings::krate::store::secret::set(name, secret)
    }

    /// Store one secret given as text.
    pub fn set_text(name: &str, secret: &str) -> Result<(), SecretError> {
        set(name, secret.as_bytes())
    }

    /// Remove one secret. Removing one that is absent succeeds.
    pub fn delete(name: &str) -> Result<(), SecretError> {
        crate::bindings::krate::store::secret::delete(name)
    }

    /// The names of stored secrets, never their values.
    pub fn names() -> Result<Vec<String>, SecretError> {
        crate::bindings::krate::store::secret::names()
    }
}

/// The app's own database.
///
/// Tables, not files: the app writes SQL against a database the runtime keeps
/// for it, and never learns a path. Requires the `store.sql` capability.
/// Statements that would reach outside that database -- attaching another one,
/// pragmas, the file-reading functions -- are refused by the host.
pub mod sql {
    pub use crate::bindings::krate::store::sql::{QueryResult, Row, SqlError, Value};
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Run a statement that returns rows.
    ///
    /// Pass values as `params` rather than building them into the text; they
    /// are bound all the way to the database, so user input cannot become SQL.
    pub fn query(statement: &str, params: &[Value]) -> Result<QueryResult, SqlError> {
        crate::bindings::krate::store::sql::query(statement, params)
    }

    /// Run a statement that changes data, returning the rows affected.
    pub fn execute(statement: &str, params: &[Value]) -> Result<u64, SqlError> {
        crate::bindings::krate::store::sql::execute(statement, params)
    }

    /// Run several statements as one unit. Any failure rolls the batch back, so
    /// a half-applied migration cannot survive a crash.
    pub fn transaction(statements: &[String]) -> Result<(), SqlError> {
        crate::bindings::krate::store::sql::transaction(statements)
    }

    /// The text of the first column of the first row, which is the shape of
    /// most one-answer queries ("what is the current schema version?").
    pub fn query_one_text(statement: &str, params: &[Value]) -> Result<Option<String>, SqlError> {
        let result = query(statement, params)?;
        Ok(result
            .rows
            .first()
            .and_then(|row| row.values.first())
            .and_then(|value| match value {
                Value::Text(text) => Some(text.clone()),
                _ => None,
            }))
    }

    /// Every row's first column as text, the shape of "list the things".
    pub fn query_texts(statement: &str, params: &[Value]) -> Result<Vec<String>, SqlError> {
        let result = query(statement, params)?;
        let mut out = Vec::new();
        for row in &result.rows {
            if let Some(Value::Text(text)) = row.values.first() {
                out.push(text.clone());
            }
        }
        Ok(out)
    }
}

/// Capability-checked file access.
pub mod fs {
    pub use crate::bindings::krate::fs::files::File;
    pub use crate::bindings::krate::fs::types::{FileStat, FsError, OpenMode};
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    /// Open a file through the Krate filesystem UAPI.
    ///
    /// The runtime checks the active UCap session before the host filesystem is
    /// touched.
    pub fn open(path: &str, mode: OpenMode) -> Result<File, FsError> {
        crate::bindings::krate::fs::files::open(path, mode)
    }

    /// Read a whole file as bytes.
    pub fn read(path: &str) -> Result<Vec<u8>, FsError> {
        open(path, OpenMode::Read)?.read_to_end()
    }

    /// Open a file the person chose: the `token` of a `ChosenFile` from
    /// `ui::dialog::open_file`, `save_file` or a dropped file. Their pick is
    /// the grant, so no `fs.*` capability is needed, and the app never
    /// learns the path. Works the same on a computer and in a browser tab.
    pub fn open_chosen(token: &str, mode: OpenMode) -> Result<File, FsError> {
        crate::bindings::krate::fs::files::open_chosen(token, mode)
    }

    /// Read the whole of a file the person chose.
    pub fn read_chosen(token: &str) -> Result<Vec<u8>, FsError> {
        open_chosen(token, OpenMode::Read)?.read_to_end()
    }

    /// Replace the contents of a file the person chose to save to. In a
    /// browser tab the bytes reach the person as a download of that name.
    pub fn write_chosen(token: &str, bytes: &[u8]) -> Result<(), FsError> {
        open_chosen(token, OpenMode::Write)?.write_all(bytes)
    }

    /// Read a whole file as UTF-8 text.
    pub fn read_to_string(path: &str) -> Result<String, FsError> {
        open(path, OpenMode::Read)?.read_text()
    }

    /// Replace or create a file with the supplied bytes.
    pub fn write(path: &str, bytes: &[u8]) -> Result<(), FsError> {
        open(path, OpenMode::Write)?.write_all(bytes)
    }

    /// Return metadata for a path.
    pub fn stat(path: &str) -> Result<FileStat, FsError> {
        crate::bindings::krate::fs::files::stat(path)
    }

    /// List a directory.
    pub fn list(path: &str) -> Result<Vec<String>, FsError> {
        crate::bindings::krate::fs::files::list(path)
    }

    /// Remove a file.
    pub fn remove_file(path: &str) -> Result<(), FsError> {
        crate::bindings::krate::fs::files::remove_file(path)
    }

    /// Remove a directory.
    pub fn remove_dir(path: &str) -> Result<(), FsError> {
        crate::bindings::krate::fs::files::remove_dir(path)
    }

    /// Create a directory.
    pub fn mkdir(path: &str) -> Result<(), FsError> {
        crate::bindings::krate::fs::files::mkdir(path)
    }

    /// Rename or move a path.
    pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
        crate::bindings::krate::fs::files::rename(from, to)
    }

    /// Convenience methods for generated Krate file resources.
    pub trait FileExt {
        /// Read the file from the current cursor position until EOF.
        fn read_to_end(&self) -> Result<Vec<u8>, FsError>;

        /// Read the file from the current cursor position as UTF-8 text.
        fn read_text(&self) -> Result<String, FsError>;

        /// Keep writing until every byte has been accepted by the host.
        fn write_all(&self, bytes: &[u8]) -> Result<(), FsError>;

        /// Write text without adding a newline.
        fn write_text(&self, value: &str) -> Result<(), FsError>;
    }

    impl FileExt for File {
        fn read_to_end(&self) -> Result<Vec<u8>, FsError> {
            let mut out = Vec::new();

            loop {
                // 1 MiB a call: a 14 MB file in 14 calls, not 1,700 (K-1335).
                let chunk = self.read(1024 * 1024)?;
                if chunk.is_empty() {
                    break;
                }
                out.extend_from_slice(&chunk);
            }

            Ok(out)
        }

        fn read_text(&self) -> Result<String, FsError> {
            String::from_utf8(self.read_to_end()?)
                .map_err(|_| FsError::Io("file is not valid UTF-8".to_string()))
        }

        fn write_all(&self, bytes: &[u8]) -> Result<(), FsError> {
            // At most 4 MiB a call, well under the most one call moves, so a
            // big file is sent in pieces rather than whole on every retry
            // (K-1335: a Krate before 0.6.2 refused a call over 8 MiB).
            const PIECE: usize = 4 * 1024 * 1024;
            let mut written = 0;
            while written < bytes.len() {
                let end = bytes.len().min(written + PIECE);
                let count = self.write(&bytes[written..end])? as usize;
                if count == 0 {
                    return Err(FsError::Io("file write made no progress".to_string()));
                }
                written += count;
            }

            Ok(())
        }

        fn write_text(&self, value: &str) -> Result<(), FsError> {
            self.write_all(value.as_bytes())
        }
    }

    /// Noticing when the files in a folder change.
    ///
    /// Allowed wherever listing the folder is. `changes` looks at most four
    /// times a second, so it is fine to ask every frame.
    pub mod watch {
        pub use crate::bindings::krate::fs::watch::{Change, ChangeKind};
        use alloc::vec::Vec;

        use super::FsError;

        /// Start watching a folder and everything under it.
        pub fn start(path: &str) -> Result<u64, FsError> {
            crate::bindings::krate::fs::watch::start(path)
        }

        /// What changed since `start` or the last call, sorted by path.
        pub fn changes(watch: u64) -> Result<Vec<Change>, FsError> {
            crate::bindings::krate::fs::watch::changes(watch)
        }

        /// Stop watching.
        pub fn stop(watch: u64) {
            crate::bindings::krate::fs::watch::stop(watch)
        }
    }
}

/// Capability-checked HTTP client access.
pub mod net {
    pub use crate::bindings::krate::net::types::{Header, HttpMethod, NetError, Request, Response};
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    /// Fetch a URL with a simple GET and return the response body.
    ///
    /// Both `http://` and `https://` work. HTTPS verifies the certificate and
    /// there is no way to ask it not to; redirects are not followed, because a
    /// redirect can move the request to a host the person never granted.
    pub fn get(url: &str) -> Result<Vec<u8>, NetError> {
        crate::bindings::krate::net::http_client::get(url)
    }

    /// Fetch a URL with HTTP GET and decode the response body as UTF-8 text.
    pub fn get_text(url: &str) -> Result<String, NetError> {
        String::from_utf8(get(url)?)
            .map_err(|_| NetError::Other("response body is not valid UTF-8".to_string()))
    }

    /// A two-way connection that stays open (IC-298).
    ///
    /// Unlike `get`, nothing here blocks: `poll` answers `Pending` when
    /// there is nothing new, so an app keeps drawing between messages
    /// instead of freezing on the socket. That is the whole shape of the
    /// interface, and the reason it is a handle rather than a stream.
    ///
    /// Requires `net.connect` for the host, the same grant an HTTP
    /// request to it needs -- a socket that stays open is not a wider
    /// permission than one that closes.
    pub mod ws {
        use super::NetError;
        pub use crate::bindings::krate::net::ws::{WsEvent, WsMessage};
        use alloc::string::String;
        use alloc::vec::Vec;

        /// Open a connection. The handle is live once `poll` reports
        /// `Opened`; sending before then is refused rather than queued,
        /// because a queue would hide a handshake that never finished.
        pub fn open(url: &str) -> Result<u64, NetError> {
            crate::bindings::krate::net::ws::open(url)
        }

        /// Send one message.
        pub fn send(handle: u64, message: WsMessage) -> Result<(), NetError> {
            crate::bindings::krate::net::ws::send(handle, &message)
        }

        /// Send one text message, which is what most protocols carry.
        pub fn send_text(handle: u64, text: &str) -> Result<(), NetError> {
            send(handle, WsMessage::Text(String::from(text)))
        }

        /// Send one binary message.
        pub fn send_binary(handle: u64, bytes: &[u8]) -> Result<(), NetError> {
            send(handle, WsMessage::Binary(Vec::from(bytes)))
        }

        /// What has happened since the last call. Never blocks.
        pub fn poll(handle: u64) -> WsEvent {
            crate::bindings::krate::net::ws::poll(handle)
        }

        /// Close the connection. Closing a handle that is already closed,
        /// or was never opened, does nothing -- so an app tidying up does
        /// not have to remember which.
        pub fn close(handle: u64) {
            crate::bindings::krate::net::ws::close(handle)
        }
    }

    /// TCP and UDP for a protocol of the app's own (IC-935): a game's
    /// server, QUIC, a chat protocol.
    ///
    /// Judged exactly as a fetch is: a connection to `host:port`, and every
    /// datagram sent to one, needs a `net.connect` grant for it, checked
    /// before any socket exists. An address `lookup` returned stands for the
    /// name looked up, so a grant for the name covers it. A UDP socket hears
    /// only addresses it has sent to.
    ///
    /// Nothing here blocks: a connection reports `pending` until it is up,
    /// a read `pending` until bytes arrive, and an app keeps drawing between
    /// asks. Most programs want std-like types on top of this; the
    /// `net-krate` crate has them (and tokio and quinn adapters).
    ///
    /// ```ignore
    /// let h = net::sockets::tcp_connect("play.example.com", 14004)?;
    /// net::sockets::tcp_write(h, b"hello")?;           // sent once connected
    /// loop {
    ///     match net::sockets::tcp_read(h, 4096) {
    ///         ReadResult::Data(bytes) => handle(bytes),
    ///         ReadResult::Pending => {}                 // draw a frame
    ///         ReadResult::Closed | ReadResult::Failed(_) => break,
    ///     }
    /// }
    /// ```
    pub mod sockets {
        pub use crate::bindings::krate::net::sockets::{
            close, lookup, poll_lookup, tcp_accept, tcp_addresses, tcp_announce, tcp_connect,
            tcp_listen, tcp_local_port, tcp_read, tcp_status, tcp_write, udp_bind, udp_local_port,
            udp_receive, udp_send, Announcement, ConnectStatus, Datagram, ListenAddress,
            ListenError, ListenScope, LookupStatus, ReadResult,
        };
    }

    /// Serving the people on the network (IC-987): a factory or lab app
    /// that tablets and the floor's other computers open in a browser, or a
    /// tool other programs on this computer talk to.
    ///
    /// Declare `net.listen:<port>` (1024 or above) with a rationale. A
    /// [`Listener`] for [`Scope::ThisComputer`] needs only the declaration;
    /// one for [`Scope::LocalNetwork`] also needs the person's yes, which
    /// the consent screen asks as "let other devices on your network open
    /// this app on port N". Nothing here blocks: ask [`Listener::accept`]
    /// from the app's loop, and read and write each [`Connection`] the same
    /// way. Dropping either closes it, and every one closes when the app
    /// ends.
    ///
    /// A listener for the network says where it is reached (IC-990):
    /// [`Listener::addresses`] gives this computer's addresses on the local
    /// network with the port and a link to show the person ("open
    /// http://192.168.1.20:8080/ on the tablet"), and [`Listener::announce`]
    /// lets the network's devices find it by the app's name, as printers are
    /// found, at `http://<app-name>.local:<port>/`, until it closes.
    ///
    /// ```ignore
    /// use krate::net::listen::{Listener, Scope};
    /// let server = Listener::open(8080, Scope::LocalNetwork)?;
    /// for at in server.addresses()? {
    ///     show(&at.url); // "http://192.168.1.20:8080/"
    /// }
    /// let named = server.announce("_http._tcp")?; // named.url: "http://shop-floor.local:8080/"
    /// // each turn of the loop:
    /// while let Some(conn) = server.accept()? {
    ///     clients.push(conn);
    /// }
    /// for conn in &clients {
    ///     if let ReadResult::Data(bytes) = conn.read(4096) { /* a request */ }
    /// }
    /// ```
    pub mod listen {
        use super::NetError;
        use crate::bindings::krate::net::sockets as host;
        pub use crate::bindings::krate::net::sockets::{
            Announcement, ConnectStatus, ListenAddress, ListenError, ListenScope as Scope,
            ReadResult,
        };
        use alloc::string::String;
        use alloc::vec::Vec;

        /// A port this app listens on. Dropped, it is closed: the
        /// connections it accepted stay open until each is dropped.
        pub struct Listener {
            handle: u64,
        }

        impl Listener {
            /// Listen on `port`, which the manifest declares as
            /// `net.listen:<port>`.
            pub fn open(port: u16, scope: Scope) -> Result<Self, ListenError> {
                host::tcp_listen(port, scope).map(|handle| Self { handle })
            }

            /// The next device that connected, or `None`. Never waits.
            pub fn accept(&self) -> Result<Option<Connection>, ListenError> {
                host::tcp_accept(self.handle).map(|c| c.map(|handle| Connection { handle }))
            }

            /// The port it listens on.
            pub fn port(&self) -> Result<u16, ListenError> {
                host::tcp_local_port(self.handle)
            }

            /// Where other devices on the local network reach it: this
            /// computer's private addresses with the port, the main
            /// connection first, each with a `url` to show the person. Only
            /// for a [`Scope::LocalNetwork`] listener (`NotAllowed`
            /// otherwise); empty when the computer is on no network. Ask
            /// again when showing it later: an address changes when the
            /// computer joins another network.
            pub fn addresses(&self) -> Result<Vec<ListenAddress>, ListenError> {
                host::tcp_addresses(self.handle)
            }

            /// Let devices on the local network find it by the app's name
            /// (DNS-SD over multicast DNS, as printers are found):
            /// `"_http._tcp"` for web pages, or the app's own type
            /// (`"_shopfloor._tcp"`). Returns the name devices list, the
            /// `<app-name>.local` host and a `url` to show. Withdrawn when the
            /// listener is dropped or the app ends. A [`Scope::LocalNetwork`]
            /// listener only.
            pub fn announce(&self, service_type: &str) -> Result<Announcement, ListenError> {
                host::tcp_announce(self.handle, service_type)
            }

            /// The raw handle, for the `sockets` calls.
            pub fn handle(&self) -> u64 {
                self.handle
            }
        }

        impl Drop for Listener {
            fn drop(&mut self) {
                host::close(self.handle);
            }
        }

        /// One device connected to a [`Listener`]. Dropped, it is closed.
        pub struct Connection {
            handle: u64,
        }

        impl Connection {
            /// Take up to `max_bytes` of what the device sent. Never waits:
            /// `Pending` means nothing new, `Closed` that it finished.
            pub fn read(&self, max_bytes: u32) -> ReadResult {
                host::tcp_read(self.handle, max_bytes)
            }

            /// Queue bytes to send; returns how many were taken, which is
            /// fewer when the queue is full (send the rest later).
            pub fn write(&self, bytes: &[u8]) -> Result<u32, NetError> {
                host::tcp_write(self.handle, bytes)
            }

            /// Who connected, as "ip:port".
            pub fn peer(&self) -> Option<String> {
                match host::tcp_status(self.handle) {
                    ConnectStatus::Connected(peer) => Some(peer),
                    _ => None,
                }
            }

            /// The raw handle, for the `sockets` calls.
            pub fn handle(&self) -> u64 {
                self.handle
            }
        }

        impl Drop for Connection {
            fn drop(&mut self) {
                host::close(self.handle);
            }
        }

        /// Words to show the person for a refusal.
        pub fn words(err: &ListenError) -> &str {
            match err {
                ListenError::NotAllowed(why)
                | ListenError::InUse(why)
                | ListenError::BadPort(why)
                | ListenError::TooMany(why)
                | ListenError::Unavailable(why)
                | ListenError::Failed(why) => why,
                ListenError::UnknownHandle => "that listener is not open in this app",
            }
        }
    }

    /// Send a lower-level HTTP or HTTPS request record.
    ///
    /// It sends the selected method, app headers, and buffered body while
    /// keeping transport headers such as `Host`, `Connection`, and `Content-Length`
    /// under host control.
    pub fn fetch(req: Request) -> Result<Response, NetError> {
        crate::bindings::krate::net::http_client::fetch(&req)
    }

    pub use crate::bindings::krate::net::types::FetchStatus;

    /// Start a request and get a handle back immediately.
    ///
    /// Every function above blocks until the response is complete, and an app
    /// is single threaded -- so a slow server freezes the window: no frame, no
    /// click, no cancel button. Use this instead whenever a person is watching.
    ///
    /// The shape in an app's loop:
    ///
    /// ```ignore
    /// let handle = net::begin(req)?;          // returns at once
    /// loop {
    ///     match net::poll(handle) {
    ///         FetchStatus::Pending => {}       // draw a spinner, keep going
    ///         FetchStatus::Ready(res) => { show(res); break }
    ///         FetchStatus::Failed(e) => { show_error(e); break }
    ///         FetchStatus::UnknownHandle => break,
    ///     }
    ///     draw_frame();                        // the app stays alive
    ///     // ... handle events, and call net::cancel(handle) on a cancel click
    /// }
    /// ```
    ///
    /// The permission check happens here, so an ungranted host fails this
    /// call rather than the later poll.
    pub fn begin(req: Request) -> Result<u64, NetError> {
        crate::bindings::krate::net::http_client::begin(&req)
    }

    /// Ask what happened to a request from `begin`. Returns immediately.
    ///
    /// `Pending` means keep going. Anything else is final and retires the
    /// handle, so polling again answers `UnknownHandle`.
    pub fn poll(handle: u64) -> FetchStatus {
        crate::bindings::krate::net::http_client::poll(handle)
    }

    /// Abandon a request. This is what a cancel button calls, and it is safe
    /// on a handle that has already answered.
    pub fn cancel(handle: u64) {
        crate::bindings::krate::net::http_client::cancel(handle)
    }
}

/// Wall-clock, monotonic clock, and sleep helpers.
pub mod time {
    /// Return the current wall-clock time in milliseconds since Unix epoch.
    pub fn now_millis() -> u64 {
        clock::now_millis()
    }

    /// Return a monotonic timestamp in nanoseconds.
    pub fn monotonic_nanos() -> u64 {
        clock::monotonic_nanos()
    }

    /// Sleep the current component for at least the requested milliseconds.
    pub fn sleep_millis(millis: u32) {
        sleep::sleep_millis(millis)
    }

    /// Clock functions from `krate:time/clock`.
    pub mod clock {
        /// Return the current wall-clock time in milliseconds since Unix epoch.
        pub fn now_millis() -> u64 {
            crate::bindings::krate::time::clock::now_millis()
        }

        /// Return a monotonic timestamp in nanoseconds.
        pub fn monotonic_nanos() -> u64 {
            crate::bindings::krate::time::clock::monotonic_nanos()
        }
    }

    /// Sleep functions from `krate:time/sleep`.
    pub mod sleep {
        /// Sleep the current component for at least the requested milliseconds.
        pub fn sleep_millis(millis: u32) {
            crate::bindings::krate::time::sleep::sleep_millis(millis)
        }
    }
}

/// Locale, timezone, date, and number formatting helpers.
/// Random bytes from the operating system.
///
/// Requires the `random.bytes` capability; every call refuses with `Denied`
/// without it. There is no seeded generator and no way to ask for one -- an app
/// handed a predictable stream while believing it is random has no way to tell.
/// Programs and a terminal on the computer the app opens on (IC-977).
///
/// Declare each program by its bare name -- `process.run:cargo` -- and
/// `process.terminal` for a terminal; the person is asked about each. A
/// program runs in the app's own folder (`"."`) or one the person picked
/// (`picked/<token>/...` from the folder dialog), named as files are. Nothing
/// waits: read output as it arrives (from the event loop in a windowed app),
/// and `wait(0)` to see whether it ended. Dropping a [`Process`] kills it
/// and forgets it; every process also ends when the app does.
///
/// A computer only: in a browser tab and on a phone every call answers
/// `ProcessError::Platform` with words saying so.
pub mod process {
    use crate::bindings::krate::process::processes as host;
    pub use crate::bindings::krate::process::processes::{ExitStatus, Output, ProcessError};
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    /// The words a refusal carries, to show the person.
    pub fn words(err: &ProcessError) -> &str {
        match err {
            ProcessError::NotDeclared(w)
            | ProcessError::NotFound(w)
            | ProcessError::RefusedByPerson(w)
            | ProcessError::BadFolder(w)
            | ProcessError::TooMany(w)
            | ProcessError::Platform(w) => w,
            ProcessError::UnknownHandle => "that process is not running in this app",
        }
    }

    /// A program or a terminal this app started. Dropped, it is killed and
    /// forgotten.
    #[derive(Debug)]
    pub struct Process {
        handle: u64,
    }

    impl Process {
        /// Start `program` with `args` in the folder `cwd`.
        pub fn start(program: &str, args: &[&str], cwd: &str) -> Result<Self, ProcessError> {
            Self::start_with_env(program, args, cwd, &[])
        }

        /// The same, with `env` added to the person's environment.
        pub fn start_with_env(
            program: &str,
            args: &[&str],
            cwd: &str,
            env: &[(&str, &str)],
        ) -> Result<Self, ProcessError> {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let env: Vec<(String, String)> = env
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            host::start(program, &args, cwd, &env).map(|handle| Self { handle })
        }

        /// Open the person's own shell in a terminal of `cols` by `rows`.
        /// Everything it shows comes from [`Process::read_stdout`].
        pub fn terminal(cwd: &str, cols: u16, rows: u16) -> Result<Self, ProcessError> {
            host::open_terminal(cwd, cols, rows).map(|handle| Self { handle })
        }

        /// The handle the host knows it by.
        pub fn handle(&self) -> u64 {
            self.handle
        }

        /// Queue bytes for its stdin (a terminal: as if typed). Never waits.
        pub fn write(&self, bytes: &[u8]) -> Result<(), ProcessError> {
            host::write_stdin(self.handle, bytes)
        }

        /// End its input (a terminal: Ctrl-D).
        pub fn close_stdin(&self) -> Result<(), ProcessError> {
            host::close_stdin(self.handle)
        }

        /// Up to `max` bytes of what it wrote to stdout; empty when nothing
        /// new has arrived. Never waits.
        pub fn read_stdout(&self, max: u32) -> Result<Output, ProcessError> {
            host::read_stdout(self.handle, max)
        }

        /// The same for stderr (a terminal has none).
        pub fn read_stderr(&self, max: u32) -> Result<Output, ProcessError> {
            host::read_stderr(self.handle, max)
        }

        /// Wait up to `timeout_ms` for it to end; 0 only looks.
        pub fn wait(&self, timeout_ms: u32) -> Result<Option<ExitStatus>, ProcessError> {
            host::wait(self.handle, timeout_ms)
        }

        /// End it and everything it started.
        pub fn kill(&self) -> Result<(), ProcessError> {
            host::kill(self.handle)
        }

        /// Tell a terminal its new size.
        pub fn resize(&self, cols: u16, rows: u16) -> Result<(), ProcessError> {
            host::resize(self.handle, cols, rows)
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            host::release(self.handle);
        }
    }

    /// What a program that ran to the end left.
    #[derive(Debug, Clone)]
    pub struct Finished {
        pub status: ExitStatus,
        pub stdout: Vec<u8>,
        pub stderr: Vec<u8>,
    }

    /// Run `program` to the end and collect everything it printed. For a
    /// command-line app; a windowed app reads as output arrives instead, so
    /// its window keeps drawing.
    pub fn run(program: &str, args: &[&str], cwd: &str) -> Result<Finished, ProcessError> {
        let process = Process::start(program, args, cwd)?;
        process.close_stdin()?;
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let (mut out_done, mut err_done) = (false, false);
        loop {
            if !out_done {
                let out = process.read_stdout(1 << 20)?;
                stdout.extend_from_slice(&out.bytes);
                out_done = out.ended;
            }
            if !err_done {
                let err = process.read_stderr(1 << 20)?;
                stderr.extend_from_slice(&err.bytes);
                err_done = err.ended;
            }
            if out_done && err_done {
                break;
            }
            // Give the program a moment rather than spin.
            process.wait(5)?;
        }
        let status = loop {
            if let Some(status) = process.wait(1_000)? {
                break status;
            }
        };
        Ok(Finished {
            status,
            stdout,
            stderr,
        })
    }
}

/// Serial devices the person picks (IC-985): a lab instrument, a sensor, a
/// microcontroller board, a drone or robot on a USB serial line.
///
/// Declare `device.serial` with a rationale. The app never lists ports and
/// never names one: [`pick`] shows the person the computer's serial devices
/// and returns the one they chose, or `None` when they cancelled. That pick
/// is the grant, for that one device, until the [`Port`] is dropped or the
/// app ends. Without `device.serial` (or when the person said no) [`pick`]
/// answers `SerialError::NotAllowed`, whose words name the capability.
///
/// ```ignore
/// use krate::serial::{self, Settings};
/// if let Some(port) = serial::pick("Choose the plate reader")? {
///     port.open(&Settings::baud(115_200))?;
///     port.write(b"READ\r\n")?;
///     let answer = port.read(256, Some(2_000))?; // empty if the wait ran out
/// }
/// ```
///
/// On a computer, and from a link in a Chrome or Edge tab through Web
/// Serial, where the browser's own device list is the pick; in other
/// browsers and on a phone every call answers `SerialError::Unavailable`
/// with words saying so.
pub mod serial {
    use crate::bindings::krate::serial::ports as host;
    pub use crate::bindings::krate::serial::ports::{Parity, SerialError, Settings, StopBits};
    use alloc::vec::Vec;

    /// The words a refusal carries, to show the person.
    pub fn words(err: &SerialError) -> &str {
        match err {
            SerialError::NotAllowed(w)
            | SerialError::Unavailable(w)
            | SerialError::BadSettings(w)
            | SerialError::Busy(w)
            | SerialError::Disconnected(w)
            | SerialError::TooMany(w)
            | SerialError::Failed(w) => w,
            SerialError::UnknownHandle => "that serial device is not open in this app",
            SerialError::NotOpen => "open the serial device before reading or writing",
        }
    }

    impl Settings {
        /// `baud` bits a second, 8 data bits, no parity, one stop bit (8N1),
        /// and reads that wait up to a second: what most devices expect.
        pub fn baud(baud: u32) -> Self {
            Settings {
                baud_rate: baud,
                data_bits: 8,
                parity: Parity::None,
                stop_bits: StopBits::One,
                read_timeout_ms: 1_000,
            }
        }
    }

    /// A serial device the person picked. Dropped, it is closed and the pick
    /// is spent.
    #[derive(Debug)]
    pub struct Port {
        handle: u64,
        name: alloc::string::String,
    }

    /// Ask the person to choose a serial device. `title` is a short line for
    /// the list ("Choose the plate reader"). `None` when they cancelled.
    pub fn pick(title: &str) -> Result<Option<Port>, SerialError> {
        Ok(host::pick(title)?.map(|port| Port {
            handle: port.handle,
            name: port.name,
        }))
    }

    impl Port {
        /// The device's name as the computer gives it, to show the person.
        pub fn name(&self) -> &str {
            &self.name
        }

        /// The handle the host knows it by.
        pub fn handle(&self) -> u64 {
            self.handle
        }

        /// Open it with `settings`, or change the settings of an open port.
        pub fn open(&self, settings: &Settings) -> Result<(), SerialError> {
            host::open(self.handle, *settings)
        }

        /// Read at most `max` bytes (at most 65536), waiting up to
        /// `timeout_ms` (`None`: the wait it was opened with) for the first.
        /// Empty when the wait ran out.
        pub fn read(&self, max: u32, timeout_ms: Option<u32>) -> Result<Vec<u8>, SerialError> {
            host::read(self.handle, max, timeout_ms)
        }

        /// Write every byte (at most 65536 a call).
        pub fn write(&self, bytes: &[u8]) -> Result<(), SerialError> {
            host::write(self.handle, bytes)
        }
    }

    impl Drop for Port {
        fn drop(&mut self) {
            host::close(self.handle);
        }
    }
}

/// USB devices the person picks (IC-988): a radio dongle, an instrument with
/// its own protocol, a label printer or a board that talks raw USB.
///
/// Declare each device model the app is for by its vendor and product ids
/// in hex, `device.usb:1915:7777`, with a rationale (one `[[capabilities]]`
/// entry a model). The app never lists devices: [`pick`] shows the person
/// only the connected devices of those models and returns the one they
/// chose, or `None` when they cancelled. That pick is the grant, for that one
/// device, until the [`Device`] is dropped or the app ends. Claim one
/// interface, then move bytes on its endpoints. Keyboards, mice, storage,
/// audio, video and hubs answer `UsbError::NotForApps`: the computer's own
/// drivers serve them.
///
/// ```ignore
/// use krate::usb;
/// if let Some(radio) = usb::pick("Choose the radio dongle")? {
///     radio.claim(0)?;
///     // A Crazyradio is set up with vendor requests to the whole device.
///     radio.control_out(usb::vendor_device_request(0x01, 80, 0), &[], 1_000)?; // channel 80
///     radio.control_out(usb::vendor_device_request(0x03, 2, 0), &[], 1_000)?; // 2 Mbit/s
///     radio.bulk_out(0x01, &[0xff], 1_000)?;
///     let ack = radio.bulk_in(0x81, 64, 1_000)?; // empty if the wait ran out
/// }
/// ```
///
/// A control request goes to the claimed interface ([`vendor_request`],
/// [`class_request`]), one of its endpoints, or, a class or vendor request,
/// to the whole device ([`vendor_device_request`], [`class_device_request`]);
/// an interface is claimed first either way. Of the standard requests only
/// GET_STATUS and GET_DESCRIPTOR are sent. On a computer, and from a link in
/// a Chrome or Edge tab through WebUSB, where the browser's own device list
/// is the pick; in other browsers and on a phone every call answers
/// `UsbError::Unavailable` with words saying so.
pub mod usb {
    use crate::bindings::krate::usb::devices as host;
    pub use crate::bindings::krate::usb::devices::{
        ControlSetup, Recipient, RequestType, UsbError,
    };
    use alloc::string::String;
    use alloc::vec::Vec;

    /// The words a refusal carries, to show the person.
    pub fn words(err: &UsbError) -> &str {
        match err {
            UsbError::NotAllowed(w)
            | UsbError::Unavailable(w)
            | UsbError::NotForApps(w)
            | UsbError::BadRequest(w)
            | UsbError::Busy(w)
            | UsbError::Disconnected(w)
            | UsbError::Stalled(w)
            | UsbError::TimedOut(w)
            | UsbError::TooMany(w)
            | UsbError::Failed(w) => w,
            UsbError::UnknownHandle => "that USB device is not open in this app",
            UsbError::NotClaimed => "claim an interface of the USB device before using it",
        }
    }

    /// A vendor request to the claimed interface: `request` with `value`, the
    /// interface's own number in the low byte of the index.
    pub fn vendor_request(request: u8, value: u16, interface: u8) -> ControlSetup {
        ControlSetup {
            request_type: RequestType::Vendor,
            recipient: Recipient::Interface,
            request,
            value,
            index: u16::from(interface),
        }
    }

    /// A class request to the claimed interface, the same way.
    pub fn class_request(request: u8, value: u16, interface: u8) -> ControlSetup {
        ControlSetup {
            request_type: RequestType::Class,
            ..vendor_request(request, value, interface)
        }
    }

    /// A vendor request to the whole device the person picked: `request`
    /// with `value` and `index`, both the request's own. Many vendor
    /// devices are set up this way (a Crazyradio's channel is
    /// `vendor_device_request(0x01, channel, 0)`). Claim an interface first.
    pub fn vendor_device_request(request: u8, value: u16, index: u16) -> ControlSetup {
        ControlSetup {
            request_type: RequestType::Vendor,
            recipient: Recipient::Device,
            request,
            value,
            index,
        }
    }

    /// A class request to the whole device, the same way.
    pub fn class_device_request(request: u8, value: u16, index: u16) -> ControlSetup {
        ControlSetup {
            request_type: RequestType::Class,
            ..vendor_device_request(request, value, index)
        }
    }

    /// A USB device the person picked. Dropped, its interface is released,
    /// it is closed and the pick is spent.
    #[derive(Debug)]
    pub struct Device {
        handle: u64,
        name: String,
        vendor_id: u16,
        product_id: u16,
    }

    /// Ask the person to choose one connected device of a model the manifest
    /// names. `title` is a short line for the list ("Choose the radio
    /// dongle"). `None` when they cancelled.
    pub fn pick(title: &str) -> Result<Option<Device>, UsbError> {
        Ok(host::pick(title)?.map(|device| Device {
            handle: device.handle,
            name: device.name,
            vendor_id: device.vendor_id,
            product_id: device.product_id,
        }))
    }

    impl Device {
        /// The device's name, to show the person.
        pub fn name(&self) -> &str {
            &self.name
        }

        /// Its vendor id: one the manifest named.
        pub fn vendor_id(&self) -> u16 {
            self.vendor_id
        }

        /// Its product id: one the manifest named.
        pub fn product_id(&self) -> u16 {
            self.product_id
        }

        /// The handle the host knows it by.
        pub fn handle(&self) -> u64 {
            self.handle
        }

        /// Claim interface `number`: one a pick.
        pub fn claim(&self, number: u8) -> Result<(), UsbError> {
            host::claim(self.handle, number)
        }

        /// Read up to `max` bytes (rounded up to whole packets, at most
        /// 65536) from bulk IN endpoint `endpoint` (0x81 and up), waiting up
        /// to `timeout_ms` (1 to 60000). Empty when the wait ran out.
        pub fn bulk_in(
            &self,
            endpoint: u8,
            max: u32,
            timeout_ms: u32,
        ) -> Result<Vec<u8>, UsbError> {
            host::bulk_in(self.handle, endpoint, max, timeout_ms)
        }

        /// Write `bytes` (at most 65536) to bulk OUT endpoint `endpoint`.
        pub fn bulk_out(
            &self,
            endpoint: u8,
            bytes: &[u8],
            timeout_ms: u32,
        ) -> Result<(), UsbError> {
            host::bulk_out(self.handle, endpoint, bytes, timeout_ms)
        }

        /// As [`Device::bulk_in`], from an interrupt endpoint.
        pub fn interrupt_in(
            &self,
            endpoint: u8,
            max: u32,
            timeout_ms: u32,
        ) -> Result<Vec<u8>, UsbError> {
            host::interrupt_in(self.handle, endpoint, max, timeout_ms)
        }

        /// As [`Device::bulk_out`], to an interrupt endpoint.
        pub fn interrupt_out(
            &self,
            endpoint: u8,
            bytes: &[u8],
            timeout_ms: u32,
        ) -> Result<(), UsbError> {
            host::interrupt_out(self.handle, endpoint, bytes, timeout_ms)
        }

        /// A control request that reads up to `length` bytes (at most 4096)
        /// from the claimed interface, one of its endpoints or the device.
        pub fn control_in(
            &self,
            setup: ControlSetup,
            length: u16,
            timeout_ms: u32,
        ) -> Result<Vec<u8>, UsbError> {
            host::control_in(self.handle, setup, length, timeout_ms)
        }

        /// A control request that writes `data` (at most 4096 bytes) to the
        /// claimed interface, one of its endpoints or the device.
        pub fn control_out(
            &self,
            setup: ControlSetup,
            data: &[u8],
            timeout_ms: u32,
        ) -> Result<(), UsbError> {
            host::control_out(self.handle, setup, data, timeout_ms)
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            host::close(self.handle);
        }
    }
}

#[cfg(any(feature = "sheets", test))]
pub mod sheets;

// Machine protocols over the serial port the person picked or a TCP
// connection to a declared host (IC-994): `link` is the byte link both run
// over, `modbus` and `mqtt` the protocols. No grant of their own.
#[cfg(any(feature = "modbus", feature = "mqtt", test))]
pub mod link;
#[cfg(any(feature = "modbus", test))]
pub mod modbus;
#[cfg(any(feature = "mqtt", test))]
pub mod mqtt;

/// Printers the person picks (IC-986): documents and labels, without a
/// dialog every time.
///
/// Declare `device.printer` with a rationale (required: the person is only
/// asked about required capabilities). The app never lists printers and
/// never names one: [`printer`] answers the printer the person picked for
/// this app before, and asks them to pick one only when there is none, so
/// a label after a label prints with no dialog. [`pick`] always asks (a
/// "Change printer" button). The pick is remembered for the app until the
/// person takes it back with `krate permissions --forget <app id>`.
///
/// ```ignore
/// use krate::print::{self, PaperSize, PrintOutcome};
/// if let Some(printer) = print::printer("Choose the label printer")? {
///     match printer.raw(b"^XA^FO50,50^ADN,36,20^FDWO-1042^FS^XZ", 1, "WO-1042")? {
///         PrintOutcome::Queued(_) => { /* printed */ }
///         PrintOutcome::Failed(words) | PrintOutcome::Gone(words) => { /* show words */ }
///     }
///     printer.pdf(&traveller_pdf, 1, PaperSize::A4, "Traveller WO-1042")?;
/// }
/// ```
///
/// A computer only (macOS and Linux through CUPS, Windows through its print
/// spooler; Windows prints PNG pages and raw label language, not PDF). In a
/// browser tab and on a phone every call answers `PrintError::Unavailable`
/// with words saying so.
pub mod print {
    use crate::bindings::krate::print::printers as host;
    pub use crate::bindings::krate::print::printers::{
        Document, DocumentFormat, PaperMm, PaperSize, PrintError, PrintOutcome,
    };
    use alloc::string::String;

    /// The words a refusal carries, to show the person.
    pub fn words(err: &PrintError) -> &str {
        match err {
            PrintError::NotAllowed(w) | PrintError::Unavailable(w) | PrintError::BadJob(w) => w,
            PrintError::UnknownHandle => "that printer was not picked in this app",
        }
    }

    /// The words of an outcome: the job's name when queued, the system's
    /// reason otherwise.
    pub fn outcome_words(outcome: &PrintOutcome) -> &str {
        match outcome {
            PrintOutcome::Queued(w) | PrintOutcome::Failed(w) | PrintOutcome::Gone(w) => w,
        }
    }

    /// A printer the person picked, now or on an earlier run.
    #[derive(Debug, Clone)]
    pub struct Printer {
        handle: u64,
        name: String,
    }

    impl From<host::Printer> for Printer {
        fn from(printer: host::Printer) -> Self {
            Printer {
                handle: printer.handle,
                name: printer.name,
            }
        }
    }

    /// The printer the person picked for this app before, if it is still
    /// set up. Never asks anyone.
    pub fn remembered() -> Result<Option<Printer>, PrintError> {
        Ok(host::remembered()?.map(Printer::from))
    }

    /// Ask the person to choose a printer, remembered for this app in place
    /// of any earlier pick. `title` is a short line for the list ("Choose
    /// the label printer"). `None` when they cancelled.
    pub fn pick(title: &str) -> Result<Option<Printer>, PrintError> {
        Ok(host::pick(title)?.map(Printer::from))
    }

    /// The printer to use: the one remembered for this app, or, when there
    /// is none, the one the person picks now. `None` when they cancelled.
    pub fn printer(title: &str) -> Result<Option<Printer>, PrintError> {
        match remembered()? {
            Some(printer) => Ok(Some(printer)),
            None => pick(title),
        }
    }

    impl Printer {
        /// The printer's name as the computer shows it, to show the person.
        pub fn name(&self) -> &str {
            &self.name
        }

        /// The handle the host knows it by.
        pub fn handle(&self) -> u64 {
            self.handle
        }

        /// Print a PDF (at most 16 MiB), `copies` from 1 to 100, on `paper`;
        /// `title` names the job in the printer's queue.
        pub fn pdf(
            &self,
            bytes: &[u8],
            copies: u32,
            paper: PaperSize,
            title: &str,
        ) -> Result<PrintOutcome, PrintError> {
            self.document(DocumentFormat::Pdf, bytes, copies, paper, title)
        }

        /// Print one PNG page, scaled to fit `paper`.
        pub fn png(
            &self,
            bytes: &[u8],
            copies: u32,
            paper: PaperSize,
            title: &str,
        ) -> Result<PrintOutcome, PrintError> {
            self.document(DocumentFormat::Png, bytes, copies, paper, title)
        }

        fn document(
            &self,
            format: DocumentFormat,
            bytes: &[u8],
            copies: u32,
            paper: PaperSize,
            title: &str,
        ) -> Result<PrintOutcome, PrintError> {
            host::print_document(
                self.handle,
                &Document {
                    format,
                    bytes: bytes.to_vec(),
                    copies,
                    paper,
                    title: title.into(),
                },
            )
        }

        /// Send raw printer language -- ZPL, EPL, ESC/POS -- byte for byte
        /// to a label or receipt printer, `copies` times.
        pub fn raw(
            &self,
            bytes: &[u8],
            copies: u32,
            title: &str,
        ) -> Result<PrintOutcome, PrintError> {
            host::print_raw(self.handle, bytes, copies, title)
        }
    }
}

pub mod random {
    pub use crate::bindings::krate::random::bytes::RandomError;
    use alloc::vec::Vec;

    /// Return exactly `count` random bytes.
    pub fn bytes(count: u32) -> Result<Vec<u8>, RandomError> {
        crate::bindings::krate::random::bytes::get(count)
    }

    /// A uniformly distributed 64-bit value.
    pub fn u64() -> Result<u64, RandomError> {
        crate::bindings::krate::random::bytes::next_u64()
    }

    /// A uniform integer in `[0, bound)`.
    ///
    /// Prefer this over `u64()? % bound`. Taking a remainder skews the result
    /// toward the low end whenever `bound` does not divide the range evenly:
    /// a shuffled deck deals some cards more often than others, and nothing in
    /// the output looks wrong. The host draws again instead.
    pub fn below(bound: u64) -> Result<u64, RandomError> {
        crate::bindings::krate::random::bytes::below(bound)
    }

    /// Fill a fixed-size buffer with random bytes.
    ///
    /// Takes a slice the caller already owns, so an app following the
    /// fixed-capacity discipline can draw entropy without allocating.
    pub fn fill(buf: &mut [u8]) -> Result<(), RandomError> {
        let drawn = bytes(buf.len() as u32)?;
        buf.copy_from_slice(&drawn);
        Ok(())
    }

    /// Shuffle a slice into a uniformly random order.
    ///
    /// Provided because writing this by hand is where shuffles go wrong: the
    /// obvious loop that swaps each item with any other position does not
    /// produce a uniform permutation. This is Fisher-Yates, which does.
    pub fn shuffle<T>(items: &mut [T]) -> Result<(), RandomError> {
        if items.len() < 2 {
            return Ok(());
        }
        let mut i = items.len() - 1;
        while i > 0 {
            let j = below(i as u64 + 1)? as usize;
            items.swap(i, j);
            i -= 1;
        }
        Ok(())
    }
}

// The getrandom custom backend. Ordinary crates -- rand, uuid, ahash, and a
// large slice of the ecosystem -- depend on getrandom, and on a target with no
// OS entropy source (which a Krate component is: no wasi:*) getrandom will not
// build unless a backend is registered. Downstream registration is exactly what
// getrandom's `custom` feature plus `--cfg getrandom_backend="custom"` is for:
// getrandom calls the symbol below for every draw.
//
// Routing entropy through `krate:random/bytes` means an app that pulls getrandom
// works with no per-app wiring, at the cost of declaring the `random.bytes`
// capability -- which is correct, because it really is asking the host for
// entropy. Without this feature nothing changes: an app that touches no
// getrandom-dependent crate never links it.
//
// The signature is getrandom 0.3's: fill `len` bytes at `dest`, return a custom
// error code on failure. It is `unsafe` because getrandom hands over a raw
// buffer; the length is exactly what getrandom asked for.
#[cfg(all(feature = "getrandom-backend", target_arch = "wasm32"))]
#[no_mangle]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom::Error> {
    // SAFETY: getrandom guarantees `dest` points at `len` writable bytes.
    let buffer = core::slice::from_raw_parts_mut(dest, len);
    match random::fill(buffer) {
        Ok(()) => Ok(()),
        // The host refused (the app did not get the random.bytes capability) or
        // errored. Report a custom-source failure rather than pretend success:
        // a caller handed a zeroed buffer while believing it is random is worse
        // off than one that sees the error.
        Err(_) => Err(getrandom::Error::UNEXPECTED),
    }
}

pub mod locale {
    pub use crate::bindings::krate::locale::types::{DateStyle, LocaleId, NumberStyle};
    use alloc::string::String;

    /// Return the user's current locale.
    pub fn current() -> LocaleId {
        info::current()
    }

    /// Return the user's current timezone identifier.
    pub fn timezone() -> String {
        info::timezone()
    }

    /// Format a millisecond timestamp for a locale and timezone.
    pub fn format_date(millis: u64, tz: &str, style: DateStyle, loc: &LocaleId) -> String {
        format::format_date(millis, tz, style, loc)
    }

    /// Format a number for a locale.
    pub fn format_number(value: f64, style: NumberStyle, loc: &LocaleId) -> String {
        format::format_number(value, style, loc)
    }

    /// Minutes east of UTC in the person's own timezone at `millis` (Unix
    /// epoch milliseconds), daylight saving included: 60 in Zurich in
    /// January, 120 in July, -300 in New York in January, 330 in India.
    /// Needs `locale.info` (granted by default).
    pub fn utc_offset(millis: u64) -> i32 {
        info::utc_offset(millis)
    }

    /// A moment in the person's own time, as plain numbers (IC-991).
    ///
    /// Use it for anything a person reads as a date or a time of day:
    /// "today", streaks, daily resets, schedules, reminders, calendars. The
    /// UTC day (`millis / 86_400_000`) is the wrong day for most of the
    /// world for part of every day.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct LocalTime {
        /// Calendar year, e.g. 2026.
        pub year: i32,
        /// 1 = January ... 12 = December.
        pub month: u8,
        /// Day of the month, 1 to 31.
        pub day: u8,
        /// 0 to 23.
        pub hour: u8,
        /// 0 to 59.
        pub minute: u8,
        /// 0 to 59.
        pub second: u8,
        /// ISO weekday: 1 = Monday ... 7 = Sunday.
        pub weekday: u8,
        /// Minutes east of UTC at this moment (what `utc_offset` answered).
        pub offset_minutes: i32,
        /// The local day as a number: days since 1970-01-01 in the person's
        /// time. Equal numbers are the same day; one apart are consecutive
        /// days -- store it for "done today" and streaks.
        pub day_number: i64,
    }

    impl LocalTime {
        /// `millis` seen at `offset_minutes` east of UTC. Pure arithmetic --
        /// no host call -- so it is also how to show a time in a zone other
        /// than the person's when its offset is known.
        pub fn at_offset(millis: u64, offset_minutes: i32) -> Self {
            let local_ms = i128::from(millis) + i128::from(offset_minutes) * 60_000;
            let secs = local_ms.div_euclid(1_000);
            let day_number = secs.div_euclid(86_400) as i64;
            let in_day = secs.rem_euclid(86_400) as u32;
            let (year, month, day) = date_of_day(day_number);
            LocalTime {
                year,
                month,
                day,
                hour: (in_day / 3_600) as u8,
                minute: (in_day / 60 % 60) as u8,
                second: (in_day % 60) as u8,
                weekday: weekday_of_day(day_number),
                offset_minutes,
                day_number,
            }
        }
    }

    /// `millis` in the person's own time. Needs `locale.info`.
    pub fn local_time(millis: u64) -> LocalTime {
        LocalTime::at_offset(millis, utc_offset(millis))
    }

    /// Now, in the person's own time. Needs `time.clock` and `locale.info`.
    pub fn local_now() -> LocalTime {
        local_time(crate::time::now_millis())
    }

    /// The person's local day number for `millis` (see
    /// [`LocalTime::day_number`]). Needs `locale.info`.
    pub fn day_number(millis: u64) -> i64 {
        local_time(millis).day_number
    }

    /// Today's local day number: store it with whatever was done today, and
    /// a different number on the next open means a new day. Needs
    /// `time.clock` and `locale.info`.
    pub fn today() -> i64 {
        local_now().day_number
    }

    /// The calendar date `(year, month, day)` of a local day number.
    pub fn date_of_day(day_number: i64) -> (i32, u8, u8) {
        // Howard Hinnant's civil_from_days.
        let z = day_number + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        (year, month, day)
    }

    /// The local day number of a calendar date -- the inverse of
    /// [`date_of_day`], for a date the person picked or typed.
    pub fn day_of_date(year: i32, month: u8, day: u8) -> i64 {
        let y = i64::from(year) - i64::from(month <= 2);
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = i64::from(month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// ISO weekday of a local day number: 1 = Monday ... 7 = Sunday.
    pub fn weekday_of_day(day_number: i64) -> u8 {
        // 1970-01-01 was a Thursday (4).
        ((day_number + 3).rem_euclid(7) + 1) as u8
    }

    /// Locale and timezone discovery.
    pub mod info {
        pub use crate::bindings::krate::locale::info::{current, timezone, utc_offset};
    }

    /// Date and number formatting.
    pub mod format {
        pub use crate::bindings::krate::locale::format::{format_date, format_number};
        pub use crate::bindings::krate::locale::types::{DateStyle, LocaleId, NumberStyle};
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    #[test]
    fn sdk_reexports_core_phase2_types() {
        let mode = fs::OpenMode::Read;
        let method = net::HttpMethod::Get;
        let date_style = locale::DateStyle::Short;

        assert!(matches!(mode, fs::OpenMode::Read));
        assert!(matches!(method, net::HttpMethod::Get));
        assert!(matches!(date_style, locale::DateStyle::Short));
    }

    /// IC-991: the local day comes from the offset, not the UTC day. 23:30
    /// UTC on Wednesday 14 January 2026 is already Thursday the 15th in
    /// Zurich (+60) and still the 14th in New York (-300).
    #[test]
    fn local_time_is_the_persons_day_not_the_utc_day() {
        let late = 1_768_433_400_000_u64; // 2026-01-14 23:30:00 UTC
        let utc = locale::LocalTime::at_offset(late, 0);
        assert_eq!((utc.year, utc.month, utc.day), (2026, 1, 14));
        assert_eq!((utc.hour, utc.minute, utc.weekday), (23, 30, 3));

        let zurich = locale::LocalTime::at_offset(late, 60);
        assert_eq!((zurich.year, zurich.month, zurich.day), (2026, 1, 15));
        assert_eq!((zurich.hour, zurich.minute, zurich.second), (0, 30, 0));
        assert_eq!(zurich.weekday, 4, "Thursday");
        assert_eq!(zurich.day_number, utc.day_number + 1);
        assert_eq!(zurich.offset_minutes, 60);

        let new_york = locale::LocalTime::at_offset(late, -300);
        assert_eq!((new_york.day, new_york.hour), (14, 18));
        assert_eq!(new_york.day_number, utc.day_number);

        // Half-hour zone, and the day before the epoch.
        let india = locale::LocalTime::at_offset(0, 330);
        assert_eq!((india.year, india.month, india.day), (1970, 1, 1));
        assert_eq!((india.hour, india.minute), (5, 30));
        let hawaii = locale::LocalTime::at_offset(0, -600);
        assert_eq!((hawaii.year, hawaii.month, hawaii.day), (1969, 12, 31));
        assert_eq!((hawaii.day_number, hawaii.weekday), (-1, 3));
    }

    /// Day numbers and dates round-trip across leap days, month ends and
    /// centuries, and consecutive days are one apart -- what a streak needs.
    #[test]
    fn day_numbers_and_dates_round_trip() {
        assert_eq!(locale::day_of_date(1970, 1, 1), 0);
        assert_eq!(locale::date_of_day(0), (1970, 1, 1));
        assert_eq!(
            locale::day_of_date(2000, 2, 29) + 1,
            locale::day_of_date(2000, 3, 1)
        );
        assert_eq!(
            locale::day_of_date(2026, 12, 31) + 1,
            locale::day_of_date(2027, 1, 1)
        );
        assert_eq!(
            locale::date_of_day(locale::day_of_date(2100, 2, 28) + 1),
            (2100, 3, 1)
        );
        for day in -800_000..800_000_i64 {
            if day % 997 != 0 {
                continue;
            }
            let (y, m, d) = locale::date_of_day(day);
            assert_eq!(locale::day_of_date(y, m, d), day, "{y}-{m}-{d}");
        }
        assert_eq!(
            locale::weekday_of_day(locale::day_of_date(2026, 11, 21)),
            6,
            "Saturday"
        );
        assert_eq!(
            locale::weekday_of_day(locale::day_of_date(2026, 11, 23)),
            1,
            "Monday"
        );
    }

    #[test]
    fn sdk_splits_raw_phase2_args() {
        assert_eq!(
            io::args::split_raw("one\n\nthree\n").collect::<Vec<_>>(),
            vec!["one", "three"]
        );

        assert_eq!(io::args::first_raw("one\nthree\n"), Some("one"));
    }
}

#[cfg(test)]
mod mem_tests {
    use super::mem;

    #[test]
    fn asking_for_more_than_exists_answers_rather_than_dying() {
        // The whole point: an allocation too large must come back as `None`,
        // not take the process with it. On the host this is a normal
        // allocation failure; in a guest it is the memory budget refusing
        // (K-416). Either way the caller must still be running to read the
        // answer.
        //
        // usize::MAX / 2 is past any real machine and still a valid usize, so
        // this exercises the refusal without relying on a particular budget.
        let huge = usize::MAX / 2;
        assert!(mem::try_vec::<u8>(huge).is_none());
        assert!(mem::try_string(huge).is_none());
        assert!(!mem::have_room_for(huge));

        let mut v: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
        assert!(!mem::try_grow(&mut v, huge));
        assert!(v.is_empty(), "a refused growth must not disturb the vector");
    }

    #[test]
    fn an_ordinary_request_still_succeeds() {
        // The other half: a check that always says no is useless, and would
        // pass the test above on its own.
        let v = mem::try_vec::<u8>(1024).expect("1 KB must be available");
        assert!(v.capacity() >= 1024);
        assert!(mem::have_room_for(1024 * 1024));

        let mut grown: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
        assert!(mem::try_grow(&mut grown, 256));
        assert!(grown.capacity() >= 256);
    }
}

#[cfg(test)]
mod motion_tests {
    use super::motion::{ease_in_out, ease_out, smoothstep, Spring};

    /// The eases are anchored at their ends and monotonic -- an ease that
    /// dips or overshoots turns every animation using it into a glitch.
    #[test]
    fn eases_are_anchored_and_monotonic() {
        for f in [ease_out, ease_in_out, smoothstep] {
            assert!(f(0.0).abs() < 1e-6);
            assert!((f(1.0) - 1.0).abs() < 1e-6);
            let mut last = 0.0;
            for i in 1..=100 {
                let v = f(i as f32 / 100.0);
                assert!(v + 1e-6 >= last, "monotonic");
                last = v;
            }
        }
    }

    /// The spring reaches its target and does not meaningfully overshoot --
    /// critically damped is the promise, because a bouncing scroll position
    /// reads as broken, not lively.
    #[test]
    fn a_spring_settles_without_bouncing() {
        let mut s = Spring::rest_at(0.0, 20.0);
        let mut peak = 0.0f32;
        for _ in 0..600 {
            s.tick(100.0, 1.0 / 60.0);
            peak = peak.max(s.value);
        }
        assert!(s.settled(100.0), "settled at {} v={}", s.value, s.velocity);
        assert!(
            peak <= 102.0,
            "overshoot beyond 2% reads as a bounce: peaked {peak}"
        );
    }

    /// A bouncy spring must actually overshoot -- that is its whole job --
    /// and still settle.
    #[test]
    fn a_bouncy_spring_overshoots_then_settles() {
        let mut s = crate::motion::BouncySpring::rest_at(0.0, 30.0, 0.5);
        let mut peak = 0.0f32;
        for _ in 0..600 {
            s.tick(100.0, 1.0 / 60.0);
            peak = peak.max(s.value);
        }
        assert!(peak > 110.0, "no visible bounce: peaked {peak}");
        assert!(
            s.settled(100.0),
            "never settled: {} v={}",
            s.value,
            s.velocity
        );
    }

    /// pulse stays in 0..=1 and completes a cycle; mix hits its endpoints.
    #[test]
    fn pulse_and_mix_stay_in_bounds() {
        for ms in 0..2000u64 {
            let v = crate::motion::pulse(ms, 1000);
            assert!((0.0..=1.0).contains(&v), "pulse({ms}) = {v}");
        }
        assert_eq!(crate::motion::mix(0xFF000000, 0xFFFFFFFF, 0.0), 0xFF000000);
        assert_eq!(crate::motion::mix(0xFF000000, 0xFFFFFFFF, 1.0), 0xFFFFFFFF);
    }

    /// Later items start later and never lead earlier ones.
    #[test]
    fn stagger_orders_items() {
        let early = crate::motion::stagger(200, 0, 60, 240);
        let late = crate::motion::stagger(200, 3, 60, 240);
        assert!(early > late, "{early} vs {late}");
        assert_eq!(crate::motion::stagger(10_000, 7, 60, 240), 1.0);
    }

    /// A huge dt (a stalled frame) must not explode the integration.
    #[test]
    fn a_stalled_frame_does_not_explode_the_spring() {
        let mut s = Spring::rest_at(0.0, 30.0);
        s.tick(50.0, 5.0); // clamped internally
        assert!(s.value.is_finite() && s.value.abs() < 1000.0);
    }

    /// Divergence regression: repeated BIG dts (a background window ticking
    /// once a second) must converge, never run away -- the idle-CPU battery
    /// caught a spring whose velocity grew 30x under exactly this.
    #[test]
    fn one_second_frames_still_settle() {
        let mut s = Spring::rest_at(0.0, 25.0);
        for _ in 0..40 {
            s.tick(468.0, 1.0);
        }
        assert!(
            s.settled(468.0),
            "value {} velocity {}",
            s.value,
            s.velocity
        );
        let mut b = crate::motion::BouncySpring::rest_at(0.0, 25.0, 0.5);
        for _ in 0..80 {
            b.tick(468.0, 1.0);
        }
        assert!(b.settled(468.0), "bouncy {} v {}", b.value, b.velocity);
    }
}
