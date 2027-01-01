#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod bandeja;
mod core;
mod cuenta;
mod estado;
mod estudio;
mod fondo;
mod icono; mod marco;
mod modelo;
mod musica;
mod nube;
mod r3d;
mod servidor;
mod ventana;

use estado::{d, Modo, Puerta, Subida};
use estudio::{Cuadro, Estudio, Pedido};
use gpui_kit::{base::{Switch, SwitchThumb, SwitchTrack}, component::{Theme, ThemeMode}, prelude::*, *};
use modelo::{Ranura, CATALOGO};
use std::{borrow::Cow, sync::Arc, time::{Duration, Instant}};

// ------------------------------------------------------------------ recursos
struct Recursos;
macro_rules! iconos { ($($n:literal)*) => { &[$(($n, include_bytes!(concat!("../iconos/", $n, ".svg")) as &[u8])),*] } }
const ICONOS: &[(&str, &[u8])] = iconos!("feather" "crown" "ribbon" "glasses" "backpack" "flag" "paw-print" "orbit" "tag" "keyboard" "play" "chevron-down" "minus" "x" "settings" "users" "star" "check" "folder-open" "message-circle" "shopping-bag" "arrow-up-right" "rotate-ccw" "user" "log-out" "memory-stick" "server" "lock");
impl AssetSource for Recursos {
    fn load(&self, p: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match ICONOS.iter().find(|(n, _)| *n == p) { Some((_, b)) => Ok(Some(Cow::Borrowed(*b))), None => gpui_kit::assets::Assets.load(p) }
    }
    fn list(&self, p: &str) -> gpui_kit::Result<Vec<SharedString>> { gpui_kit::assets::Assets.list(p) }
}

// ------------------------------------------------------------------ colores
fn tinta() -> Hsla { rgb(0xf6f2ee).into() }
fn suave() -> Hsla { rgb(0xaaa3a4).into() }
fn blanco(a: f32) -> Hsla { gpui_kit::white().opacity(a) }
fn cristal() -> Hsla { rgba(0x14131abf).into() }
fn oro() -> Hsla { rgb(0xffc857).into() }
fn rojo() -> Hsla { rgb(0xff6b6b).into() }
fn icono(n: &'static str, t: f32, c: Hsla) -> Svg { svg().path(n).size(px(t)).flex_none().text_color(c) }
fn miles(n: u64) -> String { let s = n.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push('\u{a0}'); } o.push(c); } o }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pagina { Inicio, Personalizar, Comunidad, Ajustes }
#[derive(Clone, Copy, PartialEq)]
enum Menu { Version, Destino, Memoria, Cuenta }

const MARGEN: f32 = 16.;
const PANEL: f32 = 176.;

struct App_ {
    pagina: Pagina,
    vuelta: usize,
    menu: Option<Menu>,
    cerrado: Option<(Menu, Instant)>,
    ranura: Ranura,
    lista: ScrollHandle,
    estudio: Arc<Estudio>,
    cuadro: Option<Cuadro>,
    pedido: bool,
    ultimo: Instant,
    cielo: Arc<RenderImage>,
    logo: Arc<RenderImage>,
    inicio: Instant,
    antes: Instant,
    giro: f32,
    meta: f32,
    arrastre: Option<f32>,
    cabeza: [f32; 2],
    raton: [f32; 2],
    saludo: f32,
    saluda_hasta: f32,
    /// Camara: centro x del personaje (0..1 de la ventana), alto y centro en unidades.
    cam: [f32; 3],
    ms: f32,
    cuadros: u32,
    oferta: Option<AnyWindowHandle>,
}

