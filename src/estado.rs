//! Todo lo que pasa fuera de la ventana: tareas, red, ajustes y miniaturas.
use crate::{core::{self, Cod, Cuenta, Res}, cuenta, nube, modelo::{self, Cosmetico, Ranura, Skin}, r3d, servidor};
use gpui_kit::RenderImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, fs, sync::{mpsc, Arc, LazyLock, Mutex, MutexGuard}, time::{Duration, Instant}};

pub static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap());

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes { pub ram_mb: u32, pub optifine: bool, pub directo: bool, pub minimizar: bool, pub nick: String }
impl Default for Ajustes {
    fn default() -> Self { Self { ram_mb: 2048, optifine: true, directo: false, minimizar: true, nick: String::new() } }
}
fn ruta(n: &str) -> std::path::PathBuf { core::carpeta_juego().join(n) }
impl Ajustes {
    fn leer() -> Self { fs::read(ruta("launcher.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    fn guardar(&self) -> Res<()> {
        core::e(fs::create_dir_all(core::carpeta_juego()), 401)?;
        core::e(fs::write(ruta("launcher.json"), serde_json::to_vec_pretty(self).unwrap()), 401)
    }
}

pub struct Servidor { pub nombre: String, pub ip: String, /** None: preguntando. Some(None): no contesta */ pub gente: Option<Option<u64>> }

#[derive(Clone, PartialEq, Debug)]
pub enum Subida { No, Bajando, Fallo(String) }

/// Antes de la ventana normal: comprobar, actualizar y entrar con la cuenta.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Puerta { Buscando, Sesion, Entrar, Abierta }

pub struct Datos {
    pub aj: Ajustes,
    pub instalada: Option<String>,
    pub optifine: bool,
    /// Texto y porcentaje de la tarea en marcha.
    pub tarea: Option<(String, f32)>,
    pub aviso: Option<(String, bool)>,
    /// Aviso de Personalizar: solo se ve ahi y se va al cambiar de categoria o de pagina.
    pub aviso_ropa: Option<String>,
    /// Lo que ocupa el personaje con lo puesto (modelo::medir), para encuadrarlo.
    pub medida: [[f32; 3]; 2],
    pub cuenta: Option<Cuenta>,
    pub puerta: Puerta,
    pub sesion: String,
    pub tuyos: HashSet<String>,
    pub versiones: Option<nube::Manifiesto>,
    /// Version del launcher mas nueva que esta, desde cuando se vuelve a ofrecer y como va.
    pub nueva: Option<nube::Manifiesto>,
    pub luego: Option<Instant>,
    pub subida: Subida,
    /// Salir de verdad: se pidio en el menu o el launcher nuevo ya esta abierto.
    pub cerrar: bool,
    pub codigo: Option<(String, String)>,
    pub servidores: Vec<Servidor>,
    pub puesto: HashMap<Ranura, Arc<Cosmetico>>,
    /// Lo de `puesto` es solo un ejemplo: aun no ha elegido nada.
    pub fotos: HashMap<(Ranura, String), Arc<RenderImage>>,
    pub skin: Arc<Skin>,
    pub cara: Arc<RenderImage>,
    pub noticia: Option<Arc<RenderImage>>,
    /// Pendiente para la ventana: true minimizar, false volver.
    pub ventana: Option<bool>,
}
pub static D: LazyLock<Mutex<Datos>> = LazyLock::new(|| {
    let skin = fs::read(ruta("launcher-skin.png")).ok().and_then(|b| leer_skin(&b, fs::metadata(ruta("launcher-skin.fina")).is_ok())).unwrap_or_else(Skin::de_serie);
    let mut servidores = vec![Servidor { nombre: "HyfeCraft".into(), ip: servidor::HOST.into(), gente: None }];
    servidores.extend(fs::read(ruta("servers.dat")).map(|b| servidor::guardados(&b)).unwrap_or_default().into_iter().take(2).map(|(nombre, ip)| Servidor { nombre, ip, gente: None }));
    Mutex::new(Datos {
        aj: Ajustes::leer(), instalada: core::version_instalada(), optifine: core::hay_optifine(), tarea: None, aviso: None, aviso_ropa: None, cuenta: None, codigo: None, puerta: Puerta::Buscando, sesion: String::new(), tuyos: HashSet::new(), versiones: None, cerrar: false,
        servidores, puesto: HashMap::new(), medida: SOLO, fotos: HashMap::new(), cara: imagen_rgba(&skin.cara), skin: Arc::new(skin), noticia: None, ventana: None, nueva: None, luego: None, subida: Subida::No,
    })
});
const SOLO: [[f32; 3]; 2] = [[-8., 8., 33.]; 2];
pub fn d() -> MutexGuard<'static, Datos> { D.lock().unwrap() }
fn avisar(t: impl Into<String>, mal: bool) { d().aviso = Some((t.into(), mal)); }

// ------------------------------------------------------------------ imagenes
pub fn imagen(w: usize, h: usize, bgra: Vec<u8>) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w as u32, h as u32, bgra).expect("medidas"))]))
}
pub fn imagen_rgba(im: &image::RgbaImage) -> Arc<RenderImage> {
    imagen(im.width() as usize, im.height() as usize, im.pixels().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect())
}
pub fn de_png(b: &[u8], lado: u32) -> Arc<RenderImage> {
    let im = image::load_from_memory(b).expect("imagen");
    imagen_rgba(&im.resize(lado, lado, image::imageops::Lanczos3).to_rgba8())
}

