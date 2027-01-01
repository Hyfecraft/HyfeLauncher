//! Servidores del jugador (servers.dat) y cuantos hay conectados (ping de la lista de servidores de Minecraft).
use serde_json::Value;
use std::time::Duration;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, time::timeout};

pub const HOST: &str = "mc.hyfecraft.com";

fn varint(mut v: u32, o: &mut Vec<u8>) {
    while v > 127 {
        o.push(v as u8 | 128);
        v >>= 7;
    }
    o.push(v as u8);
}

async fn leer(s: &mut TcpStream) -> Option<u32> {
    let mut r = 0;
    for i in 0..5 {
        let b = s.read_u8().await.ok()?;
        r |= ((b & 127) as u32) << (7 * i);
        if b < 128 {
            return Some(r);
        }
    }
    None
}

async fn ping(ip: &str) -> Option<u64> {
    let (host, puerto) = ip.rsplit_once(':').and_then(|(h, p)| Some((h, p.parse::<u16>().ok()?))).unwrap_or((ip, 25565));
    let mut s = TcpStream::connect((host, puerto)).await.ok()?;
    let mut p = vec![0, 47];
    varint(host.len() as u32, &mut p);
    p.extend(host.as_bytes());
    p.extend(puerto.to_be_bytes());
    p.push(1);
    let mut m = vec![];
    varint(p.len() as u32, &mut m);
    m.extend(p);
    m.extend([1, 0]);
    s.write_all(&m).await.ok()?;
    leer(&mut s).await?;
    leer(&mut s).await?;
    let n = leer(&mut s).await?;
    if n > 1 << 20 {
        return None;
    }
    let mut b = vec![0; n as usize];
    s.read_exact(&mut b).await.ok()?;
    let v: Value = serde_json::from_slice(&b).ok()?;
    v["players"]["online"].as_u64()
}

pub async fn jugadores(ip: &str) -> Option<u64> {
    timeout(Duration::from_secs(6), ping(ip)).await.ok()?
}

/// Nombre e IP de cada servidor guardado en el juego, sin HyfeCraft (que siempre va el primero).
pub fn guardados(b: &[u8]) -> Vec<(String, String)> {
    let mut l = vec![];
    let _ = nbt(&mut Lector(b), &mut l);
    l.retain(|(_, ip)| !ip.to_lowercase().starts_with(HOST));
    l
}

/// Lector minimo de NBT: solo se queda con los "name" e "ip" de cada servidor.
struct Lector<'a>(&'a [u8]);
impl<'a> Lector<'a> {
    fn n(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> { Some(self.n(1)?[0]) }
    fn i32(&mut self) -> Option<usize> { usize::try_from(i32::from_be_bytes(self.n(4)?.try_into().ok()?)).ok() }
    fn txt(&mut self) -> Option<String> {
        let n = u16::from_be_bytes(self.n(2)?.try_into().ok()?);
        Some(String::from_utf8_lossy(self.n(n as usize)?).into_owned())
    }
}
fn nbt(r: &mut Lector, l: &mut Vec<(String, String)>) -> Option<()> {
    if r.u8()? != 10 { return None; }
    r.txt()?;
    valor(r, 10, 0, l)
}
fn valor(r: &mut Lector, tipo: u8, hondo: u8, l: &mut Vec<(String, String)>) -> Option<()> {
    if hondo > 16 { return None; }
    match tipo {
        1 => { r.n(1)?; }
        2 => { r.n(2)?; }
        3 | 5 => { r.n(4)?; }
        4 | 6 => { r.n(8)?; }
        7 => { let n = r.i32()?; r.n(n)?; }
        8 => { r.txt()?; }
        9 => { let t = r.u8()?; let n = r.i32()?; if t != 0 { for _ in 0..n { valor(r, t, hondo + 1, l)?; } } }
        10 => {
            let (mut nombre, mut ip) = (None, None);
            loop {
                let t = r.u8()?;
                if t == 0 { break; }
                let k = r.txt()?;
                match (t, k.as_str()) {
                    (8, "name") => nombre = Some(r.txt()?),
                    (8, "ip") => ip = Some(r.txt()?),
                    _ => valor(r, t, hondo + 1, l)?,
                }
            }
            if let Some(ip) = ip { l.push((sin_colores(&nombre.unwrap_or_else(|| ip.clone())), ip)); }
        }
        11 => { let n = r.i32()?; r.n(n.checked_mul(4)?)?; }
        _ => return None,
    }
    Some(())
}
fn sin_colores(s: &str) -> String {
    let mut o = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() { if x == '\u{a7}' { c.next(); } else { o.push(x); } }
    o.trim().into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn servers_dat() {
        let t = |s: &str| [&(s.len() as u16).to_be_bytes()[..], s.as_bytes()].concat();
        let sv = |n: &str, ip: &str| [&[8][..], &t("name"), &t(n), &[8], &t("ip"), &t(ip), &[1], &t("hideAddress"), &[0], &[0]].concat();
        let b = [&[10, 0, 0, 9][..], &t("servers"), &[10, 0, 0, 0, 2], &sv("\u{a7}cUno", "uno.com"), &sv("x", "mc.hyfecraft.com"), &[0]].concat();
        assert_eq!(super::guardados(&b), vec![("Uno".to_string(), "uno.com".to_string())]);
        assert!(super::guardados(&b[..20]).is_empty());
    }
}
