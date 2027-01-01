//! Personaje y cosmeticos: lee los mismos archivos que el juego (.bbmodel, capas, efectos) y los anima igual.
//! Medidas en unidades de Blockbench: pies en y=0, cuello en y=24, mirando a -Z.
use crate::{core, r3d::{*, M}};
use image::RgbaImage;
use serde_json::Value;
use std::{collections::HashMap, f32::consts::PI, sync::{Arc, LazyLock, Mutex}};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ranura { Alas, Cabeza, Bandana, Cara, Mochila, Capa, Mascota, Aura, Etiqueta, Alfombrilla }
use Ranura::*;
impl Ranura {
    pub const TODAS: [Ranura; 10] = [Alas, Cabeza, Bandana, Cara, Mochila, Capa, Mascota, Aura, Etiqueta, Alfombrilla];
    /// Nombre que usa la configuracion del juego.
    pub fn clave(self) -> &'static str { ["BACK", "HAT", "BANDANA", "FACE", "PACK", "CAPE", "PET", "AURA", "TAG", "PAD"][self as usize] }
    pub fn nombre(self) -> &'static str { ["Alas", "Cabeza", "Bandanas", "Cara", "Mochilas", "Capas", "Mascotas", "Auras", "Etiquetas", "Alfombrillas"][self as usize] }
    pub fn icono(self) -> &'static str { ["feather", "crown", "ribbon", "glasses", "backpack", "flag", "paw-print", "orbit", "tag", "keyboard"][self as usize] }
    fn de(c: &str) -> Option<Self> { Self::TODAS.into_iter().find(|r| r.clave() == c) }
    /// Lo que se quita al ponerse algo de esta ranura (igual que en el juego).
    pub fn estorba(self) -> &'static [Ranura] { match self { Mochila => &[Alas, Capa], Alas | Capa => &[Mochila], _ => &[] } }
    pub fn de_espaldas(self) -> bool { matches!(self, Alas | Mochila | Capa) }
}

/// Entrada del catalogo; `v` guarda el resto de propiedades del JSON del mod.
pub struct Cosmetico { pub id: String, pub nombre: String, pub ranura: Ranura, tipo: Tipo, v: Value }
#[derive(PartialEq)]
enum Tipo { Modelo, Capa, Manto, Efecto, Etiqueta, Alfombrilla }

fn json(n: &str) -> Vec<Value> { core::cosmetico(n).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
pub static CATALOGO: LazyLock<Vec<Arc<Cosmetico>>> = LazyLock::new(|| {
    let mut l = vec![];
    for (f, tipo) in [("models", 0), ("mantos", 2), ("capes", 1), ("efectos", 3), ("tags", 4), ("alfombrillas", 5)] {
        for v in json(&format!("{f}.json")) {
            let ranura = match tipo { 1 | 2 => Some(Capa), 4 => Some(Etiqueta), 5 => Some(Alfombrilla), _ => v["slot"].as_str().and_then(Ranura::de) };
            let (Some(id), Some(ranura)) = (v["id"].as_str(), ranura) else { continue };
            l.push(Arc::new(Cosmetico {
                id: id.into(), nombre: v["name"].as_str().unwrap_or(id).into(), ranura,
                tipo: [Tipo::Modelo, Tipo::Capa, Tipo::Manto, Tipo::Efecto, Tipo::Etiqueta, Tipo::Alfombrilla].into_iter().nth(tipo).unwrap(), v,
            }));
        }
    }
    l
});
pub fn buscar(r: Ranura, id: &str) -> Option<Arc<Cosmetico>> { CATALOGO.iter().find(|c| c.ranura == r && c.id == id).cloned() }

fn f(v: &Value, k: &str, d: f32) -> f32 { v[k].as_f64().map_or(d, |x| x as f32) }
fn v3(v: &Value) -> V3 { std::array::from_fn(|i| v[i].as_f64().unwrap_or(0.) as f32) }
fn color(s: &str) -> [f32; 3] { let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xffffff); [16, 8, 0].map(|k| (n >> k & 255) as f32 / 255.) }

// ------------------------------------------------------------------ mallas
struct Cara { v: [V3; 4], uv: [[f32; 2]; 4], n: V3 }
struct Hueso { nombre: String, piv: V3, caras: Vec<Cara>, cy: f32 }
pub struct Modelo { huesos: Vec<Hueso>, tex: Arc<Textura>, esq: Option<Esqueleto> }

