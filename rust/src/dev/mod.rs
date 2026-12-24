//! T8: servicios y páginas de GitHub/git/servidores/despliegues.
//!
//! Módulos puros y sin D-Bus: la E/S real (git, `gh`, `ss`, Docker, señales) se
//! construye aparte inyectando lectores de `/proc` o ejecutores; aquí solo viven
//! los parseos, las reglas y las comprobaciones de seguridad.

pub mod ci;
pub mod context;
pub mod repo;
pub mod deploys;
pub mod devnews;
pub mod fmt;
pub mod ghaccounts;
pub mod github;
pub mod gitwatch;
pub mod intervals;
pub mod microsoft;
pub mod safety;
pub mod servers;
pub mod terminal;
