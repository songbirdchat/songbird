//! Match the standalone delivery benchmark to the server. Sanitizers must
//! intercept allocations, so they and system-allocator take precedence.
#[cfg(not(any(feature = "system-allocator", feature = "jemalloc", songbird_sanitizer)))]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(all(
    feature = "jemalloc",
    not(any(feature = "system-allocator", songbird_sanitizer))
))]
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;
