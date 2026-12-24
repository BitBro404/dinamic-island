//! Constantes de la extensión GNOME Shell, compartidas por doctor y adaptadores.

use crate::platform::chain::Tools;

pub const FAMILY: &str = "gnome";
pub const BUS: &str = "io.github.bitbro404.IslaDinamica.Shell";
pub const PATH: &str = "/io/github/bitbro404/IslaDinamica/Shell";
pub const BACKEND: &str = "gnome-shell";
pub const LABEL: &str = "GNOME Shell (extensión)";

pub fn present(tools: &Tools) -> bool {
    tools.has_name(BUS)
}
