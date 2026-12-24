"""Pestaña escondida (estilo NUSA): en reposo la isla es una lengüeta en su borde y se abre al poner el
puntero encima. Aquí se decide, sin GTK, qué avisos sí se dejan ver con la isla escondida.

Se ven: novedades de GitHub/git, agentes de código que terminan (Claude, Codex, OpenCode…), alertas del
sistema (batería, red, Bluetooth, dispositivos…), correo entrante y llamadas. Lo demás queda escondido
(sigue en la lista de notificaciones). `user` son respuestas a algo que acaba de hacer el usuario
(volumen, captura): se ven siempre.
"""
import re

TAB_CATS = frozenset({"github", "agent", "mail", "call", "system", "user"})

_AGENT = re.compile(r"\b(claude|codex|opencode|gemini|aider|cursor|copilot|goose|crush)\b")
_MAIL = re.compile(r"\b(mail|e-?mail|correo|gmail|thunderbird|betterbird|evolution|geary|kmail|mailspring|"
                   r"outlook|proton ?mail)\b")
_CALL = re.compile(r"\b(llamada|llamando|te llama|call|calling|ringing|zoom|meet\.google|google meet|"
                   r"reuni[oó]n|meeting)\b")
_SYSTEM = re.compile(r"\b(networkmanager|network|red|wi-?fi|bluetooth|bluedevil|upower|battery|bater[ií]a|"
                     r"power|energ[ií]a|devices?|dispositivos?|kdeconnect|udisks?|disks?|solid|kded|usb)\b")


def notif_cat(n):
    """Categoría de una notificación del escritorio (o None si no se muestra con la isla escondida)."""
    text = " ".join(str(n.get(k) or "") for k in ("app", "desktop", "summary", "body")).lower()
    app = " ".join(str(n.get(k) or "") for k in ("app", "desktop")).lower()
    if _AGENT.search(app):
        return "agent"
    if n.get("ms") == "outlook" or _MAIL.search(text):
        return "mail"
    if _CALL.search(text):
        return "call"
    if "github" in text:
        return "github"
    if n.get("urgent") or _SYSTEM.search(app):
        return "system"
    return None


def tab_shows(ev):
    """¿Este aviso se deja ver aunque la isla esté escondida en la pestaña?"""
    return bool(ev) and ev.get("cat") in TAB_CATS
