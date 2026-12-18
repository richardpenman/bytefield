//! What differs between a native build and a browser one (wasm32-unknown-unknown): threads and the clock. Natively these
//! are `std`'s own. In a browser there are no threads, so [`scope`] runs each spawned closure at once, in the order it is
//! spawned, and `std::time::Instant::now` panics, so [`Instant`] is the browser's clock. Results are the same either way:
//! the callers already merge their threads' work in a fixed order, so it does not depend on the threads.

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::scope;
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

#[cfg(target_arch = "wasm32")]
pub use one_thread::scope;

/// `std::thread::scope` without threads: the same signatures, each closure run when it is spawned.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub mod one_thread {
    use std::marker::PhantomData;

    pub struct Scope<'scope, 'env: 'scope> {
        _lives: PhantomData<(&'scope (), &'env ())>,
    }

    pub struct ScopedJoinHandle<'scope, T> {
        out: T,
        _lives: PhantomData<&'scope ()>,
    }

    impl<'scope, T> ScopedJoinHandle<'scope, T> {
        pub fn join(self) -> std::thread::Result<T> {
            Ok(self.out)
        }
    }

    impl<'scope, 'env> Scope<'scope, 'env> {
        pub fn spawn<F, T>(&'scope self, f: F) -> ScopedJoinHandle<'scope, T>
        where
            F: FnOnce() -> T + Send + 'scope,
            T: Send + 'scope,
        {
            ScopedJoinHandle { out: f(), _lives: PhantomData }
        }
    }

    pub fn scope<'env, F, T>(f: F) -> T
    where
        F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
    {
        f(&Scope { _lives: PhantomData })
    }
}

#[cfg(test)]
mod tests {
    /// The stand-in gives what the threads give: each closure's result, joined in spawn order, borrowing from outside.
    #[test]
    fn one_thread_scope_gives_what_threads_give() {
        let data: Vec<u32> = (0..100).collect();
        let sum = |sc: fn(&[u32]) -> Vec<u32>| sc(&data);
        let threads = |d: &[u32]| std::thread::scope(|s| d.chunks(7).map(|c| s.spawn(move || c.iter().sum())).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        let one = |d: &[u32]| super::one_thread::scope(|s| d.chunks(7).map(|c| s.spawn(move || c.iter().sum())).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        assert_eq!(sum(threads), sum(one));
        let mut out = vec![0u8; 10];
        super::one_thread::scope(|s| {
            for (k, c) in out.chunks_mut(3).enumerate() {
                s.spawn(move || c.fill(k as u8));
            }
        });
        assert_eq!(out, [0, 0, 0, 1, 1, 1, 2, 2, 2, 3]);
    }
}
