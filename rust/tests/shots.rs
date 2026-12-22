use isla_dinamica::services::shots::{shot_argv, tool_for, Tool};

#[test]
fn herramienta_segun_escritorio() {
    let all = |_: &str| true;
    assert_eq!(tool_for(true, all), Some(Tool::Grim));
    // en KWin no hay captura de wlroots: grim fallaría aunque esté instalado
    assert_eq!(tool_for(false, all), Some(Tool::Spectacle));
    assert_eq!(tool_for(true, |t| t != "slurp" && t != "spectacle"), None);
}

#[test]
fn argv_de_captura() {
    assert_eq!(shot_argv(Tool::Grim, Some("0,0 10x10"), "/p.png"), ["grim", "-g", "0,0 10x10", "/p.png"]);
    assert_eq!(shot_argv(Tool::Spectacle, None, "/p.png"), ["spectacle", "-b", "-n", "-r", "-o", "/p.png"]);
    assert_eq!(shot_argv(Tool::Spectacle, Some("x"), "/p.png"), ["spectacle", "-b", "-n", "-m", "-o", "/p.png"]);
}
