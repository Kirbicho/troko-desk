# Troko Desk v1.1.0 — Proyecto de escritorio (Tauri v2 + Rust)

Asistente de escritorio con IA local: chat, tareas, hábitos, enfoque (pomodoro), correo, Mi PC y ajustes, todo en un solo lugar y sin nube. Este es el proyecto para abrir en **Visual Studio Code** y compilar a **.exe** en Windows.

## Qué hay en este proyecto

| Carpeta / archivo | Para qué sirve |
|---|---|
| `src/index.html` | La aplicación completa (HTML/CSS/JS). Es el frontend de Troko Desk: los 8 módulos, el chat local y la isla dinámica. |
| `src-tauri/src/main.rs` | Punto de entrada en Rust. Abre la ventana principal con el frontend. |
| `src-tauri/src/{db,store,commands,island}.rs` | Núcleo Rust: conexión SQLite, mapeo del estado, comandos IPC (`state_load`/`state_seed`/`ui_state_save`) y ventanas (principal + isla). |
| `src-tauri/src/ai.rs` | Motor de IA local: carga de modelos GGUF con Candle (Qwen2/Llama), verificación SHA-256 y generación del chat. |
| `src-tauri/src/scheduler.rs` | Planificador en segundo plano: avisos de hábitos (notificaciones nativas) y temporizador de enfoque, con sus comandos. |
| `src-tauri/src/pc.rs` | Métricas reales del equipo con `sysinfo` (CPU, RAM, discos, procesos). |
| `src-tauri/src/secrets.rs` | Almacén de secretos con `keyring` (credenciales del sistema operativo). |
| `src-tauri/migrations/0001_init.sql` | Esquema de la base SQLite (tareas, hábitos, chat, enfoque, modelo, configuración y correo). |
| `src-tauri/tauri.conf.json` | Configuración de Tauri: nombre, ventana, empaquetado e instalador. |
| `src-tauri/Cargo.toml` | Dependencias de Rust (Tauri v2). |
| `src-tauri/icons/icon.png` | Icono de la app (verde lima con la T). Tauri genera el .ico del instalador a partir de este PNG. |
| `package.json` | Scripts de Tauri (`dev` y `build`) y la CLI de Tauri. |
| `.vscode/` | Ajustes y extensiones recomendadas para VS Code. |
| `MANUAL.md` | Manual de uso de la aplicación. |

## Requisitos (instalar una sola vez en tu laptop)

1. **Visual Studio Code** — https://code.visualstudio.com
2. **Node.js LTS** (viene con npm) — https://nodejs.org (elige la versión LTS).
3. **Rust** con `rustup` — https://rustup.rs — en Windows, descarga `rustup-init.exe` y sigue el instalador. Después cierra y vuelve a abrir la terminal.
4. **Herramientas de compilación de C++ para Visual Studio** (obligatorias en Windows para compilar Rust/Tauri):
   - Descarga el instalador de Visual Studio desde https://visualstudio.microsoft.com/es/downloads/ (la edición **Community** es gratuita).
   - En el instalador marca la carga **"Desarrollo de escritorio con C++"** e instala.
   - Sin esto, la compilación falla con errores de `link.exe` o del compilador de C++.
5. **WebView2** — ya viene preinstalado en Windows 10 y 11. Si te pide instalarlo, descárgalo de Microsoft.

> **Nota:** la compilación a .exe se hace en tu laptop con Windows. Yo no pude compilarlo aquí (esta máquina no tiene Rust), así que el .exe lo generas tú con los pasos de abajo. El proyecto sigue la plantilla oficial de Tauri v2, así que la compilación debe funcionar si los requisitos están instalados.

## Abrir el proyecto en VS Code

1. Descomprime este `.zip` en una carpeta (por ejemplo, `C:\Proyectos\Troko-Desk`).
2. Abre **Visual Studio Code**.
3. **Archivo → Abrir carpeta** y elige la carpeta del proyecto.
4. VS Code te sugerirá instalar las extensiones recomendadas (**rust-analyzer** y **Tauri**). Acéptalas.

## Probar la app (modo desarrollo)

En la terminal integrada de VS Code (`Terminal → Nueva terminal`):

```bash
npm install
npm run tauri dev
```

- `npm install` descarga la CLI de Tauri (solo la primera vez).
- `npm run tauri dev` compila el backend en Rust y abre la ventana de Troko Desk con el frontend.
- Cada cambio que hagas en `src/index.html` se refleja al recargar la ventana (o se recarga solo).

