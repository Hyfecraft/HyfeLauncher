//! Prepara y arranca Minecraft 1.8.9 + Forge + HyfeClient.
//! Usa el mismo formato y la misma carpeta (.minecraft/hyfeclient) que el instalador .jar.
use crate::nube::{self, Manifiesto};
use futures::{stream, FutureExt, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub const MOD_VERSION: &str = env!("HYFE_MOD_VERSION");
pub static MOD_JAR: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/HyfeClient-mod.jar"));
const FORGE: &str = "1.8.9-11.15.1.2318-1.8.9";
const VERSION_ID: &str = "HyfeClient-1.8.9";
const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const REPOS: [&str; 3] = ["https://libraries.minecraft.net/", "https://maven.minecraftforge.net/", "https://repo1.maven.org/maven2/"];

/// Lo unico que se enseña de un error: su numero (lista en SOPORTE-codigos.txt). No lleva texto a proposito,
/// para que ninguna direccion ni ruta pueda llegar a la pantalla.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cod(pub u16);
impl std::fmt::Display for Cod {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Error HC-{}", self.0) }
}
pub type Res<T> = Result<T, Cod>;
pub type Aviso<'a> = &'a (dyn Fn(&str, f64) + Send + Sync);

pub fn e<T, E>(r: Result<T, E>, codigo: u16) -> Res<T> {
    r.map_err(|_| Cod(codigo))
}

pub fn carpeta_mc() -> PathBuf {
    if let Some(p) = std::env::var_os("HYFE_MC") {
        return p.into();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(".minecraft")
}
pub fn carpeta_juego() -> PathBuf {
    carpeta_mc().join("hyfeclient")
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("HyfeLauncher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .expect("cliente http")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn sha256_de(b: &[u8]) -> String {
    hex(&sha2::Sha256::digest(b))
}
fn sha1_de(b: &[u8]) -> String {
    hex(&Sha1::digest(b))
}

pub async fn bajar(c: &reqwest::Client, url: &str) -> Res<Vec<u8>> {
    for intento in 0..3u64 {
        if intento > 0 {
            tokio::time::sleep(Duration::from_millis(600 * intento)).await;
        }
        match c.get(url).send().await.and_then(|r| r.error_for_status()) {
            Ok(r) => match r.bytes().await {
                Ok(b) => return Ok(b.to_vec()),
                Err(_) => {}
            },
            Err(x) => {
                if x.status().is_some_and(|s| s.is_client_error()) {
                    break;
                }
            }
        }
    }
    Err(Cod(301))
}

/// Escribe por medio de un temporal: un corte de luz no deja archivos a medias.
pub fn escribir(p: &Path, b: &[u8]) -> Res<()> {
    if let Some(d) = p.parent() {
        e(fs::create_dir_all(d), 401)?;
    }
    let tmp = PathBuf::from(format!("{}.part", p.display()));
    e(fs::write(&tmp, b), 401)?;
    e(fs::rename(&tmp, p), 401)
}

struct Archivo {
    urls: Vec<String>,
    destino: PathBuf,
    sha1: Option<String>,
    tam: Option<u64>,
}

fn zip_ok(p: &Path) -> bool {
    fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some_and(|z| !z.is_empty())
}

fn falta(a: &Archivo) -> bool {
    match (fs::metadata(&a.destino), a.tam) {
        (Ok(m), Some(t)) => m.len() != t,
        (Ok(_), None) => !zip_ok(&a.destino),
        _ => true,
    }
}

async fn bajar_archivo(c: &reqwest::Client, a: &Archivo) -> Res<()> {
    let mut err = Cod(301);
    for u in &a.urls {
        match bajar(c, u).await {
            Ok(b) if a.sha1.as_ref().is_some_and(|s| *s != sha1_de(&b)) => err = Cod(302),
            Ok(b) if a.sha1.is_none() && zip::ZipArchive::new(Cursor::new(&b)).is_err() => err = Cod(302),
            Ok(b) => return escribir(&a.destino, &b),
            Err(x) => err = x,
        }
    }
    Err(err)
}

async fn bajar_todo(c: &reqwest::Client, v: Vec<Archivo>, texto: &str, desde: f64, hasta: f64, av: Aviso<'_>) -> Res<()> {
    let v: Vec<_> = v.into_iter().filter(falta).collect();
    let (n, hechos) = (v.len() as f64, AtomicU64::new(0));
    av(texto, desde);
    // En caja y ya reunidas: asi el compilador puede demostrar que la tarea entera es Send
    let tareas: Vec<futures::future::BoxFuture<Res<()>>> = v.iter().map(|a| bajar_archivo(c, a).boxed()).collect();
    stream::iter(tareas)
        .buffer_unordered(16)
        .try_for_each(|_| {
            let k = hechos.fetch_add(1, Ordering::Relaxed) + 1;
            av(&format!("{texto} ({k}/{n})"), desde + (hasta - desde) * k as f64 / n);
            futures::future::ready(Ok(()))
        })
        .await
}

fn ruta_maven(coord: &str) -> String {
    let p: Vec<_> = coord.split(':').collect();
    let clas = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    format!("{}/{}/{}/{}-{}{clas}.jar", p[0].replace('.', "/"), p[1], p[2], p[1], p[2])
}
fn clave(coord: &str) -> String {
    let p: Vec<_> = coord.split(':').collect();
    format!("{}:{}:{}", p[0], p[1], p.get(3).unwrap_or(&""))
}

/// Une una ruta de un JSON o zip a una carpeta, sin dejar que se salga de ella.
fn dentro(base: &Path, rel: &str) -> Res<PathBuf> {
    let r = Path::new(rel);
    if !rel.is_empty() && r.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        Ok(base.join(r))
    } else {
        Err(Cod(405))
    }
}

/// El JSON de una version trae todo lo que hace falta: el juego y donde va cada libreria.
fn completo(v: &Value) -> bool {
    let ruta = |a: &Value| a["path"].as_str().is_some_and(|p| !p.is_empty());
    v["downloads"]["client"].is_object() && v["assetIndex"]["url"].is_string() && v["libraries"].as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|l| {
        let d = &l["downloads"];
        (d["artifact"].is_null() || ruta(&d["artifact"])) && d["classifiers"].as_object().into_iter().flat_map(|c| c.values()).all(ruta)
    }))
}

