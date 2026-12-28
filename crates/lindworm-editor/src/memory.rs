//! Whether the computer can hold what is about to be made. It is better said than found
//! out by running out of memory, which ends the program.

/// Whether this many more bytes can be had.
pub fn holds(bytes: u64) -> bool {
    let mut probe = Vec::<u8>::new();
    let fits = usize::try_from(bytes).is_ok_and(|bytes| probe.try_reserve_exact(bytes).is_ok());
    // Without this, the compiler may leave out a reservation that nothing uses.
    std::hint::black_box(&probe);
    fits
}