## Compilar a .exe (la versión final)

> **Entorno de compilación en este equipo:** por la ruta larga del proyecto y la compilación de whisper.cpp se usa una carpeta de salida corta y variables especiales:
>
> ```powershell
> $env:CARGO_TARGET_DIR = "C:\tt\troko"
> $env:WHISPER_DONT_GENERATE_BINDINGS = "1"
> # y ejecutar desde un entorno de Visual Studio (vcvars64.bat) con CMake en el PATH
> npm run build -- --bundles nsis
> ```
>
> El instalador generado queda en `C:\tt\troko\release\bundle\nsis\Troko Desk_1.1.0_x64-setup.exe`.

```bash
npm run tauri build
```

Esto compila en modo release y genera:

- **El instalador:** `src-tauri/target/release/bundle/nsis/Troko Desk_1.1.0_x64-setup.exe` — es el .exe que instalas en cualquier PC con Windows (doble clic → instalar).
- **El binario suelto:** `src-tauri/target/release/troko-desk.exe` — el .exe de la app, que también puedes copiar y ejecutar directamente.

La primera compilación tarda varios minutos (descarga y compila Tauri y sus dependencias). Las siguientes son más rápidas.

## Cómo funciona por dentro

- **Frontend (`src/index.html`):** un solo archivo con toda la app. Los 8 módulos (Inicio, Chat, Tareas, Hábitos, Enfoque, Correo, Mi PC, Ajustes) funcionan con JavaScript local. El chat responde con el modelo GGUF cargado (inferencia local con Candle en Rust, en streaming y con memoria de los últimos turnos) y, si no hay modelo, usa un motor local por reglas en español (entiende órdenes como "Crea una tarea para mañana" y ejecuta la acción). Las acciones ejecutadas (tarea, hábito, enfoque) se muestran como tarjetas de confirmación en el chat. Los datos se guardan en una base SQLite local (`src-tauri/src/db.rs` + `store.rs`, archivo `troko.db` en la carpeta de datos de la app) y sobreviven al cerrar y reabrir; si abres el HTML en un navegador plano se usa `localStorage` como respaldo. En Ajustes puedes exportar/importar un respaldo JSON.
- **Isla dinámica:** la píldora flotante de la parte superior, con accesos a los 8 módulos. En escritorio funciona como **dock externo acoplable**: aparece al cerrar/minimizar la ventana principal, se acopla a cualquier borde del monitor (horizontal arriba/abajo, vertical izquierda/derecha) y cada icono abre un panel compacto funcional del módulo. Con el botón **⤢** se abre como **ventana nativa** aparte: sin marco, siempre visible por encima de otros programas. Al cerrar la ventana principal, la app no se cierra: se esconde y la isla queda en tu escritorio. Al pulsar un módulo en la isla, la ventana principal vuelve y abre ese módulo. Para salir de la app por completo, pulsa el botón **✕** de la isla.
- **Backend (`src-tauri/src/main.rs` + módulos):** abre la ventana principal y la ventana nativa de la isla, inicializa la base SQLite y el motor de IA. Expone comandos IPC: `show_island`, `show_main`, `quit_app`, `state_load`, `state_seed`, `ui_state_save`, `app_shutdown`, `ai_status`, `ai_list_models`, `ai_load_model`, `ai_download_model`, `ai_chat`, `ai_chat_stream`, `task_list`, `task_create`, `task_set_state`, `task_delete`, `task_clear_completed`, `habits_list`, `habit_create`, `habit_log`, `habit_delete`, `habit_snooze`, `focus_status`, `focus_start`, `focus_pause`, `focus_resume`, `focus_reset`, `pc_metrics`, `secret_set`, `secret_get`, `secret_delete`, `chat_list`, `chat_append`, `chat_clear`, `mail_state`, `mail_update`, `mail_delete`, `mail_mark_all_read`, `mail_save`, `account_save`, `mail_account_save`, `mail_account_test`, `mail_sync`, `mail_send`. La interfaz y la lógica de los módulos siguen en el frontend; la persistencia y la inferencia ya viven en Rust.
- **Modelos:** se colocan los `.gguf` (y su `tokenizer.json`) en la carpeta de modelos, que la app crea en su carpeta de datos y muestra en Ajustes. Al cargar se verifica el SHA-256 antes de usar el modelo.
- **Voz:** el modelo de Whisper (`ggml-base.bin`) va en la subcarpeta `whisper` de la carpeta de modelos.
- **Sin nube:** la app no envía tus datos a internet. Las únicas peticiones externas son opcionales: Google Fonts (tipografía), la librería JSZip del botón de descarga del .zip, la descarga de modelos cuando tú pegas una URL, y la sincronización/envío de correo cuando configuras tu cuenta IMAP/SMTP.

