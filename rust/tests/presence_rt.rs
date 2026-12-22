use isla_dinamica::services::presence_rt::{faces_of, thumb_of};
use serde_json::json;

#[test]
fn respuesta_del_worker_se_valida() {
    assert_eq!(faces_of(&json!([[1, 2, 3, 4, 0.9]])).map(|f| f.len()), Some(1));
    assert!(faces_of(&json!([["x", 2, 3, 4]])).is_none());
    assert!(faces_of(&json!([[1, 2]])).is_none());
    let ok = json!({"thumb": {"w": 2, "h": 1, "rgb": "AAAAAAAA"}}).to_string();
    assert_eq!(thumb_of(ok.as_bytes()).map(|t| (t.0, t.1, t.2.len())), Some((2, 1, 6)));
    let bad = json!({"thumb": {"w": 3, "h": 1, "rgb": "AAAAAAAA"}}).to_string();
    assert!(thumb_of(bad.as_bytes()).is_none());
}