impl App_ {
    fn nueva(win: &mut Window, cx: &mut Context<Self>) -> Self {
        marco::preparar(win, true);
        win.on_window_should_close(cx, |_, cx| { cerrar(cx); false });
        // Minimizar al jugar y volver al cerrar el juego
        cx.spawn_in(win, async move |yo, cx| {
            let mut antes = false;
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                if d().cerrar { let _ = yo.update_in(cx, |_, _, cx| salir(cx)); return; }
                let m = d().ventana.take();
                let ahora = bandeja::oculta();
                let r = yo.update_in(cx, |yo, win, cx| {
                    match m { Some(true) => minimizar(win), Some(false) => bandeja::mostrar(), None => {} }
                    // Guardada no se dibuja nada; al volver hay que pedir el primer dibujo
                    if antes && !ahora { yo.antes = Instant::now(); cx.notify(); }
                    if yo.oferta.is_some_and(|o| !cx.windows().contains(&o)) { yo.oferta = None; }
                    if yo.oferta.is_none() && d().toca_ofrecer() { yo.ofrecer(cx); }
                });
                if r.is_err() { return; }
                antes = ahora;
            }
        }).detach();
        let e = Self {
            pagina: Pagina::Inicio, vuelta: 0, menu: None, cerrado: None, ranura: Ranura::Alas, lista: ScrollHandle::new(), estudio: Estudio::abrir(), cuadro: None, pedido: false, ultimo: Instant::now(),
            cielo: fondo::nebulosa(), logo: estado::de_png(include_bytes!("../recursos/logo.png"), 144), inicio: Instant::now(), antes: Instant::now(),
            giro: -20., meta: -20., arrastre: None, cabeza: [0.; 2], raton: [0.5; 2], saludo: 0., saluda_hasta: 4.2, cam: camara(Pagina::Comunidad, [-8., 8., 33.], 1120., 680.), ms: 0., cuadros: 0, oferta: None,
        };
        estado::pedir_fotos(e.ranura);
        e
    }

    /// Abre la ventanita de version nueva en la esquina de abajo a la derecha.
    fn ofrecer(&mut self, cx: &mut Context<Self>) {
        let (w, h) = (px(392.), px(170.));
        let Some(v) = cx.primary_display().map(|p| p.visible_bounds()) else { return };
        let op = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(v.right() - w - px(16.), v.bottom() - h - px(16.)), size(w, h)))),
            titlebar: None, kind: WindowKind::PopUp, focus: false, is_resizable: false, window_background: WindowBackgroundAppearance::Transparent, ..Default::default()
        };
        let logo = self.logo.clone();
        let t = open_window(op, cx, move |win, cx| cx.new(|cx| Oferta::nueva(logo, win, cx)));
        cx.spawn(async move |yo, cx| {
            let r = t.await;
            let _ = yo.update(cx, |yo, _| match r { Ok((w, _)) => yo.oferta = Some(w), Err(_) => estado::mas_tarde() });
        }).detach();
        // Hasta que la ventana exista, que no se abra otra
        self.oferta = Some(cx.windows()[0]);
    }

    fn ir(&mut self, p: Pagina, cx: &mut Context<Self>) {
        self.menu = None;
        if p != self.pagina {
            // Cada aviso se queda en su pagina
            { let mut g = d(); g.aviso_ropa = None; if self.pagina == Pagina::Inicio { g.aviso = None; } }
            self.pagina = p;
            self.vuelta += 1;
            self.meta = if p == Pagina::Personalizar && self.ranura.de_espaldas() { 156. } else { -20. };
        }
        cx.notify();
    }
    fn abrir_ranura(&mut self, r: Ranura, cx: &mut Context<Self>) {
        d().aviso_ropa = None;
        self.ranura = r;
        self.vuelta += 1;
        self.meta = if r.de_espaldas() { 156. } else { -20. };
        self.lista = ScrollHandle::new();
        estado::pedir_fotos(r);
        cx.notify();
    }

    /// Avanza el movimiento y pide el siguiente dibujo del personaje.
    fn mover(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let dt = self.antes.elapsed().as_secs_f32().min(0.1);
        self.antes = Instant::now();
        let quieto = cx.reduce_motion();
        let t = if quieto { 1. } else { self.inicio.elapsed().as_secs_f32() };
        let k = |v: f32| if quieto { 1. } else { 1. - (-dt * v).exp() };
        let dif = (self.meta - self.giro + 180.).rem_euclid(360.) - 180.;
        self.giro += if self.arrastre.is_some() { self.meta - self.giro } else { dif * k(6.) };
        let v = win.viewport_size();
        let (w, h) = (f32::from(v.width), f32::from(v.height));
        let (puerta_abierta, medida) = { let g = d(); (g.puerta == Puerta::Abierta, g.medida[(self.meta.to_radians().cos() < 0.) as usize]) };
        let c = camara(if puerta_abierta { self.pagina } else { Pagina::Comunidad }, medida, w, h);
        for i in 0..3 { self.cam[i] += (c[i] - self.cam[i]) * k(7.); }
        self.saludo += ((t < self.saluda_hasta && t > 0.7 && !quieto) as u8 as f32 - self.saludo) * k(7.);
        // La cabeza sigue al raton cuando mira de frente
        let frente = (self.giro.to_radians()).cos() > 0.2;
        let m = if frente { [(self.raton[0] - self.cam[0]) * 62. - self.giro * 0.35, (0.3 - self.raton[1]) * 34.] } else { [0.; 2] };
        for i in 0..2 { self.cabeza[i] += (m[i].clamp(-48., 48.) - self.cabeza[i]) * k(5.); }
        if let Some(c) = self.estudio.recoger() {
            self.ms = c.ms;
            if let Some(v) = self.cuadro.replace(c) { let _ = win.drop_image(v.nitido); if let Some(c) = v.cristal { let _ = win.drop_image(c); } }
            self.pedido = false;
        }
        // 60 dibujos por segundo como mucho; menos si la ventana no esta delante
        if !self.pedido && self.ultimo.elapsed().as_millis() >= if win.is_window_active() { 14 } else { 45 } {
            self.ultimo = Instant::now();
            let f = win.scale_factor().min(2.);
            let g = d();
            let d_abierta = g.puerta == Puerta::Abierta;
            self.estudio.pedir(Pedido {
                w: (w * f) as usize, h: (h * f) as usize, cam: r3d::Camara { centro: [0., self.cam[2]], alto: self.cam[1], lejos: 150., x: self.cam[0] },
                pose: modelo::Pose { giro: self.giro, cabeza: self.cabeza, saludo: self.saludo, t: t * 20. + 40. },
                skin: g.skin.clone(), puesto: g.puesto.values().cloned().collect(),
                cristal: (self.pagina == Pagina::Inicio && d_abierta).then_some((((h - PANEL - MARGEN) * f) as usize, (5. * f) as usize)),
            });
            self.pedido = true;
        }
        if !bandeja::oculta() { win.request_animation_frame(); }
    }

    /// Fondo y personaje, todo en un lienzo.
    fn escena(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (cielo, t) = (self.cielo.clone(), if cx.reduce_motion() { 1.5 } else { self.inicio.elapsed().as_secs_f32() });
        let cuadro = self.cuadro.as_ref().map(|c| (c.nitido.clone(), c.cristal.clone(), c.zona));
        let inicio = self.pagina == Pagina::Inicio && d().puerta == Puerta::Abierta;
        canvas(|_, _, _| (), move |b, _, win, _| {
            fondo::pintar(&cielo, b, t, px(marco::esquina(win)), win);
            let (w, h) = (b.size.width, b.size.height);
            let Some((im, bl, z)) = cuadro else { return };
            let caja = Bounds::new(point(w * z[0], h * z[1]), size(w * z[2], h * z[3]));
            let corte = h - px(PANEL + MARGEN);
            if let (true, Some(bl)) = (inicio, bl) {
                let _ = win.paint_image(Bounds::new(caja.origin, size(caja.size.width, corte - caja.origin.y)), caja, Corners::default(), im, 0, false);
                let bajo = Bounds::new(point(caja.origin.x, corte), size(caja.size.width, caja.bottom() - corte));
                // Solo dentro del panel de cristal
                let (de, a) = (bajo.origin.x.max(px(MARGEN + 10.)), bajo.right().min(w - px(MARGEN + 10.)));
                let _ = win.paint_image(Bounds::new(point(de, corte), size(a - de, bajo.size.height.min(px(PANEL)))), bajo, Corners::default(), bl, 0, false);
            } else { let _ = win.paint_image(caja, caja, Corners::default(), im, 0, false); }
        }).absolute().inset_0()
    }

    // -------------------------------------------------------------- barra
    fn barra(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = d();
        let (gente, nombre, cara) = (g.servidores[0].gente, g.cuenta.as_ref().map(|c| c.nombre.clone()).unwrap_or_default(), g.cara.clone());
        drop(g);
        let mut nav = div().flex().items_center().gap(px(4.));
        for (p, n) in [(Pagina::Inicio, "Inicio"), (Pagina::Personalizar, "Personalizar"), (Pagina::Comunidad, "Comunidad")] {
            let si = self.pagina == p;
            nav = nav.child(div().id(n).occlude().cursor_pointer().role(Role::Tab).h(px(38.)).px(px(17.)).rounded_full().flex().items_center().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD)
                .text_color(if si { tinta() } else { suave() }).when(si, |e| e.bg(blanco(0.13))).when(!si, |e| e.hover(|e| e.text_color(tinta()).bg(blanco(0.06))))
                .active(|e| e.bg(blanco(0.18))).on_click(cx.listener(move |yo, _, _, cx| yo.ir(p, cx))).child(n));
        }
        let boton = |id: &'static str, ic: &'static str, si: bool| div().id(id).occlude().cursor_pointer().role(Role::Button).size(px(38.)).rounded_full().flex().items_center().justify_center()
            .when(si, |e| e.bg(blanco(0.13))).hover(|e| e.bg(blanco(0.1))).active(|e| e.bg(blanco(0.18))).child(icono(ic, 18., if si { tinta() } else { suave() }));
        div().absolute().top(px(MARGEN)).left(px(MARGEN)).right(px(MARGEN)).h(px(58.)).rounded_full().bg(cristal()).border_1().border_color(blanco(0.08))
            .window_control_area(WindowControlArea::Drag).flex().items_center().pl(px(14.)).pr(px(10.)).gap(px(14.))
            .child(img(ImageSource::Render(self.logo.clone())).size(px(42.)))
            .child(div().text_size(px(21.)).font_weight(FontWeight::BOLD).mr(px(6.)).child("HyfeLauncher"))
            .child(nav)
            .child(div().flex_1())
            .child(div().id("gente").h(px(38.)).px(px(14.)).rounded_full().bg(blanco(0.07)).flex().items_center().gap(px(8.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
                .child(icono("users", 16., if matches!(gente, Some(Some(_))) { oro() } else { suave() }))
                .child(match gente { Some(Some(n)) => format!("{} en línea", miles(n)), Some(None) => "Sin conexión".into(), None => "Conectando".into() }))
            .child(boton("ajustes", "settings", self.pagina == Pagina::Ajustes).on_click(cx.listener(|yo, _, _, cx| yo.ir(Pagina::Ajustes, cx))))
            .child(div().relative()
                .child(div().id("cuenta").occlude().cursor_pointer().role(Role::Button).h(px(42.)).pl(px(12.)).pr(px(5.)).rounded_full().flex().items_center().gap(px(10.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
                    .hover(|e| e.bg(blanco(0.07))).on_click(cx.listener(|yo, _, _, cx| yo.alternar(Menu::Cuenta, cx)))
                    .child(div().max_w(px(130.)).truncate().child(nombre)).child(img(ImageSource::Render(cara)).size(px(32.)).rounded(px(7.))))
                .when(self.menu == Some(Menu::Cuenta), |e| e.child(deferred(self.menu_cuenta(cx)).with_priority(2))))
            .child(div().flex().items_center().child(boton("min", "minus", false).on_click(|_, w, _| minimizar(w))).child(boton("cerrar", "x", false).on_click(|_, _, cx| cerrar(cx))))
    }

    fn alternar(&mut self, m: Menu, cx: &mut Context<Self>) {
        // El mismo clic ya lo ha cerrado al pulsar "fuera": no se vuelve a abrir
        if self.cerrado.take().is_some_and(|(c, t)| c == m && t.elapsed().as_millis() < 600) { cx.notify(); return; }
        self.menu = if self.menu == Some(m) { None } else { Some(m) };
        cx.notify();
    }
    /// Menu que se abre bajo su pastilla, sin tapar Jugar: mismo ancho, borde izquierdo y separacion para todos.
    fn sobre(&self, m: Menu, cx: &mut Context<Self>) -> Stateful<Div> { self.flotante(m, 280., cx).top(px(50.)).left_0() }
    /// Panel flotante: se cierra al pulsar fuera.
    fn flotante(&self, m: Menu, ancho: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        div().id(("menu", m as usize)).occlude().absolute().w(px(ancho)).p(px(8.)).rounded(px(18.)).bg(rgb(0x1b1a22)).border_1().border_color(blanco(0.1))
            .shadow(vec![BoxShadow::new(px(0.), px(18.), gpui_kit::black().opacity(0.5)).blur_radius(px(40.))])
            .flex().flex_col().gap(px(2.)).on_mouse_down_out(cx.listener(move |yo, _, _, cx| { if yo.menu == Some(m) { yo.menu = None; yo.cerrado = Some((m, Instant::now())); cx.notify(); } }))
    }
    fn opcion(id: &'static str, ic: &'static str, t: impl Into<SharedString>, sub: Option<&'static str>, si: bool) -> Stateful<Div> {
        div().id(id).cursor_pointer().role(Role::MenuItem).px(px(12.)).py(px(9.)).rounded(px(11.)).flex().items_center().gap(px(11.)).hover(|e| e.bg(blanco(0.08))).active(|e| e.bg(blanco(0.13)))
            .child(icono(ic, 17., suave()))
            .child(div().flex_1().flex().flex_col().child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t.into())).children(sub.map(|s| div().text_size(px(13.)).text_color(suave()).child(s))))
            .when(si, |e| e.child(icono("check", 16., oro())))
    }
    /// Selector de memoria en una fila; con `ancho` = 1 llena el hueco.
    fn memorias(id: &'static str, ram: u32, ancho: f32, cx: &mut Context<Self>) -> Div {
        div().p(px(4.)).rounded_full().bg(blanco(0.07)).flex().children([2048u32, 3072, 4096, 6144, 8192].map(|m| {
            let si = ram == m;
            div().id((id, m as usize)).cursor_pointer().role(Role::RadioButton).h(px(32.)).px(px(10.)).rounded_full().flex().items_center().justify_center().when(ancho > 0., |e| e.flex_1()).text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD)
                .when(si, |e| e.bg(tinta()).text_color(rgb(0x16131a))).when(!si, |e| e.text_color(suave()).hover(|e| e.text_color(tinta()).bg(blanco(0.08))))
                .on_click(cx.listener(move |yo, _, _, cx| { estado::ajustar(|a| a.ram_mb = m); yo.menu = None; cx.notify(); })).child(if ancho > 0. { format!("{}", m / 1024) } else { format!("{} GB", m / 1024) })
        }))
    }
    fn menu_cuenta(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = d();
        let (nombre, n) = (g.cuenta.as_ref().map(|c| c.nombre.clone()).unwrap_or_default(), g.tuyos.len());
        drop(g);
        self.flotante(Menu::Cuenta, 280., cx).top(px(54.)).right(px(0.))
            .child(div().px(px(12.)).pt(px(8.)).pb(px(10.)).flex().flex_col().gap(px(2.)).child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(nombre))
                .child(div().text_size(px(13.5)).text_color(suave()).child(match n { 0 => "Todavía no tienes cosméticos".into(), 1 => "Tienes 1 cosmético".into(), n => format!("Tienes {n} cosméticos") })))
            .child(Self::opcion("mios", "crown", "Mis cosméticos", None, false).on_click(cx.listener(|yo, _, _, cx| { estado::refrescar(); yo.ir(Pagina::Personalizar, cx); })))
            .child(Self::opcion("salir", "log-out", "Cerrar sesión", None, false).on_click(cx.listener(|yo, _, _, cx| { estado::salir(); yo.menu = None; yo.pagina = Pagina::Inicio; cx.notify(); })))
    }

    // -------------------------------------------------------------- entrada
    /// Lo primero que se ve: comprobar, actualizar y entrar con Microsoft.
    fn puerta(&self, p: Puerta) -> impl IntoElement {
        let g = d();
        let (aviso, codigo, espera) = (g.aviso.clone(), g.codigo.clone(), g.tarea.clone());
        drop(g);
        let boton = |id: &'static str, ic: &'static str| div().id(id).occlude().cursor_pointer().role(Role::Button).size(px(38.)).rounded_full().flex().items_center().justify_center().hover(|e| e.bg(blanco(0.12))).active(|e| e.bg(blanco(0.2))).child(icono(ic, 18., suave()));
        let (titulo, texto) = match p {
            Puerta::Buscando => ("Un momento", "Buscando la última versión."),
            Puerta::Sesion => ("Un momento", "Comprobando tu cuenta."),
            _ if codigo.is_some() => ("Confirma en el navegador", "Escribe este código en la página de Microsoft que se acaba de abrir."),
            _ => ("Entra para jugar", "Usa la cuenta de Microsoft con la que compraste Minecraft Java. Tus cosméticos van con ella."),
        };
        let libre = p == Puerta::Entrar && espera.is_none();
        div().absolute().inset_0()
            .child(div().absolute().top_0().left_0().right_0().h(px(74.)).window_control_area(WindowControlArea::Drag))
            .child(div().absolute().top(px(MARGEN + 8.)).left(px(48.)).flex().items_center().gap(px(12.)).child(img(ImageSource::Render(self.logo.clone())).size(px(46.))).child(div().text_size(px(23.)).font_weight(FontWeight::BOLD).child("HyfeLauncher")))
            .child(div().absolute().top(px(MARGEN)).right(px(MARGEN)).flex().child(boton("min", "minus").on_click(|_, w, _| minimizar(w))).child(boton("cerrar", "x").on_click(|_, _, cx| cerrar(cx))))
            .child(div().absolute().left(px(48.)).top_0().bottom_0().w(px(450.)).flex().flex_col().justify_center().gap(px(14.))
                .child(div().text_size(px(48.)).line_height(px(52.)).font_weight(FontWeight::BOLD).child(titulo))
                .child(div().text_size(px(18.)).line_height(px(26.)).text_color(rgb(0xcfc8c8)).child(texto))
                .when_some(codigo, |e, (c, u)| e
                    .child(div().mt(px(6.)).text_size(px(54.)).line_height(px(60.)).font_weight(FontWeight::BOLD).text_color(oro()).child(c.clone()))
                    .child(div().flex().gap(px(10.))
                        .child(div().id("copiar").cursor_pointer().role(Role::Button).h(px(44.)).px(px(20.)).rounded_full().bg(blanco(0.12)).hover(|e| e.bg(blanco(0.2))).flex().items_center().text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(c.clone()))).child("Copiar código"))
                        .child(div().id("abrir").cursor_pointer().role(Role::Button).h(px(44.)).px(px(20.)).rounded_full().bg(blanco(0.12)).hover(|e| e.bg(blanco(0.2))).flex().items_center().text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD).on_click(move |_, _, _| if u.starts_with("https://") { estado::abrir(&u) }).child("Abrir la página"))))
                .when(libre, |e| e.child(div().id("entrar-ms").mt(px(10.)).cursor_pointer().role(Role::Button).h(px(64.)).w(px(330.)).rounded_full().bg(gpui_kit::white()).hover(|e| e.bg(rgb(0xffe9c4))).active(|e| e.bg(rgb(0xffd68a))).flex().items_center().justify_center().gap(px(14.))
                    .text_size(px(21.)).font_weight(FontWeight::BOLD).text_color(rgb(0x0f0d13)).on_click(|_, _, _| estado::entrar())
                    .child(div().w(px(23.)).flex().flex_wrap().gap(px(2.)).children([0xf25022, 0x7fba00, 0x00a4ef, 0xffb900].map(|c| div().size(px(10.)).bg(rgb(c)))))
                    .child("Entrar con Microsoft")))
                .children(espera.map(|t| div().text_size(px(15.5)).text_color(suave()).child(t.0)))
                .children(aviso.map(|(t, mal)| div().text_size(px(16.)).line_height(px(23.)).text_color(if mal { rojo() } else { suave() }).child(t))))
            .child(div().absolute().left(px(48.)).bottom(px(26.)).text_size(px(13.5)).text_color(suave()).child(format!("Versión {}", env!("CARGO_PKG_VERSION"))))
    }

    // -------------------------------------------------------------- inicio
    fn pastilla(&self, m: Menu, id: &'static str, k: &'static str, v: impl Into<SharedString>, cx: &mut Context<Self>) -> Div {
        let si = self.menu == Some(m);
        div().relative().child(div().id(id).cursor_pointer().role(Role::Button).h(px(42.)).pl(px(17.)).pr(px(14.)).rounded_full().bg(rgba(0x14131a99)).border_1().border_color(blanco(if si { 0.2 } else { 0.07 }))
            .flex().items_center().gap(px(8.)).text_size(px(15.)).hover(|e| e.bg(rgba(0x26242ecc))).on_click(cx.listener(move |yo, _, _, cx| yo.alternar(m, cx)))
            .child(div().text_color(suave()).font_weight(FontWeight::MEDIUM).child(k)).child(div().font_weight(FontWeight::SEMIBOLD).child(v.into())).child(icono("chevron-down", 15., suave())))
    }

    fn inicio_(&self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alto = f32::from(win.viewport_size().height);
        let g = d();
        let modo = g.modo();
        let (tarea, aviso) = (g.tarea.clone(), g.aviso.clone());
        let (directo, ram) = (g.aj.directo, g.aj.ram_mb);
        drop(g);
        let (texto, pct) = match &tarea { Some((_, p)) if *p >= 100. => ("Jugando".to_string(), 1.), Some((_, p)) => (if *p > 0. { format!("{} %", p.round()) } else { "Un momento".into() }, *p / 100.), None => (match modo { Modo::Jugar => "Jugar", Modo::Instalar => "Instalar", }.into(), 1.) };
        let ocupado = tarea.is_some();
        let negro: Hsla = rgb(0x0f0d13).into();
        let boton = div().id("jugar").role(Role::Button).relative().w(px(268.)).h(px(86.)).rounded_full().overflow_hidden().bg(if ocupado { rgb(0xa8a2a0) } else { rgb(0xffffff) }).flex().items_center().justify_center().gap(px(18.))
            .when(!ocupado, |e| e.cursor_pointer().hover(|e| e.bg(rgb(0xffe9c4))).active(|e| e.bg(rgb(0xffd68a))).on_click(|_, _, _| estado::jugar(None)))
            .when(ocupado, |e| e.child(div().absolute().left_0().top_0().bottom_0().w(relative(pct.max(0.17))).rounded_full().bg(gpui_kit::white())))
            .when(!ocupado, |e| e.child(triangulo(24., negro)))
            .child(div().relative().text_size(px(if texto.len() > 9 { 33. } else { 42. })).font_weight(FontWeight::BOLD).text_color(negro).child(texto));
        let linea = tarea.filter(|t| t.1 < 100.).map(|t| (t.0, false)).or(aviso);
        div().absolute().inset_0()
            .child(div().absolute().left(px(MARGEN + 8.)).bottom(px(PANEL + MARGEN + 26.)).flex().flex_col().gap(px(16.))
                .child(boton)
                .child(div().flex().gap(px(10.))
                    .child(self.pastilla(Menu::Version, "p-version", "Versión", "1.8.9", cx).when(self.menu == Some(Menu::Version), |e| e.child(deferred(self.sobre(Menu::Version, cx)
                        .child(Self::opcion("v-rev", "rotate-ccw", "Revisar instalación", Some("Repara o descarga lo que falte"), false).on_click(cx.listener(|yo, _, _, cx| { yo.menu = None; estado::revisar(); cx.notify(); })))
                        .child(Self::opcion("v-car", "folder-open", "Abrir carpeta del juego", None, false).on_click(cx.listener(|yo, _, _, cx| { yo.menu = None; estado::abrir("carpeta"); cx.notify(); })))).with_priority(2))))
                    .child(self.pastilla(Menu::Destino, "p-destino", "Al abrir", if directo { "HyfeCraft" } else { "Menú" }, cx).when(self.menu == Some(Menu::Destino), |e| e.child(deferred(self.sobre(Menu::Destino, cx)
                        .child(Self::opcion("d-si", "star", "HyfeCraft", Some("Entra directo al servidor"), directo).on_click(cx.listener(|yo, _, _, cx| { estado::ajustar(|a| a.directo = true); yo.menu = None; cx.notify(); })))
                        .child(Self::opcion("d-no", "play", "Menú principal", Some("Tú eliges dónde jugar"), !directo).on_click(cx.listener(|yo, _, _, cx| { estado::ajustar(|a| a.directo = false); yo.menu = None; cx.notify(); })))).with_priority(2))))
                    .child(self.pastilla(Menu::Memoria, "p-memoria", "Memoria", format!("{} GB", ram / 1024), cx).when(self.menu == Some(Menu::Memoria), |e| e.child(deferred(self.sobre(Menu::Memoria, cx).p(px(14.)).gap(px(10.))
                        .child(div().flex().items_center().justify_between().child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Memoria para el juego")).child(div().text_size(px(13.)).text_color(suave()).child("En GB")))
                        .child(Self::memorias("m", ram, 1., cx))
                        .child(div().text_size(px(13.)).text_color(suave()).child("Con 3 GB va perfecto."))).with_priority(2))))
                )
            )
            .when_some(linea.filter(|_| !matches!(self.menu, Some(Menu::Version | Menu::Destino | Menu::Memoria))), |e, (t, mal)| e.child(div().absolute().left(px(MARGEN + 12.)).top(px((alto - PANEL - MARGEN - 26. - 144. - 48.).max(92.))).max_w(px(440.)).text_size(px(16.)).line_height(px(22.)).font_weight(FontWeight::MEDIUM).text_color(if mal { rojo() } else { tinta() }).child(t)))
            .child(self.panel(cx))
    }

    fn panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = d();
        let filas: Vec<_> = g.servidores.iter().map(|s| (s.nombre.clone(), s.ip.clone(), s.gente)).collect();
        let (noti, ocupado, solo) = (g.noticia.clone(), g.tarea.is_some(), g.servidores.len() == 1);
        drop(g);
        div().absolute().left(px(MARGEN)).right(px(MARGEN)).bottom(px(MARGEN)).h(px(PANEL)).rounded(px(26.)).bg(rgba(0x17161e84)).border_1().border_color(blanco(0.09)).p(px(20.)).flex().gap(px(28.))
            .child(div().id("noticia").cursor_pointer().w(relative(0.47)).flex().gap(px(20.)).on_click(cx.listener(|yo, _, _, cx| { yo.ir(Pagina::Personalizar, cx); yo.abrir_ranura(Ranura::Bandana, cx); }))
                .child(div().w(px(196.)).h(px(126.)).flex_none().rounded(px(16.)).overflow_hidden().bg(blanco(0.05)).children(noti.map(|n| img(ImageSource::Render(n)).size_full().object_fit(ObjectFit::Cover).rounded(px(16.)))))
                .child(div().flex_1().min_w_0().pt(px(6.)).flex().flex_col().gap(px(6.))
                    .child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child("Ya están aquí las bandanas"))
                    .child(div().text_size(px(15.)).line_height(px(21.)).text_color(suave()).child("21 diseños, además de gorros, mochilas, alas y mascotas nuevas."))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(oro()).child("Ver las mías"))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(5.)).child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).mb(px(3.)).child("Tus servidores"))
                .children(filas.into_iter().enumerate().map(|(i, (n, ip, q))| {
                    let (n2, ip2) = (n.clone(), ip.clone());
                    div().h(px(33.)).flex().items_center().gap(px(12.)).text_size(px(15.5))
                        .child(div().flex_1().min_w_0().flex().items_center().gap(px(8.)).font_weight(FontWeight::SEMIBOLD).child(div().min_w_0().truncate().child(n)).when(i == 0, |e| e.child(icono("star", 14., oro()))))
                        .child(div().text_color(suave()).child(match q { Some(Some(1)) => "1 jugando".into(), Some(Some(n)) => format!("{} jugando", miles(n)), Some(None) => "No responde".into(), None => "…".to_string() }))
                        .child(div().id(("entrar", i)).role(Role::Button).h(px(30.)).px(px(17.)).rounded(px(10.)).bg(blanco(0.1)).flex().items_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
                            .when(ocupado, |e| e.opacity(0.45)).when(!ocupado, |e| e.cursor_pointer().hover(|e| e.bg(blanco(0.2))).active(|e| e.bg(blanco(0.28))).on_click(move |_, _, _| estado::jugar(Some((n2.clone(), ip2.clone())))))
                            .child("Entrar"))
                }))
                .when(solo, |e| e.child(div().text_size(px(14.5)).line_height(px(20.)).text_color(suave()).child("Los servidores que guardes en el juego aparecerán aquí."))))
    }

    // -------------------------------------------------------------- personalizar
    fn personalizar(&self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let g = d();
        let puesto = g.puesto.get(&self.ranura).cloned();
        let ancho = f32::from(win.viewport_size().width) * 0.44;
        let ancha = self.ranura == Ranura::Alfombrilla;
        let col = ((ancho - 44. + 10.) / if ancha { 210. } else { 128. }).floor().max(2.);
        let lado = (ancho - 44. - 10. * (col - 1.)) / col;
        let r = self.ranura;
        // Solo lo que tiene: lo bloqueado ni se enseña ni se dibuja
        let lista: Vec<_> = CATALOGO.iter().filter(|c| c.ranura == r && g.tuyos.contains(&c.id)).collect();
        let mios = lista.len();
        let faltan = lista.iter().any(|c| !g.fotos.contains_key(&(r, c.id.clone())));
        let cartas: Vec<_> = lista.into_iter().enumerate().map(|(i, c)| {
            let si = puesto.as_ref().is_some_and(|p| p.id == c.id);
            let foto = g.fotos.get(&(r, c.id.clone())).cloned();
            let c2 = c.clone();
            div().id(("carta", i)).cursor_pointer().role(Role::Button).w(px(lado)).h(px(if ancha { lado / 3. + 44. } else { lado * 0.8 + 38. })).rounded(px(16.)).border_1().border_color(if si { oro() } else { blanco(0.06) }).bg(blanco(if si { 0.11 } else { 0.045 }))
                .hover(|e| e.bg(blanco(0.12))).active(|e| e.bg(blanco(0.17))).flex().flex_col().items_center().p(px(6.)).on_click(cx.listener(move |_, _, _, cx| { estado::vestir(c2.clone()); cx.notify(); }))
                .child(div().w_full().flex_1().min_h_0().flex().items_center().justify_center().children(foto.map(|f| img(ImageSource::Render(f)).size_full().object_fit(ObjectFit::Contain))))
                .child(div().h(px(26.)).w_full().px(px(4.)).flex().items_center().justify_center().gap(px(5.)).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(tinta())
                    .child(div().min_w_0().truncate().child(c.nombre.clone())))
        }).collect();
        let aviso = g.aviso_ropa.clone();
        let marcadas: Vec<_> = Ranura::TODAS.iter().map(|r| g.puesto.contains_key(r)).collect();
        drop(g);
        if faltan { estado::pedir_fotos(r); }
        let cx: &mut Context<Self> = cx;
        div().absolute().inset_0()
            .child(div().absolute().left(px(MARGEN)).top(px(92.)).w(px(158.)).flex().flex_col().gap(px(3.)).children(Ranura::TODAS.into_iter().enumerate().map(|(i, r)| {
                let si = self.ranura == r;
                div().id(("ranura", i)).cursor_pointer().role(Role::Tab).h(px(42.)).px(px(14.)).rounded_full().flex().items_center().gap(px(11.)).text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(if si { tinta() } else { rgb(0xc9c3c3).into() }).border_1().border_color(blanco(if si { 0.16 } else { 0.05 }))
                    // Fondo casi opaco: el personaje y sus alas pasan por detras sin tapar las letras
                    .when(si, |e| e.bg(rgba(0x35323df2))).when(!si, |e| e.bg(rgba(0x0e0d13e0)).hover(|e| e.bg(rgba(0x23212af0)).text_color(tinta())))
                    .on_click(cx.listener(move |yo, _, _, cx| yo.abrir_ranura(r, cx)))
                    .child(icono(r.icono(), 17., if si { tinta() } else { suave() })).child(div().flex_1().child(r.nombre())).when(marcadas[i], |e| e.child(div().size(px(6.)).rounded_full().bg(oro())))
            })))
            .child(div().absolute().right(px(MARGEN)).top(px(90.)).bottom(px(MARGEN)).w(px(ancho)).rounded(px(26.)).bg(cristal()).border_1().border_color(blanco(0.08)).flex().flex_col()
                .child(div().px(px(22.)).pt(px(18.)).pb(px(12.)).flex().items_center().gap(px(12.))
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(r.nombre()))
                        .child(div().text_size(px(14.5)).truncate().text_color(aviso.as_ref().map_or(suave(), |_| rojo())).child(aviso.unwrap_or_else(|| puesto.as_ref().map_or(if mios == 0 { "Nada por ahora".to_string() } else { format!("Tienes {mios}") }, |p| format!("Llevas {}", p.nombre))))))
                    .when_some(puesto, |e, p| e.child(div().id("quitar").cursor_pointer().role(Role::Button).h(px(34.)).px(px(16.)).rounded_full().bg(blanco(0.09)).hover(|e| e.bg(blanco(0.18))).flex().items_center().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |_, _, _, cx| { estado::vestir(p.clone()); cx.notify(); })).child("Quitar"))))
                .when(mios == 0, |e| e.child(div().flex_1().flex().flex_col().items_center().justify_center().gap(px(8.)).pb(px(70.)).px(px(40.)).text_center()
                    .child(icono(r.icono(), 40., blanco(0.22)))
                    .child(div().mt(px(8.)).text_size(px(19.)).font_weight(FontWeight::BOLD).child("Todavía no tienes nada aquí"))
                    .child(div().text_size(px(15.)).line_height(px(21.)).text_color(suave()).child("Los cosméticos se consiguen en eventos y sorteos de HyfeCraft."))))
                .when(mios > 0, |e| e.child(div().id(("lista", r as usize)).flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.lista).px(px(20.)).pb(px(20.)).child(div().flex().flex_wrap().gap(px(10.)).children(cartas)))))
    }

    // -------------------------------------------------------------- comunidad y ajustes
    fn columna(titulo: &'static str) -> Div { div().absolute().left(px(MARGEN + 12.)).top(px(112.)).bottom(px(MARGEN)).w(relative(0.5)).flex().flex_col().gap(px(14.)).child(div().text_size(px(38.)).font_weight(FontWeight::BOLD).mb(px(6.)).child(titulo)) }
    fn comunidad(&self) -> impl IntoElement {
        let tarjeta = |id: &'static str, ic: &'static str, t: &'static str, s: &'static str, u: &'static str, c: u32| div().id(id).cursor_pointer().role(Role::Link).p(px(22.)).rounded(px(24.)).bg(cristal()).border_1().border_color(blanco(0.08)).flex().items_center().gap(px(20.))
            .hover(|e| e.bg(rgba(0x23212bd9)).border_color(blanco(0.18))).on_click(move |_, _, _| estado::abrir(u))
            .child(div().size(px(62.)).flex_none().rounded(px(18.)).bg(rgb(c)).flex().items_center().justify_center().child(icono(ic, 29., gpui_kit::white())))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(div().text_size(px(21.)).font_weight(FontWeight::BOLD).child(t)).child(div().text_size(px(15.5)).line_height(px(21.)).text_color(suave()).child(s)))
            .child(icono("arrow-up-right", 21., suave()));
        Self::columna("Comunidad")
            .child(tarjeta("discord", "message-circle", "Discord de HyfeCraft", "Eventos, sorteos y ayuda del equipo.", "https://discord.gg/hyfecraft", 0x5865f2))
            .child(tarjeta("tienda", "shopping-bag", "Tienda", "La tienda oficial del servidor.", "https://tienda.hyfecraft.com", 0xc8323c))
    }
    fn ajustes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let a = d().aj.clone();
        let fila = |t: &'static str, s: &'static str| div().px(px(22.)).py(px(15.)).flex().items_center().gap(px(18.)).child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t)).child(div().text_size(px(14.5)).line_height(px(20.)).text_color(suave()).child(s)));
        // Interruptor de gpui-base (sin estilo, como los de Radix) con nuestro aspecto
        let inter = |id: &'static str, t: &'static str, v: bool, f: fn(&mut estado::Ajustes, bool)| Switch::new(id).checked(v).aria_label(t).on_change(move |v, _, _, _| estado::ajustar(|a| f(a, v)))
            .child(SwitchTrack::new(SharedString::from(format!("{id}-t"))).checked(v).w(px(48.)).h(px(28.)).rounded_full().p(px(3.)).flex().when(v, |e| e.bg(oro()).justify_end()).when(!v, |e| e.bg(blanco(0.16)))
                .child(SwitchThumb::new(v).size(px(22.)).rounded_full().bg(if v { rgb(0x1a1410) } else { rgb(0xffffff) })));
        let raya = || div().h(px(1.)).mx(px(22.)).bg(blanco(0.07));
        Self::columna("Ajustes").child(div().rounded(px(24.)).bg(cristal()).border_1().border_color(blanco(0.08)).py(px(5.)).flex().flex_col()
            .child(fila("Memoria", "2 o 3 GB bastan para la 1.8.9.").child(Self::memorias("ram", a.ram_mb, 0., cx)))
            .child(raya()).child(fila("OptiFine", "Más FPS y zoom. Se descarga de su web oficial.").child(inter("optifine", "OptiFine", a.optifine, |a, v| a.optifine = v)))
            .child(raya()).child(fila("Entrar directo a HyfeCraft", "Al abrir el juego vas al servidor sin pasar por el menú.").child(inter("directo", "Entrar directo a HyfeCraft", a.directo, |a, v| a.directo = v)))
            .child(raya()).child(fila("Minimizar al jugar", "Se guarda junto al reloj y vuelve cuando cierras el juego.").child(inter("minimizar", "Minimizar al jugar", a.minimizar, |a, v| a.minimizar = v)))
            .child(raya()).child(fila("Carpeta del juego", "Mods, capturas, resource packs y registros.").child(div().id("carpeta").cursor_pointer().role(Role::Button).h(px(36.)).px(px(17.)).rounded_full().bg(blanco(0.1)).hover(|e| e.bg(blanco(0.2))).flex().items_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).on_click(|_, _, _| estado::abrir("carpeta")).child("Abrir"))))
            .child(div().text_size(px(14.)).text_color(suave()).pl(px(6.)).child(format!("HyfeLauncher {} con HyfeClient {}", env!("CARGO_PKG_VERSION"), d().instalada.clone().unwrap_or(core::MOD_VERSION.into()))))
    }
}

