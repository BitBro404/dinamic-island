//! Qué muestra la isla cerrada: la base (hora, fecha y clima) salvo que algo puntual la tape.
//! Lo que está en curso nunca la tapa: va en burbujas. Espejo de `ui/pill.py`.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PillState {
    /// Alarma del temporizador sonando.
    pub alert: bool,
    /// El ratón está encima de una tarjeta de aviso.
    pub card_hold: bool,
    /// El panel está expandido.
    pub hover: bool,
    pub presence_warning: bool,
    /// Aviso puntual vigente (tarjeta o píldora).
    pub event: bool,
    pub call: bool,
    pub playing: bool,
    /// Ratón sobre la burbuja de la música.
    pub peek: bool,
    /// En reposo se encoge a una pestaña.
    pub tab: bool,
    /// El aviso vigente también se muestra sobre la pestaña.
    pub event_tab: bool,
    /// Presencia está mirando por la cámara a petición del usuario.
    pub look: bool,
}

pub type PillRule = (&'static str, fn(&PillState) -> bool);

/// (clave, condición) en orden de prioridad; gana la primera que se cumple.
pub const PILL_ORDER: &[PillRule] = &[
    ("alert", |s| s.alert),
    ("card_hold", |s| s.card_hold),
    ("expanded", |s| s.hover),
    ("look", |s| s.look),
    ("presence", |s| s.presence_warning),
    ("event", |s| s.event && (s.event_tab || !s.tab)),
    ("media", |s| s.peek),
    ("tab", |s| s.tab && !s.playing && !s.call),
    ("idle", |_| true),
];

/// Clave de lo que toca mostrar; siempre devuelve algo («idle» al final).
pub fn pick_pill(state: &PillState) -> &'static str {
    PILL_ORDER
        .iter()
        .find_map(|(key, cond)| cond(state).then_some(*key))
        .expect("la última condición siempre es cierta")
}
