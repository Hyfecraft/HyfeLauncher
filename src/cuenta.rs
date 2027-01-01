//! Inicio de sesion oficial: Microsoft (ventana propia o, sin WebView2, codigo en el navegador) -> Xbox -> Minecraft.
//! El launcher nunca ve la contraseña. El token de renovacion va al Administrador de credenciales de Windows.
use crate::{core::{e, http, Cod, Cuenta, Res}, ventana::RETORNO};
use serde_json::{json, Value};
use std::time::Duration;

/// Id de la aplicacion de Azure (no es secreto). Se pone al compilar con HYFE_MS_CLIENT_ID.
const CLIENTE: Option<&str> = option_env!("HYFE_MS_CLIENT_ID");
const MS: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";

/// Cuenta inventada para las pruebas automaticas; no existe en el launcher que se reparte.
#[cfg(feature = "captura")]
pub fn de_prueba() -> Option<Cuenta> {
    let v = std::env::var("HYFE_CUENTA").ok()?;
    let (nombre, uuid) = v.split_once(':')?;
    Some(Cuenta { nombre: nombre.into(), uuid: uuid.into(), token: "prueba".into() })
}
fn cliente() -> Res<&'static str> {
    CLIENTE.filter(|c| !c.is_empty()).ok_or_else(|| Cod(216))
}

fn llavero() -> Res<keyring::Entry> {
    e(keyring::Entry::new("HyfeLauncher", "microsoft"), 215)
}
fn guardar(t: &str) -> Res<()> {
    e(llavero()?.set_secret(t.as_bytes()), 215)
}
fn guardado() -> Option<String> {
    String::from_utf8(llavero().ok()?.get_secret().ok()?).ok()
}
pub fn salir() -> Res<()> {
    match llavero()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(Cod(215)),
    }
}

async fn form(ruta: &str, campos: &[(&str, &str)]) -> Res<Value> {
    let r = e(http().post(format!("{MS}/{ruta}")).form(campos).send().await, 201)?;
    e(r.json().await, 202)
}

pub enum Ventana { Entro(Cuenta), Cerrada, NoHay }

fn b64(b: &[u8]) -> String { use base64::Engine; base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b) }

/// Abre la ventana de Microsoft y espera. PKCE: el codigo que vuelve no sirve sin la clave que se queda en este proceso.
pub async fn con_ventana() -> Res<Ventana> {
    use sha2::Digest;
    use tokio::io::AsyncReadExt;
    let mut azar = [0u8; 48];
    e(getrandom::fill(&mut azar), 202)?;
    let (clave, estado) = (b64(&azar[..32]), b64(&azar[32..]));
    let reto = b64(&sha2::Sha256::digest(clave.as_bytes()));
    let url = e(reqwest::Url::parse_with_params(&format!("{MS}/authorize"), [("client_id", cliente()?), ("response_type", "code"), ("redirect_uri", RETORNO), ("scope", SCOPE), ("state", &estado), ("code_challenge", &reto), ("code_challenge_method", "S256"), ("prompt", "select_account")]), 202)?;
    let Ok(yo) = std::env::current_exe() else { return Ok(Ventana::NoHay) };
    use std::process::Stdio;
    let Ok(mut h) = tokio::process::Command::new(yo).args(["--entrar", url.as_str()]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn() else { return Ok(Ventana::NoHay) };
    let _viva = h.stdin.take(); // al soltarla, la ventana se cierra
    let mut t = String::new();
    if let Some(mut s) = h.stdout.take() { let _ = s.read_to_string(&mut t).await; }
    let fin = h.wait().await.ok().and_then(|s| s.code());
    if t.trim().is_empty() { return Ok(if fin == Some(0) { Ventana::Cerrada } else { Ventana::NoHay }); }
    let Some(codigo) = codigo_de(t.trim(), &estado)? else { return Ok(Ventana::Cerrada) };
    let v = form("token", &[("grant_type", "authorization_code"), ("client_id", cliente()?), ("code", &codigo), ("redirect_uri", RETORNO), ("code_verifier", &clave), ("scope", SCOPE)]).await?;
    if !v["error"].is_null() { return Err(Cod(202)); }
    entrar(v).await.map(Ventana::Entro)
}
/// Saca el codigo de la direccion de vuelta; None si el jugador cancelo.
fn codigo_de(url: &str, estado: &str) -> Res<Option<String>> {
    let u = e(reqwest::Url::parse(url), 202)?;
    let q = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned());
    if q("state").as_deref() != Some(estado) { return Err(Cod(202)); }
    match (q("code"), q("error").as_deref()) { (Some(c), None) => Ok(Some(c)), (_, Some("access_denied")) => Ok(None), _ => Err(Cod(202)) }
}

