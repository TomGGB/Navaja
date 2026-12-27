# Navaja

Portapapeles cifrado, paleta de comandos y decodificador para pentesters. Un solo ejecutable, escrito en Rust.

[Descargar la última versión](https://github.com/TomGGB/Navaja/releases/latest) para Windows o Linux (x86-64).

## Uso

Abre la app, crea tu contraseña maestra y sigue trabajando. **Ctrl+Shift+Espacio** la muestra u oculta
(se cambia en Ajustes).

| Pestaña | Para qué |
|---|---|
| Historial (Ctrl+1) | Lo que has copiado: buscar, fijar, marcar secretos, ver decodificado |
| Comandos (Ctrl+2) | 295 plantillas en 20 categorías, rellenadas con el proyecto: reconocimiento, web, Active Directory, nube, reverse shells, escuchas… Puedes crear, editar y quitar |
| Decodificar (Ctrl+3) | Detecta el formato solo, o eliges entre 212 operaciones de CyberChef: codificación, cifrado, compresión, red, texto, fechas y bits |
| Herramientas (Ctrl+4) | Hash, contraseñas, subredes, fechas Unix y extracción de URL, IP y correos |
| Proyecto (Ctrl+5) | IP, dominio, credenciales y otros datos de cada cliente, y sus objetivos: hosts y puertos que puedes importar de Nmap, con los comandos que van con cada puerto |
| Ajustes (Ctrl+6) | Atajo, inicio con el sistema, caducidad de secretos, bloqueo, privacidad, tema, idioma y actualizaciones |

| Tecla | Acción |
|---|---|
| ↑ ↓ / Enter | Elegir / copiar y ocultar |
| Mayús+Enter | Copiar la última decodificación |
| Ctrl+P / Ctrl+M / Ctrl+D | Fijar / marcar como secreto / borrar |
| Ctrl+E (en Comandos) | Ir al dato que falta |
| Ctrl+Tab | Pestaña siguiente |
| Ctrl+F | Ir al buscador; en Decodificar, al de operaciones |
| Esc | Limpiar la búsqueda; si está vacía, ocultar |
| Ctrl+L / Ctrl+Q | Bloquear / salir |

Un clic fuera de las islas oculta la ventana. Para moverla, arrastra cualquier zona vacía; para cambiar su
tamaño, arrastra los bordes. Los colores salen de tu fondo de pantalla (en Linux se usa un fondo propio).

Navaja **copia** los comandos, nunca los ejecuta. Los valores se insertan tal cual, sin escapar comillas.

El icono de la bandeja abre Navaja, pausa la captura, la bloquea o la cierra.

Idiomas: español, inglés, portugués, francés, alemán e italiano. Por defecto usa el del sistema.

## Conexión a internet

Solo una, y se puede apagar en Ajustes: una vez al día consulta en GitHub si hay una versión nueva. Si la hay,
pregunta antes de descargarla, comprueba su huella SHA-256 y reemplaza el ejecutable. No envía ningún dato tuyo.

## Archivos

Windows: `%LOCALAPPDATA%\Navaja\data` · Linux: `~/.local/share/navaja`
(la variable `NAVAJA_DIR` permite usar otra carpeta).

- `config.toml`: lo mismo que la pestaña Ajustes.
- `comandos.toml`: tus comandos, que se suman a los incluidos. Si uno tiene el mismo nombre, manda el tuyo.
  Tras editarlo a mano, pulsa «Recargar» en Ajustes. `{{shell:/bin/bash}}` propone un valor.
- `boveda.nvj`: historial y proyectos cifrados (Argon2id + XChaCha20-Poly1305).

## Seguridad: qué cubre y qué no

- Los secretos detectados o marcados caducan, y no se escriben a disco ni siquiera cifrados.
- La detección usa patrones y puede fallar. Revisa y usa Ctrl+M.
- Mientras la bóveda está bloqueada no se captura nada.
- No protege contra malware que corra con tu usuario: puede leer el portapapeles y la memoria.
- El historial propio de Windows (Win+V) guarda aparte lo que copias en otras apps. Conviene desactivarlo.
- En Windows se respetan las marcas de los gestores de contraseñas; en Linux todavía no.

## Linux

Requiere X11 o XWayland, y OpenGL. En Wayland las apps no pueden registrar atajos globales: asigna
uno en la configuración del escritorio que ejecute `navaja`. Abrirla otra vez alterna la ventana.

## Diferencias con CyberChef

Las operaciones están escritas de cero en Rust y se comprueban con 993 casos: los de las pruebas oficiales de
CyberChef y otros generados al ejecutar el original. Quedan fuera las que no codifican ni decodifican texto o
dependen de bibliotecas muy grandes: PGP, RSA y firma JWT con RSA o ECDSA, GOST, Enigma y otras máquinas,
imágenes, Protobuf con esquema y Zip con AES. Los hashes están en Herramientas.

Las reverse shells de PHP y la de PowerShell con `TCPClient` no vienen incluidas porque Windows Defender
bloquea el archivo que las contiene.

## Compilar

- Windows: `powershell -File compilar.ps1` (genera ambos sistemas en `dist/`)
- En Linux: `cargo build --release`
- Pruebas: `cargo test`

## Licencia

MIT (`LICENSE`). Incluye las fuentes Selawik (OFL, `assets/Selawik-LICENSE.txt`) y Phosphor (MIT,
`assets/Phosphor-LICENSE.txt`), y casos de prueba y tablas derivados de
[CyberChef](https://github.com/gchq/CyberChef) (Crown Copyright, Apache 2.0, `assets/CyberChef-LICENSE.txt`).

Úsalo solo en sistemas para los que tengas autorización.
