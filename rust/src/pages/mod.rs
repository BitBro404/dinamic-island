//! Páginas del grupo A (T7): registro, hooks y construcción diferida.
//!
//! `PAGES` guarda solo `fn() -> Box<dyn Page>`: abrir una página construye su estado, y nadie
//! construye las 16 de antemano. Los ganchos (`live`, `on_collapse`, `typing`, `waiting`) son la
//! interfaz que el cableo de T11 conectará con la ventana; aquí son puros y sin GTK.
//!
//! Las horas pasan siempre por `fmt::hm(ts, clock24)`: `3:58 pm` en 12 h, nunca `%I:%M %p`.

pub mod data;
pub mod format;
pub mod states;

pub use data::*;
pub use format::*;
pub use states::*;

use std::any::Any;

/// Entrada del registro, espejo de `registry.page(build, fill, watch, open)`.
#[derive(Debug, Clone, Copy)]
pub struct PageDef {
    pub key: &'static str,
    pub title: &'static str,
    /// Claves de `Core.ver` que fuerzan `live()` al cambiar.
    pub watch: &'static [&'static str],
    pub has_open: bool,
    pub build: fn() -> Box<dyn Page>,
}

/// Las 16 páginas del grupo A, en orden de registro. La clave pública es `pomodoro`; `open()`
/// acepta también `pomo`, la ruta que usaba el oráculo (`pages/pomodoro.py`).
pub static PAGES: &[PageDef] = &[
    PageDef {
        key: "home",
        title: "Inicio",
        watch: &[],
        has_open: true,
        build: build_home,
    },
    PageDef {
        key: "more",
        title: "Más",
        watch: &["features"],
        has_open: false,
        build: build_more,
    },
    PageDef {
        key: "notifs",
        title: "Notificaciones",
        watch: &["notifs"],
        has_open: true,
        build: build_notifs,
    },
    PageDef {
        key: "network",
        title: "Red",
        watch: &["netmon"],
        has_open: false,
        build: build_network,
    },
    PageDef {
        key: "wifi",
        title: "Wi-Fi",
        watch: &["wifi"],
        has_open: true,
        build: build_wifi,
    },
    PageDef {
        key: "bt",
        title: "Bluetooth",
        watch: &["bt"],
        has_open: true,
        build: build_bt,
    },
    PageDef {
        key: "usb",
        title: "Medios extraíbles",
        watch: &["usb"],
        has_open: true,
        build: build_usb,
    },
    PageDef {
        key: "power",
        title: "Energía",
        watch: &[],
        has_open: false,
        build: build_power,
    },
    PageDef {
        key: "system",
        title: "Sistema",
        watch: &["sysmon"],
        has_open: false,
        build: build_system,
    },
    PageDef {
        key: "downloads",
        title: "Descargas",
        watch: &["downloads"],
        has_open: false,
        build: build_downloads,
    },
    PageDef {
        key: "timer",
        title: "Temporizador",
        watch: &[],
        has_open: false,
        build: build_timer,
    },
    PageDef {
        key: "pomodoro",
        title: "Pomodoro",
        watch: &[],
        has_open: false,
        build: build_pomo,
    },
    PageDef {
        key: "reminders",
        title: "Recordatorios",
        watch: &["reminders"],
        has_open: true,
        build: build_reminders,
    },
    PageDef {
        key: "tasks",
        title: "Tareas en curso",
        watch: &[],
        has_open: false,
        build: build_tasks,
    },
    PageDef {
        key: "fx",
        title: "Dólar hoy",
        watch: &["fx"],
        has_open: false,
        build: build_fx,
    },
    PageDef {
        key: "weather",
        title: "Clima",
        watch: &["weather"],
        has_open: true,
        build: build_weather,
    },
];

/// Las 18 funciones activables de `registry.FEATURES`, en orden de registro.
#[derive(Debug, Clone, Copy)]
pub struct Feature {
    pub key: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
}