/// Reglas de las librerias de Mojang (solo Windows).
fn permitida(lib: &Value) -> bool {
    let Some(r) = lib["rules"].as_array() else { return true };
    let mut si = false;
    for x in r {
        if x["os"]["name"].as_str().is_none_or(|o| o == "windows") {
            si = x["action"] == "allow";
        }
    }
    si
}

pub fn numeros(v: &str) -> Vec<u32> {
    v.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()
}

fn jars_mod() -> Vec<PathBuf> {
    let Ok(d) = fs::read_dir(carpeta_juego().join("mods")) else { return vec![] };
    d.flatten()
        .map(|f| f.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            n.starts_with("hyfeclient") && n.ends_with(".jar")
        })
        .collect()
}

/// Version instalada segun el nombre del jar (HyfeClient-1.5.0.jar).
pub fn version_instalada() -> Option<String> {
    jars_mod()
        .iter()
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase().strip_prefix("hyfeclient-")?.to_string()))
        .max_by_key(|v| numeros(v))
}

pub fn hay_optifine() -> bool {
    fs::read_dir(carpeta_juego().join("mods"))
        .is_ok_and(|d| d.flatten().any(|f| f.file_name().to_string_lossy().to_lowercase().starts_with("optifine")))
}

/// Archivo en uso: casi siempre es Minecraft abierto.
const ABIERTO: u16 = 402;

