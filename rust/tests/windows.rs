//! Lecturas de Windows: las reglas puras y que la API real responda. Nada cambia el equipo:
//! solo se cierran procesos que abre la propia prueba.
#![cfg(windows)]

use isla_dinamica::platform::win::{self, devices, media, notify, screen, settings_uri, system};
use isla_dinamica::dev::servers::{self as srv, launch, parse_ports, terminate, Recent};
use isla_dinamica::platform::win::process;
use isla_dinamica::services::{agents, longcmd, ops};
use isla_dinamica::services::{network::rank, sysmon};

#[test]
fn procesos_memoria_y_cpu() {
    let a = sysmon::sample(None).expect("primera lectura");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let b = sysmon::sample(None).expect("segunda lectura");
    assert!(b.mem_total > 1 << 30 && b.mem_free < b.mem_total);
    assert!((0.0..=100.0).contains(&sysmon::cpu_percent(a.cpu, b.cpu)));
    let (name, _, ram) = &b.procs[&std::process::id()];
    assert!(name.starts_with("windows-") && !name.ends_with(".exe") && *ram > 0);
    assert_eq!(system::process_name(std::process::id()).as_ref(), Some(name));
    assert!(sysmon::top(&a, &b).len() <= 6);
}

#[test]
fn discos_y_red() {
    let disks = system::disks();
    let c = disks.iter().find(|d| d.mount == "C:").expect("disco C:");
    assert!(c.avail < c.size && (0.0..=100.0).contains(&c.used_pct));
    if let Some((name, ..)) = system::net_counters() {
        assert!(!name.is_empty());
    }
}

#[test]
fn vpn_sin_confundir_adaptadores_propios() {
    assert!(system::is_vpn(53, "WireGuard Tunnel"));
    assert!(system::is_vpn(6, "TAP-Windows Adapter V9"));
    assert!(system::is_vpn(23, "Trabajo"));
    assert!(!system::is_vpn(71, "MediaTek Wi-Fi 6E"));
    assert!(!system::is_vpn(131, "WAN Miniport (IKEv2)"));
    assert!(!system::is_vpn(131, "Teredo Tunneling Pseudo-Interface"));
}

#[test]
fn bateria() {
    let b = system::battery_from(8, 40);
    assert!(b.present && b.charging && b.percent == 40.0);
    assert!(!system::battery_from(0, 40).charging);
    assert!(!system::battery_from(128, 255).present && !system::battery_from(255, 255).present);
}

#[test]
fn camara() {
    assert_eq!(system::camera_app("C:#Program Files#Zoom#Zoom.exe", false), "Zoom");
    assert_eq!(system::camera_app("Microsoft.WindowsCamera_8wekyb3d8bbwe", true), "WindowsCamera");
}

#[test]
fn posicion_de_la_musica() {
    assert_eq!(media::position(10.0, 200.0, Some(5.0)), 15.0);
    assert_eq!(media::position(10.0, 200.0, None), 10.0); // en pausa
    assert_eq!(media::position(198.0, 200.0, Some(30.0)), 200.0);
    assert_eq!(media::position(10.0, 200.0, Some(9e9)), 10.0); // la app no dice cuándo la midió
}

#[test]
fn captura_de_pantalla() {
    assert_eq!(screen::parse_geom("-1920,0 1920x1080"), Some((-1920, 0, 1920, 1080)));
    assert_eq!(screen::parse_geom("0,0 0x10"), None);
    if let Some(shot) = screen::grab("0,0 64x32") {
        assert_eq!((shot.width(), shot.height()), (64, 32));
    }
}

#[test]
fn redes_y_ajustes() {
    use isla_dinamica::pages::data::WifiNet;
    let net = |ssid: &str, signal, inuse| WifiNet { ssid: ssid.into(), signal, inuse, ..Default::default() };
    let nets = rank(vec![net("a", 90, false), net("b", 20, true), net("a", 95, false)]);
    assert_eq!(nets.iter().map(|n| (n.ssid.as_str(), n.signal)).collect::<Vec<_>>(), [("b", 20), ("a", 95)]);
    assert_eq!(settings_uri("bluetooth"), "ms-settings:bluetooth");
    assert_eq!(settings_uri(""), "ms-settings:");
    assert!(devices::quick().awake == Some(false));
}

