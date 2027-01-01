//! Icono de los accesos directos. Windows guarda en cache el del .exe y, si lo pide justo cuando el launcher se
//! esta cambiando por la version nueva, se queda con la hoja en blanco. Con un .ico aparte, que no cambia, no pasa.
use std::{fs, path::{Path, PathBuf}};
use windows::{core::{Interface, Result, HSTRING, PCWSTR}, Win32::{Storage::EnhancedStorage::PKEY_AppUserModel_ID, System::Com::{StructuredStorage::PROPVARIANT, *}, UI::Shell::{PropertiesSystem::IPropertyStore, *}}};

/// Identidad del launcher en la barra de tareas. Sin ella, Windows usa la ruta del .exe y arrastra el icono que recordaba.
const ID: &str = "HyfeCraft.HyfeLauncher";

/// Antes de abrir la ventana, para que la barra ya encuentre los accesos directos arreglados.
pub fn preparar() {
    unsafe { let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(ID)); }
    if let Ok(yo) = std::env::current_exe() { crate::nube::renombrar_accesos(&yo); licencias(&yo); let _ = std::thread::spawn(move || reparar(yo)).join(); }
}
/// Los creditos y licencias van junto al programa; al actualizarse solo cambia el .exe, asi que los deja el mismo.
fn licencias(yo: &Path) {
    const TEXTO: &[u8] = include_bytes!("../recursos/LICENCIAS.txt");
    // Solo donde esta instalado (ahi esta el desinstalador), no en cualquier carpeta desde la que se abra
    if !yo.with_file_name("desinstalar.exe").is_file() { return }
    let p = yo.with_file_name("LICENCIAS.txt");
    if fs::metadata(&p).map(|m| m.len()).ok() != Some(TEXTO.len() as u64) { let _ = fs::write(p, TEXTO); }
}
fn reparar(yo: PathBuf) { unsafe {
    if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() { return }
    let var = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
    let d = var("APPDATA");
    for c in [d.join("Microsoft/Windows/Start Menu/Programs"), var("USERPROFILE").join("Desktop"), d.join("Microsoft/Internet Explorer/Quick Launch/User Pinned/TaskBar")] {
        for n in ["HyfeLauncher.lnk", "HyfeCraft.lnk"] { let p = c.join(n); if p.is_file() { let _ = acceso(&p, &yo); } }
    }
    CoUninitialize();
} }

/// Solo toca los accesos directos que abren este mismo .exe.
pub unsafe fn acceso(p: &Path, yo: &Path) -> Result<bool> {
    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let f: IPersistFile = l.cast()?;
    let ruta = HSTRING::from(p.to_string_lossy().replace('/', "\\").as_str());
    f.Load(&ruta, STGM_READWRITE)?;
    let texto = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
    let mut b = [0u16; 1024];
    l.GetPath(&mut b, std::ptr::null_mut(), 0)?;
    if !texto(&b).eq_ignore_ascii_case(&yo.to_string_lossy()) { return Ok(false) }
    let ico = yo.with_file_name("HyfeLauncher.ico");
    if !ico.is_file() && fs::write(&ico, include_bytes!("../recursos/icon.ico")).is_err() { return Ok(false) }
    let (mut b, mut i) = ([0u16; 1024], 0i32);
    l.GetIconLocation(&mut b, &mut i)?;
    let ps: IPropertyStore = l.cast()?;
    let id = ps.GetValue(&PKEY_AppUserModel_ID).map(|v| v.to_string()).unwrap_or_default();
    if texto(&b).eq_ignore_ascii_case(&ico.to_string_lossy()) && id == ID { return Ok(false) }
    ps.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(ID))?;
    ps.Commit()?;
    l.SetIconLocation(&HSTRING::from(ico.as_os_str()), 0)?;
    f.Save(PCWSTR(ruta.as_ptr()), true)?;
    SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(ruta.as_ptr() as _), None);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repara_solo_lo_nuestro() { unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d = std::env::temp_dir().join(format!("hyfe-icono-{}", std::process::id())); fs::create_dir_all(&d).unwrap();
        let (yo, p) = (d.join("HyfeCraft.exe"), d.join("HyfeLauncher.lnk")); fs::write(&yo, b"x").unwrap();
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.SetPath(&HSTRING::from(yo.as_os_str())).unwrap();
        l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(p.as_os_str()), true).unwrap();
        assert!(!acceso(&p, &d.join("Otro.exe")).unwrap(), "no toca accesos de otros programas");
        assert!(acceso(&p, &yo).unwrap() && d.join("HyfeLauncher.ico").is_file());
        assert!(!acceso(&p, &yo).unwrap(), "la segunda vez ya esta bien");
        if let Some(g) = std::env::var_os("HYFE_GUARDA") { fs::create_dir_all(&g).unwrap(); fs::copy(&p, Path::new(&g).join("prueba.lnk")).unwrap(); } else { fs::remove_dir_all(&d).unwrap(); }
    } }
}