pub const FOTO: (usize, usize) = (200, 176);
/// Pide las miniaturas de lo que tiene en una pestaña; las hacen dos hilos en segundo plano.
pub fn pedir_fotos(r: Ranura) {
    static COLA: LazyLock<(mpsc::Sender<Arc<Cosmetico>>, Mutex<HashSet<(Ranura, String)>>)> = LazyLock::new(|| {
        let (tx, rx) = mpsc::channel::<Arc<Cosmetico>>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..2 {
            let rx = rx.clone();
            std::thread::spawn(move || loop {
                let Ok(c) = rx.lock().unwrap().recv() else { return };
                let (w, h, p) = if c.ranura == Ranura::Alfombrilla { modelo::miniatura(&c, 400, 136) } else { modelo::miniatura(&c, FOTO.0, FOTO.1) };
                let im = imagen(w, h, r3d::a_bgra(&p));
                let mut g = d();
                g.fotos.insert((c.ranura, c.id.clone()), im);
                // Hecha la foto, el modelo solo se queda si lo lleva puesto
                let puesto = g.puesto.values().any(|p| p.id == c.id);
                drop(g);
                if !puesto { c.olvidar(); }
            });
        }
        (tx, Mutex::new(HashSet::new()))
    });
    let mios: Vec<_> = { let g = d(); modelo::CATALOGO.iter().filter(|c| c.ranura == r && g.tuyos.contains(&c.id)).cloned().collect() };
    let mut pedidas = COLA.1.lock().unwrap();
    for c in mios {
        if pedidas.insert((r, c.id.clone())) { let _ = COLA.0.send(c.clone()); }
    }
}

