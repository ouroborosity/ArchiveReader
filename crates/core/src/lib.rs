pub mod language;
pub mod packs;
pub mod paths;
pub mod rate_limit;
pub mod types;

/// Incremented whenever the SQLite schema of catalog pack databases (`catalog-<id>.db`)
/// changes in a way incompatible with older ArchiveReader releases.
pub const CATALOG_SCHEMA_VERSION: u32 = 2;
