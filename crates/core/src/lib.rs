pub mod language;
pub mod paths;
pub mod rate_limit;
pub mod types;

/// Incremented whenever the SQLite schema of `catalog.db` changes in a way
/// incompatible with older ArchiveReader releases.
pub const CATALOG_SCHEMA_VERSION: u32 = 1;