/// Ancho de la imagen del personaje respecto a la ventana.
/// Encuadre: el personaje cabe siempre con todo lo que lleve puesto. `m` es lo que ocupa: izquierda, derecha y tope.
fn camara(p: Pagina, m: [f32; 3], w: f32, h: f32) -> [f32; 3] {
    // Hueco libre a los lados, centro preferido, y pixeles donde caen lo mas alto y la altura `pie` del modelo
    let (izq, der, centro, arriba, abajo, pie) = match p {
        Pagina::Inicio => (310., w - 18., w * 0.755, 90., h - PANEL - MARGEN, 7.),
        Pagina::Personalizar => (155., w * 0.56 - MARGEN - 8., w * 0.325, 100., h - 40., -1.),
        _ => (590., w - 18., w * 0.755, 100., h - 40., -1.),
    };
    let alto = (abajo - arriba) / (m[2] - pie);
    let k = alto.min(((der - izq) / (m[1] - m[0])).max(alto * 0.6)); // pixeles por unidad
    let (de, a) = (izq - m[0] * k, der - m[1] * k);
    let x = if de <= a { centro.clamp(de, a) } else { (de + a) / 2. };
    // Si se reduce por ancho, el hueco que queda arriba se reparte
    let abajo = if p == Pagina::Inicio { abajo } else { abajo - (abajo - arriba - k * (m[2] - pie)) * 0.42 };
    [x / w, h / k, pie + (abajo - h / 2.) / k]
}
fn triangulo(t: f32, c: Hsla) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, win, _| {
        let (o, w, h) = (b.origin, b.size.width, b.size.height);
        let mut p = PathBuilder::fill();
        // Esquinas algo redondeadas
        p.move_to(point(o.x, o.y + h * 0.1));
        p.curve_to(point(o.x + w * 0.13, o.y + h * 0.02), point(o.x, o.y - h * 0.05));
        p.line_to(point(o.x + w * 0.95, o.y + h * 0.43));
        p.curve_to(point(o.x + w * 0.95, o.y + h * 0.57), point(o.x + w * 1.06, o.y + h * 0.5));
        p.line_to(point(o.x + w * 0.13, o.y + h * 0.98));
        p.curve_to(point(o.x, o.y + h * 0.9), point(o.x, o.y + h * 1.05));
        p.close();
        if let Ok(p) = p.build() { win.paint_path(p, c); }
    }).w(px(t)).h(px(t * 1.12)).flex_none()
}

