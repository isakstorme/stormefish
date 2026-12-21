//! A monotonic clock that also works in the browser. Plain WebAssembly has no
//! clock of its own, so there the page supplies one: it must provide
//! `env.stormefish_now`, returning milliseconds (such as `performance.now()`).

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;

#[cfg(target_arch = "wasm32")]
pub use wasm::Instant;

/// A value that differs from call to call, to vary choices such as book moves.
/// Native builds return 0: there `RandomState` is already randomly seeded.
pub fn entropy() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (wasm::now_ms() * 1000.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::ops::Add;
    use std::time::Duration;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn stormefish_now() -> f64;
    }

    pub fn now_ms() -> f64 {
        // SAFETY: the page provides this import; it takes no arguments.
        unsafe { stormefish_now() }
    }

    /// Milliseconds on the page's clock.
    #[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
    pub struct Instant(f64);

    impl Instant {
        pub fn now() -> Instant {
            Instant(now_ms())
        }

        pub fn elapsed(&self) -> Duration {
            Duration::from_secs_f64(((now_ms() - self.0) / 1000.0).max(0.0))
        }
    }

    impl Add<Duration> for Instant {
        type Output = Instant;

        fn add(self, d: Duration) -> Instant {
            Instant(self.0 + d.as_secs_f64() * 1000.0)
        }
    }
}
