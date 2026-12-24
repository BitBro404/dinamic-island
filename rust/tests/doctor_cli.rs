use std::process::Command;

#[test]
fn el_binario_entiende_doctor() {
    let salida = Command::new(env!("CARGO_BIN_EXE_isla-dinamica"))
        .arg("--doctor")
        .output()
        .expect("no se pudo ejecutar el binario");
    assert!(
        salida.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&salida.stderr)
    );
    let texto = String::from_utf8_lossy(&salida.stdout);
    assert!(
        texto.starts_with("Isla dinámica — diagnóstico\n"),
        "salida real: {texto}"
    );
    assert_eq!(texto.lines().filter(|ln| ln.starts_with("  ")).count(), 15);
}
