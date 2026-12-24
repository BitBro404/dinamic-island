//! Lectura de contadores de `/proc/<pid>/stat` para medir CPU y RAM.

fn despues_del_comando(stat: &str) -> &str {
    let fin = stat.rfind(')').expect("stat sin comando entre paréntesis");
    &stat[fin + 1..]
}

/// utime + stime, en ticks de USER_HZ (normalmente 100).
pub fn cpu_ticks(stat: &str) -> u64 {
    let f = despues_del_comando(stat);
    let mut campos = f.split_whitespace();
    let utime = campos.nth(11).expect("stat sin utime");
    let stime = campos.next().expect("stat sin stime");
    utime.parse::<u64>().expect("utime no numérico")
        + stime.parse::<u64>().expect("stime no numérico")
}

/// RSS en páginas; multiplicalo por el tamaño de página para obtener KiB.
pub fn rss_pages(stat: &str) -> u64 {
    let campo = despues_del_comando(stat)
        .split_whitespace()
        .nth(21)
        .expect("stat sin rss");
    campo.parse::<u64>().expect("rss no numérico")
}
