use isla_dinamica::core::{CoreState, Notification};
use isla_dinamica::events::desktop_matches_app;
use isla_dinamica::ui::tab::notif_cat;

#[test]
fn categoria_de_avisos() {
    assert_eq!(notif_cat("Claude", "", "listo", "", None, false), Some("agent"));
    assert_eq!(notif_cat("Thunderbird", "", "Nuevo", "", None, false), Some("mail"));
    assert_eq!(notif_cat("Chrome", "", "Ana te llama", "", None, false), Some("call"));
    assert_eq!(notif_cat("Chrome", "", "PR en GitHub", "", None, false), Some("github"));
    assert_eq!(notif_cat("NetworkManager", "", "Conectado", "", None, false), Some("system"));
    assert_eq!(notif_cat("Spotify", "", "Canción", "", None, true), Some("system"));
    assert_eq!(notif_cat("Spotify", "", "Canción", "", None, false), None);
}

#[test]
fn solo_abre_la_app_que_envia_el_aviso() {
    assert!(desktop_matches_app("org.telegram.desktop", "Telegram Desktop"));
    assert!(desktop_matches_app("firefox", "Firefox"));
    assert!(!desktop_matches_app("org.gnome.Terminal", "Spotify"));
    assert!(!desktop_matches_app("", "Spotify"));
}

#[test]
fn lista_de_avisos_se_borra_y_se_marca_leida() {
    let mut core = CoreState::new();
    core.notify(Notification::new("a", "x", "uno", ""));
    core.notify(Notification::new("b", "x", "dos", ""));
    assert_eq!(core.unread(), 2);
    core.mark_read();
    assert_eq!(core.unread(), 0);
    core.remove_notif(0);
    assert_eq!(core.notifications()[0].summary, "uno");
    core.clear_notifs();
    assert!(core.notifications().is_empty());
}
