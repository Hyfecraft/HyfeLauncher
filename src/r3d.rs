//! Dibujo 3D por software: z-buffer, texturas y suavizado 2x, repartido entre los nucleos.
//! gpui no deja usar shaders propios en Windows, asi que el personaje se pinta aparte y se le pasa como imagen.
//! El personaje en vivo lo pinta la grafica (gpu.rs); esto hace las miniaturas y sirve de reserva si no hay.
#[path = "gpu.rs"]
pub mod gpu;
use rayon::prelude::*;
use std::sync::Arc;

pub type V3 = [f32; 3];
const G: f32 = std::f32::consts::PI / 180.0;

/// Matriz afin de 3x4.
#[derive(Clone, Copy)]
pub struct M(pub [[f32; 4]; 3]);
impl M {
    pub const I: M = M([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]);
    pub fn t(x: f32, y: f32, z: f32) -> M { M([[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]]) }
    pub fn s(x: f32, y: f32, z: f32) -> M { M([[x, 0., 0., 0.], [0., y, 0., 0.], [0., 0., z, 0.]]) }
    pub fn rx(a: f32) -> M { let (s, c) = (a * G).sin_cos(); M([[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]]) }
    pub fn ry(a: f32) -> M { let (s, c) = (a * G).sin_cos(); M([[c, 0., s, 0.], [0., 1., 0., 0.], [-s, 0., c, 0.]]) }
    pub fn rz(a: f32) -> M { let (s, c) = (a * G).sin_cos(); M([[c, -s, 0., 0.], [s, c, 0., 0.], [0., 0., 1., 0.]]) }
    pub fn p(&self, v: V3) -> V3 { let m = &self.0; std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2] + m[i][3]) }
    pub fn d(&self, v: V3) -> V3 { let m = &self.0; std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]) }
    /// Gira `self` alrededor de un punto.
    pub fn en(self, p: V3) -> M { M::t(p[0], p[1], p[2]) * self * M::t(-p[0], -p[1], -p[2]) }
    /// Misma posicion y tamaño, sin giro: lo que se dibuje mira a la camara (el frente de los modelos es -Z).
    pub fn de_cara(&self) -> M {
        let m = &self.0;
        let k = (m[0][0].powi(2) + m[1][0].powi(2) + m[2][0].powi(2)).sqrt();
        M([[-k, 0., 0., m[0][3]], [0., k, 0., m[1][3]], [0., 0., -k, m[2][3]]])
    }
}
impl std::ops::Mul for M {
    type Output = M;
    fn mul(self, o: M) -> M {
        let (a, b) = (&self.0, &o.0);
        M(std::array::from_fn(|i| std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + if j == 3 { a[i][3] } else { 0. })))
    }
}
pub fn norma(v: V3) -> V3 { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6); [v[0] / l, v[1] / l, v[2] / l] }
pub fn cruz(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
pub fn resta(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }

/// Textura RGBA con sus versiones reducidas.
pub struct Textura { niveles: Vec<(usize, usize, Vec<[u8; 4]>)>, pub mezcla: bool, suave: bool }
impl Textura {
    pub fn nueva(im: &image::RgbaImage, suave: bool) -> Arc<Self> {
        let (mut w, mut h) = (im.width() as usize, im.height() as usize);
        let mut px: Vec<[u8; 4]> = im.pixels().map(|p| p.0).collect();
        let mezcla = px.iter().any(|p| p[3] > 8 && p[3] < 247);
        let mut niveles = vec![];
        while suave && w > 32 && h > 32 {
            let (w2, h2) = (w / 2, h / 2);
            let r = (0..w2 * h2).map(|i| {
                let (x, y) = (i % w2 * 2, i / w2 * 2);
                let q = [px[y * w + x], px[y * w + x + 1], px[(y + 1) * w + x], px[(y + 1) * w + x + 1]];
                let a: u32 = q.iter().map(|p| p[3] as u32).sum();
                let c = |k: usize| if a == 0 { 0 } else { (q.iter().map(|p| p[k] as u32 * p[3] as u32).sum::<u32>() / a) as u8 };
                [c(0), c(1), c(2), (a / 4) as u8]
            }).collect();
            niveles.push((w, h, std::mem::replace(&mut px, r)));
            (w, h) = (w2, h2);
        }
        niveles.push((w, h, px));
        Arc::new(Self { niveles, mezcla, suave })
    }
    #[inline]
    fn muestra(&self, n: usize, u: f32, v: f32) -> [f32; 4] {
        let (w, h, px) = &self.niveles[n];
        let (fx, fy) = (u * *w as f32, v * *h as f32);
        let en = |x: i32, y: i32| px[y.clamp(0, *h as i32 - 1) as usize * w + x.clamp(0, *w as i32 - 1) as usize].map(|c| c as f32);
        if !self.suave { return en(fx.floor() as i32, fy.floor() as i32); }
        let (fx, fy) = (fx - 0.5, fy - 0.5);
        let (x, y) = (fx.floor(), fy.floor());
        let (a, b) = (fx - x, fy - y);
        let (x, y) = (x as i32, y as i32);
        let (p, q, r, s) = (en(x, y), en(x + 1, y), en(x, y + 1), en(x + 1, y + 1));
        std::array::from_fn(|i| (p[i] * (1. - a) + q[i] * a) * (1. - b) + (r[i] * (1. - a) + s[i] * a) * b)
    }
    fn nivel(&self, texeles_por_pixel: f32) -> usize { (texeles_por_pixel.max(1.).log2() + 0.2).floor().min(self.niveles.len() as f32 - 1.) as usize }
}

#[derive(Clone, Copy)]
pub struct Vert { pub p: V3, pub uv: [f32; 2], /** luz o color (0..1) y opacidad */ pub c: [f32; 4] }

struct Tri { v: [[f32; 3]; 3], uv: [[f32; 2]; 3], c: [[f32; 4]; 3], tex: Option<Arc<Textura>>, niv: usize, y0: i32, y1: i32, lejos: f32, mezcla: bool }

/// Camara en +Z mirando hacia -Z; `alto` son las unidades que caben en vertical a la altura del personaje.
#[derive(Clone, Copy)]
pub struct Camara { pub centro: [f32; 2], pub alto: f32, pub lejos: f32, /** donde cae el centro a lo ancho, 0..1 */ pub x: f32 }

pub struct Lienzo { pub w: usize, pub h: usize, cam: Camara, tris: Vec<Tri> }
pub const SS: usize = 2;

/// Luz de estudio fija a la camara: principal arriba a la izquierda y un contraluz calido.
pub fn luz(n: V3) -> [f32; 4] {
    let n = norma(n);
    let k = |d: V3| { let d = norma(d); (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.) };
    let (a, b, c) = (k([-0.5, 0.75, 0.9]), k([0.9, 0.35, -0.35]), n[1] * 0.06);
    [0.50 + a * 0.52 + b * 0.30 + c, 0.50 + a * 0.52 + b * 0.22 + c, 0.52 + a * 0.52 + b * 0.16 + c, 1.]
}

impl Lienzo {
    pub fn nuevo(w: usize, h: usize, cam: Camara) -> Self { Self { w: w * SS, h: h * SS, cam, tris: Vec::with_capacity(4096) } }
    fn proy(&self, p: V3) -> Option<[f32; 3]> {
        let z = self.cam.lejos - p[2];
        if z < 1. { return None; }
        let f = self.h as f32 / self.cam.alto * self.cam.lejos / z;
        Some([self.w as f32 * self.cam.x + (p[0] - self.cam.centro[0]) * f, self.h as f32 / 2. - (p[1] - self.cam.centro[1]) * f, 1. / z])
    }
    pub fn cara(&mut self, v: [Vert; 4], tex: Option<&Arc<Textura>>) {
        self.tri([v[0], v[1], v[2]], tex);
        self.tri([v[0], v[2], v[3]], tex);
    }
    pub fn tri(&mut self, v: [Vert; 3], tex: Option<&Arc<Textura>>) {
        let (Some(a), Some(b), Some(c)) = (self.proy(v[0].p), self.proy(v[1].p), self.proy(v[2].p)) else { return };
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-3 { return; }
        let (y0, y1) = (a[1].min(b[1]).min(c[1]).floor() as i32, a[1].max(b[1]).max(c[1]).ceil() as i32);
        let (x0, x1) = (a[0].min(b[0]).min(c[0]), a[0].max(b[0]).max(c[0]));
        if y1 < 0 || y0 >= self.h as i32 || x1 < 0. || x0 >= self.w as f32 { return; }
        let niv = tex.map_or(0, |t| {
            let (w, h) = (t.niveles[0].0 as f32, t.niveles[0].1 as f32);
            let u = |i: usize, k: usize| v[i].uv[k] - v[0].uv[k];
            let at = (u(1, 0) * u(2, 1) - u(1, 1) * u(2, 0)).abs() * w * h;
            t.nivel((at / area.abs()).sqrt())
        });
        let mezcla = tex.is_some_and(|t| t.mezcla) || v.iter().any(|q| q.c[3] < 0.99);
        self.tris.push(Tri { v: [a, b, c], uv: v.map(|q| q.uv), c: v.map(|q| q.c), tex: tex.cloned(), niv, y0, y1, lejos: a[2] + b[2] + c[2], mezcla });
    }

    /// Lo que ocupa lo dibujado, en unidades.
    pub fn caja(&self) -> Option<[f32; 4]> {
        let k = self.cam.alto / self.h as f32;
        let r = self.tris.iter().flat_map(|t| t.v).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, v| [r[0].min(v[0]), r[1].min(v[1]), r[2].max(v[0]), r[3].max(v[1])]);
        (r[0] < r[2]).then(|| [
            self.cam.centro[0] + (r[0] - self.w as f32 * self.cam.x) * k, self.cam.centro[1] - (r[3] - self.h as f32 / 2.) * k,
            self.cam.centro[0] + (r[2] - self.w as f32 * self.cam.x) * k, self.cam.centro[1] - (r[1] - self.h as f32 / 2.) * k,
        ])
    }

    /// Deja el lienzo en lo justo para lo dibujado, con `margen` pixeles alrededor, y dice donde empieza.
    /// `hasta`: fila que tiene que entrar aunque no haya nada en ella.
    pub fn recortar(&mut self, margen: usize, hasta: Option<usize>) -> (usize, usize) {
        const PASO: usize = 32 * SS; // de 32 en 32 para que el tamaño no baile en cada cuadro
        let r = self.tris.iter().flat_map(|t| t.v).fold([f32::MAX, f32::MAX, 0., 0.], |r, v| [r[0].min(v[0]), r[1].min(v[1]), r[2].max(v[0]), r[3].max(v[1])]);
        let g = (margen * SS) as f32;
        let menos = |v: f32, tope: usize| ((v - g).max(0.) as usize).min(tope) / PASO * PASO;
        let mas = |v: f32, tope: usize| (((v + g).max(1.) as usize).div_ceil(PASO) * PASO).min(tope);
        let (x0, mut y0, x1, mut y1) = (menos(r[0], self.w - SS), menos(r[1], self.h - SS), mas(r[2], self.w), mas(r[3], self.h));
        if let Some(y) = hasta { y0 = y0.min(y * SS / PASO * PASO); y1 = y1.max((y * SS + PASO).min(self.h)); }
        for t in &mut self.tris {
            for v in &mut t.v { v[0] -= x0 as f32; v[1] -= y0 as f32; }
            t.y0 -= y0 as i32;
            t.y1 -= y0 as i32;
        }
        self.w = x1.saturating_sub(x0).max(SS);
        self.h = y1.saturating_sub(y0).max(SS);
        (x0 / SS, y0 / SS)
    }
    fn translucidos(&self) -> Vec<usize> {
        let mut o: Vec<usize> = (0..self.tris.len()).filter(|&i| self.tris[i].mezcla).collect();
        o.sort_by(|&a, &b| self.tris[a].lejos.total_cmp(&self.tris[b].lejos));
        o
    }

    /// Pinta todo y devuelve la imagen ya reducida, RGBA con el color multiplicado por la opacidad.
    pub fn pintar(self) -> (usize, usize, Vec<[u8; 4]>) {
        let (w, h) = (self.w, self.h);
        let (ow, oh) = (w / SS, h / SS);
        let orden = self.translucidos();
        // Lo opaco, de cerca a lejos: casi todo lo tapado se descarta sin leer su textura
        let mut opacos: Vec<usize> = (0..self.tris.len()).collect();
        opacos.sort_by(|&a, &b| self.tris[b].lejos.total_cmp(&self.tris[a].lejos));
        const BANDA: usize = 24;
        thread_local! { static B: std::cell::RefCell<(Vec<[u8; 4]>, Vec<f32>)> = const { std::cell::RefCell::new((vec![], vec![])) }; }
        let mut sal = vec![[0u8; 4]; ow * oh];
        sal.par_chunks_mut(ow * BANDA).enumerate().for_each(|(n, sal)| {
            let filas = sal.len() / ow * SS;
            let y0 = (n * BANDA * SS) as i32;
            // Columnas con algo dibujado en esta banda; el resto se queda transparente
            let (xa, xb) = self.tris.iter().filter(|t| t.y1 > y0 && t.y0 < y0 + filas as i32).flat_map(|t| t.v).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v[0]), b.max(v[0])));
            if xa > xb { return; }
            let (xa, xb) = ((xa.max(0.) as usize) / SS, ((xb.max(0.) as usize + SS) / SS + 1).min(ow));
            B.with_borrow_mut(|(col, z)| {
            col.clear(); col.resize(w * filas, [0; 4]);
            z.clear(); z.resize(w * filas, 0.);
            for &i in &opacos { relleno(&self.tris[i], w, y0, filas, col, z, false); }
            for &i in &orden { relleno(&self.tris[i], w, y0, filas, col, z, true); }
            for (fila, sal) in sal.chunks_mut(ow).enumerate() { for i in xa..xb {
                let (x, y) = (i * SS, fila * SS);
                let mut s = [0u32; 4];
                for dy in 0..SS { for dx in 0..SS { let q = col[(y + dy) * w + x + dx]; for k in 0..4 { s[k] += q[k] as u32; } } }
                sal[i] = s.map(|c| ((c + (SS * SS / 2) as u32) / (SS * SS) as u32) as u8);
            } }
            });
        });
        (ow, oh, sal)
    }
}

