//! API de HyfeCraft: versiones firmadas, actualizaciones, sesion y permiso de partida.
use crate::core::{self, bajar, e, escribir, http, numeros, sha256_de, Cod, Cuenta, Res};
use p256::{ecdsa::{signature::Verifier, Signature, VerifyingKey}, pkcs8::DecodePublicKey};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};

const PUBLICA: &str = include_str!("../recursos/versiones.pub.pem");

pub fn base() -> String {
    // Solo las compilaciones de prueba pueden apuntar a otro servidor
    #[cfg(feature = "captura")]
    if let Ok(b) = std::env::var("HYFE_API") { return b; }
    // La direccion real no esta en el codigo publico: se pone al compilar con HYFE_API
    option_env!("HYFE_API").unwrap_or("https://servidor.invalid").into()
}

#[derive(Deserialize, Clone, Debug)]
pub struct Archivo { #[serde(default)] pub version: String, pub archivo: String, pub sha256: String }
#[derive(Deserialize, Clone, Debug)]
pub struct Mod { pub actual: String, pub versiones: Vec<Archivo> }
#[derive(Deserialize, Clone, Debug)]
pub struct Manifiesto { pub serie: u64, pub lanzador: Archivo, #[serde(rename = "mod")] pub modd: Mod, pub optifine: Archivo }
impl Manifiesto {
    pub fn mod_actual(&self) -> Res<&Archivo> { self.modd.versiones.iter().find(|v| v.version == self.modd.actual).ok_or(Cod(303)) }
}

/// Solo vale lo firmado con nuestra llave: ni un servidor hackeado puede colar otro mod.
fn comprobar(sobre: &[u8], pem: &str) -> Res<Manifiesto> {
    use base64::Engine;
    let v: Value = e(serde_json::from_slice(sobre), 303)?;
    let (m, f) = (v["manifiesto"].as_str().unwrap_or_default(), v["firma"].as_str().unwrap_or_default());
    let mal = Cod(303);
    let f = base64::engine::general_purpose::STANDARD.decode(f).ok().and_then(|b| Signature::from_der(&b).ok()).ok_or(mal)?;
    e(VerifyingKey::from_public_key_pem(pem), 303)?.verify(m.as_bytes(), &f).map_err(|_| mal)?;
    let m: Manifiesto = e(serde_json::from_str(m), 303)?;
    let simple = |a: &str| !a.is_empty() && a.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) && !a.starts_with('.');
    if ![&m.lanzador, &m.optifine].into_iter().chain(&m.modd.versiones).all(|a| simple(&a.archivo) && a.sha256.len() == 64) { return Err(Cod(303)); }
    Ok(m)
}

fn cache() -> PathBuf { core::carpeta_juego().join("cache") }

/// Versiones disponibles. Sin conexion sirve la ultima lista guardada; una mas vieja que esa se rechaza.
pub async fn versiones() -> Res<Manifiesto> {
    let p = cache().join("versiones.json");
    let vieja = fs::read(&p).ok().and_then(|b| comprobar(&b, PUBLICA).ok());
    match bajar(&http(), &format!("{}/v1/version", base())).await {
        Ok(b) => {
            let m = comprobar(&b, PUBLICA)?;
            if let Some(v) = vieja.filter(|v| v.serie > m.serie) { return Ok(v); }
            escribir(&p, &b)?;
            Ok(m)
        }
        Err(_) => vieja.ok_or(Cod(101)),
    }
}

pub async fn bajar_archivo(a: &Archivo) -> Res<Vec<u8>> {
    // El hash en la direccion evita que una cache intermedia devuelva un archivo viejo
    let b = bajar(&http(), &format!("{}/archivos/{}?h={}", base(), a.archivo, &a.sha256[..16])).await?;
    if sha256_de(&b) == a.sha256 { Ok(b) } else { Err(Cod(302)) }
}

/// Jar del mod vigente: el que va dentro del launcher si es ese; si no, se descarga.
pub async fn jar_mod(m: &Manifiesto) -> Res<Vec<u8>> {
    let a = m.mod_actual()?;
    if sha256_de(core::MOD_JAR) == a.sha256 { Ok(core::MOD_JAR.to_vec()) } else { bajar_archivo(a).await }
}

fn hermanos() -> Res<(PathBuf, PathBuf, PathBuf)> {
    let yo = e(std::env::current_exe(), 309)?;
    Ok((yo.clone(), yo.with_extension("nuevo.exe"), yo.with_extension("viejo.exe")))
}
/// Borra lo que quedo de la ultima actualizacion.
pub fn limpiar() {
    let Ok((_, n, v)) = hermanos() else { return };
    let _ = fs::remove_file(n);
    let _ = fs::remove_file(v);
}
/// Las instalaciones hechas cuando se llamaba HyfeCraft conservan su carpeta; solo cambia el nombre del acceso directo
pub fn renombrar_accesos(yo: &Path) {
    let var = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
    if *yo == var("LOCALAPPDATA").join("Programs/HyfeCraft/HyfeCraft.exe") {
        for d in [var("APPDATA").join("Microsoft/Windows/Start Menu/Programs"), var("USERPROFILE").join("Desktop")] {
            let nuevo = d.join("HyfeLauncher.lnk");
            if !nuevo.exists() { let _ = fs::rename(d.join("HyfeCraft.lnk"), nuevo); }
        }
    }
}

/// Cambia este .exe por el nuevo y lo abre. true: hay que cerrar este.
pub async fn actualizar(m: &Manifiesto) -> Res<bool> {
    if numeros(&m.lanzador.version) <= numeros(env!("CARGO_PKG_VERSION")) { return Ok(false); }
    let b = bajar_archivo(&m.lanzador).await?;
    let (yo, nuevo, viejo) = hermanos()?;
    e(fs::write(&nuevo, b), 309)?;
    let _ = fs::remove_file(&viejo);
    e(fs::rename(&yo, &viejo), 309)?;
    if fs::rename(&nuevo, &yo).is_err() { let _ = fs::rename(&viejo, &yo); return Err(Cod(309)); }
    if std::process::Command::new(&yo).arg("--actualizado").spawn().is_err() { let _ = fs::rename(&yo, &nuevo); let _ = fs::rename(&viejo, &yo); return Err(Cod(310)); }
    Ok(true)
}

// ------------------------------------------------------------------ sesion
#[derive(Deserialize, Clone, Default)]
pub struct Sesion { #[serde(default)] pub sesion: String, pub tuyos: Vec<String>, pub puesto: Vec<String> }

async fn leer(r: Result<reqwest::Response, reqwest::Error>) -> Res<Value> {
    let r = r.map_err(|_| Cod(101))?;
    match r.status().as_u16() {
        200..=299 => r.json().await.map_err(|_| Cod(106)),
        401 => Err(Cod(103)),
        409 => Err(Cod(105)),
        429 => Err(Cod(104)),
        400..=499 => Err(Cod(107)),
        _ => Err(Cod(102)),
    }
}

/// Demuestra a HyfeCraft que la cuenta es tuya, igual que al entrar a un servidor: el token solo lo ve Mojang.
pub async fn entrar(c: &Cuenta) -> Res<Sesion> {
    let v = leer(http().post(format!("{}/v1/reto", base())).json(&json!({})).send().await).await?;
    let reto = v["reto"].as_str().ok_or(Cod(106))?;
    let mojang = { #[cfg(feature = "captura")] { std::env::var("HYFE_MOJANG").unwrap_or("https://sessionserver.mojang.com".into()) } #[cfg(not(feature = "captura"))] { "https://sessionserver.mojang.com" } };
    let r = e(http().post(format!("{mojang}/session/minecraft/join")).json(&json!({"accessToken": c.token, "selectedProfile": c.uuid, "serverId": reto})).send().await, 213)?;
    if !r.status().is_success() { return Err(Cod(214)); }
    e(serde_json::from_value(leer(http().post(format!("{}/v1/entrar", base())).json(&json!({"nombre": c.nombre, "reto": reto})).send().await).await?), 106)
}
pub async fn yo(s: &str) -> Res<Sesion> { e(serde_json::from_value(leer(http().get(format!("{}/v1/yo", base())).bearer_auth(s).send().await).await?), 106) }
pub async fn ponerse(s: &str, ids: &[String]) -> Res<()> { leer(http().put(format!("{}/v1/yo/puesto", base())).bearer_auth(s).json(&json!({"ids": ids})).send().await).await.map(|_| ()) }
/// Permiso firmado de un solo uso, ligado a la cuenta y al hash del mod que se va a abrir.
pub async fn boleto(s: &str, sha: &str) -> Res<String> {
    leer(http().post(format!("{}/v1/partida", base())).bearer_auth(s).json(&json!({"mod": sha})).send().await).await?["boleto"].as_str().map(Into::into).ok_or(Cod(106))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use p256::{ecdsa::{signature::Signer, SigningKey}, pkcs8::EncodePublicKey};

    #[test]
    fn solo_vale_lo_firmado() {
        let k = SigningKey::from_slice(&[7; 32]).unwrap();
        let pem = k.verifying_key().to_public_key_pem(Default::default()).unwrap();
        let h = "a".repeat(64);
        let m = |a: &str| json!({"serie": 1, "lanzador": {"version": "1", "archivo": "x.exe", "sha256": h}, "mod": {"actual": "1", "versiones": [{"version": "1", "archivo": a, "sha256": h}]}, "optifine": {"archivo": "o.jar", "sha256": h}}).to_string();
        let sobre = |m: &str, firma: &str| { let f: Signature = k.sign(firma.as_bytes()); json!({"manifiesto": m, "firma": base64::engine::general_purpose::STANDARD.encode(f.to_der())}).to_string() };
        let bien = m("m.jar");
        assert_eq!(comprobar(sobre(&bien, &bien).as_bytes(), &pem).unwrap().mod_actual().unwrap().archivo, "m.jar");
        assert!(comprobar(sobre(&m("otro.jar"), &bien).as_bytes(), &pem).is_err());
        assert!(comprobar(sobre(&bien, &bien).as_bytes(), PUBLICA).is_err());
        let sale = m("../m.jar");
        assert!(comprobar(sobre(&sale, &sale).as_bytes(), &pem).is_err());
    }
}
