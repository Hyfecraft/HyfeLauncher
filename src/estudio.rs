//! Hilo que dibuja al personaje. La ventana pide un cuadro y recoge el ultimo que este listo, sin esperar.
use crate::{estado::imagen, modelo::{self, Cosmetico, Pose, Skin}, r3d::{self, gpu::Gpu, Camara, Lienzo}};
use gpui_kit::RenderImage;
use std::sync::{Arc, Condvar, Mutex};

pub struct Pedido {
    pub w: usize, pub h: usize, pub cam: Camara, pub pose: Pose, pub skin: Arc<Skin>, pub puesto: Vec<Arc<Cosmetico>>,
    /// Fila desde la que se ve tras el cristal, y su radio de desenfoque.
    pub cristal: Option<(usize, usize)>,
}
pub struct Cuadro { pub nitido: Arc<RenderImage>, pub cristal: Option<Arc<RenderImage>>, /** x, y, ancho y alto que ocupa, 0..1 de la ventana */ pub zona: [f32; 4], pub ms: f32 }
#[derive(Default)]
pub struct Estudio { pedido: Mutex<Option<Pedido>>, hay: Condvar, listo: Mutex<Option<Cuadro>> }

impl Estudio {
    pub fn abrir() -> Arc<Self> {
        let e = Arc::new(Self::default());
        let yo = e.clone();
        std::thread::spawn(move || { let (mut gpu, mut fallos) = (None, 0); #[cfg(feature = "captura")] if std::env::var("HYFE_SIN_GPU").is_ok() { fallos = 9; } loop {
            let p = {
                let mut g = yo.pedido.lock().unwrap();
                while g.is_none() { g = yo.hay.wait(g).unwrap(); }
                g.take().unwrap()
            };
            let c = pintar(p, &mut gpu, &mut fallos);
            *yo.listo.lock().unwrap() = Some(c);
        } });
        e
    }
    pub fn pedir(&self, p: Pedido) { *self.pedido.lock().unwrap() = Some(p); self.hay.notify_one(); }
    pub fn recoger(&self) -> Option<Cuadro> { self.listo.lock().unwrap().take() }
}

fn pintar(p: Pedido, gpu: &mut Option<Gpu>, fallos: &mut u32) -> Cuadro {
    let t = std::time::Instant::now();
    let mut l = Lienzo::nuevo(p.w, p.h, p.cam);
    modelo::jugador(&mut l, &p.skin, &p.puesto, p.pose);
    // El desenfoque se extiende: necesita aire alrededor
    let (x, y) = l.recortar(p.cristal.map_or(2, |c| c.1 * 12), p.cristal.map(|c| c.0));
    // La grafica puede perderse (suspension, cambio de controlador): se vuelve a abrir, y si no hay manera pinta el procesador
    if gpu.is_none() && *fallos < 4 { *gpu = Gpu::nueva().ok(); if gpu.is_none() { *fallos += 1; } }
    let hecho = gpu.as_mut().map(|g| g.pintar(&l));
    let (w, h, px) = match hecho { Some(Ok(o)) => o, r => { if r.is_some() { *gpu = None; *fallos += 1; } l.pintar() } };
    let cristal = p.cristal.and_then(|(c, r)| {
        let (cw, ch, q) = r3d::desenfoque(w, h, &px, c.saturating_sub(y), r);
        (cw > 0).then(|| imagen(cw, ch, r3d::a_bgra(&q)))
    });
    let f = |a: usize, b: usize| a as f32 / b as f32;
    Cuadro { nitido: imagen(w, h, r3d::a_bgra(&px)), cristal, zona: [f(x, p.w), f(y, p.h), f(w, p.w), f(h, p.h)], ms: t.elapsed().as_secs_f32() * 1000. }
}
