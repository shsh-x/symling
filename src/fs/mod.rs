// Filesystem primitives are wired into `engine/` in subsequent tasks.
#![allow(dead_code, unused_imports)]

pub mod copy;
pub mod junction;
pub mod locks;
pub mod scan;

pub use copy::copy_dir_verified;
pub use junction::{create_junction, read_junction_target, remove_junction};
pub use locks::check_locks;
pub use scan::{scan_dir, DirEntryInfo};

#[cfg(test)]
mod tests;