impl Render for App_ {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.cuadros += 1;
        self.mover(win, cx);
        let puerta = d().puerta;
        let abierta = puerta == Puerta::Abierta;
        let pag = if !abierta { self.puerta(puerta).into_any_element() } else { match self.pagina {
            Pagina::Inicio => self.inicio_(win, cx).into_any_element(),
            Pagina::Personalizar => self.personalizar(win, cx).into_any_element(),
            Pagina::Comunidad => self.comunidad().into_any_element(),
            Pagina::Ajustes => self.ajustes(cx).into_any_element(),
        } };
        div().id("raiz").relative().size_full().overflow_hidden().rounded(px(marco::esquina(win))).text_color(tinta()).font_family("Barlow").font_weight(FontWeight::MEDIUM)
            .on_mouse_move(cx.listener(|yo, e: &MouseMoveEvent, win, _| {
                let v = win.viewport_size();
                let x = f32::from(e.position.x);
                yo.raton = [x / f32::from(v.width), e.position.y / v.height];
                if e.pressed_button != Some(MouseButton::Left) { yo.arrastre = None; }
                if let Some(a) = yo.arrastre { yo.meta += (x - a) * 0.55; yo.giro = yo.meta; yo.arrastre = Some(x); }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|yo, _, _, _| yo.arrastre = None))
            .child(self.escena(cx))
            // Zona para girar al personaje; dos clics y saluda
            .child(div().id("girar").absolute().top(px(80.)).bottom(px(if self.pagina == Pagina::Inicio { PANEL + MARGEN } else { 0. })).left(relative(self.cam[0] - 0.17)).w(relative(0.34)).cursor(if self.arrastre.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
                .on_mouse_down(MouseButton::Left, cx.listener(|yo, e: &MouseDownEvent, _, _| {
                    yo.meta = yo.giro;
                    yo.arrastre = Some(f32::from(e.position.x));
                    if e.click_count == 2 { yo.saluda_hasta = yo.inicio.elapsed().as_secs_f32() + 2.8; }
                })))
            .child(div().absolute().inset_0().child(pag).with_animation(("pagina", if abierta { self.pagina as usize } else { 9 }), Animation::new(Duration::from_millis(260)).with_easing(|t| 1. - (1. - t).powi(3)), |e, t| e.opacity(t).top(px(10. * (1. - t)))))
            .when(abierta, |e| e.child(self.barra(cx)))
            // Filo suave: separa la ventana de un escritorio oscuro
            .child(div().absolute().inset_0().rounded(px(marco::esquina(win))).border_1().border_color(blanco(0.09)))
    }
}

/// Se guarda junto al reloj; si Windows no dejo poner el icono, se minimiza como siempre.
fn minimizar(win: &Window) { if !bandeja::guardar() { win.minimize_window(); } }
/// La X: sigue abierto junto al reloj y lo avisa.
fn cerrar(cx: &mut App) {
    if !bandeja::guardar() { return salir(cx); }
    bandeja::avisar("HyfeLauncher sigue abierto", "Está junto al reloj. Pulsa su icono para volver, o clic derecho y Salir para cerrarlo del todo.");
}
fn salir(cx: &mut App) { bandeja::quitar(); cx.quit(); }

// ------------------------------------------------------------------ version nueva
struct Oferta { logo: Arc<RenderImage> }
impl Oferta {
    fn nueva(logo: Arc<RenderImage>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        marco::preparar(win, false);
        cx.spawn_in(win, async move |yo, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let fuera = { let g = d(); g.subida != Subida::Bajando && !g.toca_ofrecer() };
            if yo.update_in(cx, |_, win, cx| if fuera { win.remove_window() } else { cx.notify() }).is_err() || fuera { return; }
        }).detach();
        Self { logo }
    }
}
impl Render for Oferta {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (v, s) = { let g = d(); (g.nueva.as_ref().map(|m| m.lanzador.version.clone()).unwrap_or_default(), g.subida.clone()) };
        let bajando = s == Subida::Bajando;
        let (titulo, texto) = match &s {
            Subida::No => ("Hay una versión nueva", format!("HyfeLauncher {v}. Tienes la {}.", env!("CARGO_PKG_VERSION"))),
            Subida::Bajando => ("Actualizando", "Se abrirá solo al terminar.".into()),
            Subida::Fallo(e) => ("No se pudo actualizar", e.clone()),
        };
        let boton = |id: &'static str| div().id(id).role(Role::Button).h(px(44.)).rounded_full().flex().items_center().justify_center().text_size(px(16.));
        div().size_full().rounded(px(marco::esquina(win))).overflow_hidden().bg(rgb(0x17161d)).border_1().border_color(blanco(0.13)).p(px(18.)).flex().flex_col().justify_between()
            .text_color(tinta()).font_family("Barlow").font_weight(FontWeight::MEDIUM)
            .child(div().flex().items_center().gap(px(15.)).child(img(ImageSource::Render(self.logo.clone())).size(px(62.)).flex_none())
                .child(div().flex().flex_col().gap(px(3.)).child(div().text_size(px(21.)).line_height(px(25.)).font_weight(FontWeight::BOLD).child(titulo))
                    .child(div().text_size(px(15.)).line_height(px(20.)).text_color(suave()).child(texto))))
            .child(div().flex().gap(px(10.))
                .child(boton("actualizar").flex_1().font_weight(FontWeight::BOLD).bg(rgb(0xfff4e0)).text_color(rgb(0x0f0d13))
                    .when(bajando, |e| e.opacity(0.5)).when(!bajando, |e| e.cursor_pointer().hover(|e| e.bg(rgb(0xffe9c4))).active(|e| e.bg(rgb(0xffd68a))).on_click(|_, _, _| estado::actualizar()))
                    .child(if bajando { "Descargando" } else if s == Subida::No { "Actualizar" } else { "Reintentar" }))
                .when(!bajando, |e| e.child(boton("luego").px(px(22.)).font_weight(FontWeight::SEMIBOLD).bg(blanco(0.1)).cursor_pointer().hover(|e| e.bg(blanco(0.17))).active(|e| e.bg(blanco(0.24))).on_click(|_, _, _| estado::mas_tarde()).child("Más tarde"))))
    }
}

