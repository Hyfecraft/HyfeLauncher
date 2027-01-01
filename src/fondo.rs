//! Cielo del launcher: nebulosa oscura con el rojo y el oro de HyfeCraft, estrellas y una fugaz.
use crate::estado::imagen;
use gpui_kit::*;
use rayon::prelude::*;
use std::sync::Arc;

fn azar(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.
}
fn ruido(x: f32, y: f32) -> f32 {
    let (a, b) = (x.floor(), y.floor());
    let s = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (s(x - a), s(y - b));
    let (a, b) = (a as i32, b as i32);
    let m = |p: f32, q: f32, t: f32| p + (q - p) * t;
    m(m(azar(a, b), azar(a + 1, b), u), m(azar(a, b + 1), azar(a + 1, b + 1), u), v)
}
fn nubes(x: f32, y: f32) -> f32 { (0..5).fold((0., 0.5, 1.), |(s, a, f), i| (s + a * ruido(x * f + i as f32 * 7.3, y * f), a * 0.5, f * 2.05)).0 }

pub fn nebulosa() -> Arc<RenderImage> {
    let (w, h) = (1280usize, 780usize);
    let mut b = vec![0u8; w * h * 4];
    b.par_chunks_mut(w * 4).enumerate().for_each(|(j, fila)| {
        for i in 0..w {
            let (x, y) = (i as f32 / w as f32, j as f32 / h as f32);
            let n = nubes(x * 3.2 + 1.7, y * 2.2 + x * 1.3);
            let m = nubes(x * 5. + n * 1.6, y * 4. - n);
            // Dos focos: uno calido tras el personaje y otro frio y tenue a la izquierda
            let g = |cx: f32, cy: f32, r: f32| (-((x - cx).powi(2) * 2.6 + (y - cy).powi(2)) / (r * r)).exp();
            let calor = g(0.78, 0.42, 0.50) * (0.12 + 1.9 * (n * m * 2.1 - 0.22).clamp(0., 1.));
            let frio = (g(0.20, 0.30, 0.50) + g(0.45, 0.85, 0.5) * 0.7) * (n * 1.9 - 0.62).clamp(0., 1.);
            let oro = g(0.90, 0.20, 0.30) * (m * 1.7 - 0.5).clamp(0., 1.);
            let c = [7. + calor * 92. + oro * 66. + frio * 40., 7. + calor * 30. + oro * 40. + frio * 38., 11. + calor * 38. + oro * 16. + frio * 52.];
            let gr = (azar(i as i32 + 91, j as i32 * 3 + 7) - 0.5) * 2.2; // grano: evita las bandas
            for k in 0..3 { fila[i * 4 + 2 - k] = (c[k] + gr).clamp(0., 255.) as u8; }
            fila[i * 4 + 3] = 255;
        }
    });
    imagen(w, h, b)
}

pub fn pintar(cielo: &Arc<RenderImage>, b: Bounds<Pixels>, t: f32, esquina: Pixels, win: &mut Window) {
    // La imagen cubre toda la ventana sin deformarse
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let k = (w / 1280.).max(h / 780.);
    let im = Bounds::new(point(px((w - 1280. * k) / 2.), px((h - 780. * k) / 2.)), size(px(1280. * k), px(780. * k)));
    let _ = win.paint_image(b, im, Corners::all(esquina), cielo.clone(), 0, false);
    for i in 0..110 {
        let (x, y, r) = (azar(i, 11), azar(i, 23), azar(i, 37));
        if (x * w).min(w - x * w) < 14. && (y * h).min(h - y * h) < 14. { continue; } // nada fuera de las esquinas
        let tam = if r > 0.93 { 2.2 } else if r > 0.6 { 1.4 } else { 1. };
        let al = (0.16 + r * 0.5) * (0.72 + 0.28 * (t * (0.4 + azar(i, 5)) + r * 40.).sin());
        let c = if azar(i, 71) > 0.8 { rgb(0xffd9a0) } else { rgb(0xffffff) };
        win.paint_quad(fill(Bounds::new(point(px(x * w), px(y * h)), size(px(tam), px(tam))), Hsla::from(c).opacity(al)).corner_radii(px(tam / 2.)));
    }
    // Estrella fugaz cada 8 segundos
    let q = (t + 5.) % 8.;
    if q < 1.5 {
        let n = ((t + 5.) / 8.) as i32;
        let (x0, y0) = (w * (0.28 + azar(n, 3) * 0.3), h * (0.14 + azar(n, 4) * 0.14));
        let p = q / 1.5;
        let e = 1. - (1. - p).powi(3);
        let (dx, dy) = (0.899, 0.438);
        let (cab, cola) = (e * w * 0.36, (e - 0.62 * (1. - p * 0.55)).max(0.) * w * 0.36);
        let al = (p * 8.).min(1.) * (1. - p).powf(0.7);
        let en = |s: f32, o: f32| point(px(x0 + dx * s - dy * o), px(y0 + dy * s + dx * o));
        let mut pb = PathBuilder::fill();
        pb.move_to(en(cola, 0.));
        pb.line_to(en(cab, -1.1));
        pb.line_to(en(cab + 3., 0.));
        pb.line_to(en(cab, 1.1));
        pb.close();
        if let Ok(pth) = pb.build() {
            let c = Hsla::from(rgb(0xfff0d0));
            win.paint_path(pth, linear_gradient(116., linear_color_stop(c.opacity(0.), 0.), linear_color_stop(c.opacity(al), 1.)));
        }
    }
}