pub struct Codigo {
    pub codigo: String,
    pub url: String,
    dispositivo: String,
    cada: u64,
    caduca: u64,
}

pub async fn pedir_codigo() -> Res<Codigo> {
    let v = form("devicecode", &[("client_id", cliente()?), ("scope", SCOPE)]).await?;
    let t = |k: &str| v[k].as_str().map(String::from).ok_or_else(|| Cod(202));
    Ok(Codigo { codigo: t("user_code")?, url: t("verification_uri")?, dispositivo: t("device_code")?, cada: v["interval"].as_u64().unwrap_or(5), caduca: v["expires_in"].as_u64().unwrap_or(900) })
}

pub async fn esperar(c: Codigo) -> Res<Cuenta> {
    let (mut cada, mut total) = (c.cada, 0);
    while total < c.caduca {
        tokio::time::sleep(Duration::from_secs(cada)).await;
        total += cada;
        let v = form("token", &[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", cliente()?), ("device_code", &c.dispositivo)]).await?;
        match v["error"].as_str() {
            None => return entrar(v).await,
            Some("authorization_pending") => {}
            Some("slow_down") => cada += 5,
            Some("authorization_declined") => return Err(Cod(203)),
            Some(_) => return Err(Cod(202)),
        }
    }
    Err(Cod(204))
}

/// Renueva la sesion guardada; Ok(None) si no hay ninguna.
pub async fn renovar() -> Res<Option<Cuenta>> {
    #[cfg(feature = "captura")]
    if let Ok(v) = std::env::var("HYFE_CUENTA") { if v.is_empty() { return Ok(None); } return Ok(de_prueba()); }
    let Some(t) = guardado() else { return Ok(None) };
    let v = form("token", &[("grant_type", "refresh_token"), ("client_id", cliente()?), ("refresh_token", &t), ("scope", SCOPE)]).await?;
    if v["error"] == "invalid_grant" {
        salir()?;
        return Ok(None);
    }
    entrar(v).await.map(Some)
}

async fn post(url: &str, cuerpo: Value) -> Res<(u16, Value)> {
    let r = e(http().post(url).header("Accept", "application/json").json(&cuerpo).send().await, 213)?;
    let s = r.status().as_u16();
    Ok((s, r.json().await.unwrap_or(Value::Null)))
}

async fn entrar(ms: Value) -> Res<Cuenta> {
    let acceso = ms["access_token"].as_str().ok_or(Cod(202))?;
    let (_, xbl) = post(
        "https://user.auth.xboxlive.com/user/authenticate",
        json!({"Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={acceso}")}, "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"}),
    )
    .await?;
    let tx = xbl["Token"].as_str().ok_or_else(|| Cod(206))?;
    let (_, xsts) = post(
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        json!({"Properties": {"SandboxId": "RETAIL", "UserTokens": [tx]}, "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"}),
    )
    .await?;
    let Some(tk) = xsts["Token"].as_str() else {
        return Err(match xsts["XErr"].as_u64() {
            Some(2148916233) => Cod(207),
            Some(2148916235) => Cod(208),
            Some(2148916236..=2148916238) => Cod(209),
            _ => Cod(206),
        });
    };
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().ok_or(Cod(206))?;
    let (s, mc) = post("https://api.minecraftservices.com/authentication/login_with_xbox", json!({"identityToken": format!("XBL3.0 x={uhs};{tk}")})).await?;
    if s == 403 {
        // Mojang contesta "Invalid app registration" si la app no esta aprobada; otro 403 es otra cosa
        return Err(Cod(if mc["errorMessage"].as_str().is_some_and(|m| m.contains("app registration")) { 210 } else { 217 }));
    }
    let token = mc["access_token"].as_str().ok_or_else(|| Cod(211))?.to_string();
    let r = e(http().get("https://api.minecraftservices.com/minecraft/profile").bearer_auth(&token).send().await, 213)?;
    if r.status().as_u16() == 404 {
        return Err(Cod(212));
    }
    let p: Value = e(r.json().await, 211)?;
    let (nombre, uuid) = (p["name"].as_str().ok_or(Cod(211))?.to_string(), p["id"].as_str().ok_or(Cod(211))?.to_string());
    if let Some(t) = ms["refresh_token"].as_str() {
        guardar(t)?;
    }
    Ok(Cuenta { nombre, uuid, token })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vuelta_de_microsoft() {
        let u = |q: &str| format!("{RETORNO}?{q}");
        assert_eq!(codigo_de(&u("code=M.a%21b&state=x"), "x").unwrap().as_deref(), Some("M.a!b"));
        assert_eq!(codigo_de(&u("error=access_denied&state=x"), "x").unwrap(), None);
        assert!(codigo_de(&u("code=a&state=otro"), "x").is_err());
        assert!(codigo_de(&u("error=server_error&state=x"), "x").is_err());
    }
}
