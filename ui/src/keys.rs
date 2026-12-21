//! The scheduler's keys for the editors' state (`runtime.rs`), hashed again
//! only after an edit. The runtime steps on every 100 ms tick of a run and
//! on every timer, and the keys used to be hashed each time, a long test
//! string included. Pure, so `cargo test -p ui` checks it natively.

/// Keys that are worked out again only after [`Keys::edited`].
#[derive(Debug)]
pub struct Keys<T> {
    keys: T,
    edited: bool,
}

impl<T: Copy> Keys<T> {
    /// The keys of the state as it is now.
    pub fn new(keys: T) -> Self {
        Self { keys, edited: false }
    }

    /// The editors changed: the next [`Keys::get`] hashes them again.
    pub fn edited(&mut self) {
        self.edited = true;
    }

    /// The keys: from `hash` if the editors changed since the last call,
    /// else the ones from then.
    pub fn get(&mut self, hash: impl FnOnce() -> T) -> T {
        if std::mem::take(&mut self.edited) {
            self.keys = hash();
        }
        self.keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_hashed_once_per_edit_and_not_on_ticks() {
        let mut hashed = 0;
        let mut hash = |v: u64| {
            hashed += 1;
            v
        };
        let mut keys = Keys::new(1);
        for _ in 0..10 {
            assert_eq!(keys.get(|| hash(9)), 1);
        }
        keys.edited();
        keys.edited();
        assert_eq!(keys.get(|| hash(2)), 2);
        for _ in 0..10 {
            assert_eq!(keys.get(|| hash(9)), 2);
        }
        assert_eq!(hashed, 1);
    }
}