## Solución de problemas

| Problema | Solución |
|---|---|
| `cargo` no se reconoce en la terminal | Cierra y vuelve a abrir la terminal/VS Code después de instalar Rust. En Windows, revisa que `rustup` haya añadido Cargo al PATH. |
| Error de `link.exe` o del compilador C++ | Falta la carga "Desarrollo de escritorio con C++" de Visual Studio. Instálala y reintenta. |
| `npm run tauri dev` abre una ventana en blanco | Revisa la consola de la ventana (clic derecho → Inspeccionar). Lo primero a revisar es el CSP en `src-tauri/tauri.conf.json`: la app usa scripts y estilos en línea, por eso el CSP permite `'unsafe-inline'`. |
| La isla (⤢) no se abre | En la versión de escritorio la isla es una ventana nativa: si no aparece, revisa que no esté detrás de otra ventana (es siempre visible, arriba). En la versión web, permite las ventanas emergentes para el sitio y pulsa ⤢ de nuevo. |
| El .exe no se genera / `tauri build` falla | Lee el error completo de la terminal. Lo más común es que falte Rust, Node o las herramientas de C++. Ejecuta `npm run tauri build` de nuevo tras instalar lo que falte. |
| Quiero cambiar el nombre o el icono | Cambia `productName` en `src-tauri/tauri.conf.json` y sustituye `src-tauri/icons/icon.png` por tu PNG de 512×512. |

## Licencias y EULA

- Al abrir la app se muestra el **EULA** (`EULA.md`) y, en compilaciones *release*, se exige una **licencia activada**. En modo desarrollo (debug) la licencia no es obligatoria.
- Las claves se gestionan con `tools/license.cjs`:
  - `node tools/license.cjs gen` → crea el par de claves y guarda la **privada fuera del proyecto** (en `TROKO_LICENSE_KEY` o `~/.troko-license-key`). Imprime la pública.
  - `node tools/license.cjs sign --name "Nombre" --expires 2027-12-31` → emite una clave de licencia.
- Pega la clave pública en `LICENSE_PUBLIC_KEY` (`src-tauri/src/license.rs`) y recompila. La clave privada **nunca** debe distribuirse con la app.
- Los secretos y la clave maestra de cifrado se guardan en el **almacén de credenciales del sistema** (`keyring`).

## Compilar en Linux o macOS

Requisitos del sistema:

- **Linux (Ubuntu/Debian):**
  ```bash
  sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
    libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
    libasound2-dev speech-dispatcher libspeechd-dev libclang-dev cmake pkg-config libdbus-1-dev
  ```
- **macOS:** `xcode-select --install` y `brew install cmake`. Exporta `MACOSX_DEPLOYMENT_TARGET=11.0` antes de compilar (whisper.cpp usa `std::filesystem`, que requiere macOS 10.15+).

Después, en la carpeta del proyecto:

```bash
npm install
npm run build          # .deb/.AppImage en Linux, .dmg/.app en macOS
```

Notas por plataforma:
- **Correo (IMAP/SMTP):** en Linux usa OpenSSL (`libssl-dev`).
- **Voz:** el dictado usa Whisper (mismo modelo `ggml-*.bin`); el TTS usa speech-dispatcher en Linux y la voz del sistema en macOS.
- **Contraseñas:** llavero del sistema (secret-service/keyutils en Linux, Keychain en macOS, Credential Manager en Windows).
- **Micrófono:** ALSA en Linux (`libasound2-dev`).
- El archivo `.github/workflows/ci.yml` compila y ejecuta las pruebas en Windows, Linux y macOS automáticamente.

## Manual de uso de la app

Lee **`MANUAL.md`**: explica cada módulo, los comandos del chat, la isla dinámica fuera de la ventana, el respaldo de datos y la solución de problemas de uso.

---

*Troko Desk v1.1.0 — Hecho para funcionar en local, sin nube.*