/// Huesos anidados y la animacion "reposo" del .bbmodel (igual que Esqueleto.kt en el juego).
struct Esqueleto { raices: Vec<Nodo>, largo: f32 }
struct Nodo { h: Hueso, giro: V3, pistas: [Vec<(f32, V3, u8)>; 3], hijos: Vec<Nodo> }
fn pista(p: &[(f32, V3, u8)], t: f32, base: V3) -> V3 {
    let (Some(a), Some(b)) = (p.first(), p.last()) else { return base };
    if t <= a.0 { return a.1; }
    if t >= b.0 { return b.1; }
    let i = p.partition_point(|k| k.0 <= t) - 1;
    let (a, b) = (&p[i], &p[i + 1]);
    let k = (t - a.0) / (b.0 - a.0).max(1e-5);
    if a.2 == 2 { return a.1; }
    if a.2 != 1 && b.2 != 1 { return std::array::from_fn(|e| a.1[e] + (b.1[e] - a.1[e]) * k); }
    let (o, u) = (p[i.saturating_sub(1)].1, p[(i + 2).min(p.len() - 1)].1);
    std::array::from_fn(|e| { let (o, p, s, u) = (o[e], a.1[e], b.1[e], u[e]); 0.5 * (2. * p + (s - o) * k + (2. * o - 5. * p + 4. * s - u) * k * k + (3. * p - o - 3. * s + u) * k * k * k) })
}
fn animado(l: &mut Lienzo, n: &Nodo, tex: &Arc<Textura>, v: &Value, m: M, t: f32, s: f32, todo: bool) {
    let r = pista(&n.pistas[0], s, [0.; 3]);
    let p = pista(&n.pistas[1], s, [0.; 3]);
    let mut e = pista(&n.pistas[2], s, [1.; 3]);
    let nom = n.h.nombre.as_str();
    if nom.starts_with("ojos") && t % 90. < 5. { e[1] *= (1. - (t % 90. / 5. * PI).sin() * 1.1).max(0.08); }
    let g = v["giros"][nom].as_f64().unwrap_or(0.) as f32;
    let giro = M::rz(n.giro[2] + r[2]) * M::ry(n.giro[1] + r[1]) * M::rx(n.giro[0] + r[0]) * M::rz(-(t * g % 360.)) * M::s(e[0], e[1], e[2]);
    let m = m * M::t(p[0], p[1], p[2]) * giro.en(n.h.piv);
    let brilla = todo || v["brilla"].as_array().is_some_and(|b| b.iter().any(|x| x == nom));
    caras(l, &n.h, tex, m, brilla);
    for h in &n.hijos { animado(l, h, tex, v, m, t, s, todo); }
}

fn girar(p: V3, o: V3, r: V3) -> V3 { if r == [0.; 3] { p } else { (M::rz(r[2]) * M::ry(r[1]) * M::rx(r[0])).en(o).p(p) } }

