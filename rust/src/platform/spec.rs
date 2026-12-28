//! Especificación de la acción de un método: la misma cadena explica `--doctor` y ejecuta.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusKind {
    Session,
    System,
}

/// Llamada D-Bus con firma y timeout explícitos (evita el gotcha del tipo de respuesta).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbusCall {
    pub bus: BusKind,
    pub dest: &'static str,
    pub path: &'static str,
    pub iface: &'static str,
    pub member: &'static str,
    /// `""` significa «sin argumentos».
    pub input: &'static str,
    /// `None` = no se declara respuesta (el original no la declara en varias llamadas).
    pub output: Option<&'static str>,
    pub timeout_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    None,
    Cmd(&'static [&'static str]),
    /// (apagado, encendido).
    CmdPair(&'static [&'static str], &'static [&'static str]),
    Dbus(DbusCall),
    /// D-Bus con un booleano en `(b)`: apagar/encender pantalla.
    DbusToggle(DbusCall),
    Process(&'static [&'static str]),
}
