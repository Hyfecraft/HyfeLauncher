//! Icono junto al reloj: el launcher se guarda ahi al minimizar o cerrar. Vive en su propio hilo con una ventana oculta.
use crate::estado::{self, d, Puerta};
use std::sync::{atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst}, OnceLock};
use windows::{core::{w, HSTRING, PCWSTR}, Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::{Shell::*, WindowsAndMessaging::*}}};

/// Las pruebas usan otra clase para no hablar con el launcher de verdad.
const CLASE: PCWSTR = if cfg!(feature = "captura") { w!("HyfeLauncher.Prueba") } else { w!("HyfeLauncher.Bandeja") };
const RATON: u32 = WM_APP + 1;
const MOSTRAR: u32 = WM_APP + 2;
/// La manda el instalador para poder cambiar el .exe.
const CERRAR: u32 = WM_APP + 3;
const AVISO_PULSADO: u32 = WM_USER + 5;
/// Ventana principal, y la oculta que recibe los clics del icono.
static VENTANA: AtomicIsize = AtomicIsize::new(0);
static OYENTE: AtomicIsize = AtomicIsize::new(0);
static PUESTO: AtomicBool = AtomicBool::new(false);
static OCULTA: AtomicBool = AtomicBool::new(false);
static EXPLORADOR: OnceLock<u32> = OnceLock::new();

fn ventana() -> HWND { HWND(VENTANA.load(SeqCst) as _) }
fn oyente() -> HWND { HWND(OYENTE.load(SeqCst) as _) }
pub fn oculta() -> bool { OCULTA.load(SeqCst) }

/// Si ya hay un launcher abierto (quiza guardado junto al reloj), lo muestra. true: este sobra.
pub fn ya_abierto() -> bool { unsafe {
    let Ok(h) = FindWindowW(CLASE, None) else { return false };
    let mut p = 0;
    GetWindowThreadProcessId(h, Some(&mut p));
    let _ = AllowSetForegroundWindow(p);
    PostMessageW(Some(h), MOSTRAR, WPARAM(0), LPARAM(0)).is_ok()
} }

pub fn empezar() { std::thread::spawn(|| unsafe {
    let Ok(m) = GetModuleHandleW(None) else { return };
    let _ = EXPLORADOR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(oir), hInstance: m.into(), lpszClassName: CLASE, ..Default::default() });
    let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, CLASE, w!("HyfeLauncher"), WS_POPUP, 0, 0, 0, 0, None, None, Some(m.into()), None) else { return };
    OYENTE.store(h.0 as _, SeqCst);
    poner();
    let mut g = MSG::default();
    while GetMessageW(&mut g, None, 0, 0).as_bool() { let _ = TranslateMessage(&g); DispatchMessageW(&g); }
}); }

/// Apunta la ventana principal y le pone el logo directamente, sin pasar por la memoria de iconos de Windows.
pub fn apuntar(h: isize) { unsafe {
    VENTANA.store(h, SeqCst);
    for (t, a) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        if let Some(i) = logo(GetSystemMetrics(a)) { let _ = PostMessageW(Some(ventana()), WM_SETICON, WPARAM(t as _), LPARAM(i.0 as _)); }
    }
} }
unsafe fn logo(n: i32) -> Option<HICON> {
    LoadImageW(Some(GetModuleHandleW(None).ok()?.into()), PCWSTR(1 as _), IMAGE_ICON, n, n, LR_SHARED).ok().map(|h| HICON(h.0))
}