/// Deja en mods/ solo archivos conocidos: HyfeClient y OptiFine con el hash de la lista firmada.
/// Lo modificado se vuelve a descargar; los mods ajenos no se borran, van a mods-apartados.
pub async fn asegurar_mods(m: &Manifiesto, optifine: bool, av: Aviso<'_>) -> Res<()> {
    let (juego, a, o) = (carpeta_juego(), m.mod_actual()?, &m.optifine);
    let (mut hay_mod, mut hay_of, mut apartados) = (false, false, 0);
    // Forge tambien lee mods/1.8.9
    for d in [juego.join("mods"), juego.join("mods/1.8.9")] {
        for p in fs::read_dir(&d).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file()) {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let min = n.to_lowercase();
            if ![".jar", ".zip", ".litemod"].iter().any(|x| min.ends_with(x)) { continue; }
            let sha = sha256_de(&e(fs::read(&p), 403)?);
            if sha == a.sha256 && !hay_mod { hay_mod = true; }
            else if sha == o.sha256 && optifine && !hay_of { hay_of = true; }
            else if min.starts_with("hyfeclient") || (min.starts_with("optifine") && sha != o.sha256 && n == o.archivo) { e(fs::remove_file(&p), ABIERTO)?; }
            else {
                let fuera = juego.join("mods-apartados");
                e(fs::create_dir_all(&fuera), 401)?;
                let mut q = fuera.join(&n);
                if q.exists() { q = fuera.join(format!("{}-{n}", &sha[..8])); }
                e(fs::rename(&p, &q), ABIERTO)?;
                apartados += 1;
            }
        }
    }
    if apartados > 0 { av("Aparté mods que no son de HyfeClient", 1.0); }
    if !hay_mod {
        av(&format!("Descargando HyfeClient {}", a.version), 1.0);
        escribir(&juego.join("mods").join(&a.archivo), &nube::jar_mod(m).await?)?;
    }
    if optifine && !hay_of {
        av("Descargando OptiFine", 2.0);
        // Sin OptiFine el juego funciona igual: no se detiene por esto
        if let Err(x) = poner_optifine(&http(), o).await { av(&format!("{x}: sigo sin OptiFine"), 2.0); }
    }
    Ok(())
}

/// OptiFine se baja de su web oficial y solo se usa si su hash es el que tenemos guardado.
async fn poner_optifine(c: &reqwest::Client, o: &nube::Archivo) -> Res<()> {
    let html = String::from_utf8_lossy(&bajar(c, &format!("https://optifine.net/adloadx?f={}", o.archivo)).await?).to_string();
    let i = html.find("downloadx?f=").ok_or(Cod(304))?;
    let fin = html[i..].find(['\'', '"', ' ', '>']).ok_or(Cod(304))?;
    let b = bajar(c, &format!("https://optifine.net/{}", html[i..i + fin].replace("&amp;", "&"))).await?;
    if sha256_de(&b) != o.sha256 { return Err(Cod(304)); }
    escribir(&carpeta_juego().join("mods").join(&o.archivo), &b)
}

// ------------------------------------------------------------------ cosmeticos
/// Lee un archivo de cosmeticos del mod que va dentro del launcher (asi no se duplican).
pub fn cosmetico(ruta: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(MOD_JAR)).ok()?;
    let mut f = z.by_name(&format!("assets/hyfeclient/cosmetics/{}", ruta.trim_start_matches('/'))).ok()?;
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

// ------------------------------------------------------------------ Java 8
fn java_instalado() -> Option<PathBuf> {
    let propio = carpeta_mc().join("runtime/hyfe-java8/bin/javaw.exe");
    if propio.is_file() {
        return Some(propio);
    }
    if std::env::var_os("HYFE_JAVA_PROPIO").is_some() {
        return None;
    }
    // C:\Program Files solo contiene Java de 64 bits
    let pf = PathBuf::from(std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?);
    ["Eclipse Adoptium", "Java", "Zulu", "Amazon Corretto"].iter().find_map(|m| {
        fs::read_dir(pf.join(m)).ok()?.flatten().find_map(|d| {
            let n = d.file_name().to_string_lossy().to_lowercase();
            let j = d.path().join("bin/javaw.exe");
            (["jdk-8", "jre-8", "jdk1.8", "jre1.8", "zulu-8", "jdk8", "jre8"].iter().any(|p| n.starts_with(p)) && j.is_file() && reciente(&d.path())).then_some(j)
        })
    })
}

/// Un Java 8 viejo no reconoce los certificados de hoy: hace falta 8u300 o posterior.
fn reciente(d: &Path) -> bool {
    fs::read_to_string(d.join("release")).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("JAVA_VERSION=")?.trim_matches('"').rsplit_once('_')?.1.parse::<u32>().ok())).is_some_and(|n| n >= 300)
}

