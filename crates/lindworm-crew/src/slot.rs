use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// What one block at a time works on, or what many look at. Nobody ever waits for it.
#[derive(Default)]
pub struct Slot<T>(RwLock<T>);

/// A [`Slot`] that is being worked on.
pub type Open<'a, T> = RwLockWriteGuard<'a, T>;

/// A [`Slot`] that is being looked at.
pub type Seen<'a, T> = RwLockReadGuard<'a, T>;

const TWO: &str = "two blocks of the same stage need the same slot";

impl<T> Slot<T> {
    pub const fn new(inner: T) -> Slot<T> {
        Slot(RwLock::new(inner))
    }

    /// # Panics
    ///
    /// If another block has it open or looks at it. The two then depend on each other.
    pub fn open(&self) -> Open<'_, T> {
        self.0.try_write().unwrap_or_else(|_| panic!("{TWO}"))
    }

    /// # Panics
    ///
    /// If another block has it open. The two then depend on each other.
    pub fn look(&self) -> Seen<'_, T> {
        self.0.try_read().unwrap_or_else(|_| panic!("{TWO}"))
    }

    pub fn into_inner(self) -> T {
        self.0.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}