fn main() {
    // El dibujo usa pocos hilos para no quitarle CPU al juego
    let _ = rayon::ThreadPoolBuilder::new().num_threads(4).build_global();
    let args: Vec<String> = std::env::args().collect();
    if let [_, a, url] = &args[..] { if a == "--entrar" { ventana::abrir(url) } }
    // --fotos <carpeta>: miniaturas de todo el catalogo para el panel web
    #[cfg(feature = "captura")]
    if let Some(i) = args.iter().position(|a| a == "--fotos") {
        for c in CATALOGO.iter() {
            let (w, h, p) = if c.ranura == Ranura::Alfombrilla { modelo::miniatura(c, 400, 136) } else { modelo::miniatura(c, 200, 176) };
            let b: Vec<u8> = r3d::a_bgra(&p).chunks(4).flat_map(|q| [q[2], q[1], q[0], q[3]]).collect();
            image::RgbaImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{}/{}.png", args[i + 1], c.id)).unwrap();
        }
        return;
    }
    // --musica <segundos>: solo el detector de musica, sobre la carpeta HYFE_MC
    #[cfg(feature = "captura")]
    if let Some(i) = args.iter().position(|a| a == "--musica") {
        let o = musica::escuchar(); std::thread::sleep(std::time::Duration::from_secs(args[i + 1].parse().unwrap())); drop(o); std::thread::sleep(std::time::Duration::from_millis(1500)); return;
    }
    #[cfg(feature = "captura")]
    let captura = args.iter().position(|a| a == "--captura").map(|i| (args[i + 1].clone(), args.get(i + 2).map_or(1., |s| s.parse::<f32>().unwrap())));
    #[cfg(not(feature = "captura"))]
    let _ = args;
    // Uno solo: abrirlo otra vez trae el que esta junto al reloj (tras actualizarse, el viejo se esta cerrando)
    if !std::env::args().any(|a| a == "--actualizado") && bandeja::ya_abierto() { return; }
    icono::preparar();
    bandeja::empezar();
    gpui_kit::application().with_assets(Recursos).run(move |cx| {
        gpui_kit::init(cx);
        cx.text_system().add_fonts([&include_bytes!("../recursos/Barlow-Medium.ttf")[..], include_bytes!("../recursos/Barlow-SemiBold.ttf"), include_bytes!("../recursos/Barlow-Bold.ttf")].map(Cow::Borrowed).to_vec()).expect("fuentes");
        Theme::change(ThemeMode::Dark, None, cx);
        // Sin fondo propio en el marco: las esquinas de la ventana quedan transparentes
        Theme::global_mut(cx).tokens.background = transparent_black().into();
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { salir(cx) }).detach();
        estado::empezar();
        let op = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1120.), px(680.)), cx))),
            window_min_size: Some(size(px(960.), px(600.))),
            titlebar: Some(TitlebarOptions { title: Some("HyfeLauncher".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: WindowBackgroundAppearance::Transparent,
            app_id: Some("HyfeLauncher".into()),
            ..Default::default()
        };
        let v = gpui_kit::open_window(op, cx, |win, cx| cx.new(|cx| App_::nueva(win, cx)));
        cx.spawn(async move |cx| {
            let r = v.await;
            #[cfg(feature = "captura")]
            if let (Some((dir, _)), Ok((w, v))) = (captura, &r) { if dir == "clics" { clics(*w, v.clone(), cx).await } else if dir == "jugar" { jugar(cx).await } else if dir == "bandeja" { bandeja_(*w, v.clone(), cx).await } else { capturar(dir, *w, v.clone(), cx).await } }
            #[cfg(not(feature = "captura"))]
            let _ = &cx;
            if let Err(e) = r { eprintln!("No se pudo abrir la ventana: {e}"); }
        }).detach();
    });
}

