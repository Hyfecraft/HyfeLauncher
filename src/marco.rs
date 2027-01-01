//! Esquinas redondas limpias en Windows 10 y 11.
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::LazyLock;

#[link(name = "dwmapi")]
extern "system" { fn DwmSetWindowAttribute(h: isize, atributo: u32, valor: *const u32, n: u32) -> i32; }
#[link(name = "user32")]
extern "system" { fn SetWindowPos(h: isize, tras: isize, x: i32, y: i32, w: i32, z: i32, f: u32) -> i32; }
#[repr(C)]
struct Version { n: u32, mayor: u32, menor: u32, compilacion: u32, plataforma: u32, texto: [u16; 128] }
#[link(name = "ntdll")]
extern "system" { fn RtlGetVersion(v: *mut Version) -> i32; }

static ONCE: LazyLock<bool> = LazyLock::new(|| unsafe {
    let mut v: Version = std::mem::zeroed();
    v.n = std::mem::size_of::<Version>() as u32;
    RtlGetVersion(&mut v) == 0 && v.compilacion >= 22000
});
/// Windows 11 redondea a 8; en Windows 10 lo dibujamos nosotros.
pub fn esquina(win: &Window) -> f32 { if win.is_maximized() { 0. } else if *ONCE { 8. } else { 14. } }

pub fn preparar(win: &Window, principal: bool) {
    let Ok(RawWindowHandle::Win32(h)) = HasWindowHandle::window_handle(win).map(|h| h.as_raw()) else { return };
    let h = h.hwnd.get();
    if principal { crate::bandeja::apuntar(h); }
    // 11: que redondee el sistema (33 = esquinas, 2 = redondas).
    // 10: fuera el marco del sistema (2 = marco, 1 = nunca), que deja una linea y una sombra cuadradas tras las esquinas.
    let (a, v) = if *ONCE { (33, 2u32) } else { (2, 1u32) };
    unsafe {
        DwmSetWindowAttribute(h, a, &v, 4);
        SetWindowPos(h, 0, 0, 0, 0, 0, 0x37);
    }
}
