use isla_dinamica::session::{on_sleep, LockEffect, LockGuard, SleepEffect};
use std::time::Duration;

#[test]
fn bloqueo_oculta_y_limpia_desbloqueo_saluda() {
    let mut guard = LockGuard::new();
    assert!(!guard.is_locked());
    assert_eq!(
        guard.set_locked(true),
        vec![LockEffect::Hide, LockEffect::ClearClipboard]
    );
    assert!(guard.is_locked());
    assert!(guard.set_locked(true).is_empty());
    assert_eq!(
        guard.set_locked(false),
        vec![LockEffect::Show, LockEffect::Welcome]
    );
    assert!(!guard.is_locked());
}

#[test]
fn peticion_de_visibilidad_nunca_rompe_s2() {
    let mut guard = LockGuard::new();
    assert_eq!(guard.request_visible(true), Some(LockEffect::Show));
    guard.set_locked(true);
    assert_eq!(guard.request_visible(true), None);
    assert_eq!(guard.request_visible(false), Some(LockEffect::Hide));
    assert!(guard.is_locked());
}

#[test]
fn despertar_actualiza_red_y_saluda() {
    assert!(on_sleep(false).is_empty());
    assert_eq!(
        on_sleep(true),
        vec![
            SleepEffect::RefreshNetwork,
            SleepEffect::RefreshBluetooth,
            SleepEffect::WelcomeBack(Duration::from_millis(1200)),
        ]
    );
}
