//! Geometría pura del acople y la colocación: espejo de `ui/dock.py` y `ui/placement.py`.

pub const DRAG_MIN: f64 = 8.0;
pub const SNAP: f64 = 0.06;

/// Orden fijo: en empate gana el primero, igual que `min(dict, key=dist.get)`.
pub fn nearest_edge(cx: f64, cy: f64, mw: f64, mh: f64) -> &'static str {
    let mut mejor = "top";
    let mut dist = cy;
    for (nombre, d) in [("bottom", mh - cy), ("left", cx), ("right", mw - cx)] {
        if d < dist {
            mejor = nombre;
            dist = d;
        }
    }
    mejor
}

/// Esquina superior izquierda de la isla pegada al borde. `center` se usa mientras se arrastra.
// La firma refleja `dock_xy` del original para poder comparar casos uno a uno.
#[allow(clippy::too_many_arguments)]
pub fn dock_xy(
    edge: Option<&str>,
    pos: Option<f64>,
    w: f64,
    h: f64,
    mw: f64,
    mh: f64,
    gap: f64,
    center: Option<(f64, f64)>,
) -> (f64, f64) {
    let (cx, cy) = if let Some(c) = center {
        c
    } else {
        match edge.unwrap_or("top") {
            "bottom" => (pos.unwrap_or(0.5) * mw, mh - gap - h / 2.0),
            "left" => (gap + w / 2.0, pos.unwrap_or(0.5) * mh),
            "right" => (mw - gap - w / 2.0, pos.unwrap_or(0.5) * mh),
            _ => (pos.unwrap_or(0.5) * mw, gap + h / 2.0),
        }
    };
    (
        gap.max((cx - w / 2.0).min(mw - w - gap)),
        gap.max((cy - h / 2.0).min(mh - h - gap)),
    )
}

/// Borde más cercano al soltar y posición relativa; cerca del medio se ajusta a 0.5.
pub fn drop_position(cx: f64, cy: f64, mw: f64, mh: f64) -> (&'static str, f64) {
    let edge = nearest_edge(cx, cy, mw, mh);
    let pos = if matches!(edge, "top" | "bottom") {
        cx / mw
    } else {
        cy / mh
    };
    (edge, if (pos - 0.5).abs() <= SNAP { 0.5 } else { pos })
}

/// Anclas y márgenes (`top`, `right`, `bottom`, `left`) de layer-shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerLayout {
    pub anchors: Vec<String>,
    /// Índices: 0 arriba, 1 derecha, 2 abajo, 3 izquierda.
    pub margins: [i32; 4],
}

/// Centrada en su borde, el compositor la centra: solo se ancla a ese borde y crece a ambos lados.
/// Fuera del centro crece alejándose del borde; abajo y derecha se anclan additionally a la esquina.
pub fn layer_layout(
    edge: Option<&str>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    mw: f64,
    mh: f64,
) -> LayerLayout {
    let borde = edge.unwrap_or("top");
    if matches!(borde, "top" | "bottom") && (x + w / 2.0 - mw / 2.0).abs() <= 1.0 {
        let m = if borde == "top" { y } else { mh - y - h } as i32;
        return LayerLayout {
            anchors: vec![borde.into()],
            margins: if borde == "top" {
                [m, 0, 0, 0]
            } else {
                [0, 0, m, 0]
            },
        };
    }
    if matches!(borde, "left" | "right") && (y + h / 2.0 - mh / 2.0).abs() <= 1.0 {
        let m = if borde == "left" { x } else { mw - x - w } as i32;
        return LayerLayout {
            anchors: vec![borde.into()],
            margins: if borde == "left" {
                [0, 0, 0, m]
            } else {
                [0, m, 0, 0]
            },
        };
    }
    match borde {
        "bottom" => LayerLayout {
            anchors: vec!["bottom".into(), "left".into()],
            margins: [0, 0, (mh - y - h) as i32, x as i32],
        },
        "right" => LayerLayout {
            anchors: vec!["top".into(), "right".into()],
            margins: [y as i32, (mw - x - w) as i32, 0, 0],
        },
        _ => LayerLayout {
            anchors: vec!["top".into(), "left".into()],
            margins: [y as i32, 0, 0, x as i32],
        },
    }
}

/// En X11 las coordenadas son globales: se suma el origen del monitor.
pub fn x11_origin(x: i32, y: i32, origen: (i32, i32)) -> (i32, i32) {
    (origen.0 + x, origen.1 + y)
}