/// Recorre las pantallas y guarda lo que dibuja la propia ventana (nunca el escritorio).
#[cfg(feature = "captura")]
async fn capturar(dir: String, w: AnyWindowHandle, v: Entity<App_>, cx: &mut AsyncApp) {
    let pasos: Vec<(&str, u64, fn(&mut App_, &mut Context<App_>))> = vec![
        ("0_entrar", 3500, |_, _| {}), // con HYFE_CUENTA="" se queda en la entrada
        ("0b_codigo", 500, |_, cx| { d().codigo = Some(("ABCD1234".into(), "https://www.microsoft.com/link".into())); cx.notify(); }),
        ("1_inicio", 2600, |_, cx| { let mut g = d(); g.codigo = None; g.puerta = Puerta::Abierta; cx.notify(); }),
        ("2_menu", 500, |a, cx| a.alternar(Menu::Version, cx)),
        ("2b_menu", 500, |a, cx| { a.menu = None; a.alternar(Menu::Destino, cx) }),
        ("2c_menu", 500, |a, cx| { a.menu = None; a.alternar(Menu::Memoria, cx) }),
        ("3_alas", 2500, |a, cx| a.ir(Pagina::Personalizar, cx)),
        ("4_mascotas", 3500, |a, cx| a.abrir_ranura(Ranura::Mascota, cx)),
        ("5_bandanas", 3500, |a, cx| a.abrir_ranura(Ranura::Bandana, cx)),
        ("6_capas", 3500, |a, cx| a.abrir_ranura(Ranura::Capa, cx)),
        ("6b_alfombrillas", 3500, |a, cx| a.abrir_ranura(Ranura::Alfombrilla, cx)),
        ("7_comunidad", 1500, |a, cx| a.ir(Pagina::Comunidad, cx)),
        ("8_ajustes", 1200, |a, cx| a.ir(Pagina::Ajustes, cx)),
        ("9_cuenta", 900, |a, cx| { a.ir(Pagina::Inicio, cx); a.alternar(Menu::Cuenta, cx) }),
        ("a_progreso", 700, |a, cx| { a.menu = None; d().tarea = Some(("Descargando recursos".into(), 46.)); cx.notify(); }),
    ];
    for (n, ms, f) in pasos {
        v.update(cx, |a, cx| f(a, cx));
        cx.background_executor().timer(Duration::from_millis(ms)).await;
        let _ = w.update(cx, |_, win, cx| {
            match win.render_to_image() { Ok(i) => i.save(format!("{dir}/{n}.png")).unwrap(), Err(e) => println!("{n}: {e}") }
            println!("{n}: personaje {:.1} ms", v.read(cx).ms);
        });
    }
    d().tarea = None;
    cx.update(|cx| cx.quit());
}