async fn java(c: &reqwest::Client, av: Aviso<'_>) -> Res<PathBuf> {
    if let Some(j) = java_instalado() {
        return Ok(j);
    }
    av("Descargando Java 8", 3.0);
    let api = "https://api.adoptium.net/v3/assets/latest/8/hotspot?architecture=x64&image_type=jre&os=windows&vendor=eclipse";
    let v: Value = e(serde_json::from_slice(&bajar(c, api).await?), 305)?;
    let p = &v[0]["binary"]["package"];
    let (url, sha) = (p["link"].as_str().ok_or(Cod(305))?, p["checksum"].as_str().ok_or(Cod(305))?);
    let b = bajar(c, url).await?;
    if hex(&sha2::Sha256::digest(&b)) != sha {
        return Err(Cod(305));
    }
    av("Preparando Java 8", 9.0);
    let (dst, tmp) = (carpeta_mc().join("runtime/hyfe-java8"), carpeta_mc().join("runtime/hyfe-java8.tmp"));
    let _ = fs::remove_dir_all(&tmp);
    extraer(&b, &tmp, |n| n.split_once('/').map(|(_, r)| r.to_string()).filter(|r| !r.is_empty()))?;
    let _ = fs::remove_dir_all(&dst);
    e(fs::rename(&tmp, &dst), 306)?;
    java_instalado().ok_or(Cod(306))
}