/// Espera hasta 10 s a que se cumpla algo.
fn until(mut done: impl FnMut() -> bool) -> bool {
    (0..100).any(|_| done() || { std::thread::sleep(std::time::Duration::from_millis(100)); false })
}

#[test]
fn proceso_propio_y_puertos() {
    let me = std::process::id();
    let info = process::info(me).unwrap();
    assert_eq!(std::path::Path::new(&info.cwd), std::env::current_dir().unwrap());
    assert!(info.argv[0].contains("windows-") && info.ppid != 0 && !info.path.is_empty());
    assert!(process::started(me).is_some_and(|t| t > 1e9));
    assert_eq!(process::split(r#""C:\a b\n.exe" x "y z""#), [r"C:\a b\n.exe", "x", "y z"]);
    assert!(process::split("  ").is_empty());

    for (addr, public) in [("127.0.0.1:0", false), ("[::1]:0", false)] {
        let l = std::net::TcpListener::bind(addr).unwrap();
        let port = l.local_addr().unwrap().port();
        let all = parse_ports(&process::listeners());
        let p = all.iter().find(|p| p.port == port).expect("el puerto de la prueba");
        assert_eq!((p.pid, p.public), (Some(me), public));
    }
}

#[test]
fn cerrar_un_servidor_cierra_lo_que_lanzo() {
    let mut top = std::process::Command::new("cmd").args(["/d", "/c", "ping -n 60 127.0.0.1 >nul & rem"]).spawn().unwrap();
    let mut child = 0;
    assert!(until(|| {
        let pings = process::command_lines(|n| n == "ping");
        child = pings.iter().map(|p| p.0).find(|p| process::ancestors(*p).contains(&top.id())).unwrap_or(0);
        child != 0
    }));
    // otro proceso con el mismo número: no se toca
    let since = process::started(top.id());
    assert!(!process::kill(child, Some(1.0)));
    let spec = srv::LaunchSpec { top: top.id(), pid: child, top_started: since, pid_started: process::started(child), ..Default::default() };
    terminate(&spec);
    assert!(until(|| top.try_wait().unwrap().is_some() && process::command_lines(|n| n == "ping").iter().all(|p| p.0 != child)));
    assert!(!process::kill(std::process::id(), None));
}

#[test]
fn relanzar_con_nombre_sin_extension() {
    let dir = std::env::temp_dir().join(format!("isla-relanza-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/servir"), "script de sh: no vale").unwrap();
    std::fs::write(dir.join("bin/servir.cmd"), "@echo hola %1 en %cd%").unwrap();
    let r = |prog: &str, path: String| Recent {
        name: "web".into(),
        cwd: Some(dir.display().to_string()),
        argv: vec![prog.into(), "uno".into()],
        path: Some(path),
        ..Default::default()
    };
    assert!(!launch(&r("servir", ".;bin".into()), &dir).0); // relativas, nunca
    let (ok, msg) = launch(&r("servir", dir.join("bin").display().to_string()), &dir);
    assert!(ok, "{msg}");
    let log = srv::log_file("web", 0, &dir);
    assert!(until(|| std::fs::read_to_string(&log).is_ok_and(|t| t.contains(&format!("hola uno en {}", dir.display())))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn npm_se_reconoce_como_lanzador() {
    let p = |ppid, argv: &[&str]| srv::ProcInfo {
        ppid,
        cwd: r"C:\web".into(),
        argv: argv.iter().map(|s| s.to_string()).collect(),
        path: String::new(),
    };
    let info = |pid| match pid {
        10 => Some(p(1, &["powershell.exe"])),
        20 => Some(p(10, &[r"C:\Program Files\nodejs\node.exe", r"C:\Program Files\nodejs\node_modules\npm\bin\npm-cli.js", "run", "dev"])),
        30 => Some(p(20, &[r"C:\WINDOWS\system32\cmd.exe", "/d", "/s", "/c", "vite"])),
        40 => Some(p(30, &["node", r"C:\web\node_modules\vite\bin\vite.js"])),
        _ => None,
    };
    let spec = srv::launch_spec(40, info, |_| Some(1.0)).unwrap();
    assert_eq!((spec.top, spec.argv[2].as_str()), (20, "run"));
}

#[test]
fn agentes_y_ping() {
    let of = |a: &[&str]| agents::agent_of(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(of(&[r"C:\Users\u\.local\bin\claude.exe"]), Some("claude"));
    assert_eq!(of(&[r"C:\Program Files\Microsoft VS Code\Code.exe"]), Some("vscode"));
    assert_eq!(of(&["node", r"C:\npm\codex.js"]), Some("codex"));
    assert_eq!(of(&[r"C:\Program Files\WindowsApps\Claude_1.0_x64__x\app\Claude.exe"]), None);
    assert_eq!(ops::ping_ms("Respuesta desde 1.1.1.1: bytes=32 tiempo=12ms TTL=57"), Some(12.0));
    assert_eq!(ops::ping_ms("Reply from ::1: time<1ms"), Some(1.0));
    assert_eq!(ops::ping_ms("octets=32 temps=8 ms TTL=57"), Some(8.0));
    assert_eq!(ops::ping_ms("Respuesta desde 192.168.0.12: Host de destino inaccesible.\n(0% perdidos)"), None);
}

#[test]
fn comando_largo_en_powershell() {
    use longcmd::command_name;
    assert_eq!(command_name(r"C:\tools\cargo.exe build --release").as_deref(), Some("cargo build"));
    assert_eq!(command_name("$env:TOKEN='sk-1'; npm test").as_deref(), Some("npm test"));
    assert_eq!(command_name("$env:TOKEN='sk-1'"), None);
    assert_eq!(command_name("pwsh"), None);
    assert!(longcmd::HOOK.is_ascii());

    let dir = std::env::temp_dir().join(format!("isla-perfil-{}", std::process::id()));
    let (rc, hook) = (dir.join("docs/profile.ps1"), dir.join("h/hook.ps1"));
    longcmd::install(true, &rc, &hook).unwrap(); // crea la carpeta del perfil
    assert!(std::fs::read_to_string(&rc).unwrap().starts_with("if (Test-Path "));
    // un perfil en UTF-16 no se toca
    let utf16 = [0xffu8, 0xfe, b'a', 0, 0xf1, 0];
    std::fs::write(&rc, utf16).unwrap();
    assert!(longcmd::install(true, &rc, &hook).is_err());
    assert_eq!(std::fs::read(&rc).unwrap(), utf16);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn avisos_nuevos_una_sola_vez_y_en_orden() {
    let mut seen = None;
    let ids = |v: Vec<(u32, ())>| v.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    assert!(notify::fresh(&mut seen, vec![(7, ()), (5, ())]).is_empty(), "los que ya estaban no se repiten al abrir la isla");
    assert_eq!(ids(notify::fresh(&mut seen, vec![(9, ()), (8, ()), (7, ())])), [8, 9]);
    assert!(notify::fresh(&mut seen, vec![(9, ())]).is_empty(), "cerrar avisos no crea otros");
}

#[test]
fn abrir_una_app_que_no_existe_no_hace_nada() {
    win::prepare();
    assert!(!win::launch_app("") && !win::launch_app("No.Existe_123!App"));
}

#[test]
fn inactividad_del_sistema() {
    // como mucho, el tiempo que lleva encendido el equipo
    assert!(win::idle_ms() <= u64::from(unsafe { windows::Win32::System::SystemInformation::GetTickCount() }));
}

#[test]
fn temperatura() {
    assert_eq!(system::celsius(3282).map(f64::round), Some(55.0));
    assert_eq!((system::celsius(0), system::celsius(2732), system::celsius(9999)), (None, None, None));
    println!("temperatura: {:?}", system::temperature());
}

#[test]
fn servicios_caidos() {
    assert!(system::service_failed(true, false, 50));
    assert!(!system::service_failed(true, false, 0)); // se paró bien
    assert!(!system::service_failed(true, false, 1077)); // nunca arrancó
    assert!(!system::service_failed(true, true, 50)); // se inicia por evento
    assert!(!system::service_failed(false, false, 50)); // manual
    let list = system::failed_services().expect("lista de servicios");
    assert!(list.iter().all(|f| !f.unit.is_empty() && !f.desc.is_empty()));
    println!("servicios: {list:?}");
}

#[test]
fn modo_avion_recuerda_lo_encendido() {
    const WIFI: i32 = 1;
    const BT: i32 = 3;
    assert!(devices::airplane(&[(WIFI, true), (BT, false)], &[]).is_empty());
    assert_eq!(devices::airplane(&[(WIFI, false), (BT, false)], &[WIFI]), [WIFI]);
    assert_eq!(devices::airplane(&[(WIFI, false), (BT, false)], &[]), [WIFI, BT]); // no se sabe: todo
}

#[test]
fn memoria_que_se_puede_liberar() {
    use isla_dinamica::platform::win::memory;
    use isla_dinamica::services::memrelief;
    let m = memrelief::meminfo().expect("memoria");
    assert!(m.avail < m.total && m.swap_free <= m.swap_total);
    // ping vive en la carpeta de Windows: no cuenta como app tuya; una copia fuera de ella, sí
    let exe = std::env::temp_dir().join(format!("isla-memoria-{}.exe", std::process::id()));
    std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
    let start = |p: &std::path::Path| std::process::Command::new(p).args(["-t", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let (mut own, mut system) = (start(&exe), start(r"C:\Windows\System32\PING.EXE".as_ref()));
    let name = exe.file_stem().unwrap().to_str().unwrap().to_string();
    assert!(until(|| memrelief::apps().get(&name).is_some_and(|a| a.0 > 0)));
    let apps = memrelief::apps();
    assert!(!apps.contains_key("PING") && !apps.contains_key("explorer") && !apps.keys().any(|k| k.starts_with("windows-")));
    let ram = |pid: u32| sysmon::sample(None).unwrap().procs[&pid].2;
    let before = ram(own.id());
    memory::trim(&name);
    assert!(ram(own.id()) < before);
    assert!(own.try_wait().unwrap().is_none()); // sigue en marcha
    for p in [&mut own, &mut system] {
        p.kill().unwrap();
        p.wait().unwrap();
    }
    std::fs::remove_file(&exe).ok();
    assert_eq!(memrelief::biggest(3).len(), 3);
}

#[test]
fn unidades_y_modo_de_energia() {
    let drives = system::drives();
    println!("unidades: {:?}", drives.iter().map(|d| &d.name).collect::<Vec<_>>());
    assert!(drives.iter().all(|d| !d.id.starts_with("C:")));
    let q = devices::quick();
    println!("avión {:?}, energía {:?}", q.airplane, q.profile);
    assert!(q.profile.is_none_or(|p| ["power-saver", "balanced"].contains(&p.as_str())));
}

#[test]
fn tokens_de_opencode() {
    let home = std::env::temp_dir().join(format!("isla-opencode-ñ-{}", std::process::id()));
    let dir = home.join(".local/share/opencode");
    std::fs::create_dir_all(&dir).unwrap();
    let now = 1_766_500_000.0;
    assert!(agents::opencode_today(&home, now).is_none()); // sin base no hay dato
    let db = dir.join("opencode.db");
    let python = std::path::Path::new(&std::env::var("USERPROFILE").unwrap()).join(r".isla-dinamica\python\Scripts\python.exe");
    if !python.is_file() {
        return println!("sin Python: no se puede crear la base de prueba");
    }
    let code = r#"import sqlite3, sys, json
db = sqlite3.connect(sys.argv[1]); t = int(float(sys.argv[2]) * 1000)
db.execute("CREATE TABLE session_message (type TEXT, time_created INTEGER, data TEXT)")
row = lambda i, at: ("assistant", at, json.dumps({"tokens": {"input": i, "output": 20, "reasoning": 5, "cache": {"read": 3, "write": 2}}, "cost": 0.5, "model": {"id": "modelo-ñ"}}))
db.executemany("INSERT INTO session_message VALUES (?,?,?)", [row(100, t), row(7, t - 40 * 86400000), ("user", t, "{}")]); db.commit()"#;
    let made = std::process::Command::new(python).args(["-I", "-c", code]).arg(&db).arg(now.to_string()).status().unwrap();
    assert!(made.success());
    let u = agents::opencode_today(&home, now).expect("lectura");
    assert_eq!((u.month, u.week), (130, 130)); // ni el de hace 40 días ni el del usuario
    std::fs::remove_dir_all(&home).ok();
}