/// Abre el juego de verdad con un permiso de la API y espera a que se cierre.
#[cfg(feature = "captura")]
async fn jugar(cx: &mut AsyncApp) {
    while d().puerta != Puerta::Abierta { cx.background_executor().timer(Duration::from_millis(200)).await; }
    println!("abierta, {} cosmeticos", d().tuyos.len());
    estado::jugar(None);
    while d().tarea.is_some() { cx.background_executor().timer(Duration::from_millis(500)).await; }
    println!("fin: {:?}", d().aviso);
    cx.update(|cx| cx.quit());
}

/// Guardar junto al reloj, volver, y la ventanita de version nueva (HYFE_FOTO: donde guardar su dibujo).
#[cfg(feature = "captura")]
async fn bandeja_(w: AnyWindowHandle, v: Entity<App_>, cx: &mut AsyncApp) {
    macro_rules! espera { ($ms:expr) => { cx.background_executor().timer(Duration::from_millis($ms)).await } }
    macro_rules! ver { ($n:expr, $e:expr) => { println!("{} {}", if $e { "bien" } else { "MAL " }, $n) } }
    macro_rules! clic { ($w:expr, $x:expr, $y:expr) => {{ let _ = $w.update(cx, |_, win, cx| {
        let p = point(px($x), px($y));
        win.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: None, modifiers: Modifiers::default() }), cx);
        win.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
        win.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1 }), cx);
    }); espera!(900); }} }
    while d().puerta != Puerta::Abierta { espera!(200); }
    espera!(1500);
    let real = d().nueva.is_some();
    if !real {
        ver!("icono junto al reloj", bandeja::puesto());
        clic!(w, 1080., 45.); // la X
        ver!("la X guarda y no cierra", !bandeja::se_ve());
        let n = v.read_with(cx, |a, _| a.cuadros); espera!(3000);
        ver!("guardada no dibuja", v.read_with(cx, |a, _| a.cuadros) - n <= 1);
        bandeja::pulsar(); espera!(900);
        ver!("pulsar el icono la trae", bandeja::se_ve());
        let n = v.read_with(cx, |a, _| a.cuadros); espera!(1000);
        ver!("al volver se mueve", v.read_with(cx, |a, _| a.cuadros) - n > 20);
        clic!(w, 1042., 45.); // minimizar
        ver!("minimizar guarda", !bandeja::se_ve());
        d().ventana = Some(false); espera!(1200);
        ver!("vuelve al cerrar el juego", bandeja::se_ve());
        let mut m = d().versiones.clone().unwrap(); m.lanzador.version = "9.9.9".into(); d().nueva = Some(m);
        espera!(2500);
    }
    let o = v.read_with(cx, |a, _| a.oferta).filter(|o| *o != w);
    ver!("sale la ventanita", o.is_some());
    let Some(o) = o else { return cx.update(|cx| salir(cx)) };
    if let Ok(f) = std::env::var("HYFE_FOTO") { let _ = o.update(cx, |_, win, _| match win.render_to_image() { Ok(i) => i.save(&f).unwrap(), Err(e) => println!("{e}") }); }
    if real {
        clic!(o, 120., 130.); // Actualizar
        println!("tras pulsar: {:?}", d().subida);
        loop { espera!(100); let g = d(); if g.cerrar || g.subida != Subida::Bajando { println!("fin: {:?} cerrar {}", g.subida, g.cerrar); break; } }
        return;
    }
    d().tarea = Some(("Jugando".into(), 100.)); espera!(700);
    ver!("jugando se quita", v.read_with(cx, |a, _| a.oferta.is_none()));
    d().tarea = None; espera!(1500);
    let o = v.read_with(cx, |a, _| a.oferta).unwrap();
    clic!(o, 320., 130.); // Mas tarde
    espera!(500);
    ver!("Más tarde la cierra y no insiste", v.read_with(cx, |a, _| a.oferta.is_none()));
    d().cerrar = true;
}

