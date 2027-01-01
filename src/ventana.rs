//! Ventana de inicio de sesion de Microsoft. Es este mismo .exe abierto con --entrar <direccion>:
//! va en un proceso aparte porque el navegador integrado necesita su propio bucle de eventos.
//! Al terminar escribe por la salida lo que devuelve Microsoft y se cierra. La contraseña solo la ve Microsoft.
use std::{io::Read, process::exit};
use tao::{dpi::LogicalSize, event::{Event, WindowEvent}, event_loop::{ControlFlow, EventLoopBuilder}, platform::windows::IconExtWindows, window::{Icon, WindowBuilder}};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

/// Direccion de retorno de Microsoft para programas de escritorio; tiene que estar en la app de Azure.
pub const RETORNO: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
/// No hay WebView2 en este Windows: se usa el codigo en el navegador.
pub const SIN_NAVEGADOR: i32 = 3;

enum Aviso { Fin(String), Sitio(String) }

pub fn abrir(url: &str) -> ! {
    if wry::webview_version().is_err() || !url.starts_with("https://") { exit(SIN_NAVEGADOR) }
    // Si se cierra el launcher, esta ventana se cierra con el
    std::thread::spawn(|| { let _ = std::io::stdin().read(&mut [0]); exit(0) });
    let bucle = EventLoopBuilder::<Aviso>::with_user_event().build();
    let icono = Icon::from_resource(1, None).ok();
    let Ok(v) = WindowBuilder::new().with_title("Entrar con Microsoft").with_inner_size(LogicalSize::new(480., 640.)).with_min_inner_size(LogicalSize::new(400., 520.)).with_window_icon(icono).build(&bucle) else { exit(SIN_NAVEGADOR) };
    if let Some(m) = v.current_monitor() {
        let (a, b, p) = (m.size(), v.outer_size(), m.position());
        v.set_outer_position(tao::dpi::PhysicalPosition::new(p.x + (a.width as i32 - b.width as i32) / 2, p.y + (a.height as i32 - b.height as i32) / 2));
    }
    // Sin rastro: cada vez se empieza de cero, para que en un PC compartido no quede la cuenta de otro
    let mut ctx = WebContext::new(Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("HyfeLauncher/web")));
    let (nav, carga) = (bucle.create_proxy(), bucle.create_proxy());
    let web = WebViewBuilder::new_with_web_context(&mut ctx).with_incognito(true).with_devtools(false).with_url(url)
        .with_navigation_handler(move |u| {
            if u.strip_prefix(RETORNO).is_some_and(|r| r.is_empty() || r.starts_with(['?', '#'])) { let _ = nav.send_event(Aviso::Fin(u)); return false; }
            u.starts_with("https://") || u.starts_with("about:")
        })
        .with_new_window_req_handler(|u, _| { if u.starts_with("https://") { let _ = open::that_detached(u); } NewWindowResponse::Deny })
        .with_on_page_load_handler(move |_, u| { let _ = carga.send_event(Aviso::Sitio(u)); })
        .build(&v);
    let Ok(web) = web else { exit(SIN_NAVEGADOR) };
    v.set_focus();
    bucle.run(move |ev, _, flujo| {
        let _ = &web;
        *flujo = ControlFlow::Wait;
        match ev {
            Event::UserEvent(Aviso::Fin(u)) => { println!("{u}"); exit(0) }
            // El sitio real va en el titulo: asi se ve que la pagina es de Microsoft
            Event::UserEvent(Aviso::Sitio(u)) => if let Some(s) = u.strip_prefix("https://").and_then(|r| r.split(['/', '?']).next()) { v.set_title(&format!("Entrar con Microsoft  ·  {s}")) },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => exit(0),
            _ => {}
        }
    })
}