pub static FEATURES: &[Feature] = &[
    Feature {
        key: "tab_hide",
        title: "Esconder en pestaña",
        desc: "En reposo la isla queda como una lengüeta en su borde y se abre al pasar el ratón. Solo se ve sola con música, llamadas, correo, GitHub, agentes de código que terminan y alertas del sistema",
    },
    Feature {
        key: "clock24",
        title: "Hora en formato 24 h",
        desc: "Apágalo para ver la hora en 12 h (3:58 pm)",
    },
    Feature {
        key: "audio",
        title: "Audio en vivo",
        desc: "Barras que siguen el sonido real, brillo al ritmo y aviso de llamadas o de apps que reproducen audio",
    },
    Feature {
        key: "privacy",
        title: "Cámara y micrófono",
        desc: "Punto verde (cámara) o naranja (micrófono) en la píldora mientras una app los usa",
    },
    Feature {
        key: "bt_bubble",
        title: "Burbuja Bluetooth",
        desc: "Muestra el dispositivo Bluetooth conectado y su batería como burbuja junto a la píldora",
    },
    Feature {
        key: "weather",
        title: "Clima",
        desc: "Temperatura en la píldora, página de clima y avisos de lluvia",
    },
    Feature {
        key: "github",
        title: "GitHub",
        desc: "PR, revisiones, CI, commits por subir/bajar y cuentas de gh (consulta cada 5 min)",
    },
    Feature {
        key: "deploys",
        title: "Despliegues en vivo",
        desc: "Despliegues de tus repos (Railway) en Proyectos: progreso en la píldora y aviso al terminar",
    },
    Feature {
        key: "ms",
        title: "Teams y correo",
        desc: "Mensajes de Teams y Outlook a partir de sus notificaciones",
    },
    Feature {
        key: "servers",
        title: "Servidores locales",
        desc: "Servidores de desarrollo en este equipo: abrirlos, detenerlos, relanzarlos y aviso si se caen",
    },
    Feature {
        key: "sysmon",
        title: "Monitor del sistema",
        desc: "CPU, RAM y temperatura; aviso si un proceso se come la CPU, falta memoria o se calienta",
    },
    Feature {
        key: "mem_relief",
        title: "Liberar memoria",
        desc: "Con la RAM al 90 % pasa a swap lo que no usan las apps en reposo. No cierra nada; volver a una puede tardar un segundo",
    },
    Feature {
        key: "netmon",
        title: "Red y VPN",
        desc: "Velocidad de bajada y subida, VPN activa y aviso si se cae Internet o la VPN",
    },
    Feature {
        key: "downloads",
        title: "Descargas",
        desc: "Progreso de las descargas de Chrome en la píldora y aviso al terminar",
    },
    Feature {
        key: "reminders",
        title: "Recordatorios",
        desc: "Avisos a la hora que digas: «llamar a Ana en 20 min», «daily a las 9:30»",
    },
    Feature {
        key: "day_tasks",
        title: "Mi día",
        desc: "La tarea en la que trabajas con su tiempo y un resumen de hoy (tareas, commits y PR) para copiar",
    },
    Feature {
        key: "clickup",
        title: "ClickUp en Mi día",
        desc: "Tus tareas abiertas de ClickUp, leídas por Claude cada 5 min. Gasta algo de tu cuota de Claude",
    },
    Feature {
        key: "meetings",
        title: "Calendario en Mi día",
        desc: "Tus eventos de Google Calendar con cuenta atrás y botón para entrar a las reuniones. Claude lo lee cada 30 min y gasta algo de tu cuota",
    },
    Feature {
        key: "fx",
        title: "Dólar (TRM)",
        desc: "TRM del día, su variación y un conversor USD ⇄ COP",
    },
    Feature {
        key: "git",
        title: "Proyectos (git)",
        desc: "Rama, cambios sin commit, commits por subir o bajar y stashes de tus repos",
    },
    Feature {
        key: "presence",
        title: "Presencia (cámara)",
        desc: "Si no hay nadie frente a la cámara ni usas el teclado o el ratón, bloquea y apaga la pantalla",
    },
    Feature {
        key: "agents",
        title: "Consumo de agentes",
        desc: "Burbuja por agente en marcha (Claude, Codex, OpenCode, VS Code…), tokens, cuota y aviso al 80 % de la sesión de Claude o Codex",
    },
    Feature {
        key: "agent_wait",
        title: "Agente esperando",
        desc: "Burbuja y aviso cuando Claude termina o te pregunta algo (Codex: solo al terminar)",
    },
    Feature {
        key: "ports",
        title: "Puertos",
        desc: "En Servidores, todos los demás puertos abiertos: qué programa los usa, si están abiertos a la red, abrir y cerrar",
    },
    Feature {
        key: "containers",
        title: "Contenedores",
        desc: "Aviso si un contenedor se reinicia sin parar y botón para ver sus logs en la terminal",
    },
    Feature {
        key: "units",
        title: "Servicios caídos",
        desc: "En Sistema, las unidades systemd fallidas (del sistema y tuyas) con sus logs y un botón para reiniciarlas. Avisa cuando falla una",
    },
    Feature {
        key: "disk",
        title: "Disco",
        desc: "En Sistema, cuánto ocupa cada disco. Avisa al pasar del 90 % con las carpetas que más ocupan",
    },
    Feature {
        key: "hosts",
        title: "Hosts vigilados",
        desc: "En Sistema, tus webs, puertos o equipos (HTTP, TCP o ping) cada minuto con su latencia. Avisa si se caen y cuando vuelven",
    },
    Feature {
        key: "context",
        title: "Cambio de contexto",
        desc: "En Inicio, el proyecto en el que trabajas (por tu sesión de Claude o tus cambios de git): rama, cambios sin commit y su PR",
    },
    Feature {
        key: "devclip",
        title: "Portapapeles dev",
        desc: "En Copias: formatear JSON, ver el contenido de un JWT, Base64 a texto y fechas ⇄ epoch con lo último copiado. Todo local",
    },
    Feature {
        key: "ci",
        title: "CI en vivo",
        desc: "Checks de GitHub de la rama actual de tus proyectos; si falla, avisa con el paso que falló",
    },
    Feature {
        key: "long_cmd",
        title: "Comando largo",
        desc: "Añade una línea a ~/.bashrc (al apagarla la quita). Avisa al terminar órdenes de más de 30 s, en terminales nuevas",
    },
    Feature {
        key: "dnd_auto",
        title: "No molestar automático",
        desc: "Calla las tarjetas de avisos durante el enfoque del Pomodoro y las llamadas. Las urgentes salen siempre",
    },
    Feature {
        key: "bub_more",
        title: "Burbuja de tareas",
        desc: "Si hay más actividades de las que caben, muestra una burbuja «+N» que abre la lista de tareas en curso",
    },
];

