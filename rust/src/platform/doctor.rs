//! El informe `--doctor` usa exactamente las mismas cadenas que el runtime.

use crate::platform::chain::{pick, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::{
    appearance, audio, capture, clipboard, dnd, idle, lock, notify, record, screen, session_actions,
};

pub struct Feature {
    pub title: &'static str,
    pub methods: Vec<crate::platform::chain::Method>,
}

impl Feature {
    fn new(title: &'static str, methods: Vec<crate::platform::chain::Method>) -> Self {
        Self { title, methods }
    }
}

pub fn all_features() -> Vec<Feature> {
    vec![
        Feature::new("Avisos", notify::methods()),
        Feature::new("No molestar", dnd::methods()),
        Feature::new("Centro de avisos", dnd::center_methods()),
        Feature::new("Bloqueo", lock::methods()),
        Feature::new("Apagar pantalla", screen::methods()),
        Feature::new("Inactividad", idle::methods()),
        Feature::new("Portapapeles", clipboard::methods()),
        Feature::new("Captura de pantalla", capture::methods()),
        Feature::new("Grabación", record::methods()),
        Feature::new("Modo oscuro", appearance::dark_methods()),
        Feature::new("Luz nocturna", appearance::night_methods()),
        Feature::new("Cerrar sesión", session_actions::logout_methods()),
        Feature::new("Mantener despierto", session_actions::inhibit_methods()),
        Feature::new("Volumen", audio::volume_methods()),
        Feature::new("Sonidos", audio::sound_methods()),
    ]
}

/// Informe completo, con el mismo ancho de columna y límites de hints que la versión anterior.
pub fn report(desktop: &Desktop, tools: &Tools, features: &[Feature], window: &str) -> String {
    let mut lineas = vec![
        "Isla dinámica — diagnóstico".to_string(),
        String::new(),
        format!("Escritorio: {}", desktop.label()),
        format!("Ventana: {window}"),
        String::new(),
    ];
    let ancho = features.iter().map(|f| f.title.len()).max().unwrap_or(10) + 3;

    for f in features {
        let estado = match pick(&f.methods, tools, desktop) {
            Some(m) => m.name.to_string(),
            None => {
                let mut hints: Vec<&str> = Vec::new();
                for m in &f.methods {
                    if !m.hint.is_empty() && !hints.contains(&m.hint) {
                        hints.push(m.hint);
                    }
                }
                let mut texto = "no disponible".to_string();
                if !hints.is_empty() {
                    texto.push_str(" — instala uno de: ");
                    texto.push_str(&hints[..hints.len().min(4)].join(", "));
                }
                texto
            }
        };
        lineas.push(format!("  {:.<ancho$} {estado}", f.title, ancho = ancho));
    }
    lineas.join("\n") + "\n"
}
