//! Intervalos de sondeo del oráculo legacy (milisegundos).

pub const GITHUB: u64 = 300_000;
pub const DEPLOYS_FIRST: u64 = 6_000;
pub const DEPLOYS_ACTIVE: u64 = 30_000;
pub const DEPLOYS_IDLE: u64 = 90_000;
pub const DEPLOYS_DISABLED: u64 = 120_000;
pub const GITWATCH_FIRST: u64 = 6_000;
pub const GITWATCH_LOCAL: u64 = 60_000;
pub const GITWATCH_FETCH: u64 = 300_000;
pub const SERVERS: u64 = 4_000;

/// Comprobación barata de que la jerarquía de intervalos es coherente.
pub fn validate() -> bool {
    DEPLOYS_FIRST < DEPLOYS_ACTIVE
        && DEPLOYS_ACTIVE < DEPLOYS_IDLE
        && DEPLOYS_IDLE < DEPLOYS_DISABLED
        && GITWATCH_FIRST < GITWATCH_LOCAL
        && GITWATCH_LOCAL < GITWATCH_FETCH
        && GITWATCH_FETCH == GITHUB
}
