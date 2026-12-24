//! Captura de una pantalla completa.

use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
use gtk::glib::Bytes;
use windows::Win32::Graphics::Gdi::*;

/// «x,y WxH» → (x, y, ancho, alto).
pub fn parse_geom(geom: &str) -> Option<(i32, i32, i32, i32)> {
    let (at, size) = geom.split_once(' ')?;
    let ((x, y), (w, h)) = (at.split_once(',')?, size.split_once('x')?);
    Some((x.parse().ok()?, y.parse().ok()?, w.parse().ok().filter(|w| *w > 0)?, h.parse().ok().filter(|h| *h > 0)?))
}

pub fn grab(geom: &str) -> Option<Pixbuf> {
    let (x, y, w, h) = parse_geom(geom)?;
    let mut raw = vec![0u8; w as usize * h as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // negativo: de arriba abajo
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let ok = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(memory, old);
        let lines = GetDIBits(memory, bitmap, 0, h as u32, Some(raw.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        copied && lines == h
    };
    for p in raw.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // Windows da BGR sin transparencia
        p[3] = 255;
    }
    ok.then(|| Pixbuf::from_bytes(&Bytes::from_owned(raw), Colorspace::Rgb, true, 8, w, h, w * 4))
}