fn extraer(b: &[u8], a: &Path, nombre: impl Fn(&str) -> Option<String>) -> Res<()> {
    let mut z = e(zip::ZipArchive::new(Cursor::new(b)), 404)?;
    for i in 0..z.len() {
        let mut f = e(z.by_index(i), 404)?;
        if f.is_dir() {
            continue;
        }
        let Some(n) = nombre(f.name()) else { continue };
        let p = dentro(a, &n)?;
        let mut v = Vec::new();
        e(f.read_to_end(&mut v), 404)?;
        e(fs::create_dir_all(p.parent().unwrap()), 401)?;
        e(fs::write(p, v), 401)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ preparar
pub struct Listo {
    java: PathBuf,
    classpath: Vec<PathBuf>,
    natives: PathBuf,
    main: String,
    args: String,
}

pub async fn preparar(m: &Manifiesto, optifine: bool, av: Aviso<'_>) -> Res<Listo> {
    let (mc, juego, c) = (carpeta_mc(), carpeta_juego(), http());
    let libs = mc.join("libraries");
    e(fs::create_dir_all(juego.join("mods")), 401)?;
    av("Comprobando HyfeClient", 1.0);
    asegurar_mods(m, optifine, av).await?;
    let java = java(&c, av).await?;

    // Minecraft 1.8.9. Copia propia del JSON oficial: el de versions/1.8.9 lo comparten otros launchers,
    // y algunos lo reescriben sin las rutas de las librerias.
    av("Comprobando Minecraft 1.8.9", 12.0);
    let vdir = mc.join("versions/1.8.9");
    let vjson = juego.join("cache/minecraft-1.8.9.json");
    let _ = fs::remove_file(libs.join(".part")); // resto que dejaba la 0.3.2 con esos JSON
    let mut base: Value = fs::read(&vjson).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    if !completo(&base) {
        let m: Value = e(serde_json::from_slice(&bajar(&c, MANIFEST).await?), 307)?;
        let v = m["versions"].as_array().and_then(|a| a.iter().find(|v| v["id"] == "1.8.9")).ok_or(Cod(307))?;
        let b = bajar(&c, v["url"].as_str().unwrap_or_default()).await?;
        if v["sha1"].as_str() != Some(sha1_de(&b).as_str()) {
            return Err(Cod(307));
        }
        base = e(serde_json::from_slice(&b), 307)?;
        if !completo(&base) { return Err(Cod(307)); }
        escribir(&vjson, &b)?;
    }
    let art = |a: &Value, destino: PathBuf| Archivo {
        urls: a["url"].as_str().map(|u| vec![u.to_string()]).unwrap_or_default(),
        destino,
        sha1: a["sha1"].as_str().map(Into::into),
        tam: a["size"].as_u64(),
    };
    let cliente = vdir.join("1.8.9.jar");
    let mut cola = vec![art(&base["downloads"]["client"], cliente.clone())];

    // Forge
    let coord = format!("net.minecraftforge:forge:{FORGE}");
    let forge = libs.join(ruta_maven(&coord));
    let url_forge = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{FORGE}/forge-{FORGE}-universal.jar");
    if !zip_ok(&forge) {
        av("Descargando Forge", 14.0);
        bajar_archivo(&c, &Archivo { urls: vec![url_forge.clone()], destino: forge.clone(), sha1: None, tam: None }).await?;
    }
    let fjson: Value = {
        let mut z = e(zip::ZipArchive::new(e(fs::File::open(&forge), 308)?), 308)?;
        let f = e(z.by_name("version.json"), 308)?;
        e(serde_json::from_reader(f), 308)?
    };

    // Librerias: primero las de Forge; una de Mojang repetida no se añade
    let (mut cp, mut vistas, mut nativos) = (vec![], HashSet::new(), vec![]);
    for l in fjson["libraries"].as_array().into_iter().flatten().filter(|l| l["clientreq"] != json!(false)) {
        let n = l["name"].as_str().unwrap_or_default();
        let ruta = ruta_maven(n);
        let destino = dentro(&libs, &ruta)?;
        vistas.insert(clave(n));
        cp.push(destino.clone());
        if n != coord {
            cola.push(Archivo { urls: REPOS.iter().map(|r| format!("{r}{ruta}")).collect(), destino, sha1: None, tam: None });
        }
    }
    for l in base["libraries"].as_array().into_iter().flatten().filter(|l| permitida(l)) {
        let n = l["name"].as_str().unwrap_or_default();
        let d = &l["downloads"];
        if d["artifact"].is_object() && vistas.insert(clave(n)) {
            let p = dentro(&libs, d["artifact"]["path"].as_str().unwrap_or_default())?;
            cp.push(p.clone());
            cola.push(art(&d["artifact"], p));
        }
        if let Some(k) = l["natives"]["windows"].as_str() {
            let a = &d["classifiers"][k.replace("${arch}", "64")];
            if a.is_object() {
                let p = dentro(&libs, a["path"].as_str().unwrap_or_default())?;
                nativos.push(p.clone());
                cola.push(art(a, p));
            }
        }
    }
    cp.push(cliente);
    bajar_todo(&c, cola, "Descargando librerías", 16.0, 45.0, av).await?;

    // Sonidos e idiomas
    let ai = &base["assetIndex"];
    let indice = mc.join("assets/indexes").join(format!("{}.json", ai["id"].as_str().unwrap_or("1.8")));
    bajar_todo(&c, vec![art(ai, indice.clone())], "Descargando recursos", 45.0, 46.0, av).await?;
    let idx: Value = e(serde_json::from_slice(&e(fs::read(&indice), 403)?), 403)?;
    let mut unicos = HashSet::new();
    let mut cola = vec![];
    for o in idx["objects"].as_object().into_iter().flat_map(|m| m.values()) {
        let h = o["hash"].as_str().unwrap_or_default();
        if h.len() != 40 || !h.bytes().all(|b| b.is_ascii_hexdigit()) || !unicos.insert(h) {
            continue;
        }
        cola.push(Archivo {
            urls: vec![format!("https://resources.download.minecraft.net/{}/{h}", &h[..2])],
            destino: mc.join("assets/objects").join(&h[..2]).join(h),
            sha1: Some(h.into()),
            tam: o["size"].as_u64(),
        });
    }
    bajar_todo(&c, cola, "Descargando sonidos y recursos", 46.0, 88.0, av).await?;

    av("Preparando el juego", 94.0);
    for f in ["options.txt", "optionsof.txt", "servers.dat"] {
        let (a, b) = (mc.join(f), juego.join(f));
        if a.is_file() && !b.exists() {
            let _ = fs::copy(a, b);
        }
    }
    let natives = mc.join("versions").join(VERSION_ID).join("natives-hyfelauncher");
    for n in nativos {
        extraer(&e(fs::read(&n), 403)?, &natives, |f| (f.ends_with(".dll") && !natives.join(f).exists()).then(|| f.to_string()))?;
    }
    let (main, args) = (fjson["mainClass"].as_str().unwrap_or_default(), fjson["minecraftArguments"].as_str().unwrap_or_default());
    av("Todo listo", 100.0);
    Ok(Listo { java, classpath: cp, natives, main: main.into(), args: args.into() })
}

fn opciones_java(ram_mb: u32) -> Vec<String> {
    let mut v = vec![format!("-Xmx{ram_mb}M"), format!("-Xms{}M", ram_mb.min(1024))];
    v.extend(["-XX:+UseG1GC", "-XX:+UnlockExperimentalVMOptions", "-XX:G1NewSizePercent=20", "-XX:G1ReservePercent=20", "-XX:MaxGCPauseMillis=50", "-XX:G1HeapRegionSize=32M"].map(String::from));
    v
}

// ------------------------------------------------------------------ entrada directa
/// Deja apuntado el servidor al que entrar; el mod lo lee al llegar al menu principal (EntradaDirecta.kt).
pub fn apuntar_servidor(s: Option<(&str, &str)>) -> Res<()> {
    let p = carpeta_juego().join("entrar.json");
    let Some((nombre, ip)) = s else {
        let _ = fs::remove_file(p);
        return Ok(());
    };
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    escribir(&p, json!({"nombre": nombre, "ip": ip, "hasta": ahora + 15 * 60_000}).to_string().as_bytes())
}

// ------------------------------------------------------------------ arrancar
pub struct Cuenta {
    pub nombre: String,
    pub uuid: String,
    pub token: String,
}

pub fn arrancar(l: &Listo, cu: &Cuenta, ram_mb: u32, boleto: &str) -> Res<Child> {
    let juego = carpeta_juego();
    let sep = l.classpath.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(";");
    let mut c = Command::new(&l.java);
    c.current_dir(&juego)
        .args(opciones_java(ram_mb))
        .arg(format!("-Djava.library.path={}", l.natives.display()))
        .args(["-cp", &sep, &l.main]);
    for a in l.args.split_whitespace() {
        c.arg(match a {
            "${auth_player_name}" => cu.nombre.clone(),
            "${version_name}" => VERSION_ID.into(),
            "${game_directory}" => juego.display().to_string(),
            "${assets_root}" => carpeta_mc().join("assets").display().to_string(),
            "${assets_index_name}" => "1.8".into(),
            "${auth_uuid}" => cu.uuid.clone(),
            "${auth_access_token}" => cu.token.clone(),
            "${user_properties}" => "{}".into(),
            "${user_type}" => "msa".into(),
            o => o.into(),
        });
    }
    // El mod solo arranca con este permiso; y nadie cuela agentes de Java por variables del sistema
    c.env("HYFE_BOLETO", boleto);
    for v in ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"] {
        #[cfg(feature = "captura")]
        if v == "JAVA_TOOL_OPTIONS" { continue; }
        c.env_remove(v);
    }
    #[cfg(feature = "captura")]
    if crate::cuenta::de_prueba().is_some() { c.arg("--demo"); }
    e(fs::create_dir_all(juego.join("logs")), 401)?;
    let log = e(fs::File::create(juego.join("logs/launcher.log")), 401)?;
    c.stdin(Stdio::null()).stdout(e(log.try_clone(), 401)?).stderr(log);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // sin consola
    e(c.spawn(), 406)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rutas() {
        assert_eq!(ruta_maven("a.b:c:1.0"), "a/b/c/1.0/c-1.0.jar");
        assert_eq!(ruta_maven("a.b:c:1.0:x"), "a/b/c/1.0/c-1.0-x.jar");
        assert!(dentro(Path::new("x"), "../y").is_err());
        assert!(dentro(Path::new("x"), "C:/y").is_err());
        assert!(dentro(Path::new("x"), "a/b.dll").is_ok());
        assert!(dentro(Path::new("x"), "").is_err());
    }

    #[test]
    fn cosmeticos_del_mod() {
        if MOD_JAR.is_empty() { return; } // compilado sin el mod
        assert!(cosmetico("models.json").is_some_and(|b| b.starts_with(b"[")));
        assert!(cosmetico("/models/angel_wings.bbmodel").is_some());
        assert!(cosmetico("../../../mcmod.info").is_none());
    }

    #[test]
    fn versiones_y_reglas() {
        assert!(numeros("1.10.0") > numeros("1.9.9"));
        let osx = json!({"rules": [{"action": "allow", "os": {"name": "osx"}}]});
        let no_osx = json!({"rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}]});
        let lib = |a: Value| json!({"downloads": {"client": {}}, "assetIndex": {"url": "u"}, "libraries": [{"name": "a:b:1", "downloads": {"artifact": a}}]});
        assert!(completo(&lib(json!({"path": "a/b.jar", "url": "u"}))) && !completo(&lib(json!({"url": "u"}))) && !completo(&Value::Null));
        assert!(!permitida(&osx) && permitida(&no_osx) && permitida(&json!({})));
    }
}