/// `mezcla` = false: solo lo opaco, con profundidad. true: lo translucido encima, de lejos a cerca.
fn relleno(t: &Tri, w: usize, by: i32, filas: usize, col: &mut [[u8; 4]], zb: &mut [f32], mezcla: bool) {
    let (ya, yb) = (t.y0.max(by), t.y1.min(by + filas as i32));
    if ya >= yb { return; }
    let [a, b, c] = t.v;
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let inv = 1. / area;
    let (xm, xx) = (a[0].min(b[0]).min(c[0]).floor().max(0.) as i32, (a[0].max(b[0]).max(c[0]).ceil() as i32).min(w as i32));
    let (dx1, dx2) = ((c[1] - a[1]) * inv, -(b[1] - a[1]) * inv);
    for y in ya..yb {
        let py = y as f32 + 0.5;
        let px = xm as f32 + 0.5;
        // Baricentricas: l1 y l2 avanzan linealmente en x
        let mut l1 = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) * inv;
        let mut l2 = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) * inv;
        let fila = (y - by) as usize * w;
        // Solo el tramo de la fila que cae dentro del triangulo
        let (mut de, mut a_) = (0f32, (xx - xm) as f32);
        for (l, d) in [(l1, dx1), (l2, dx2), (1. - l1 - l2, -dx1 - dx2)] {
            if d > 0. { de = de.max(-l / d - 1.); } else if d < 0. { a_ = a_.min(-l / d + 2.); } else if l < -1e-5 { a_ = 0.; }
        }
        if de >= a_ { continue; }
        let salto = de.floor();
        l1 += dx1 * salto;
        l2 += dx2 * salto;
        for x in xm + salto as i32..(xm + a_.ceil() as i32).min(xx) {
            let l0 = 1. - l1 - l2;
            if l0 >= -1e-5 && l1 >= -1e-5 && l2 >= -1e-5 {
                let i = fila + x as usize;
                let z = l0 * a[2] + l1 * b[2] + l2 * c[2];
                if z >= zb[i] {
                    let k = [l0 * a[2] / z, l1 * b[2] / z, l2 * c[2] / z];
                    let m = |f: [f32; 3]| f[0] * k[0] + f[1] * k[1] + f[2] * k[2];
                    let tono: [f32; 4] = std::array::from_fn(|j| m([t.c[0][j], t.c[1][j], t.c[2][j]]));
                    let q = match &t.tex {
                        Some(tx) => tx.muestra(t.niv, m([t.uv[0][0], t.uv[1][0], t.uv[2][0]]), m([t.uv[0][1], t.uv[1][1], t.uv[2][1]])),
                        None => [255.; 4],
                    };
                    let al = q[3] / 255. * tono[3];
                    if !mezcla {
                        if al >= 0.97 {
                            zb[i] = z;
                            col[i] = [(q[0] * tono[0] + 0.5) as u8, (q[1] * tono[1] + 0.5) as u8, (q[2] * tono[2] + 0.5) as u8, 255];
                        }
                    } else if al > 0.01 && al < 0.97 {
                        let d = &mut col[i];
                        for j in 0..3 { d[j] = ((q[j] * tono[j]).min(255.) * al + d[j] as f32 * (1. - al) + 0.5) as u8; }
                        d[3] = (255. * al + d[3] as f32 * (1. - al) + 0.5) as u8;
                    }
                }
            }
            l1 += dx1;
            l2 += dx2;
        }
    }
}