/// Accesos del grupo A en «Más → Herramientas». El orden es el del oráculo: la última página
/// registrada va primero. T8/T10 anteponen los suyos al cablear `PAGE_CLASSES`.
#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub icon: &'static str,
    pub text: &'static str,
    pub tip: &'static str,
    pub page: &'static str,
    pub feature: Option<&'static str>,
}

pub static TOOLS: &[Tool] = &[
    Tool {
        icon: "applications-graphics-symbolic",
        text: "Temas",
        tip: "Tema, tamaño y barras de carga",
        page: "themes",
        feature: None,
    },
    Tool {
        icon: "camera-web-symbolic",
        text: "Presencia",
        tip: "Bloquear si no hay nadie",
        page: "presence",
        feature: Some("presence"),
    },
    Tool {
        icon: "folder-symbolic",
        text: "Proyectos",
        tip: "Repos, PR, CI y despliegues",
        page: "projects",
        feature: Some("git"),
    },
    Tool {
        icon: "network-server-symbolic",
        text: "Servidores",
        tip: "Servidores locales",
        page: "servers",
        feature: Some("servers"),
    },
    Tool {
        icon: "money-symbolic",
        text: "Dólar",
        tip: "TRM y conversor USD ⇄ COP",
        page: "fx",
        feature: Some("fx"),
    },
    Tool {
        icon: "alarm-symbolic",
        text: "Recordar",
        tip: "Recordatorios",
        page: "reminders",
        feature: Some("reminders"),
    },
    Tool {
        icon: "folder-download-symbolic",
        text: "Descargas",
        tip: "Descargas en curso y recientes",
        page: "downloads",
        feature: Some("downloads"),
    },
    Tool {
        icon: "utilities-system-monitor-symbolic",
        text: "Sistema",
        tip: "CPU, RAM y temperatura",
        page: "system",
        feature: Some("sysmon"),
    },
    Tool {
        icon: "network-transmit-receive-symbolic",
        text: "Red",
        tip: "Velocidad, VPN e Internet",
        page: "network",
        feature: Some("netmon"),
    },
];

/// Igual que `registry.visible(t, core)`: la herramienta se oculta si su función está apagada.
pub fn tool_visible(t: &Tool, activa: impl Fn(&str) -> bool) -> bool {
    t.feature.is_none_or(activa)
}

