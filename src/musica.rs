//! Que suena en Spotify o YouTube Music, para el HUD y la letra del juego.
//! Windows lo publica para cualquier programa (es lo que sale al subir el volumen). Solo se mira con el juego
//! abierto y si el mod lo pide: el archivo `musica/pide` existe, y dice "letra" si ademas quiere la letra.
use crate::core::{carpeta_juego, escribir, http};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use windows::{core::{Result, BOOL}, Media::Control::*, Storage::Streams::DataReader, Win32::{Foundation::{HWND, LPARAM}, UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible}}};

fn carpeta() -> PathBuf { carpeta_juego().join("musica") }

/// Mientras exista, se sigue la musica; al soltarlo (se cierra el juego) se para y se borra todo.
pub struct Oyente(Arc<AtomicBool>);
impl Drop for Oyente { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); } }
pub fn escuchar() -> Oyente {
    let fin = Arc::new(AtomicBool::new(false));
    let f = fin.clone();
    let _ = fs::remove_dir_all(carpeta());
    std::thread::spawn(move || { seguir(&f); let _ = fs::remove_dir_all(carpeta()); });
    Oyente(fin)
}

#[derive(Clone, PartialEq, Debug)]
struct Suena { clave: String, titulo: String, artista: String, album: String, app: &'static str, dur: i64, pos: i64, suena: bool }

/// Nombre de la app si es una de las que interesan. Un navegador solo cuenta si lo que suena parece de YouTube Music:
/// trae album, o hay una ventana suya abierta. Un video cualquiera no se mira.
fn que_app(id: &str, album: &str, ventana: impl Fn() -> bool) -> Option<&'static str> {
    let i = id.to_lowercase();
    if i.contains("spotify") { return Some("Spotify"); }
    if i.contains("youtube") && i.contains("music") || i.contains("ytmusic") || i.rsplit(['.', '\\', '/']).any(|p| p.starts_with("ytm")) { return Some("YouTube Music"); }
    let nav = ["chrome", "msedge", "microsoftedge", "firefox", "308046b0af4a39cb", "brave", "opera", "vivaldi", "thorium", "zen"].iter().any(|n| i.contains(n));
    #[cfg(feature = "captura")]
    let nav = nav || std::env::var("HYFE_NAVEGADOR").is_ok_and(|n| i.contains(&n.to_lowercase()));
    (nav && (!album.is_empty() || ventana())).then_some("YouTube Music")
}
fn ventana_ytm() -> bool {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let mut b = [0u16; 300];
        unsafe {
            if IsWindowVisible(h).as_bool() { let n = GetWindowTextW(h, &mut b) as usize; if String::from_utf16_lossy(&b[..n]).contains("YouTube Music") { *(l.0 as *mut bool) = true; } }
        }
        true.into()
    }
    let mut hay = false;
    unsafe { let _ = EnumWindows(Some(cada), LPARAM(&mut hay as *mut bool as isize)); }
    hay
}

fn ahora_ms() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }
/// 100 ns desde 1601 a ms desde 1970
fn de_windows(t: i64) -> i64 { t / 10_000 - 11_644_473_600_000 }
fn clave(a: &str, t: &str, d: i64) -> String { use sha1::{Digest, Sha1}; Sha1::digest(format!("{a}\n{t}\n{}", d / 2000)).iter().take(8).map(|b| format!("{b:02x}")).collect() }

type Sesion = GlobalSystemMediaTransportControlsSession;
fn mirar(g: &GlobalSystemMediaTransportControlsSessionManager) -> Result<Option<(Suena, Sesion)>> {
    let mut mejor: Option<(Suena, Sesion)> = None;
    for s in g.GetSessions()? {
        let Ok(uno) = leer(&s) else { continue };
        // Gana lo que esta sonando; si hay dos, Spotify
        if let Some(u) = uno { if mejor.as_ref().is_none_or(|(m, _)| (u.suena, u.app == "Spotify") > (m.suena, m.app == "Spotify")) { mejor = Some((u, s)); } }
    }
    Ok(mejor)
}
fn leer(s: &Sesion) -> Result<Option<Suena>> {
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let album = p.AlbumTitle()?.to_string();
    let Some(app) = que_app(&s.SourceAppUserModelId()?.to_string(), &album, ventana_ytm) else { return Ok(None) };
    let (titulo, artista) = (p.Title()?.to_string(), p.Artist()?.to_string());
    if titulo.is_empty() { return Ok(None); }
    let (i, t) = (s.GetPlaybackInfo()?, s.GetTimelineProperties()?);
    let suena = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let (ini, mut pos) = (t.StartTime()?.Duration / 10_000, t.Position()?.Duration / 10_000);
    let dur = (t.EndTime()?.Duration / 10_000 - ini).max(0);
    let visto = de_windows(t.LastUpdatedTime()?.UniversalTime);
    // Windows solo refresca la posicion de vez en cuando: se le suma lo que paso desde entonces
    if suena && visto > 0 { let v = i.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.); pos += ((ahora_ms() - visto).max(0) as f64 * v) as i64; }
    pos = (pos - ini).max(0); if dur > 0 { pos = pos.min(dur); }
    Ok(Some(Suena { clave: clave(&artista, &titulo, 0), titulo, artista, album, app, dur, pos, suena }))
}
fn portada(s: &Sesion, a: &Path) -> Option<()> {
    let r = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let n = r.Size().ok()?.min(8 << 20) as u32;
    let d = DataReader::CreateDataReader(&r).ok()?;
    d.LoadAsync(n).ok()?.join().ok()?;
    let mut b = vec![0u8; d.UnconsumedBufferLength().ok()? as usize];
    d.ReadBytes(&mut b).ok()?;
    let i = image::load_from_memory(&b).ok()?;
    let l = i.width().min(i.height());
    let i = i.crop_imm((i.width() - l) / 2, (i.height() - l) / 2, l, l).resize_exact(128, 128, image::imageops::FilterType::Triangle).to_rgba8();
    let mut o = std::io::Cursor::new(vec![]);
    i.write_to(&mut o, image::ImageFormat::Png).ok()?;
    escribir(a, o.get_ref()).ok()
}