/// De color multiplicado a BGRA normal, como lo quiere gpui.
pub fn a_bgra(px: &[[u8; 4]]) -> Vec<u8> {
    let mut o = Vec::with_capacity(px.len() * 4);
    for p in px {
        let a = p[3] as u32;
        if a == 255 || a == 0 { o.extend([p[2], p[1], p[0], p[3]]); continue; }
        let d = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
        o.extend([d(p[2]), d(p[1]), d(p[0]), p[3]]);
    }
    o
}

/// Recorte de `y0` hacia abajo, a un cuarto de tamaño y muy desenfocado (lo que se ve tras el cristal).
pub fn desenfoque(w: usize, h: usize, px: &[[u8; 4]], y0: usize, radio: usize) -> (usize, usize, Vec<[u8; 4]>) {
    const R: usize = 4;
    let (rw, rh) = (w / R, h.saturating_sub(y0) / R);
    if rw == 0 || rh == 0 { return (0, 0, vec![]); }
    let mut a: Vec<[f32; 4]> = (0..rw * rh).map(|i| {
        let (x, y) = (i % rw * R, y0 + i / rw * R);
        let mut s = [0f32; 4];
        for dy in 0..R { for dx in 0..R { let q = px[(y + dy) * w + x + dx]; for k in 0..4 { s[k] += q[k] as f32; } } }
        s.map(|c| c / (R * R) as f32)
    }).collect();
    let mut b = a.clone();
    let caja = |o: &[[f32; 4]], d: &mut [[f32; 4]], n: usize, m: usize, paso: usize, salto: usize| {
        for j in 0..m {
            let mut s = [0f32; 4];
            let en = |i: isize| o[j * salto + i.clamp(0, n as isize - 1) as usize * paso];
            for i in -(radio as isize)..=radio as isize { let q = en(i); for k in 0..4 { s[k] += q[k]; } }
            for i in 0..n {
                d[j * salto + i * paso] = s.map(|c| c / (radio * 2 + 1) as f32);
                let (q, r) = (en(i as isize + radio as isize + 1), en(i as isize - radio as isize));
                for k in 0..4 { s[k] += q[k] - r[k]; }
            }
        }
    };
    for _ in 0..3 { caja(&a, &mut b, rw, rh, 1, rw); caja(&b, &mut a, rh, rw, rw, 1); }
    (rw, rh, a.into_iter().map(|p| p.map(|c| (c + 0.5).clamp(0., 255.) as u8)).collect())
}