fn cubo(e: &Value, padres: &[&Value], w: f32, h: f32, o: &mut Vec<Cara>) {
    if e["visibility"] == false { return; }
    let inf = f(e, "inflate", 0.);
    let ([x1, y1, z1], [x2, y2, z2]) = (v3(&e["from"]).map(|c| c - inf), v3(&e["to"]).map(|c| c + inf));
    let (org, rot) = (v3(&e["origin"]), v3(&e["rotation"]));
    let caras: [(&str, [V3; 4], V3, f32); 6] = [
        ("north", [[x2, y2, z1], [x1, y2, z1], [x1, y1, z1], [x2, y1, z1]], [0., 0., -1.], z2 - z1),
        ("south", [[x1, y2, z2], [x2, y2, z2], [x2, y1, z2], [x1, y1, z2]], [0., 0., 1.], z2 - z1),
        ("east", [[x2, y2, z2], [x2, y2, z1], [x2, y1, z1], [x2, y1, z2]], [1., 0., 0.], x2 - x1),
        ("west", [[x1, y2, z1], [x1, y2, z2], [x1, y1, z2], [x1, y1, z1]], [-1., 0., 0.], x2 - x1),
        ("up", [[x1, y2, z1], [x2, y2, z1], [x2, y2, z2], [x1, y2, z2]], [0., 1., 0.], y2 - y1),
        ("down", [[x1, y1, z2], [x2, y1, z2], [x2, y1, z1], [x1, y1, z1]], [0., -1., 0.], y2 - y1),
    ];
    for (k, vs, n, grosor) in caras {
        let c = &e["faces"][k];
        if c["texture"].is_null() || c["texture"].is_boolean() || !c["uv"].is_array() { continue; }
        let q: [f32; 4] = std::array::from_fn(|i| c["uv"][i].as_f64().unwrap_or(0.) as f32 / if i % 2 == 0 { w } else { h });
        let mut uv = [[q[0], q[1]], [q[2], q[1]], [q[2], q[3]], [q[0], q[3]]];
        uv.rotate_right((f(c, "rotation", 0.) as usize / 90) & 3);
        let sep = if grosor < 0.01 { 0.035 } else { 0. }; // laminas: las dos caras se separan un pelo
        let mut vs = vs.map(|p| girar([p[0] + n[0] * sep, p[1] + n[1] * sep, p[2] + n[2] * sep], org, rot));
        let mut n = girar(n, [0.; 3], rot);
        for g in padres.iter().rev() {
            let (go, gr) = (v3(&g["origin"]), v3(&g["rotation"]));
            vs = vs.map(|p| girar(p, go, gr));
            n = girar(n, [0.; 3], gr);
        }
        o.push(Cara { v: vs, uv, n });
    }
}
impl Hueso {
    fn nuevo(nombre: &str, piv: V3, caras: Vec<Cara>) -> Self {
        let ys = caras.iter().flat_map(|c| c.v.iter().map(|v| v[1]));
        let (a, b) = ys.fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
        Self { nombre: nombre.into(), piv, cy: if caras.is_empty() { 24. } else { (a + b) / 2. }, caras }
    }
}
fn leer(id: &str) -> Option<Modelo> {
    let b: Value = serde_json::from_slice(&core::cosmetico(&format!("models/{id}.bbmodel"))?).ok()?;
    let t = &b["textures"][0];
    let (w, h) = (f(t, "uv_width", f(&b["resolution"], "width", 16.)), f(t, "uv_height", f(&b["resolution"], "height", 16.)));
    use base64::Engine;
    let im = base64::engine::general_purpose::STANDARD.decode(t["source"].as_str()?.split_once(',')?.1).ok()?;
    let tex = Textura::nueva(&image::load_from_memory(&im).ok()?.to_rgba8(), false);
    let cubos: HashMap<&str, &Value> = b["elements"].as_array()?.iter().filter_map(|e| Some((e["uuid"].as_str()?, e))).collect();
    fn andar<'a>(n: &'a Value, padres: &mut Vec<&'a Value>, cubos: &HashMap<&str, &Value>, w: f32, h: f32, o: &mut Vec<Cara>) {
        if let Some(u) = n.as_str() {
            if let Some(c) = cubos.get(u) { cubo(c, padres, w, h, o); }
        } else if n["visibility"] != false {
            padres.push(n);
            for c in n["children"].as_array().into_iter().flatten() { andar(c, padres, cubos, w, h, o); }
            padres.pop();
        }
    }
    let (mut huesos, mut suelto) = (vec![], vec![]);
    for n in b["outliner"].as_array()? {
        let mut o = vec![];
        if n.is_string() { andar(n, &mut vec![], &cubos, w, h, &mut suelto); continue; }
        andar(n, &mut vec![], &cubos, w, h, &mut o);
        huesos.push(Hueso::nuevo(n["name"].as_str().unwrap_or(""), v3(&n["origin"]), o));
    }
    if !suelto.is_empty() { huesos.push(Hueso::nuevo("root", [0., 24., 0.], suelto)); }
    let esq = b["animations"].as_array().and_then(|a| a.iter().find(|a| a["name"] == "reposo")).map(|a| {
        // Hasta la version 5 los giros X/Y y la posicion X se guardaban con el signo cambiado
        let viejo = b["meta"]["format_version"].as_str().and_then(|v| v.split('.').next()?.parse::<u32>().ok()).unwrap_or(4) < 5;
        let num = |v: &Value| v.as_f64().map_or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()).unwrap_or(0.), |x| x as f32);
        let pistas = |id: &str| ["rotation", "position", "scale"].map(|canal| {
            let mut p: Vec<(f32, V3, u8)> = a["animators"][id]["keyframes"].as_array().into_iter().flatten().filter(|k| k["channel"] == canal).filter_map(|k| {
                let d = k["data_points"].as_array()?.last()?;
                let mut q = [num(&d["x"]), num(&d["y"]), num(&d["z"])];
                if viejo && canal != "scale" { q[0] = -q[0]; if canal == "rotation" { q[1] = -q[1]; } }
                Some((f(k, "time", 0.), q, match k["interpolation"].as_str() { Some("catmullrom") => 1, Some("step") => 2, _ => 0 }))
            }).collect();
            p.sort_by(|a, b| a.0.total_cmp(&b.0));
            p
        });
        fn nodo(n: &Value, cubos: &HashMap<&str, &Value>, w: f32, h: f32, pistas: &dyn Fn(&str) -> [Vec<(f32, V3, u8)>; 3]) -> Nodo {
            let (mut o, mut hijos) = (vec![], vec![]);
            for c in n["children"].as_array().into_iter().flatten() {
                if let Some(u) = c.as_str() { if let Some(c) = cubos.get(u) { cubo(c, &[], w, h, &mut o); } } else if c["visibility"] != false { hijos.push(nodo(c, cubos, w, h, pistas)); }
            }
            Nodo { h: Hueso::nuevo(n["name"].as_str().unwrap_or(""), v3(&n["origin"]), o), giro: v3(&n["rotation"]), pistas: pistas(n["uuid"].as_str().unwrap_or("")), hijos }
        }
        Esqueleto { raices: b["outliner"].as_array().into_iter().flatten().filter(|n| n.is_object()).map(|n| nodo(n, &cubos, w, h, &pistas)).collect(), largo: f(a, "length", 1.).max(0.05) }
    });
    Some(Modelo { huesos, tex, esq })
}

type Cache<T> = LazyLock<Mutex<HashMap<String, Option<Arc<T>>>>>;
fn recordar<T>(c: &Cache<T>, k: &str, hacer: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
    if let Some(x) = c.lock().unwrap().get(k) { return x.clone(); }
    let x = hacer().map(Arc::new);
    c.lock().unwrap().insert(k.into(), x.clone());
    x
}
static MODELOS: Cache<Modelo> = LazyLock::new(Default::default);
static SILUETAS: Cache<Arc<Textura>> = LazyLock::new(Default::default);
static TELAS: Cache<Vec<Arc<Textura>>> = LazyLock::new(Default::default);
fn modelo(id: &str) -> Option<Arc<Modelo>> { recordar(&MODELOS, id, || leer(id)) }
/// Fotogramas de una capa o etiqueta; `alto` es la proporcion alto/ancho de cada uno.
fn fotogramas(ruta: &str, alto: f32, suave: bool) -> Option<Arc<Vec<Arc<Textura>>>> {
    recordar(&TELAS, ruta, || {
        let im = image::load_from_memory(&core::cosmetico(ruta)?).ok()?.to_rgba8();
        let h = (im.width() as f32 * alto) as u32;
        Some((0..(im.height() / h).max(1)).map(|i| Textura::nueva(&image::imageops::crop_imm(&im, 0, i * h, im.width(), h.min(im.height())).to_image(), suave)).collect())
    })
}

