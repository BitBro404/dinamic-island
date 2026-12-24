use isla_dinamica::bench::{cpu_ticks, rss_pages};

/// `/proc/<pid>/stat` con ` comm ` entre paréntesis: los campos útiles empiezan después de `)`.
#[test]
fn lee_ticks_y_rss_de_proc_stat() {
    let campos = (1..=30)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let stat = format!("2546 (isla-dinamica) S {campos}");
    assert_eq!(cpu_ticks(&stat), 11 + 12); // utime + stime
    assert_eq!(rss_pages(&stat), 21); // rss, en páginas de 4 KiB
}
