"""Interruptores de los avisos para desarrollo que no tienen página propia."""
from .registry import feature

feature("agent_wait", "Agente esperando",
        "Burbuja y aviso cuando Claude termina o te pregunta algo (Codex: solo al terminar). Clic: va a su ventana")
feature("ci", "CI en vivo",
        "Checks de GitHub de la rama actual de tus proyectos; si falla, avisa con el paso que falló")
feature("long_cmd", "Comando largo",
        "Añade una línea a ~/.bashrc (al apagarla la quita). Avisa al terminar órdenes de más de 30 s, "
        "en terminales nuevas")