fn seguir(fin: &AtomicBool) {
    let c = carpeta();
    let letras: Arc<Mutex<HashMap<String, Option<Vec<(i64, String)>>>>> = Default::default();
    let (mut gestor, mut antes, mut escrito, mut con_letra, mut con_portada) = (None, None::<Suena>, Instant::now(), String::new(), (String::new(), 0));
    while !fin.load(Ordering::Relaxed) {
        let Ok(pide) = fs::read_to_string(c.join("pide")) else { antes = None; con_letra.clear(); con_portada = (String::new(), 0); std::thread::sleep(Duration::from_millis(1000)); continue };
        if gestor.is_none() { gestor = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.join()).ok(); }
        let s = gestor.as_ref().and_then(|g| mirar(g).ok()).flatten();
        let cambio = match (&antes, &s) {
            (Some(a), Some((b, _))) => a.clave != b.clave || a.suena != b.suena || a.dur != b.dur || (a.pos + if a.suena { escrito.elapsed().as_millis() as i64 } else { 0 } - b.pos).abs() > 350,
            (None, None) => false,
            _ => true,
        };
        if cambio || escrito.elapsed() > Duration::from_secs(2) {
            let v = match &s {
                Some((a, _)) => json!({"clave": a.clave, "titulo": a.titulo, "artista": a.artista, "app": a.app, "dur": a.dur, "pos": a.pos, "en": ahora_ms(), "suena": a.suena}),
                None => json!({"clave": ""}),
            };
            let _ = escribir(&c.join("ahora.json"), v.to_string().as_bytes());
            escrito = Instant::now();
            antes = s.as_ref().map(|(a, _)| a.clone());
        }
        if let Some((a, ses)) = &s {
            // La portada llega un poco despues que el titulo
            if con_portada.0 != a.clave { con_portada = (a.clave.clone(), 0); if let Ok(d) = fs::read_dir(&c) { for f in d.flatten() { if f.file_name().to_string_lossy().starts_with("portada-") { let _ = fs::remove_file(f.path()); } } } }
            if con_portada.1 < 12 { con_portada.1 += 1; if con_portada.1 > 2 && portada(ses, &c.join(format!("portada-{}.png", a.clave))).is_some() { con_portada.1 = 99; } }
            if pide.trim() == "letra" && a.dur > 0 && con_letra != a.clave {
                let hay = letras.lock().unwrap().get(&a.clave).cloned();
                match hay {
                    Some(Some(l)) => { let _ = escribir(&c.join("letra.json"), json!({"clave": a.clave, "lineas": l}).to_string().as_bytes()); con_letra = a.clave.clone(); }
                    Some(None) => {} // buscandose
                    None => {
                        letras.lock().unwrap().insert(a.clave.clone(), None);
                        let (l, a) = (letras.clone(), a.clone());
                        crate::estado::RT.spawn(async move { let r = buscar(&a).await.unwrap_or_default(); l.lock().unwrap().insert(a.clave, Some(r)); });
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

// ------------------------------------------------------------------ letra
/// "Cancion (Official Video) - Remastered 2011" -> "Cancion"
fn limpio(t: &str) -> String {
    let mut s = t.to_string();
    for (a, b) in [('(', ')'), ('[', ']')] {
        let mut d = 0;
        while let Some(i) = s[d..].find(a).map(|i| i + d) {
            let Some(j) = s[i..].find(b).map(|j| i + j + 1) else { break };
            let q = s[i..j].to_lowercase();
            if ["official", "oficial", "video", "lyric", "letra", "audio", "remaster", "feat", "ft.", "visualizer", "hd", "hq", "4k"].iter().any(|k| q.contains(k)) { s.replace_range(i..j, ""); d = i; } else { d = j; }
        }
    }
    if let Some(i) = s.find(" - ") { if s[i..].to_lowercase().contains("remaster") { s.truncate(i); } }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { t.trim().into() } else { s }
}
fn lrc(t: &str) -> Vec<(i64, String)> {
    let mut v = vec![];
    for l in t.lines() {
        let (mut r, mut ms) = (l.trim(), vec![]);
        while let Some((m, resto)) = r.strip_prefix('[').and_then(|x| x.split_once(']')) {
            let Some((a, b)) = m.split_once(':') else { break };
            let (Ok(a), Ok(b)) = (a.parse::<i64>(), b.parse::<f64>()) else { break };
            ms.push(a * 60_000 + (b * 1000.) as i64); r = resto.trim_start();
        }
        v.extend(ms.into_iter().map(|m| (m, r.trim().chars().take(160).collect())));
    }
    v.sort_by_key(|l: &(i64, String)| l.0);
    v.truncate(1000);
    v
}
/// Letra sincronizada de LRCLIB (abierta y sin clave). Solo se envian titulo, artista, album y duracion.
async fn buscar(a: &Suena) -> Option<Vec<(i64, String)>> {
    let (t, ar, d) = (limpio(&a.titulo), a.artista.trim_end_matches(" - Topic").trim().to_string(), (a.dur as f64 / 1000.).round() as i64);
    let c = http();
    let pedir = |ruta: &str, q: Vec<(&str, String)>| {
        let u = reqwest::Url::parse_with_params(&format!("https://lrclib.net/api/{ruta}"), q).ok();
        let c = c.clone();
        async move { let r = c.get(u?).timeout(Duration::from_secs(20)).send().await.ok()?; if !r.status().is_success() { return None; } r.json::<Value>().await.ok() }
    };
    let saca = |v: &Value| v["syncedLyrics"].as_str().map(lrc).filter(|l| !l.is_empty());
    if let Some(v) = pedir("get", vec![("track_name", t.clone()), ("artist_name", ar.clone()), ("album_name", a.album.clone()), ("duration", d.to_string())]).await { if let Some(l) = saca(&v) { return Some(l); } }
    // Otra edicion del mismo tema: vale si dura casi igual
    let v = pedir("search", vec![("track_name", t), ("artist_name", ar)]).await?;
    v.as_array()?.iter().filter(|x| x["duration"].as_f64().is_some_and(|q| (q - d as f64).abs() <= 3.)).find_map(saca)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letra_y_titulos() {
        assert_eq!(limpio("Tema (Official Video) [4K]"), "Tema");
        assert_eq!(limpio("Tema - Remastered 2011"), "Tema");
        assert_eq!(limpio("Tema (Parte 2)"), "Tema (Parte 2)");
        assert_eq!(limpio("(Official Audio)"), "(Official Audio)");
        assert_eq!(limpio("Ñandú (sin cerrar"), "Ñandú (sin cerrar");
        assert_eq!(lrc("[ar:x]\n[00:02.50] dos\n[00:01.00][00:03.00]uno\n[01:00.00]"), vec![(1000, "uno".into()), (2500, "dos".into()), (3000, "uno".into()), (60_000, "".to_string())]);
    }
    #[test]
    fn solo_las_apps_pedidas() {
        assert_eq!(que_app("Spotify.exe", "", || false), Some("Spotify"));
        assert_eq!(que_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "", || false), Some("Spotify"));
        assert_eq!(que_app("Chrome", "Un disco", || false), Some("YouTube Music"));
        assert_eq!(que_app("Chrome", "", || false), None);
        assert_eq!(que_app("MSEdge", "", || true), Some("YouTube Music"));
        assert_eq!(que_app("ytm-rs.exe", "", || false), Some("YouTube Music"));
        assert_eq!(que_app("app.ytmd", "", || false), Some("YouTube Music"));
        assert_eq!(que_app("vlc.exe", "Un disco", || true), None);
        assert_eq!(de_windows(116_444_736_000_000_000), 0);
    }
    /// Necesita internet: cargo test letra_en_linea -- --ignored
    #[test]
    #[ignore]
    fn letra_en_linea() {
        let b = |t: &str, d| crate::estado::RT.block_on(buscar(&Suena { clave: String::new(), titulo: t.into(), artista: "Queen - Topic".into(), album: String::new(), app: "Spotify", dur: d, pos: 0, suena: true }));
        let l = b("Bohemian Rhapsody (Official Video)", 354_000).expect("sin letra");
        assert!(l.len() > 20 && l.windows(2).all(|w| w[0].0 <= w[1].0) && l.last().unwrap().0 < 360_000);
        assert!(b("zzqx no existe esta cancion 91", 100_000).is_none());
    }
}
