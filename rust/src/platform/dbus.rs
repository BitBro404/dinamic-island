//! Utilidades D-Bus compartidas: validar la firma antes de leer una respuesta.

use gtk::glib::{FromVariant, Variant, VariantTy};

/// Comprueba la firma completa; una respuesta inesperada no debe interpretarse como éxito.
pub fn expect_signature(value: &Variant, expected: &str) -> Result<(), String> {
    let tipo = VariantTy::new(expected).map_err(|e| format!("firma {expected} inválida: {e}"))?;
    if value.type_() == tipo {
        Ok(())
    } else {
        Err(format!(
            "firma {} inesperada (se esperaba {expected})",
            value.type_()
        ))
    }
}

/// Lee el primer hijo solo si el contenedor tiene exactamente la firma indicada.
pub fn first_child<T: FromVariant>(value: &Variant, expected: &str) -> Option<T> {
    expect_signature(value, expected).ok()?;
    value.child_value(0).get::<T>()
}
