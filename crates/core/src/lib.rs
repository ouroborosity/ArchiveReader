pub mod language;
pub mod packs;
pub mod paths;
pub mod rate_limit;
pub mod schema;
pub mod types;

/// Incremented whenever the SQLite schema of catalog pack databases (`catalog-<id>.db`)
/// changes in a way incompatible with older ArchiveReader releases.
pub const CATALOG_SCHEMA_VERSION: u32 = 3;

/// Shared HTTP User-Agent sent by ArchiveReader runtime services.
pub const USER_AGENT: &str = concat!(
    "ArchiveReader/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ouroborosity/ArchiveReader)"
);
