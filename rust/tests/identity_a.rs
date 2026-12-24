//! T9: presencia e identidad facial con dobles inyectados (sin cámara, OpenCV ni D-Bus).
//!
//! El módulo se incluye por ruta porque `src/lib.rs` todavía no lo cablea; T11 añadirá
//! `pub mod identity;` y entonces estas pruebas podrán importarlo como `isla_dinamica::identity`.

#[allow(dead_code, unused_imports)]
#[path = "../src/identity/mod.rs"]
mod identity;

use identity::gallery::Sample;
use identity::{
    check_after, decide, ensure_models, in_schedule, next_sample_time, presence_label, Actions,
    Capture, Clock, Detector, Face, Gallery, Identity, IdentityCheck, LockEffect, LockGuard,
    ModelError, ModelSpec, PresenceConfig, PresenceDeps, PresenceLogic, PresenceService, Prompt,
    PromptSource, Recognizer, WallTime, CHECK_EVERY, DOUBT, LOCK_FAILED, MAX_ROTATING, ME, MODELS,
    PROMPT_TIMEOUT, RECENT_INPUT, SFACE, YUNET,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

const FAKE_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BODY: &[u8] = b"modelo de prueba en ram";

fn fake_sha(_data: &[u8]) -> String {
    FAKE_HASH.to_string()
}

fn other_sha(_data: &[u8]) -> String {
    "b".repeat(64)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = PathBuf::from("/tmp/opencode");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "identity-a-{}-{}-{}",
            std::process::id(),
            tag,
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Permisos exactos en Linux; en Windows los da la carpeta del usuario y basta con que exista.
fn assert_mode(path: &Path, expected: u32) {
    let meta = fs::metadata(path).unwrap();
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777, expected);
    #[cfg(not(unix))]
    let _ = (meta, expected);
}

#[test]
fn modelos_publicados_tienen_hash_sha256_completo_y_url_segura() {
    assert_eq!(YUNET.size, 232_589);
    assert_eq!(
        YUNET.sha256,
        "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4"
    );
    assert_eq!(SFACE.size, 38_696_353);
    assert_eq!(
        SFACE.sha256,
        "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79"
    );
    assert_eq!(MODELS.len(), 2);
    for (_key, spec) in MODELS {
        assert_eq!(spec.sha256.len(), 64);
        assert!(spec
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert!(spec
            .url
            .starts_with("https://media.githubusercontent.com/media/opencv/opencv_zoo/"));
    }
    assert!((ME - 0.363).abs() < f64::EPSILON);
    assert!((DOUBT - 0.25).abs() < f64::EPSILON);
    assert_eq!(MAX_ROTATING, 5);
    assert!((RECENT_INPUT - 60.0).abs() < f64::EPSILON);
    assert!((PROMPT_TIMEOUT - 20.0).abs() < f64::EPSILON);
}

#[test]
fn ensure_models_verifica_descarga_y_usa_permisos_privados() {
    let dir = TempDir::new("models-ok");
    let calls = Rc::new(Cell::new(0));
    let fetch = |url: &str| -> Result<Vec<u8>, ()> {
        assert!(url.starts_with("https://"));
        calls.set(calls.get() + 1);
        Ok(BODY.to_vec())
    };
    let spec = ModelSpec {
        name: "mini.onnx",
        size: BODY.len(),
        sha256: FAKE_HASH,
        url: "https://example.test/mini.onnx",
    };
    let paths = ensure_models(&fetch, dir.path(), fake_sha, &[("mini", spec)]).unwrap();
    assert_eq!(calls.get(), 1);
    let path = &paths["mini"];
    assert_eq!(fs::read(path).unwrap(), BODY);
    assert_mode(path, 0o600);
    assert_mode(dir.path(), 0o700);
    ensure_models(&fetch, dir.path(), fake_sha, &[("mini", spec)]).unwrap();
    assert_eq!(calls.get(), 1);
}

#[test]
fn ensure_models_rechaza_hash_invalido_sin_escribir_nada_y_no_filtra_errores() {
    let dir = TempDir::new("models-bad");
    let fetch = |_url: &str| -> Result<Vec<u8>, ()> { Ok(BODY.to_vec()) };
    let spec = ModelSpec {
        name: "mini.onnx",
        size: BODY.len(),
        sha256: FAKE_HASH,
        url: "https://example.test/mini.onnx",
    };
    assert!(matches!(
        ensure_models(&fetch, dir.path(), other_sha, &[("mini", spec)]),
        Err(ModelError::Hash("mini.onnx"))
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    let failing = |_url: &str| -> Result<Vec<u8>, ()> { Err(()) };
    let err = ensure_models(&failing, dir.path(), fake_sha, &[("mini", spec)]).unwrap_err();
    let text = err.to_string();
    assert!(text.contains("mini.onnx"));
    assert!(!text.contains("token"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn galeria_rechaza_vectores_vacios_o_no_finitos_y_guarda_solo_vectores() {
    let dir = TempDir::new("gallery");
    let path = dir.path().join("identity/gallery.json");
    let mut g = Gallery::load(&path);
    assert!(!g.enrolled());
    assert!(g.templates().is_empty());
    assert!(!g.add(&[], 1.0).unwrap());
    assert!(!g.add(&[f64::NAN], 1.0).unwrap());
    assert!(!g.add(&[1.0, f64::INFINITY], 1.0).unwrap());

    assert!(g.add(&[0.1], 1.0).unwrap());
    for i in 3..10 {
        assert!(g.add(&[i as f64], i as f64).unwrap());
    }
    assert!(g.enrolled());
    assert_eq!(g.templates().len(), 1 + MAX_ROTATING);
    assert_eq!(g.templates()[0], vec![0.1]);
    assert_eq!(g.templates()[1], vec![5.0]);
    assert_mode(&path, 0o600);
    assert_mode(path.parent().unwrap(), 0o700);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"embedding\""));
    assert!(!text.contains("image"));
    assert!(!text.contains("frame"));
}

#[test]
fn galeria_ignora_json_corrupto_y_metadatos_invalidos_y_clear_borra_archivo() {
    let dir = TempDir::new("gallery-corrupt");
    let path = dir.path().join("gallery.json");
    fs::write(&path, "{'no es json:").unwrap();
    assert!(!Gallery::load(&path).enrolled());

    fs::write(
        &path,
        r#"{"version":1,"anchor":[0.4],"samples":[{"embedding":[0.5],"when":"no-fecha"}]}"#,
    )
    .unwrap();
    let g = Gallery::load(&path);
    assert_eq!(g.samples(), &[Sample::new(vec![0.5], 0.0)]);
    assert_eq!(g.anchor(), Some(&[0.4][..]));
    fs::write(&path, r#"{"version":2,"anchor":[0.4]}"#).unwrap();
    assert!(!Gallery::load(&path).enrolled());

    let mut g = Gallery::load(&path);
    g.set_next_sample_at(1234.0).unwrap();
    assert_eq!(Gallery::load(&path).next_sample_at(), 1234.0);
    g.clear();
    assert!(!g.enrolled());
    assert_eq!(g.next_sample_at(), 0.0);
    assert!(!path.exists());
}

struct ScoreRecognizer;

impl Recognizer for ScoreRecognizer {
    fn feature(&self, frame: &[u8], face: &Face) -> Option<Vec<f64>> {
        if frame.first() == Some(&0) {
            return None;
        }
        Some(vec![face.x])
    }

    fn score(&self, a: &[f64], _b: &[f64]) -> f64 {
        a[0]
    }
}

struct TestIdentity {
    result: Identity,
    feature: Option<Vec<f64>>,
    enrolled: bool,
    recognizer: bool,
}

impl IdentityCheck for TestIdentity {
    fn available(&self) -> bool {
        self.enrolled
    }

    fn has_recognizer(&self) -> bool {
        self.recognizer
    }

    fn inspect(&self, _frame: &[u8], _faces: &[Face]) -> (Identity, Option<Vec<f64>>) {
        (self.result, self.feature.clone())
    }

    fn enroll_feature(&self, _frame: &[u8], _faces: &[Face]) -> Option<Vec<f64>> {
        self.feature.clone()
    }
}

#[test]
fn verificador_clasifica_bandas_y_elige_la_mejor_de_varias_caras() {
    let dir = TempDir::new("verifier");
    let mut gallery = Gallery::load(dir.path().join("gallery.json"));
    gallery.add(&[0.5], 0.0).unwrap();
    let v = identity::IdentityVerifier::new(gallery, Some(ScoreRecognizer));
    assert!(v.available());
    let faces = [
        Face::new(0.2, 0.0, 10.0, 10.0),
        Face::new(0.95, 0.0, 40.0, 40.0),
    ];
    assert_eq!(v.verify(&[1], &faces), Identity::Me);
    assert_eq!(v.inspect(&[1], &faces).1, Some(vec![0.95]));
    assert_eq!(v.enroll_feature(&[1], &faces), Some(vec![0.95]));
    assert_eq!(
        v.verify(&[1], &[Face::new(0.1, 0.0, 10.0, 10.0)]),
        Identity::Other
    );
    assert_eq!(
        v.verify(&[1], &[Face::new(0.3, 0.0, 10.0, 10.0)]),
        Identity::Unknown
    );
    assert_eq!(v.verify(&[1], &[]), Identity::Unknown);
    assert_eq!(
        v.verify(&[0], &[Face::new(0.9, 0.0, 10.0, 10.0)]),
        Identity::Unknown
    );
    assert!(v.error().is_some());
}

#[test]
fn verificador_sin_inscripcion_es_desconocido_y_decide_es_tabla_exacta() {
    let dir = TempDir::new("verifier-empty");
    let v = identity::IdentityVerifier::new(
        Gallery::load(dir.path().join("g.json")),
        Some(ScoreRecognizer),
    );
    assert!(!v.available());
    assert_eq!(
        v.verify(&[1], &[Face::new(0.9, 0.0, 4.0, 4.0)]),
        Identity::Unknown
    );

    let cases = [
        ((Some(Identity::Me), Some(true), false, true), (true, false)),
        (
            (Some(Identity::Other), Some(true), false, true),
            (false, false),
        ),
        (
            (Some(Identity::Unknown), Some(true), false, true),
            (false, true),
        ),
        ((Some(Identity::Me), Some(true), true, true), (false, true)),
        (
            (Some(Identity::Me), Some(true), false, false),
            (true, false),
        ),
        ((None, Some(true), false, false), (true, false)),
        ((None, Some(false), false, false), (false, false)),
        ((None, None, true, false), (false, true)),
        ((None, None, false, true), (false, true)),
    ];
    for (args, expected) in cases {
        assert_eq!(decide(args.0, args.1, args.2, args.3), expected, "{args:?}");
    }
}

fn monday(hour: u32, minute: u32) -> WallTime {
    WallTime::new(2026, 11, 23, hour, minute, 0)
}

#[test]
fn horario_respeta_dias_zero_lunes_fin_exclusivo_y_medianoche() {
    let week = [0, 1, 2, 3, 4];
    assert_eq!(monday(9, 0).weekday(), 0);
    assert!(in_schedule(monday(8, 0), "08:00", "18:00", &week));
    assert!(in_schedule(monday(17, 59), "08:00", "18:00", &week));
    assert!(!in_schedule(monday(18, 0), "08:00", "18:00", &week));
    assert!(!in_schedule(monday(7, 59), "08:00", "18:00", &week));
    assert!(!in_schedule(
        WallTime::new(2026, 11, 28, 10, 0, 0),
        "08:00",
        "18:00",
        &week
    ));
    assert!(!in_schedule(monday(10, 0), "08:00", "18:00", &[]));
    assert!(in_schedule(monday(3, 0), "00:00", "00:00", &week));

    let fri = WallTime::new(2026, 11, 20, 23, 0, 0);
    let sat = WallTime::new(2026, 11, 21, 1, 0, 0);
    let overnight = [4];
    assert!(in_schedule(fri, "22:00", "02:00", &overnight));
    assert!(in_schedule(sat, "22:00", "02:00", &overnight));
    assert!(!in_schedule(
        WallTime::new(2026, 11, 20, 1, 0, 0),
        "22:00",
        "02:00",
        &overnight
    ));
    assert!(!in_schedule(
        WallTime::new(2026, 11, 21, 2, 0, 0),
        "22:00",
        "02:00",
        &overnight
    ));
    assert!(in_schedule(
        WallTime::new(2026, 11, 20, 1, 0, 0),
        "22:00",
        "02:00",
        &[3]
    ));
}

#[test]
fn next_sample_time_usa_ventana_aleatoria_y_salta_fines_de_semana() {
    let week = [0, 1, 2, 3, 4];
    let when = next_sample_time(monday(9, 0), "08:00", "18:00", &week, || 0.5);
    assert_eq!((when.day, when.hour, when.minute), (23, 13, 0));
    let when = next_sample_time(
        WallTime::new(2026, 11, 27, 17, 59, 0),
        "08:00",
        "18:00",
        &week,
        || 0.0,
    );
    assert_eq!((when.day, when.hour, when.minute), (30, 8, 0));
    let when = next_sample_time(
        WallTime::new(2026, 11, 20, 23, 30, 0),
        "22:00",
        "02:00",
        &[4],
        || 0.9,
    );
    assert_eq!((when.day, when.hour), (21, 1));
}

#[test]
fn prompt_guarda_foto_solo_en_memoria_y_debug_no_la_revela() {
    let prompt = Prompt::new(
        b"foto-sensible-en-ram".to_vec(),
        vec![0.3],
        1.0,
        PromptSource::Doubt,
    );
    assert!(!prompt.expired(20.99));
    assert!(prompt.expired(21.0));
    assert_eq!(prompt.source, PromptSource::Doubt);
    let debug = format!("{prompt:?}");
    assert!(!debug.contains("foto-sensible"));
    assert!(debug.contains("Doubt"));
}

#[test]
fn lockguard_bloqueo_limpia_portapapeles_y_visible_no_rompe_s2() {
    let mut guard = LockGuard::new();
    assert!(!guard.is_locked());
    assert_eq!(
        guard.set_locked(true),
        vec![LockEffect::Hide, LockEffect::ClearClipboard]
    );
    assert!(guard.set_locked(true).is_empty());
    assert_eq!(guard.request_visible(true), None);
    assert_eq!(guard.request_visible(false), Some(LockEffect::Hide));
    assert_eq!(guard.set_locked(false), vec![LockEffect::Show]);
    assert!(!guard.is_locked());
}

#[test]
fn presence_logic_cuenta_inactividad_cara_aviso_y_bloqueo() {
    let mut logic = PresenceLogic::default();
    assert_eq!(logic.step(0.0, true), "active");
    logic.input_idle(0.0);
    assert_eq!(logic.step(1.0, true), "watching");
    logic.face(2.0, Some(true), false);
    assert_eq!(logic.step(2.0, true), "present");
    assert!(logic.needs_check(2.0 + CHECK_EVERY));
    assert!(!logic.needs_check(2.0 + CHECK_EVERY - 0.1));
    assert_eq!(logic.seconds_left(2.0), Some(300.0));
    assert_eq!(logic.step(272.0, true), "warning");
    assert_eq!(logic.step(302.0, true), "lock");
    logic.input_active(303.0);
    assert_eq!(logic.step(303.0, true), "active");
    assert_eq!(logic.seconds_left(303.0), None);
    logic.pause_until(400.0);
    assert_eq!(logic.step(304.0, true), "paused");
    logic.pause_until(0.0);
    assert_eq!(logic.step(304.0, false), "off_hours");
}

#[test]
fn presence_label_y_check_after_son_exactos() {
    for (state, text) in [
        ("off", "Apagado"),
        ("no_cv", "Sin OpenCV"),
        ("off_hours", "Fuera de horario"),
        ("paused", "En pausa"),
        ("active", "Vigilando"),
        ("watching", "Vigilando"),
        ("present", "Te ve"),
        ("warning", "Bloqueando"),
        ("locked", "Bloqueado"),
        ("lock_failed", "No se pudo bloquear"),
        ("other", "Otra persona"),
        ("confirm", "¿Eras tú?"),
        ("desconocido", ""),
    ] {
        assert_eq!(presence_label(state), text, "{state}");
    }
    assert_eq!(check_after(15.0, 30.0), 60.0);
    assert_eq!(check_after(1.0, 30.0), 10.0);
    assert_eq!(check_after(1.0, 50.0), 10.0);
    assert_eq!(check_after(60.0, 0.0), 60.0);
}

#[derive(Default)]
struct ActionLog {
    events: Vec<&'static str>,
    lock_ok: bool,
}

struct TestActions {
    log: Rc<RefCell<ActionLog>>,
}

impl Actions for TestActions {
    fn lock(&mut self) -> bool {
        self.log.borrow_mut().events.push("lock");
        self.log.borrow().lock_ok
    }

    fn screen_off(&mut self) {
        self.log.borrow_mut().events.push("screen_off");
    }

    fn screen_on(&mut self) {
        self.log.borrow_mut().events.push("screen_on");
    }

    fn on_lock(&mut self) {
        self.log.borrow_mut().events.push("on_lock");
    }

    fn clear_clipboard(&mut self) {
        self.log.borrow_mut().events.push("clear_clipboard");
    }
}

struct TestState {
    now: f64,
    epoch: f64,
    wall: WallTime,
}

struct TestClock {
    state: Rc<RefCell<TestState>>,
}

impl Clock for TestClock {
    fn now(&self) -> f64 {
        self.state.borrow().now
    }

    fn wall(&self) -> WallTime {
        self.state.borrow().wall
    }

    fn epoch(&self) -> f64 {
        self.state.borrow().epoch
    }
}

struct DetectorState {
    available: bool,
    calls: usize,
    faces: Vec<Face>,
    frame: Vec<u8>,
}

struct TestDetector {
    state: Rc<RefCell<DetectorState>>,
}

impl Detector for TestDetector {
    fn available(&self) -> bool {
        self.state.borrow().available
    }

    fn capture(&mut self) -> Option<Capture> {
        let mut state = self.state.borrow_mut();
        state.calls += 1;
        if !state.available {
            return None;
        }
        Some(Capture {
            frame: state.frame.clone(),
            faces: state.faces.clone(),
        })
    }
}

struct Fixture {
    state: Rc<RefCell<TestState>>,
    detector: Rc<RefCell<DetectorState>>,
    actions: Rc<RefCell<ActionLog>>,
    busy: Rc<Cell<bool>>,
    _dir: TempDir,
}

impl Fixture {
    fn service(
        result: Identity,
        faces: Vec<Face>,
        enrolled: bool,
        lock_ok: bool,
    ) -> (Self, PresenceService) {
        Self::service_with(result, faces, enrolled, lock_ok, true)
    }

    fn service_with(
        result: Identity,
        faces: Vec<Face>,
        enrolled: bool,
        lock_ok: bool,
        available: bool,
    ) -> (Self, PresenceService) {
        let dir = TempDir::new("service");
        let state = Rc::new(RefCell::new(TestState {
            now: 0.0,
            epoch: 1000.0,
            wall: monday(10, 0),
        }));
        let detector = Rc::new(RefCell::new(DetectorState {
            available,
            calls: 0,
            faces,
            frame: b"foto-en-ram".to_vec(),
        }));
        let actions = Rc::new(RefCell::new(ActionLog {
            events: Vec::new(),
            lock_ok,
        }));
        let busy = Rc::new(Cell::new(false));
        let mut gallery = Gallery::load(dir.path().join("identity/gallery.json"));
        if enrolled {
            gallery.add(&[0.5], 0.0).unwrap();
        }
        let deps = PresenceDeps::new(
            TestClock {
                state: state.clone(),
            },
            TestDetector {
                state: detector.clone(),
            },
            TestActions {
                log: actions.clone(),
            },
        )
        .with_verifier(TestIdentity {
            result,
            feature: Some(vec![0.3]),
            enrolled: true,
            recognizer: true,
        })
        .with_busy({
            let busy = busy.clone();
            move || busy.get()
        })
        .with_rand(|| 0.5);
        let mut service = PresenceService::new(gallery, PresenceConfig::default(), deps);
        service.input_idle(0.0);
        (
            Self {
                state,
                detector,
                actions,
                busy,
                _dir: dir,
            },
            service,
        )
    }

    fn advance(&self, service: &mut PresenceService, secs: u64) {
        for _ in 0..secs {
            self.state.borrow_mut().now += 1.0;
            service.tick();
        }
    }

    fn events(&self) -> Vec<&'static str> {
        self.actions.borrow().events.clone()
    }
}

#[test]
fn otra_persona_bloquea_y_apaga_pantalla_solo_tras_bloqueo_exitoso() {
    let (fixture, mut service) = Fixture::service(
        Identity::Other,
        vec![Face::new(0.1, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    fixture.advance(&mut service, 300);
    assert_eq!(service.state(), "locked");
    assert!(service.screen_off());
    let events = fixture.events();
    assert_eq!(events.iter().filter(|e| **e == "lock").count(), 1);
    assert_eq!(events.iter().filter(|e| **e == "on_lock").count(), 1);
    assert_eq!(
        events.iter().filter(|e| **e == "clear_clipboard").count(),
        1
    );
    assert_eq!(events.iter().filter(|e| **e == "screen_off").count(), 1);
}

#[test]
fn si_el_bloqueo_falla_queda_lock_failed_sin_apagar_y_on_lock_una_sola_vez() {
    let (fixture, mut service) = Fixture::service(
        Identity::Other,
        vec![Face::new(0.1, 0.0, 20.0, 20.0)],
        true,
        false,
    );
    fixture.advance(&mut service, 300);
    assert_eq!(service.state(), "lock_failed");
    assert_eq!(service.error(), Some(LOCK_FAILED));
    assert!(!service.screen_off());
    let events = fixture.events();
    assert_eq!(events.iter().filter(|e| **e == "lock").count(), 1);
    assert_eq!(events.iter().filter(|e| **e == "on_lock").count(), 1);
    assert!(!events.contains(&"screen_off"));
    fixture.advance(&mut service, 100);
    assert_eq!(events, fixture.events());
    service.input_active(500.0);
    assert!(!service.lock_failed());
    assert_eq!(service.error(), None);
}

#[test]
fn yo_nunca_bloquea_y_la_duda_con_cara_nunca_bloquea() {
    let (me, mut service) = Fixture::service(
        Identity::Me,
        vec![Face::new(0.9, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    me.advance(&mut service, 900);
    assert_eq!(service.state(), "present");
    assert!(!me.events().contains(&"lock"));

    let (doubt, mut service) = Fixture::service(
        Identity::Unknown,
        vec![Face::new(0.3, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    doubt.advance(&mut service, 20);
    assert!(service.pending().is_some());
    assert_eq!(service.pending().unwrap().source, PromptSource::Doubt);
    assert_eq!(service.state(), "confirm");
    assert!(!doubt.events().contains(&"lock"));
    doubt.advance(&mut service, 900);
    assert!(!doubt.events().contains(&"lock"));
}

#[test]
fn responder_si_anade_vector_y_responder_no_no_toca_la_galeria() {
    let (fixture, mut service) = Fixture::service(
        Identity::Unknown,
        vec![Face::new(0.3, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    fixture.advance(&mut service, 20);
    service.answer(true);
    assert!(service.pending().is_none());
    assert_eq!(service.gallery().samples().len(), 1);
    assert_eq!(service.gallery().anchor(), Some(&[0.5][..]));
    assert_eq!(service.state(), "present");

    let (fixture, mut service) = Fixture::service(
        Identity::Unknown,
        vec![Face::new(0.3, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    fixture.advance(&mut service, 20);
    service.answer(false);
    assert!(service.pending().is_none());
    assert!(service.gallery().samples().is_empty());
}

#[test]
fn sin_cara_con_plantilla_y_sin_plantilla_bloquean_como_antes() {
    let (fixture, mut service) = Fixture::service(Identity::Unknown, vec![], true, true);
    fixture.advance(&mut service, 300);
    assert_eq!(service.state(), "locked");
    assert!(fixture.events().contains(&"screen_off"));

    let (fixture, mut service) = Fixture::service(Identity::Me, vec![], false, true);
    fixture.advance(&mut service, 300);
    assert_eq!(service.state(), "locked");
    assert!(fixture.events().contains(&"screen_off"));
}

#[test]
fn llamada_camara_ocupada_o_registro_no_abren_camara_ni_bloquean() {
    let (fixture, mut service) = Fixture::service(
        Identity::Other,
        vec![Face::new(0.1, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    fixture.busy.set(true);
    fixture.advance(&mut service, 900);
    assert_eq!(fixture.detector.borrow().calls, 0);
    assert!(!fixture.events().contains(&"lock"));

    let (fixture, mut service) = Fixture::service(
        Identity::Other,
        vec![Face::new(0.1, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    service.set_enrolling(true);
    fixture.advance(&mut service, 100);
    assert_eq!(fixture.detector.borrow().calls, 0);
    assert!(!fixture.events().contains(&"lock"));
}

#[test]
fn sin_cv_o_apagado_no_usa_camara_y_reinicia_la_cuenta() {
    let (fixture, mut service) = Fixture::service_with(Identity::Other, vec![], true, true, false);
    fixture.advance(&mut service, 300);
    assert_eq!(service.state(), "no_cv");
    assert_eq!(fixture.detector.borrow().calls, 0);
    assert!(!fixture.events().contains(&"lock"));
}

#[test]
fn muestra_diaria_pregunta_solo_con_input_reciente_y_programa_la_siguiente() {
    let (fixture, mut service) = Fixture::service(
        Identity::Me,
        vec![Face::new(0.9, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    service.gallery_mut().set_next_sample_at(999.0).unwrap();
    service.input_active(0.0);
    fixture.state.borrow_mut().now = 1.0;
    service.tick();
    assert_eq!(service.pending().unwrap().source, PromptSource::Daily);
    assert_eq!(service.state(), "confirm");
    assert!(service.gallery().next_sample_at() > 1000.0);
    assert_eq!(service.gallery().samples().len(), 0);
    assert!(!service
        .gallery()
        .path()
        .parent()
        .unwrap()
        .join("foto-en-ram")
        .exists());
    service.answer(true);
    assert_eq!(service.gallery().samples().len(), 1);
    assert_eq!(service.gallery().anchor(), Some(&[0.5][..]));
    assert!(service.pending().is_none());
}

#[test]
fn muestra_diaria_no_pregunta_sin_input_fuera_de_horario_ni_en_pausa() {
    let (fixture, mut service) = Fixture::service(
        Identity::Me,
        vec![Face::new(0.9, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    service.gallery_mut().set_next_sample_at(999.0).unwrap();
    fixture.state.borrow_mut().now = 1.0;
    service.tick();
    assert!(service.pending().is_none());

    fixture.state.borrow_mut().wall = WallTime::new(2026, 11, 28, 10, 0, 0);
    service.input_active(0.0);
    service.tick();
    assert!(service.pending().is_none());

    fixture.state.borrow_mut().wall = monday(10, 0);
    service.config_mut().paused_until = 2000.0;
    service.input_active(0.0);
    service.tick();
    assert!(service.pending().is_none());
    assert_eq!(service.state(), "paused");
}

#[test]
fn caducidad_del_prompt_descarta_la_foto_sin_modificar_la_galeria() {
    let (fixture, mut service) = Fixture::service(
        Identity::Me,
        vec![Face::new(0.9, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    service.gallery_mut().set_next_sample_at(999.0).unwrap();
    service.input_active(0.0);
    fixture.state.borrow_mut().now = 1.0;
    service.tick();
    assert!(service.pending().is_some());
    fixture.state.borrow_mut().now = 1.0 + PROMPT_TIMEOUT;
    service.tick();
    assert!(service.pending().is_none());
    assert!(service.gallery().samples().is_empty());
    assert!(service.gallery().next_sample_at() > 1000.0);
}

#[test]
fn borrar_identidad_devuelve_al_modo_anterior_y_limpia_la_pregunta() {
    let (fixture, mut service) = Fixture::service(
        Identity::Me,
        vec![Face::new(0.9, 0.0, 20.0, 20.0)],
        true,
        true,
    );
    service.gallery_mut().set_next_sample_at(999.0).unwrap();
    service.input_active(0.0);
    fixture.state.borrow_mut().now = 1.0;
    service.tick();
    assert!(service.pending().is_some());
    service.clear_identity();
    assert!(!service.gallery().enrolled());
    assert!(service.pending().is_none());
    assert_eq!(service.state(), "active");
    let mut files = BTreeSet::new();
    for entry in fs::read_dir(fixture._dir.path().join("identity")).unwrap() {
        files.insert(entry.unwrap().file_name());
    }
    assert!(files.is_empty());
}

#[test]
fn sha256_del_sistema() {
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(isla_dinamica::identity::sha256sum_hex(b"abc"), abc);
}