/// `Any` para inspeccionar el estado concreto detrás de `dyn Page` (sin GTK).
pub trait AsAny {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: std::fmt::Debug + 'static> AsAny for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Ganchos opcionales de una página: los mismos cuatro de `pages/base.py`.
pub trait Page: std::fmt::Debug + AsAny {
    fn key(&self) -> &'static str;
    fn live(&mut self, ctx: &LiveCtx);
    fn on_open(&mut self, _ctx: &LiveCtx) {}
    /// Al plegar el panel se olvidan confirmaciones y contraseñas a medio escribir.
    fn on_collapse(&mut self) {}
    /// ¿Está escribiendo? Evita que la isla empiece a arrastrarse.
    fn typing(&self) -> bool {
        false
    }
    /// ¿Espera un segundo clic? Retrasa el cierre al salir el ratón.
    fn waiting(&self) -> bool {
        false
    }
}

/// Dueño de los estados. Los `slots` empiezan vacíos: solo `open()` llama al constructor.
pub struct PageHost {
    defs: &'static [PageDef],
    slots: Vec<Option<Box<dyn Page>>>,
    current: Option<usize>,
    builds: usize,
}

impl Default for PageHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PageHost {
    pub fn new() -> Self {
        Self::with_defs(PAGES)
    }

    /// Permite inyectar un registro propio (por ejemplo, constructores que cuentan llamadas).
    pub fn with_defs(defs: &'static [PageDef]) -> Self {
        Self {
            defs,
            slots: (0..defs.len()).map(|_| None).collect(),
            current: None,
            builds: 0,
        }
    }

    /// Abre una página, construyéndola solo la primera vez. `pomo` es alias de `pomodoro`.
    pub fn open(&mut self, key: &str) -> bool {
        let canonico = if key == "pomo" { "pomodoro" } else { key };
        let Some(idx) = self.defs.iter().position(|p| p.key == canonico) else {
            return false;
        };
        if let Some(anterior) = self.current.replace(idx) {
            if anterior != idx {
                if let Some(p) = self.slots[anterior].as_mut() {
                    p.on_collapse();
                }
            }
        }
        if self.slots[idx].is_none() {
            self.slots[idx] = Some((self.defs[idx].build)());
            self.builds += 1;
        }
        true
    }

    /// Abre y llama al gancho `open()` del oráculo (`_open_wifi`, `_open_weather`, …).
    pub fn enter(&mut self, key: &str, ctx: &LiveCtx) -> bool {
        if !self.open(key) {
            return false;
        }
        if let Some(i) = self.current {
            if let Some(p) = self.slots[i].as_mut() {
                p.on_open(ctx);
            }
        }
        true
    }

    /// Cierra el panel; el estado queda en caché pero con los ganchos de collapse aplicados.
    pub fn collapse(&mut self) {
        if let Some(i) = self.current.take() {
            if let Some(p) = self.slots[i].as_mut() {
                p.on_collapse();
            }
        }
    }

    pub fn live(&mut self, ctx: &LiveCtx) {
        if let Some(i) = self.current {
            if let Some(p) = self.slots[i].as_mut() {
                p.live(ctx);
            }
        }
    }

    pub fn current_key(&self) -> Option<&'static str> {
        self.current.map(|i| self.defs[i].key)
    }

    /// Estado cacheado de una página, esté o no abierta (para inspección y pruebas).
    pub fn cached(&self, key: &str) -> Option<&dyn Page> {
        let canonico = if key == "pomo" { "pomodoro" } else { key };
        let i = self.defs.iter().position(|p| p.key == canonico)?;
        match &self.slots[i] {
            Some(p) => Some(&**p),
            None => None,
        }
    }

    pub fn current(&self) -> Option<&dyn Page> {
        match &self.slots[self.current?] {
            Some(p) => Some(&**p),
            None => None,
        }
    }

    pub fn current_mut(&mut self) -> Option<&mut dyn Page> {
        match &mut self.slots[self.current?] {
            Some(p) => Some(&mut **p),
            None => None,
        }
    }

    /// Páginas construidas hasta ahora (no se construye ninguna en `new()`).
    pub fn built_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Veces que se ha llamado a un constructor; coincide con `built_count()` porque se cachean.
    pub fn build_count(&self) -> usize {
        self.builds
    }

    pub fn typing(&self) -> bool {
        self.current().is_some_and(Page::typing)
    }

    pub fn waiting(&self) -> bool {
        self.current().is_some_and(Page::waiting)
    }

    /// Mismo retraso que `window::leave_delay`: `waiting` o `typing` fuerzan 8 s.
    pub fn close_delay(&self, nav_age: f64) -> u32 {
        crate::window::leave_delay(
            nav_age,
            self.waiting(),
            self.typing(),
            self.current_key().unwrap_or("home"),
        )
    }

    /// Reloj de la cabecera: `fmt::hm` con la preferencia `clock24` del contexto.
    pub fn header_time(&self, ctx: &LiveCtx) -> String {
        crate::fmt::hm(ctx.now, ctx.clock24)
    }
}