fn datos() -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: oyente(), uID: 1, ..Default::default() } }
fn copiar<const N: usize>(t: &str) -> [u16; N] { let mut o = [0; N]; for (a, b) in o[..N - 1].iter_mut().zip(t.encode_utf16()) { *a = b; } o }
unsafe fn poner() {
    let mut n = datos();
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = RATON;
    n.hIcon = logo(GetSystemMetrics(SM_CXSMICON)).unwrap_or_default();
    n.szTip = copiar("HyfeLauncher");
    PUESTO.store(Shell_NotifyIconW(NIM_ADD, &n).as_bool(), SeqCst);
}
pub fn quitar() { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &datos()); } }
pub fn avisar(titulo: &str, texto: &str) { unsafe {
    let mut n = datos();
    n.uFlags = NIF_INFO;
    n.szInfoTitle = copiar(titulo);
    n.szInfo = copiar(texto);
    n.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND;
    n.hBalloonIcon = logo(GetSystemMetrics(SM_CXICON)).unwrap_or_default();
    let _ = Shell_NotifyIconW(NIM_MODIFY, &n);
} }

/// Guarda la ventana junto al reloj. false: no hay icono y se quedaria perdida, asi que no se toca.
pub fn guardar() -> bool {
    if !PUESTO.load(SeqCst) || VENTANA.load(SeqCst) == 0 { return false }
    OCULTA.store(true, SeqCst);
    unsafe { let _ = ShowWindowAsync(ventana(), SW_HIDE); }
    true
}
/// La trae delante de todo, este guardada, minimizada o detras de otra.
pub fn mostrar() { if VENTANA.load(SeqCst) != 0 { unsafe {
    let h = ventana();
    let _ = ShowWindowAsync(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
    OCULTA.store(false, SeqCst);
    // Windows no deja robar el foco desde segundo plano: ponerla un instante "siempre encima" la sube igualmente
    for z in [HWND_TOPMOST, HWND_NOTOPMOST] { let _ = SetWindowPos(h, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS | SWP_SHOWWINDOW); }
    let _ = SetForegroundWindow(h);
} } }

unsafe fn menu(h: HWND) {
    let (jugar, nueva) = { let g = d(); (g.puerta == Puerta::Abierta && g.tarea.is_none(), g.nueva.as_ref().filter(|_| g.tarea.is_none()).map(|m| m.lanzador.version.clone())) };
    let Ok(m) = CreatePopupMenu() else { return };
    let mas = |i: usize, t: &str| { let _ = AppendMenuW(m, MF_STRING, i, &HSTRING::from(t)); };
    mas(1, "Abrir HyfeLauncher");
    if jugar { mas(2, "Jugar"); }
    if let Some(v) = nueva { mas(3, &format!("Actualizar a la {v}")); }
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
    mas(4, "Salir");
    let _ = SetMenuDefaultItem(m, 1, 0);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(h); // si no, el menu no se cierra al pulsar fuera
    let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, h, None).0;
    let _ = DestroyMenu(m);
    match r { 1 => mostrar(), 2 => estado::jugar(None), 3 => estado::actualizar(), 4 => d().cerrar = true, _ => {} }
}
unsafe extern "system" fn oir(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        RATON => match l.0 as u32 { WM_LBUTTONUP | AVISO_PULSADO => mostrar(), WM_RBUTTONUP => menu(h), _ => {} },
        MOSTRAR => mostrar(),
        CERRAR => d().cerrar = true,
        _ if Some(&m) == EXPLORADOR.get() => poner(), // el Explorador se reinicio y perdio los iconos
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

/// Para las pruebas: pulsa el icono como lo haria el raton y dice si Windows lo tiene puesto.
#[cfg(feature = "captura")]
pub fn pulsar() { unsafe { let _ = PostMessageW(Some(oyente()), RATON, WPARAM(1), LPARAM(WM_LBUTTONUP as _)); } }
#[cfg(feature = "captura")]
pub fn puesto() -> bool { unsafe { Shell_NotifyIconGetRect(&NOTIFYICONIDENTIFIER { cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: oyente(), uID: 1, ..Default::default() }).is_ok() } }
#[cfg(feature = "captura")]
pub fn se_ve() -> bool { unsafe { IsWindowVisible(ventana()).as_bool() && !IsIconic(ventana()).as_bool() } }