/// Dibujo de la noticia: el personaje con lo mas nuevo, sobre un cielo calido.
fn hacer_noticia() {
    let (w, h) = (588usize, 376usize);
    let set: Vec<_> = [(Ranura::Alas, "filo_sombra"), (Ranura::Bandana, "banda_hyfe"), (Ranura::Mascota, "mascota_rana")].iter().filter_map(|(r, i)| modelo::buscar(*r, i)).collect();
    set.iter().for_each(|c| c.cargar());
    let skin = Skin::de_serie();
    let mut l = r3d::Lienzo::nuevo(w, h, r3d::Camara { centro: [1.5, 25.], alto: 31., lejos: 110., x: 0.5 });
    modelo::jugador(&mut l, &skin, &set, modelo::Pose { giro: -26., cabeza: [6., 0.], saludo: 0., t: 24. });
    let (_, _, p) = l.pintar();
    let mut o = Vec::with_capacity(w * h * 4);
    for (i, q) in p.iter().enumerate() {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let sol = (1. - ((x - 0.52).powi(2) * 2.2 + (y - 0.62).powi(2) * 1.6).sqrt() * 1.35).clamp(0., 1.).powf(1.4);
        let f = [70. + sol * 170. - y * 18., 18. + sol * 92., 34. + sol * 24.];
        let a = 1. - q[3] as f32 / 255.;
        let k: [u8; 3] = std::array::from_fn(|k| (f[k] * a + q[k] as f32).min(255.) as u8);
        o.extend([k[2], k[1], k[0], 255]);
    }
    let im = imagen(w, h, o);
    let mut g = d();
    g.noticia = Some(im);
    let puesto: Vec<String> = g.puesto.values().map(|c| c.id.clone()).collect();
    drop(g);
    set.iter().filter(|c| !puesto.contains(&c.id)).for_each(|c| c.olvidar());
}

