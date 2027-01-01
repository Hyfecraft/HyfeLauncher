# HyfeLauncher

Launcher oficial de **HyfeCraft** (`mc.hyfecraft.com`) para Minecraft 1.8.9. Es un programa nativo para Windows 10 y 11, hecho en Rust con [gpui](https://crates.io/crates/gpui-kit).

Publicamos este código para que cualquiera pueda ver qué hace el launcher en su PC. Usarlo es opcional: a HyfeCraft se puede entrar con cualquier cliente.

> No es un producto oficial de Minecraft. No está aprobado por Mojang o Microsoft ni asociado con ellos.

## Qué mirar

| Pregunta | Dónde |
|---|---|
| ¿Veis mi contraseña? | No. Se escribe en la página de Microsoft: `src/ventana.rs` y `src/cuenta.rs` |
| ¿Dónde se guarda mi sesión? | En el Administrador de credenciales de Windows: `guardar` en `src/cuenta.rs` |
| ¿La recibe HyfeCraft? | No. El token solo va a Microsoft, Xbox y Mojang, y al propio juego al abrirlo: `entrar` en `src/nube.rs` |
| ¿Qué descarga? | Minecraft, Java, Forge, OptiFine, el mod y sus actualizaciones: `src/core.rs` y `src/nube.rs` |
| ¿Cómo se comprueban las actualizaciones? | Lista firmada (ECDSA) y SHA-256 de cada archivo: `comprobar` en `src/nube.rs` |
| ¿Qué instala? | Solo en tu usuario, sin permisos de administrador: `instalador.nsi` |

`src/musica.rs` lee de Windows el título de la canción que suena, para el módulo de música del cliente.

## Qué no está aquí

- El mod **HyfeClient** y los modelos de los cosméticos.
- El servidor de HyfeCraft y su dirección.
- El ID de la aplicación de Microsoft.

Por eso **lo que compiles no podrá iniciar sesión ni abrir el juego**, y su hash no coincidirá con el del launcher que repartimos.

## Compilar

Con Rust 1.101 o posterior, en Windows:

```
cargo build --release
```

Opcional, al compilar: `HYFE_API`, `HYFE_MS_CLIENT_ID`, `HYFE_MOD_JAR` y `HYFE_MOD_VERSION`.

## Seguridad

Si encuentras un fallo, avísanos en privado en nuestro [Discord](https://discord.gg/hyfecraft) antes de publicarlo.

## Licencia

El código se puede leer y compilar para revisarlo, pero no es de uso libre: mira [LICENSE](LICENSE). Lo de terceros conserva su licencia, en [recursos/LICENCIAS.txt](recursos/LICENCIAS.txt).