impl Cosmetico {
    /// Deja listo en memoria todo lo que hace falta para dibujarlo.
    pub fn cargar(&self) {
        match self.tipo {
            Tipo::Modelo | Tipo::Efecto => { modelo(&self.id); }
            Tipo::Manto => { self.tela(); modelo(self.v["cuello"].as_str().unwrap_or("")); }
            _ => { self.tela(); }
        }
    }
    fn ruta(&self) -> String {
        match self.tipo {
            Tipo::Manto => format!("mantos/{}.png", self.v["archivo"].as_str().unwrap_or("")),
            Tipo::Capa => format!("capes/{}.png", self.id),
            Tipo::Alfombrilla => format!("alfombrillas/{}.png", self.id),
            _ => format!("tags/{}.png", self.id),
        }
    }
    /// Suelta su modelo y sus texturas; si vuelve a hacer falta se leen otra vez.
    pub fn olvidar(&self) {
        MODELOS.lock().unwrap().remove(&self.id);
        if let Some(n) = self.v["cuello"].as_str() { MODELOS.lock().unwrap().remove(n); }
        TELAS.lock().unwrap().remove(&self.ruta());
        SILUETAS.lock().unwrap().remove(&self.id);
    }
    fn tela(&self) -> Option<Arc<Vec<Arc<Textura>>>> {
        match self.tipo {
            Tipo::Manto => fotogramas(&format!("mantos/{}.png", self.v["archivo"].as_str()?), 1.5, true),
            Tipo::Capa => fotogramas(&format!("capes/{}.png", self.id), 0.5, true),
            Tipo::Alfombrilla => recordar(&TELAS, &format!("alfombrillas/{}.png", self.id), || {
                // El atlas del juego trae el raton aparte: se pone en su sitio
                let im = image::load_from_memory(&core::cosmetico(&format!("alfombrillas/{}.png", self.id))?).ok()?.to_rgba8();
                let mut a = image::imageops::crop_imm(&im, 0, 0, 768, 256).to_image();
                image::imageops::overlay(&mut a, &image::imageops::crop_imm(&im, 420, 264, 90, 146).to_image(), 570, 55);
                Some(vec![Textura::nueva(&a, true)])
            }),
            Tipo::Etiqueta => fotogramas(&format!("tags/{}.png", self.id), 1., false),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ dibujo
const BLANCO: [f32; 4] = [1.; 4];
fn caras(l: &mut Lienzo, h: &Hueso, tex: &Arc<Textura>, m: M, brillo: bool) {
    for c in &h.caras {
        let t = if brillo { BLANCO } else { luz(m.d(c.n)) };
        l.cara(std::array::from_fn(|i| Vert { p: m.p(c.v[i]), uv: c.uv[i], c: t }), Some(tex));
    }
}
/// Giros con los signos del juego (alli la Y va hacia abajo), alrededor del pivote del hueso.
fn mover(h: &Hueso, r: V3) -> M { (M::rz(-r[2]) * M::ry(r[1]) * M::rx(-r[0])).en(h.piv) }

/// Movimiento comun de los huesos con nombre propio (ModelCosmetic.animator).
fn animar(h: &Hueso, v: &Value, t: f32) -> M {
    let al = (t * f(v, "wingSpeed", 1.) * 0.12).sin() * 12. * f(v, "wingAmp", 1.);
    let q = t % 80.;
    let tic = if q < 8. { (q / 8. * PI).sin() * 18. } else { 0. };
    match h.nombre.as_str() {
        "wing_left" => mover(h, [0., al, 0.]),
        "wing_right" => mover(h, [0., -al, 0.]),
        "spin" => mover(h, [0., t * f(v, "spinSpeed", 4.) % 360., 0.]),
        "bob" => M::t(0., (t * 0.1).sin() * 0.6, 0.),
        "sway" => mover(h, [(t * 0.15).sin() * 12., 0., (t * 0.11).cos() * 6.]),
        "ear_left" => mover(h, [0., 0., -tic]),
        "ear_right" => mover(h, [0., 0., tic]),
        _ => M::I,
    }
}

struct Orbita<'a> { v: &'a Value, r: f32, y: f32, vel: f32, fase: f32, tx: f32, tz: f32, sube: f32 }
impl<'a> Orbita<'a> {
    fn de(v: &'a Value) -> Self { Self { v, r: f(v, "r", 10.), y: f(v, "y", 0.), vel: f(v, "vel", 1.), fase: f(v, "fase", 0.), tx: f(v, "tx", 0.), tz: f(v, "tz", 0.), sube: f(v, "sube", 0.) } }
    /// Posicion respecto a su centro, `atras` grados por detras.
    fn punto(&self, t: f32, atras: f32) -> V3 {
        let (z, x) = ((self.fase + t * self.vel - atras) * PI / 180.).sin_cos();
        let (x, z) = (x * self.r, z * self.r);
        let alto = if self.sube == 0. { 0. } else { (self.y + self.sube * (t - atras / self.vel)).rem_euclid(34.) - self.y };
        [x, z * (self.tx * PI / 180.).sin() + x * (self.tz * PI / 180.).sin() + alto, z]
    }
}

fn efecto(l: &mut Lienzo, c: &Cosmetico, md: &Modelo, base: M, t: f32) {
    let v = &c.v;
    let brillo = v["glow"] == true;
    let luzp = v["luz"] == true || brillo;
    let orb: Vec<Orbita> = v["orbitas"].as_array().into_iter().flatten().map(Orbita::de).collect();
    let en_orbita = |n: &str| orb.iter().any(|o| o.v["hueso"].as_str().is_some_and(|h| n == h || n.strip_prefix(h).is_some_and(|s| ["_ai", "_ad", "_cola"].contains(&s))));
    let giro = |n: &str| v["giros"][n].as_f64().unwrap_or(0.) as f32;
    // La mascota esta modelada alrededor de (0, 24, 0)
    let cen = |m: M| m * M::t(0., -24., 0.);
    if let (Mascota, Some(e)) = (c.ranura, &md.esq) {
        for n in &e.raices { animado(l, n, &md.tex, v, cen(base), t, t / 20. % e.largo, luzp); }
        return;
    }
    if c.ranura == Mascota {
        for h in md.huesos.iter().filter(|h| !en_orbita(&h.nombre)) {
            let n = h.nombre.as_str();
            let g = t * giro(n) % 360.;
            let m = if n.starts_with("cara") {
                let k = 1. + if giro(n) != 0. { 0.045 } else { 0.025 } * (t * 0.16 + giro(n) * 1.3).sin();
                cen(base.de_cara() * M::rz(-g) * M::s(k, k, 1.))
            } else if n.starts_with("disco") {
                let e = if v["ejes"][n].is_array() { &v["ejes"][n] } else { &v["tilt"] };
                cen(base * M::rz(-(e[1].as_f64().unwrap_or(0.) as f32)) * M::rx(-(e[0].as_f64().unwrap_or(0.) as f32)) * M::ry(g))
            } else if n.starts_with("rueda") { cen(base * M::rz(-g))
            } else if n.starts_with("ala_") && n.len() > 5 {
                let s = if n.as_bytes()[4] == b'd' { 1. } else { -1. };
                let q = t * 0.13 + (n.as_bytes()[5] as f32 - 48.) * 1.9;
                cen(base) * mover(h, [0., s * (8. + 15. * q.sin()), s * 7. * (q - 0.7).sin()])
            } else if n.starts_with("ojos") {
                let q = t % 90.;
                let p = if q < 5. { q / 5. } else if (8. ..13.).contains(&q) && (t / 90.) as i32 % 3 == 0 { (q - 8.) / 5. } else { -1. };
                cen(base) * M::s(1., if p < 0. { 1. } else { (1. - (p * PI).sin() * 1.1).max(0.08) }, 1.).en([0., h.cy, 0.])
            } else if n.starts_with("late") { let k = (t * 0.13).sin() * 0.022; cen(base * M::s(1. + k, 1. - k, 1. + k))
            } else if n == "llama" { cen(base) * M::s(1., 0.85 + 0.2 * (t * 1.9).sin() + 0.1 * (t * 3.1).sin(), 1.).en(h.piv)
            } else if n.starts_with("sway") { cen(base) * mover(h, [(t * 0.13 + h.piv[0] * 1.7).sin() * 9., 0., (t * 0.1 + h.piv[2] * 1.7).cos() * 7.])
            } else { cen(base) * animar(h, v, t) };
            caras(l, h, &md.tex, m, luzp);
        }
    }
    let hueso = |n: &str| md.huesos.iter().find(|h| h.nombre == n);
    for o in &orb {
        let mut cc = [0., o.y, 0.];
        if let Some(p) = o.v["padre"].as_str().and_then(|p| orb.iter().find(|q| q.v["hueso"] == p)) {
            let q = p.punto(t, 0.);
            cc = [q[0], q[1] + p.y, q[2]];
        }
        let nom = o.v["hueso"].as_str().unwrap_or("");
        let estela = o.v["estela"].as_str();
        if let Some(col) = estela {
            // Cinta que se afina y se apaga, de cara a la camara
            let (col, n, largo, ancho) = (color(col), 22, f(o.v, "largo", 0.), f(o.v, "ancho", 0.5));
            let mut antes: Option<[Vert; 2]> = None;
            for i in 0..=n {
                let k = i as f32 / n as f32;
                let g = 2. + k * largo;
                let en = |a: V3| base.p([a[0] + cc[0], a[1] + cc[1], a[2] + cc[2]]);
                let (raw, a, s) = (o.punto(t, g), en(o.punto(t, g)), en(o.punto(t, g + 2.)));
                let nn = norma(cruz(resta(s, a), [0., 0., 1.]));
                let esc = (base.0[0][0].powi(2) + base.0[1][0].powi(2) + base.0[2][0].powi(2)).sqrt();
                let w = ancho / 2. * (1. - k) * esc;
                let mut al = 0.67 * (1. - k) * (1. - k * 0.4);
                if o.sube != 0. { let q = raw[1] + o.y; al *= (q / 5.).min((34. - q) / 5.).clamp(0., 1.); }
                let vt = |s: f32| Vert { p: [a[0] + nn[0] * w * s, a[1] + nn[1] * w * s, a[2] + nn[2] * w * s], uv: [0.; 2], c: [col[0], col[1], col[2], al.min(0.96)] };
                let par = [vt(1.), vt(-1.)];
                if let Some(p) = antes { l.cara([p[0], p[1], par[1], par[0]], None); }
                antes = Some(par);
            }
        }
        let Some(h) = hueso(nom) else { continue };
        let p = o.punto(t, 0.);
        let mut m = base * M::t(cc[0] + p[0], cc[1] + p[1], cc[2] + p[2]);
        if o.sube != 0. { let q = p[1] + o.y; let k = (q / 4.).min((34. - q) / 4.).clamp(0., 1.); if k < 0.02 { continue; } m = m * M::s(k, k, k); }
        let (gir, ale) = (f(o.v, "giro", 0.), f(o.v, "aleteo", 0.));
        m = if nom.starts_with("rayo") {
            let q = (t + o.fase) % 46.;
            if !(q < 4. || (7. ..=16.).contains(&q)) { continue; }
            m * M::ry(o.fase)
        } else if ale != 0. { m * M::ry(180. - (o.fase + t * o.vel) % 360.) * M::rx(-(t * 0.07 + o.fase).sin() * 12.)
        } else if nom.starts_with("cara") { let k = if estela.is_none() { 0.65 + 0.35 * (t * 0.21 + o.fase).sin() } else { 1. }; m.de_cara() * M::s(k, k, k)
        } else if gir != 0. { (if f(o.v, "inclina", 0.) != 0. { m * M::rz(-o.tz) } else { m }) * M::rx(-o.tx * 1.6) * M::ry(t * gir % 360.)
        } else { m * M::ry(-(o.fase + t * o.vel) % 360. + 90.) };
        let m = cen(m);
        caras(l, h, &md.tex, m, luzp);
        if ale != 0. {
            let g = (t * f(o.v, "ritmo", 0.5) + o.fase).sin() * ale;
            for (s, r) in [("_ai", [0., 0., g]), ("_ad", [0., 0., -g]), ("_cola", [0., g * 0.6, 0.])] {
                if let Some(h) = hueso(&format!("{nom}{s}")) { caras(l, h, &md.tex, m * mover(h, r), luzp); }
            }
        }
    }
}

/// Capa de tela en reposo, con una brisa suave (la misma malla que en el juego).
fn tela(l: &mut Lienzo, c: &Cosmetico, m: M, t: f32) {
    let Some(fr) = c.tela() else { return };
    let v = &c.v;
    let manto = c.tipo == Tipo::Manto;
    let (arriba, abajo, largo, pliegue) = if manto { (f(v, "arriba", 9.4), f(v, "abajo", 14.5), f(v, "largo", 20.5), 1.35) } else { (9.6, 11.6, 17., 0.95) };
    const F: usize = 16;
    const C: usize = 12;
    let fase = t * 0.09;
    let brisa = 0.16 + 0.08 * (t * 0.021).sin();
    let mut p = [[[0f32; 3]; C + 1]; F + 1];
    let (mut py, mut pz) = (0., 0.);
    for i in 0..=F {
        let k = i as f32 / F as f32;
        let an = arriba + (abajo - arriba) * k.powf(0.8);
        let ola = (fase * 1.7 - k * 5.5).sin() * k * (0.35 + 2. * brisa);
        for j in 0..=C {
            let u = j as f32 / C as f32 * 2. - 1.;
            let fold = (u * 5.2 + 0.7 + 0.5 * (fase * 0.6).sin()).sin() * 0.55 + (u * 9.3 - fase * 0.8).sin() * 0.25;
            p[i][j] = [u * an / 2., 24. - py, 2.16 + (pz + ola + fold * pliegue * k * (0.8 + brisa) - u * u * 0.55 * (1. - k) + 0.11 * (1. - k)).max(0.02)];
        }
        let a = (6. + k * 3.5 + brisa * 14. * k) * PI / 180.;
        py += largo / F as f32 * a.cos();
        pz += largo / F as f32 * a.sin();
    }
    let ms = f(v, "frameMs", 0.);
    let pos = if fr.len() > 1 && ms > 0. { (t * 50. / ms) % fr.len() as f32 } else { 0. };
    let (a, b, mez) = (&fr[pos as usize % fr.len()], &fr[(pos as usize + 1) % fr.len()], pos.fract());
    let brillo = manto && v["glow"] == true;
    let forro = v["forro"].as_str().map(color);
    let zona = if manto { [0., 0., 1., 1.] } else { [1. / 64., 1. / 32., 11. / 64., 17. / 32.] };
    let nor: Vec<Vec<V3>> = (0..=F).map(|i| (0..=C).map(|j| norma(cruz(resta(p[(i + 1).min(F)][j], p[i.saturating_sub(1)][j]), resta(p[i][(j + 1).min(C)], p[i][j.saturating_sub(1)])))).collect()).collect();
    let mut capa = |tex: Option<&Arc<Textura>>, z: [f32; 4], dentro: bool, tono: [f32; 4]| {
        let (g, s) = if dentro { (-0.35, -1.) } else { (0., 1.) };
        for i in 0..F { for j in 0..C {
            let vt = |i: usize, j: usize| {
                let (q, n) = (p[i][j], nor[i][j]);
                let lz = if brillo && !dentro { BLANCO } else { luz(m.d(n.map(|c| c * s))) };
                let k = j as f32 / C as f32;
                Vert { p: m.p([q[0] + n[0] * g, q[1] + n[1] * g, q[2] + n[2] * g]), uv: [z[0] + (z[2] - z[0]) * if dentro && !manto { 1. - k } else { k }, z[1] + (z[3] - z[1]) * i as f32 / F as f32], c: std::array::from_fn(|q| lz[q] * tono[q]) }
            };
            l.cara([vt(i, j), vt(i, j + 1), vt(i + 1, j + 1), vt(i + 1, j)], tex);
        } }
    };
    if manto {
        let k = forro.unwrap_or([0.1; 3]);
        capa(Some(&silueta(c, a)), zona, true, [k[0] * 1.3, k[1] * 1.3, k[2] * 1.3, 1.]);
    } else { capa(Some(a), [12. / 64., 1. / 32., 22. / 64., 17. / 32.], true, BLANCO); }
    capa(Some(a), zona, false, BLANCO);
    if mez > 0.03 { capa(Some(b), zona, false, [1., 1., 1., mez.min(0.96)]); }
}
/// La forma de un manto en blanco, para teñir el forro.
fn silueta(c: &Cosmetico, a: &Arc<Textura>) -> Arc<Textura> {
    recordar(&SILUETAS, &c.id, || {
        let im = image::load_from_memory(&core::cosmetico(&format!("mantos/{}.png", c.v["archivo"].as_str()?))?).ok()?.to_rgba8();
        let mut im = image::imageops::crop_imm(&im, 0, 0, im.width(), im.width() * 3 / 2).to_image();
        im.pixels_mut().for_each(|p| p.0 = [255, 255, 255, p.0[3]]);
        Some(Textura::nueva(&im, true))
    }).map_or(a.clone(), |x| (*x).clone())
}

// ------------------------------------------------------------------ jugador
pub struct Skin { tex: Arc<Textura>, fina: bool, pub cara: RgbaImage }
impl Skin {
    pub fn nueva(im: RgbaImage, fina: bool) -> Option<Self> {
        if im.width() != 64 || (im.height() != 64 && im.height() != 32) { return None; }
        // Skins antiguas de 64x32: las piernas y brazos izquierdos son copia de los derechos
        let im = if im.height() == 32 {
            let mut n = RgbaImage::new(64, 64);
            image::imageops::replace(&mut n, &im, 0, 0);
            for (o, d) in [(0, 16), (40, 32)] { let q = image::imageops::crop_imm(&im, o, 16, 16, 16).to_image(); image::imageops::replace(&mut n, &q, d, 48); }
            n
        } else { im };
        let mut cara = image::imageops::crop_imm(&im, 8, 8, 8, 8).to_image();
        image::imageops::overlay(&mut cara, &image::imageops::crop_imm(&im, 40, 8, 8, 8).to_image(), 0, 0);
        let cara = image::imageops::resize(&cara, 96, 96, image::imageops::Nearest);
        Some(Self { tex: Textura::nueva(&im, false), fina, cara })
    }
    pub fn de_serie() -> Self { Self::nueva(image::load_from_memory(include_bytes!("../recursos/skin.png")).unwrap().to_rgba8(), false).unwrap() }
}

fn parte(u: f32, v: f32, p: V3, t: V3, inf: f32) -> Vec<Cara> {
    let [w, h, d] = t;
    let c = |a: f32, b: f32, c: f32, e: f32| serde_json::json!({"uv": [a, b, c, e], "texture": 0});
    let e = serde_json::json!({"from": p, "to": [p[0] + w, p[1] + h, p[2] + d], "inflate": inf, "faces": {
        "east": c(u, v + d, u + d, v + d + h), "north": c(u + d, v + d, u + d + w, v + d + h), "west": c(u + d + w, v + d, u + 2. * d + w, v + d + h),
        "south": c(u + 2. * d + w, v + d, u + 2. * d + 2. * w, v + d + h), "up": c(u + d + w, v + d, u + d, v), "down": c(u + d + 2. * w, v, u + d + w, v + d)}});
    let mut o = vec![];
    cubo(&e, &[], 64., 64., &mut o);
    o
}
fn cuerpo(fina: bool) -> Arc<Vec<Hueso>> {
    static C: LazyLock<[Arc<Vec<Hueso>>; 2]> = LazyLock::new(|| [false, true].map(|fina| {
        let b = if fina { 3. } else { 4. };
        let mk = |n: &str, piv: V3, u: [f32; 4], p: V3, t: V3| { let mut c = parte(u[0], u[1], p, t, 0.); c.extend(parte(u[2], u[3], p, t, if n == "cabeza" { 0.5 } else { 0.25 })); Hueso::nuevo(n, piv, c) };
        Arc::new(vec![
            mk("cabeza", [0., 24., 0.], [0., 0., 32., 0.], [-4., 24., -4.], [8., 8., 8.]),
            mk("torso", [0., 24., 0.], [16., 16., 16., 32.], [-4., 12., -2.], [8., 12., 4.]),
            mk("der", [5., 22., 0.], [40., 16., 40., 32.], [4., 12., -2.], [b, 12., 4.]),
            mk("izq", [-5., 22., 0.], [32., 48., 48., 48.], [-4. - b, 12., -2.], [b, 12., 4.]),
            mk("pd", [1.9, 12., 0.], [0., 16., 0., 32.], [0., 0., -2.], [4., 12., 4.]),
            mk("pi", [-1.9, 12., 0.], [16., 48., 0., 48.], [-4., 0., -2.], [4., 12., 4.]),
        ])
    }));
    C[fina as usize].clone()
}

#[derive(Clone, Copy, Default)]
pub struct Pose { pub giro: f32, pub cabeza: [f32; 2], pub saludo: f32, /** ticks */ pub t: f32 }

pub fn jugador(l: &mut Lienzo, skin: &Skin, puesto: &[Arc<Cosmetico>], q: Pose) {
    let t = q.t;
    let base = M::ry(180. + q.giro);
    let cab = base * (M::ry(q.cabeza[0]) * M::rx(q.cabeza[1])).en([0., 24., 0.]);
    let s = q.saludo;
    for h in cuerpo(skin.fina).iter() {
        let m = match h.nombre.as_str() {
            "cabeza" => cab,
            // El brazo saluda: sube de lado y se balancea
            "der" => base * M::t(0., 0., -0.3 * s) * (M::rz((2.5 + (t * 0.09).cos() * 2.) * (1. - s) + s * (152. + (t * 0.55).sin() * 13.)) * M::rx((t * 0.067).sin() * 3. * (1. - s))).en(h.piv),
            "izq" => base * (M::rz(-2.5 - (t * 0.09).cos() * 2.) * M::rx(-(t * 0.067).sin() * 3.)).en(h.piv),
            _ => base,
        };
        caras(l, h, &skin.tex, m, false);
    }
    for c in puesto { ponerse(l, c, base, cab, t); }
}

/// Lo que ocupa puesto, de frente y de espaldas: izquierda, derecha y tope, en unidades. Con el movimiento incluido.
pub fn medir(puesto: &[Arc<Cosmetico>]) -> [[f32; 3]; 2] {
    let skin = Skin::de_serie();
    [-20., 156.].map(|giro| (0..8).fold([-8., 8., 33.], |r: [f32; 3], i| {
        let mut l = Lienzo::nuevo(600, 600, Camara { centro: [0., 20.], alto: 130., lejos: 150., x: 0.5 });
        jugador(&mut l, &skin, puesto, Pose { giro, t: 40. + i as f32 * 13.7, ..Default::default() });
        l.caja().map_or(r, |c| [r[0].min(c[0]), r[1].max(c[2]), r[2].max(c[3])])
    }))
}

fn ponerse(l: &mut Lienzo, c: &Cosmetico, base: M, cab: M, t: f32) {
    match c.tipo {
        Tipo::Modelo => if let Some(md) = modelo(&c.id) {
            let m = if c.v["attach"] == "HEAD" { cab } else { base };
            for h in &md.huesos { caras(l, h, &md.tex, m * animar(h, &c.v, t), c.v["glow"] == true); }
        },
        Tipo::Manto => {
            tela(l, c, base, t);
            if let Some(md) = c.v["cuello"].as_str().and_then(modelo) { for h in &md.huesos { caras(l, h, &md.tex, base * animar(h, &c.v, t), false); } }
        }
        Tipo::Capa => tela(l, c, base, t),
        Tipo::Efecto => if let Some(md) = modelo(&c.id) {
            if c.ranura == Aura { efecto(l, c, &md, base, t); return; }
            let k = f(&c.v, "escala", 1.);
            let p = M::t(-15.7, 30.7 + (t * 0.09).sin() * 0.9, 2. + (t * 0.06).cos() * 0.5) * M::rz((t * 0.07).sin() * 3.);
            efecto(l, c, &md, base * p * M::s(k, k, k), t);
        },
        Tipo::Alfombrilla => {} // solo se ve en el HUD del juego
        Tipo::Etiqueta => if let Some(fr) = c.tela() {
            // Flota sobre la cabeza, donde el juego pone el nombre
            let m = (base * M::t(0., 39., 0.)).de_cara();
            cartel(l, &fr[(t * 50. / f(&c.v, "frameMs", 0.).max(1.)) as usize % fr.len()], m, 3.4);
        },
    }
}
fn cartel(l: &mut Lienzo, tex: &Arc<Textura>, m: M, r: f32) {
    let v = |x: f32, y: f32, u: f32, w: f32| Vert { p: m.p([x, y, 0.]), uv: [u, w], c: BLANCO };
    l.cara([v(r, r, 0., 0.), v(-r, r, 1., 0.), v(-r, -r, 1., 1.), v(r, -r, 0., 1.)], Some(tex));
}

// ------------------------------------------------------------------ miniaturas
/// Foto de un cosmetico suelto, encuadrada a su tamaño.
pub fn miniatura(c: &Cosmetico, w: usize, h: usize) -> (usize, usize, Vec<[u8; 4]>) {
    c.cargar();
    let t = 23.;
    let espalda = c.ranura.de_espaldas();
    let m = if c.tipo == Tipo::Capa || c.tipo == Tipo::Manto { M::ry(-14.) } else if espalda { M::rx(4.) * M::ry(-16.) } else { M::rx(12.) * M::ry(180. + 26.) };
    let dibujar = |l: &mut Lienzo| match c.tipo {
        Tipo::Etiqueta => { if let Some(fr) = c.tela() { cartel(l, &fr[0], M::ry(180.) , 8.); } }
        Tipo::Alfombrilla => { if let Some(fr) = c.tela() {
            let (m, x, y) = (M::ry(180.), 24., 8.); let v = |x: f32, y: f32, u: f32, w: f32| Vert { p: m.p([x, y, 0.]), uv: [u, w], c: BLANCO };
            l.cara([v(x, y, 0., 0.), v(-x, y, 1., 0.), v(-x, -y, 1., 1.), v(x, -y, 0., 1.)], Some(&fr[0]));
        } }
        Tipo::Efecto if c.ranura == Mascota => { if let Some(md) = modelo(&c.id) { efecto(l, c, &md, m, t); } }
        _ => ponerse(l, c, m, m, t),
    };
    // Primero se mide con una camara amplia y luego se dibuja ajustado
    let mut l = Lienzo::nuevo(w, h, Camara { centro: [0., 16.], alto: 120., lejos: 600., x: 0.5 });
    dibujar(&mut l);
    let Some([x0, y0, x1, y1]) = l.caja() else { return Lienzo::nuevo(w, h, Camara { centro: [0.; 2], alto: 10., lejos: 100., x: 0.5 }).pintar() };
    let alto = ((y1 - y0).max((x1 - x0) * h as f32 / w as f32) * 1.08).max(3.);
    let mut l = Lienzo::nuevo(w, h, Camara { centro: [(x0 + x1) / 2., (y0 + y1) / 2.], alto, lejos: 600., x: 0.5 });
    dibujar(&mut l);
    l.pintar()
}