// ------------------------------------------------------------------ arranque
pub fn empezar() {
    std::thread::spawn(|| { vestido(&[]); hacer_noticia(); });
    RT.spawn(async {
        loop {
            let ips: Vec<String> = d().servidores.iter().map(|s| s.ip.clone()).collect();
            futures::future::join_all(ips.into_iter().map(|ip| async move {
                let n = servidor::jugadores(&ip).await;
                if let Some(s) = d().servidores.iter_mut().find(|s| s.ip == ip) { s.gente = Some(n); }
            })).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
    RT.spawn(async {
        abrir_puerta().await;
        // El launcher puede pasar dias junto al reloj: se mira cada 10 minutos
        loop { tokio::time::sleep(Duration::from_secs(600)).await; if let Ok(m) = nube::versiones().await { ofrecer(&m); } }
    });
}
/// Si hay un launcher mas nuevo, deja lista la ventanita que lo ofrece.
fn ofrecer(m: &nube::Manifiesto) {
    if core::numeros(&m.lanzador.version) <= core::numeros(env!("CARGO_PKG_VERSION")) { return; }
    let mut g = d();
    // Otra version distinta se ofrece aunque dijera "Mas tarde" a la anterior
    if g.nueva.as_ref().is_some_and(|n| n.lanzador.version != m.lanzador.version) { g.luego = None; }
    if g.subida != Subida::Bajando { g.nueva = Some(m.clone()); }
}
impl Datos {
    /// Con el juego abierto o algo descargandose no se molesta.
    pub fn toca_ofrecer(&self) -> bool { self.nueva.is_some() && self.tarea.is_none() && self.luego.is_none_or(|t| Instant::now() >= t) }
}
pub fn mas_tarde() { let mut g = d(); g.luego = Some(Instant::now() + Duration::from_secs(4 * 3600)); g.subida = Subida::No; }
/// Descarga el launcher nuevo, lo cambia por este y lo abre.
pub fn actualizar() {
    let m = { let mut g = d(); if g.tarea.is_some() || g.subida == Subida::Bajando { return; } let Some(m) = g.nueva.clone() else { return }; g.subida = Subida::Bajando; g.luego = None; m };
    RT.spawn(async move {
        let r = nube::actualizar(&m).await;
        let mut g = d();
        match r { Ok(true) => g.cerrar = true, Ok(false) => { g.nueva = None; g.subida = Subida::No } Err(e) => g.subida = Subida::Fallo(e.to_string()) }
    });
}

/// Actualiza launcher y mod, y recupera la sesion guardada. Sin sesion no se pasa de aqui.
async fn abrir_puerta() {
    d().puerta = Puerta::Buscando;
    nube::limpiar();
    match nube::versiones().await {
        Ok(m) => {
            ofrecer(&m);
            // El mod se pone al dia aqui; la revision completa se repite antes de cada partida
            let of = d().aj.optifine;
            if core::version_instalada().is_some() { if let Err(e) = core::asegurar_mods(&m, of, &|_, _| {}).await { avisar(e.to_string(), true); } }
            let mut g = d();
            g.versiones = Some(m);
            g.instalada = core::version_instalada();
            g.optifine = core::hay_optifine();
        }
        Err(e) => avisar(e.to_string(), true),
    }
    d().puerta = Puerta::Sesion;
    match cuenta::renovar().await {
        Ok(Some(c)) => if let Err(e) = recibir(c).await { avisar(e.to_string(), true); d().puerta = Puerta::Entrar; },
        Ok(None) => d().puerta = Puerta::Entrar,
        Err(e) => { avisar(e.to_string(), true); d().puerta = Puerta::Entrar; }
    }
}
async fn recibir(c: Cuenta) -> Res<()> {
    let s = nube::entrar(&c).await?;
    let n = c.nombre.clone();
    { let mut g = d(); g.cuenta = Some(c); g.sesion = s.sesion; g.tuyos = s.tuyos.into_iter().collect(); g.aviso = None; g.codigo = None; }
    vestido(&s.puesto);
    d().puerta = Puerta::Abierta;
    poner_nick(n);
    Ok(())
}
/// Boton de entrar: abre la ventana de Microsoft y espera.
pub fn entrar() {
    { let mut g = d(); if g.tarea.is_some() { return; } g.aviso = None; g.tarea = Some(("Abriendo Microsoft".into(), 0.)); }
    RT.spawn(async {
        let r = async {
            // Puede que solo fallara la conexion y la sesion siga guardada
            if let Some(c) = cuenta::renovar().await? { return recibir(c).await; }
            d().tarea = Some(("Termina de entrar en la ventana de Microsoft".into(), 0.));
            match cuenta::con_ventana().await? {
                cuenta::Ventana::Entro(c) => return recibir(c).await,
                cuenta::Ventana::Cerrada => return Ok(()),
                cuenta::Ventana::NoHay => {} // sin WebView2: codigo en el navegador
            }
            let c = cuenta::pedir_codigo().await?;
            { let mut g = d(); g.codigo = Some((c.codigo.clone(), c.url.clone())); g.tarea = Some(("Esperando a que confirmes en el navegador".into(), 0.)); }
            if c.url.starts_with("https://") { let _ = open::that_detached(&c.url); }
            recibir(cuenta::esperar(c).await?).await
        }.await;
        let mut g = d();
        g.tarea = None;
        g.codigo = None;
        if let Err(e) = r { g.aviso = Some((e.to_string(), true)); }
    });
}

/// Lo que lleva puesto segun su cuenta. Si no lleva nada, el personaje sale solo con su skin.
fn vestido(ids: &[String]) {
    #[cfg(feature = "captura")]
    let ids = &std::env::var("HYFE_PUESTO").map_or(ids.to_vec(), |v| v.split(',').map(String::from).collect::<Vec<_>>())[..];
    let p: HashMap<_, _> = modelo::CATALOGO.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.ranura, c.clone())).collect();
    p.values().for_each(|c| c.cargar());
    let m = modelo::medir(&p.values().cloned().collect::<Vec<_>>());
    let mut g = d();
    g.puesto = p;
    g.medida = m;
}
/// Vuelve a preguntar que tiene (regalos y sorteos).
pub fn refrescar() {
    RT.spawn(async {
        let s = d().sesion.clone();
        if s.is_empty() { return; }
        if let Ok(y) = nube::yo(&s).await { d().tuyos = y.tuyos.into_iter().collect(); vestido(&y.puesto); }
    });
}

pub fn ajustar(f: impl FnOnce(&mut Ajustes)) {
    let mut g = d();
    f(&mut g.aj);
    if let Err(e) = g.aj.guardar() { g.aviso = Some((e.to_string(), true)); }
}

pub fn vestir(c: Arc<Cosmetico>) {
    let mut g = d();
    if g.tarea.is_some() { g.aviso_ropa = Some("Con el juego abierto, cambia los cosméticos desde el propio juego.".into()); return; }
    if !g.tuyos.contains(&c.id) { g.aviso_ropa = Some(format!("Aún no tienes {}. Se consigue en eventos y sorteos.", c.nombre)); return; }
    g.aviso_ropa = None;
    let quitar = g.puesto.get(&c.ranura).is_some_and(|p| p.id == c.id);
    let s = g.sesion.clone();
    drop(g);
    // Se carga aparte para que el personaje no se congele
    std::thread::spawn(move || {
        c.cargar();
        let antes: Vec<_> = d().puesto.values().cloned().collect();
        let ids: Vec<String> = {
            let mut g = d();
            if quitar { g.puesto.remove(&c.ranura); } else {
                c.ranura.estorba().iter().for_each(|r| { g.puesto.remove(r); });
                g.puesto.insert(c.ranura, c);
            }
            g.puesto.values().map(|c| c.id.clone()).collect()
        };
        let ahora: Vec<_> = d().puesto.values().cloned().collect();
        let m = modelo::medir(&ahora);
        d().medida = m;
        antes.iter().filter(|c| !ids.contains(&c.id)).for_each(|c| c.olvidar());
        if let Err(e) = RT.block_on(nube::ponerse(&s, &ids)) { d().aviso_ropa = Some(e.to_string()); }
    });
}

// ------------------------------------------------------------------ jugar
#[derive(Clone, Copy, PartialEq)]
pub enum Modo { Instalar, Jugar }
impl Datos {
    pub fn modo(&self) -> Modo {
        match &self.instalada {
            None => Modo::Instalar,
            _ => Modo::Jugar,
        }
    }
}

/// Vuelve a comprobar todos los archivos sin abrir el juego.
pub fn revisar() { lanzar(Modo::Instalar, None) }
/// Prepara todo y juega. `sv` es el servidor al que entrar directamente.
pub fn jugar(sv: Option<(String, String)>) { let m = d().modo(); lanzar(m, sv) }
fn lanzar(modo: Modo, sv: Option<(String, String)>) {
    {
        let mut g = d();
        // A medio cambiar el .exe no se empieza a jugar
        if g.tarea.is_some() || g.subida == Subida::Bajando { return; }
        g.aviso = None;
        g.tarea = Some(("Preparando".into(), 0.));
    }
    RT.spawn(async move {
        let r = hacer(modo, sv).await;
        let mut g = d();
        g.tarea = None;
        g.codigo = None;
        g.instalada = core::version_instalada();
        g.optifine = core::hay_optifine();
        match r { Ok(Some(t)) => g.aviso = Some((t, false)), Ok(None) => {} Err(e) => g.aviso = Some((e.to_string(), true)) }
    });
}
async fn hacer(modo: Modo, sv: Option<(String, String)>) -> Res<Option<String>> {
    let a = d().aj.clone();
    let av = |t: &str, p: f64| d().tarea = Some((t.into(), p as f32));
    let m = nube::versiones().await?;
    d().versiones = Some(m.clone());
    let listo = core::preparar(&m, a.optifine, &av).await?;
    if modo != Modo::Jugar && sv.is_none() { return Ok(Some(format!("HyfeClient {} está listo.", m.modd.actual))); }
    // El token de Minecraft dura 24 h: se renueva en cada partida
    av("Comprobando tu cuenta", 99.);
    let Some(c) = cuenta::renovar().await? else { let mut g = d(); g.puerta = Puerta::Entrar; g.cuenta = None; return Err(Cod(205)); };
    let s = nube::entrar(&c).await?;
    d().sesion = s.sesion.clone();
    // Ultima revision, justo antes de abrir
    core::asegurar_mods(&m, a.optifine, &av).await?;
    let boleto = nube::boleto(&s.sesion, &m.mod_actual()?.sha256).await?;
    let sv = sv.or_else(|| a.directo.then(|| ("HyfeCraft".into(), servidor::HOST.into())));
    core::apuntar_servidor(sv.as_ref().map(|(n, i)| (n.as_str(), i.as_str())))?;
    let _musica = crate::musica::escuchar();
    let mut hijo = core::arrancar(&listo, &c, a.ram_mb, &boleto)?;
    { let mut g = d(); g.tarea = Some(("Jugando".into(), 100.)); if a.minimizar { g.ventana = Some(true); } }
    let codigo = tokio::task::spawn_blocking(move || hijo.wait().ok().and_then(|s| s.code()).unwrap_or(-1)).await.unwrap_or(-1);
    d().ventana = Some(false);
    refrescar();
    if codigo != 0 { return Err(Cod(407)); }
    Ok(None)
}
pub fn salir() {
    let r = cuenta::salir();
    let mut g = d();
    match r { Ok(()) => { g.cuenta = None; g.sesion.clear(); g.tuyos.clear(); g.puesto.clear(); g.medida = SOLO; g.aviso_ropa = None; g.puerta = Puerta::Entrar; } Err(e) => g.aviso = Some((e.to_string(), true)) }
}

pub fn abrir(que: &str) {
    let r = if que == "carpeta" { let c = core::carpeta_juego(); fs::create_dir_all(&c).and_then(|_| open::that_detached(c)) } else { open::that_detached(que) };
    if r.is_err() { avisar(Cod(408).to_string(), true); }
}

// ------------------------------------------------------------------ skin
fn leer_skin(b: &[u8], fina: bool) -> Option<Skin> { Skin::nueva(image::load_from_memory(b).ok()?.to_rgba8(), fina) }

/// Busca la skin publica de ese jugador en Mojang y la pone en el personaje.
pub fn poner_nick(nick: String) {
    let nick = nick.trim().to_string();
    if !(3..=16).contains(&nick.len()) || !nick.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return avisar("Ese nombre no es válido: de 3 a 16 letras, números o _.", true);
    }
    ajustar(|a| a.nick = nick.clone());
    RT.spawn(async move {
        match bajar_skin(&nick).await {
            Ok((b, fina)) => if let Some(s) = leer_skin(&b, fina) {
                let _ = fs::write(ruta("launcher-skin.png"), &b);
                let marca = ruta("launcher-skin.fina");
                let _ = if fina { fs::write(marca, "") } else { fs::remove_file(marca) };
                let mut g = d();
                g.cara = imagen_rgba(&s.cara);
                g.skin = Arc::new(s);
            },
            // Sin skin propia: la de serie, y no la que dejo otra cuenta
            Err(Cod(502)) => {
                let _ = fs::remove_file(ruta("launcher-skin.png"));
                let s = Skin::de_serie();
                let mut g = d();
                g.cara = imagen_rgba(&s.cara);
                g.skin = Arc::new(s);
            }
            // Mojang no responde: se queda la de la ultima vez, sin molestar
            Err(_) => {}
        }
    });
}
async fn bajar_skin(nick: &str) -> Res<(Vec<u8>, bool)> {
    use base64::Engine;
    let c = core::http();
    let pedir = |u: String| { let c = c.clone(); async move { core::e(c.get(u).send().await, 501) } };
    let r = pedir(format!("https://api.mojang.com/users/profiles/minecraft/{nick}")).await?;
    if matches!(r.status().as_u16(), 204 | 404) { return Err(Cod(502)); }
    let v: Value = core::e(r.json().await, 501)?;
    let id = v["id"].as_str().filter(|i| i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(Cod(502))?;
    let v: Value = core::e(pedir(format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}")).await?.json().await, 501)?;
    let t = base64::engine::general_purpose::STANDARD.decode(v["properties"][0]["value"].as_str().unwrap_or("")).unwrap_or_default();
    let t: Value = serde_json::from_slice(&t).unwrap_or(Value::Null);
    let s = &t["textures"]["SKIN"];
    let url = s["url"].as_str().ok_or(Cod(502))?.replace("http://", "https://");
    if !url.starts_with("https://textures.minecraft.net/") { return Err(Cod(503)); }
    let b = core::e(pedir(url).await?.bytes().await, 501)?;
    Ok((b.to_vec(), s["metadata"]["model"] == "slim"))
}
