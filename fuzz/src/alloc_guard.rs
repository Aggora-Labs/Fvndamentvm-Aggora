//! T1: the guard allocator and the check kit (Story 16.13).
//!
//! **What it measures.** The largest SINGLE allocation request (`alloc`, `alloc_zeroed` or the new size of a `realloc`) made by the calling thread
//! while a `check` runs. A decoder that sizes one allocation by an attacker's length field (`Vec::with_capacity(count)`) shows up as a request far
//! beyond what the input could have justified; the check fails when it exceeds [`alloc_limit`]`(len)` = `8 * len + 1 MiB`.
//!
//! **Why per thread.** `cargo test` runs tests on several threads of one process; one global maximum would let a test's allocation fail another test's check.
//! libFuzzer runs one thread, so nothing changes there. The cell is `const`-initialised with no destructor, so reading it inside the allocator never allocates.
//!
//! Install it once per binary with [`install_guard_allocator!`]: the fuzz targets and every test binary of this crate do.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

#[inline]
fn note(size: usize) {
    // `try_with`: during thread teardown the cell may be gone; the allocator must never panic or allocate.
    let _ = LARGEST.try_with(|c| {
        if size > c.get() {
            c.set(size);
        }
    });
}

/// `System`, recording the largest single request of the calling thread.
pub struct GuardAlloc;

unsafe impl GlobalAlloc for GuardAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Installs [`GuardAlloc`] as this binary's global allocator.
#[macro_export]
macro_rules! install_guard_allocator {
    () => {
        #[global_allocator]
        static AGC_GUARD_ALLOCATOR: $crate::alloc_guard::GuardAlloc = $crate::alloc_guard::GuardAlloc;
    };
}

/// The largest single allocation a decoder may make for an input of `len` bytes: `8 * len + 1 MiB`.
/// A decoder that legitimately needs more (a documented fixed table) gets its own constant beside its `check_*`, with the reason in one line; never a raised global.
pub const fn alloc_limit(len: usize) -> usize {
    8usize.saturating_mul(len).saturating_add(1 << 20)
}

/// The largest single allocation of this thread since the last [`reset`].
pub fn largest() -> usize {
    LARGEST.with(|c| c.get())
}

pub fn reset() {
    LARGEST.with(|c| c.set(0));
}

/// Runs `f`, then panics if one allocation inside it exceeded `limit` bytes. Returns what `f` returns.
/// ⚠️ Only meaningful in a binary that installed [`install_guard_allocator!`]: [`guard_installed`] says so, and the replay and the targets assert it.
pub fn check_with_limit<R>(limit: usize, what: &str, f: impl FnOnce() -> R) -> R {
    reset();
    let out = f();
    let big = largest();
    assert!(big <= limit, "{what}: one allocation of {big} bytes, over the limit of {limit} (an allocation sized by the input's own length field?)");
    out
}

/// [`check_with_limit`] at the global [`alloc_limit`] for an input of `len` bytes.
pub fn check<R>(len: usize, what: &str, f: impl FnOnce() -> R) -> R {
    check_with_limit(alloc_limit(len), what, f)
}

/// True iff the guard allocator is this binary's allocator (a probe allocation is seen).
pub fn guard_installed() -> bool {
    reset();
    let v: Vec<u8> = Vec::with_capacity(4099);
    std::hint::black_box(&v);
    let seen = largest() >= 4099;
    drop(v);
    seen
}

/// **Decode-then-encode is the identity**: `decode(input) = Ok(v)` implies `encode(v) = input`, byte for byte (a re-encoding that differs is a second encoding of one value,
/// which the chain forbids). `decode` returning `Err` is the decoder refusing, which is always allowed; `encode` returning `Err` for a value the decoder produced is itself a
/// violation (a node that reads what it cannot write). Returns whether the input decoded.
pub fn roundtrip<V, E: std::fmt::Debug, F: std::fmt::Debug>(
    what: &str,
    input: &[u8],
    decode: impl FnOnce(&[u8]) -> Result<V, E>,
    encode: impl FnOnce(&V) -> Result<Vec<u8>, F>,
) -> bool {
    match decode(input) {
        Err(_) => false,
        Ok(v) => {
            let again = encode(&v).unwrap_or_else(|e| panic!("{what}: decoded, then the encoder refused its own value: {e:?}"));
            assert!(
                again == input,
                "{what}: decode-then-encode is not the identity (input {} bytes, re-encoding {} bytes, first difference at {:?})",
                input.len(),
                again.len(),
                again.iter().zip(input).position(|(a, b)| a != b)
            );
            true
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    install_guard_allocator!();

    #[test]
    fn the_guard_is_installed_in_this_binary() {
        assert!(guard_installed());
    }

    #[test]
    fn the_guard_catches_a_length_field_sized_allocation() {
        let r = std::panic::catch_unwind(|| {
            check(16, "deliberate", || {
                // What a decoder does that trusts a count field: capacity from the attacker's number (a mere 64 MiB here, so the test itself is safe).
                let v: Vec<u8> = Vec::with_capacity(64 << 20);
                std::hint::black_box(&v);
            })
        });
        assert!(r.is_err(), "a 64 MiB request for a 16 byte input must fail the guard");
    }

    #[test]
    fn the_guard_catches_u32_max_sized_request() {
        // The spec's own example: `Vec::with_capacity(u32::MAX as usize)`. A 4 GiB request is only RECORDED (the allocator note runs before System), and may fail to be satisfied: either
        // way the largest request is seen. `try_reserve` makes the request without aborting.
        reset();
        let mut v: Vec<u8> = Vec::new();
        let _ = v.try_reserve_exact(u32::MAX as usize);
        assert!(largest() >= u32::MAX as usize);
        assert!(largest() > alloc_limit(1 << 20));
    }

    #[test]
    fn an_honest_decode_passes() {
        let input = vec![7u8; 1000];
        check(input.len(), "honest", || {
            let copy = input.clone();
            std::hint::black_box(copy);
        });
    }

    #[test]
    fn the_limit_is_eight_times_the_input_plus_one_mib() {
        assert_eq!(alloc_limit(0), 1 << 20);
        assert_eq!(alloc_limit(100), 800 + (1 << 20));
        assert_eq!(alloc_limit(usize::MAX), usize::MAX);
    }

    #[test]
    fn a_wrong_reencoding_is_caught() {
        let r = std::panic::catch_unwind(|| {
            roundtrip("deliberate", &[1, 2, 3], |b| Ok::<_, ()>(b.to_vec()), |v| Ok::<_, ()>(v.iter().rev().cloned().collect()))
        });
        assert!(r.is_err());
        // A refusing decoder is fine; an encoder that refuses its own value is not; an honest pair is.
        assert!(!roundtrip("refuses", &[1], |_| Err::<(), _>("no"), |_| Ok::<_, ()>(vec![])));
        assert!(std::panic::catch_unwind(|| roundtrip("enc-refuses", &[1], |b| Ok::<_, ()>(b.to_vec()), |_| Err::<Vec<u8>, _>("no"))).is_err());
        assert!(roundtrip("honest", &[1, 2, 3], |b| Ok::<_, ()>(b.to_vec()), |v| Ok::<_, ()>(v.clone())));
    }

    #[test]
    fn the_largest_request_is_per_thread() {
        reset();
        std::thread::spawn(|| {
            let v: Vec<u8> = Vec::with_capacity(8 << 20);
            std::hint::black_box(&v);
        })
        .join()
        .unwrap();
        assert!(largest() < 1 << 20, "another thread's allocation leaked into this thread's measurement");
    }
}
