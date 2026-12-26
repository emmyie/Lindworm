//! How many cores the rules may use. `lindworm-crew` finds that out by itself on Linux, and only
//! guesses on Windows, because asking takes code that it does without.

/// Tells `lindworm-crew` how many real cores there are, if Windows says so.
#[cfg(target_os = "windows")]
pub fn use_real_cores() {
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    };

    let each = size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    let mut length = 0;
    // SAFETY: without a buffer, it only tells how long one has to be.
    let _ = unsafe { GetLogicalProcessorInformation(None, &raw mut length) };
    let mut all = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); length as usize / each];
    if all.is_empty() {
        return;
    }
    // SAFETY: the buffer has the length that it is told.
    let asked = unsafe { GetLogicalProcessorInformation(Some(all.as_mut_ptr()), &raw mut length) };
    all.truncate(length as usize / each);
    let cores = all.iter().filter(|it| it.Relationship == RelationProcessorCore).count();
    if asked.is_ok() && cores > 0 {
        // Another program or the player may have given this one fewer of them.
        let most = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        lindworm_crew::use_cores(cores.min(most) as u32);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn use_real_cores() {}