/// Pulsa los botones con eventos de raton de verdad y comprueba lo que cambia.
#[cfg(feature = "captura")]
async fn clics(w: AnyWindowHandle, v: Entity<App_>, cx: &mut AsyncApp) {
    macro_rules! espera { ($ms:expr) => { cx.background_executor().timer(Duration::from_millis($ms)).await } }
    macro_rules! clic { ($x:expr, $y:expr) => {{
        let _ = w.update(cx, |_, win, cx| {
            let p = point(px($x), px($y));
            win.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: None, modifiers: Modifiers::default() }), cx);
            win.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
            win.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: 1 }), cx);
        });
        espera!(700);
    }} }
    macro_rules! ver { ($n:expr, $e:expr) => { println!("{} {}", if $e { "bien" } else { "MAL " }, $n) } }
    espera!(1500);
    println!("modo inicial: {}", match d().modo() { Modo::Instalar => "instalar", Modo::Jugar => "jugar" });
    clic!(150., 361.); // Instalar
    ver!("instalar arranca", d().tarea.is_some() || d().modo() == Modo::Jugar);
    let t = Instant::now();
    while d().tarea.is_some() && t.elapsed().as_secs() < 240 { espera!(500); }
    println!("instalacion {:?}: {:?}", t.elapsed(), d().aviso);
    ver!("queda en Jugar", d().modo() == Modo::Jugar);
    clic!(376., 45.);
    ver!("pestaña Personalizar", v.read_with(cx, |a, _| a.pagina == Pagina::Personalizar));
    clic!(90., 383.);
    ver!("ranura Mascotas", v.read_with(cx, |a, _| a.ranura == Ranura::Mascota));
    espera!(1500);
    clic!(700., 260.);
    ver!("ponerse una mascota se guarda", d().puesto.contains_key(&Ranura::Mascota));
    clic!(1045., 138.);
    ver!("quitarla se guarda", !d().puesto.contains_key(&Ranura::Mascota));
    d().tuyos.remove("angel_wings");
    clic!(90., 113.);
    espera!(300);
    let falta = CATALOGO.iter().find(|c| c.ranura == Ranura::Alas && !d().tuyos.contains(&c.id)).unwrap().clone();
    estado::vestir(falta.clone());
    ver!("cosmetico bloqueado avisa", d().aviso_ropa.is_some() && !d().puesto.values().any(|p| p.id == falta.id));
    clic!(274., 45.);
    ver!("al volver al inicio no queda el aviso", d().aviso_ropa.is_none() && d().aviso.is_none());
    clic!(857., 45.);
    ver!("Ajustes", v.read_with(cx, |a, _| a.pagina == Pagina::Ajustes));
    let a = d().aj.optifine;
    let b = d().aj.directo;
    clic!(541., 320.);
    ver!("interruptor OptiFine", d().aj.optifine != a);
    clic!(541., 401.);
    ver!("interruptor HyfeCraft", d().aj.directo != b);
    clic!(432., 239.);
    ver!("memoria", std::fs::read_to_string(core::carpeta_juego().join("launcher.json")).unwrap().contains(&format!("\"ram_mb\": {}", d().aj.ram_mb)));
    println!("ram {}", d().aj.ram_mb);
    clic!(274., 45.);
    clic!(95., 441.);
    ver!("menu de version", v.read_with(cx, |a, _| a.menu == Some(Menu::Version)));
    clic!(500., 200.);
    ver!("se cierra al pulsar fuera", v.read_with(cx, |a, _| a.menu.is_none()));
    clic!(95., 441.);
    clic!(95., 441.);
    ver!("la pastilla abre y cierra", v.read_with(cx, |a, _| a.menu.is_none()));
    clic!(250., 441.);
    clic!(300., 561.);
    ver!("opcion del menu Al abrir", v.read_with(cx, |a, _| a.menu.is_none()) && !d().aj.directo);
    let _ = w.update(cx, |_, win, _| win.activate_window());
    let (n, t) = (v.read_with(cx, |a, _| a.cuadros), Instant::now());
    espera!(8000);
    println!("{:.0} fps, personaje {:.1} ms", (v.read_with(cx, |a, _| a.cuadros) - n) as f32 / t.elapsed().as_secs_f32(), v.read_with(cx, |a, _| a.ms));
    cx.update(|cx| cx.quit());
}
