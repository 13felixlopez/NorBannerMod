# Norbanner — Native Windows Parity & Next-Gen Shell Design

**Fecha:** 2026-12-27
**Estado:** Fase 1 completada (`v0.2.10`–`v0.2.12`); Fase 2 parcialmente implementada (toggles rápidos, Dynamic Island con privacidad/temporizador, Spaces base y Command Hub de texto/ventanas)
**Alcance:** Fase 1 (Paridad nativa completa en barra, tray, menú de inicio y popouts de estado) + Fase 2 (Toggles rápidos y diferenciadores Next-Gen).

---

## 1. Visión y Objetivos

Norbanner ya reemplaza la barra de tareas de Windows con una superficie GPU líquida (SDF + DirectComposition + Material You). Sin embargo, hoy existen cuatro brechas clave frente a la experiencia nativa de Windows:

1. **Jump Lists ausentes en la barra:** el clic derecho sobre un icono de la barra muestra acciones propias de Norbanner y el `IContextMenu` del ejecutable, pero no muestra **archivos recientes, archivos fijados por app ni tareas propias de cada app**.
2. **Clic derecho roto/ausente en iconos en 2do plano (System Tray):** al abrir la burbuja de tareas en 2do plano y dar clic derecho en cada icono, no aparece su menú nativo de forma confiable.
3. **Menú de inicio (Launcher) limitado:** aunque existe `UserAssist` y `launches.json`, no permite ordenar explícitamente por **más usadas / últimas usadas / fijadas / categorías / A–Z**, ni muestra archivos recientes o accesos rápidos de energía/sistema.
4. **Popouts de estado incompletos:** Wi-Fi, Bluetooth y Batería ya tienen paneles individuales pero requieren auditoría y mejoras; **Audio** solo mutea al hacer clic y **Micrófono** redirige a Configuración de Windows en vez de abrir popouts dedicados.

Adicionalmente, la **Fase 2** establece una hoja de ruta para diferenciar a Norbanner con funciones de alto impacto visual y productivo aprovechando su motor SDF/GPU.

---

## 2. Arquitectura General (Enfoque C — Híbrido Nativo)

- **UI 100% Norbanner** para todos los menús de barra, Launcher y popouts de estado (consistencia Material 3 / Liquid Glass, sin abrir flyouts de Explorer que rompan la estética).
- **Datos y acciones 100% Win32/COM/WinRT** desde `crates/norbanner-shell` usando únicamente APIs nativas ya habilitadas en `Cargo.toml` (`Win32_System_Com_StructuredStorage`, `Win32_UI_Shell`, `Win32_Media_Audio`, `Devices_Radios`, `Win32_NetworkManagement_WiFi`, `Win32_System_Power`).
- **Excepción intencional en System Tray:** al dar clic derecho sobre un icono de 2do plano, Norbanner **dispara el menú nativo del proceso dueño** (porque solo Discord, Steam, NVIDIA, antivirus, etc. conocen sus propios comandos), manteniendo un menú de respaldo de Norbanner si el icono no expone callback o al usar `Shift + Clic derecho`.

---

## 3. Diseño Detallado — Fase 1

### 3.1 Jump Lists nativas en clic derecho de la barra

#### Backend: `crates/norbanner-shell/src/jumplist.rs`
- **Modelo de datos:**
  ```rust
  pub struct JumpList {
      pub pinned: Vec<JumpItem>,
      pub recent: Vec<JumpItem>,
      pub tasks: Vec<JumpItem>,
  }

  pub struct JumpItem {
      pub title: String,
      pub target: String,      // Ruta del archivo, URI o ejecutable
      pub args: String,        // Argumentos (para tareas como --incognito)
      pub working_dir: String,
      pub icon_path: Option<String>,
      pub icon_index: i32,
      pub entry_id: Option<u32>, // Para identificar entradas de DestList
  }
  ```
- **Resolución de AppID Hash (CRC-64/WE usado por Windows Shell):**
  - Para cada icono de la barra (`app_id` / ruta de ejecutable), calcular el hash CRC-64 de Microsoft (UTF-16LE en minúsculas) tanto del `AppUserModelID` como de las rutas candidatas conocidas (normalizando carpetas conocidas como `%ProgramFiles%`, `%LocalAppData%`, etc.).
- **Lectura de `AutomaticDestinations` (`%APPDATA%\Microsoft\Windows\Recent\AutomaticDestinations\{hash}.automaticDestinations-ms`):**
  - Abrir el archivo OLE Compound File con `StgOpenStorage` (`STGM_READ | STGM_SHARE_DENY_NONE`).
  - Parsear el stream `DestList` (soportando versiones Windows 7/8 y Windows 10/11 — header de 32 bytes, entradas con `pin_status`, `access_time`, `entry_id`, string UTF-16).
  - Para cada entrada válida, abrir el stream nombrado `{entry_id:x}`, cargar el `IShellLinkW` vía `IPersistStream::Load` y extraer título, ruta destino, argumentos e icono.
  - Clasificar en `pinned` (`pin_status != -1`, ordenados por `pin_status`) y `recent` (ordenados por `access_time` descendente, filtrando archivos locales que ya no existen).
- **Lectura de `CustomDestinations` (`%APPDATA%\Microsoft\Windows\Recent\CustomDestinations\{hash}.customDestinations-ms`):**
  - Parsear categorías personalizadas y la sección de **Tareas** (bloques de `IShellLinkW` serializados en secuencia) para apps como Chrome, Edge, VS Code, Explorer y Terminal.
- **Lanzamiento de ítems:**
  - `ShellExecuteW` con `target`, `args` y `working_dir` (respetando URIs y accesos directos).
- **Pruebas unitarias:**
  - Tests de hash CRC-64 contra valores conocidos de Windows (ej. `notepad.exe`, `Microsoft.Windows.Explorer`).
  - Tests de parseo binario de `DestList` (formato Win10/11 y fallback de buffers corruptos/truncados sin pánico).

#### UI e integración: `apps/shell/src/app.rs` y `apps/shell/src/menu.rs`
- Cargar la `JumpList` de forma rápida (con caché en memoria por `app_id` + `mtime` del archivo `.automaticDestinations-ms` para evitar I/O repetido al abrir el menú).
- Estructura del menú contextual de icono en barra:
  1. **Fijados** (si hay, con icono de pin y acción para abrir).
  2. **Recientes** (máximo configurable, por defecto 6, con acción para abrir).
  3. **Tareas** (si la app define tareas en CustomDestinations).
  4. Separador + acciones de Norbanner: *Fijar/Desfijar en barra*, *Nueva ventana*, *Ejecutar como administrador*, *Carpetas*, *Cerrar ventana(s)*, *Finalizar tarea*.
  5. Submenú **"Más opciones de Windows"** conteniendo el `IContextMenu` de Explorer (evitando menús excesivamente largos y manteniendo el acceso completo a propiedades/extensiones).

---

### 3.2 Clic derecho confiable en iconos de 2do plano (System Tray)

#### Diagnóstico y corrección: `apps/shell/src/tray_host.rs`, `apps/shell/src/modules/tray.rs`, `apps/shell/src/app.rs`
- **Causa raíz a corregir:**
  1. En `app.rs`, la burbuja del tray (`screen.tray`) depende de estado de hover/foco y puede cerrarse o perder el hit-test al pulsar clic derecho.
  2. Apps iniciadas antes que Norbanner pueden no haber reenviado su `Shell_NotifyIcon` si `TaskbarCreated` no provocó registro completo o si su proceso se empareja solo por ruta exacta.
  3. `tray_menu` hoy abre un menú propio de Norbanner que esconde "Menú de la app" como un sub-ítem opcional en vez de disparar directamente el menú nativo del icono.
- **Diseño del fix:**
  1. **Registro de hit-test explícito en `modules/tray.rs`:** asegurar que cada tile exponga un identificador único de icono (`hwnd`, `id`, `guid`, `pid`, `path`) en lugar de solo `path` (soporta apps con múltiples iconos de tray o `rundll32`).
  2. **Manejo directo de clic derecho en `app.rs`:**
     - Al detectar clic derecho dentro de `screen.tray`, congelar el cierre automático por hover mientras el menú nativo esté activo.
     - Resolver el icono en `tray_host`: llamar `AllowSetForegroundWindow(pid)` y enviar la secuencia correcta según `version`:
       - `NOTIFYICON_VERSION_4`: `WM_RBUTTONDOWN`, `WM_RBUTTONUP`, y `WM_CONTEXTMENU` con `wParam = MAKELPARAM(x, y)` y `lParam = MAKELPARAM(msg, id)`.
       - Legacy (`< 4`): `WM_RBUTTONDOWN` y `WM_RBUTTONUP` con `wParam = id`.
     - Si el icono no tiene callback registrado en `tray_host`, o si el usuario mantiene presionada `Shift`, abrir el **menú de respaldo de Norbanner** (*Abrir*, *Mostrar en carpeta*, *Cerrar*, *Finalizar proceso*).
  3. **Mejora de descubrimiento en `tray_host.rs`:** al arrancar `TrayHost`, emitir `TaskbarCreated` (con debounce) para que las apps ya abiertas re-registren sus iconos en Norbanner.

---

### 3.3 Menú de Inicio (Launcher) potenciado

#### Backend de uso y recientes: `crates/norbanner-shell/src/userassist.rs` y `crates/norbanner-shell/src/recent_files.rs`
- **Extender `userassist.rs`:** además de `score` (ejecuciones + minutos en foco), extraer el `last_run_ms` desde los bytes `60..68` (`FILETIME`) del registro de 72 bytes de Windows UserAssist.
- **Actualizar `launches.json` (retrocompatible):** soportar tanto el formato anterior `{ "app_id": count }` como el nuevo `{ "app_id": { "count": u32, "last_used_ms": u64 } }`.
- **Nuevo módulo `crates/norbanner-shell/src/recent_files.rs`:**
  - Lee `%APPDATA%\Microsoft\Windows\Recent\*.lnk`, resuelve el destino con `IShellLinkW`, ordena por fecha de modificación descendente, elimina duplicados y rutas inexistentes, y devuelve los últimos N elementos (documentos y carpetas) con nombre, ruta y timestamp.

#### UI del Launcher: `apps/shell/src/modules/launcher.rs` y `crates/norbanner-config/src/lib.rs`
- **Barra de pestañas / modos de vista en la parte superior del home:**
  - **Más usadas** (ordenado por puntuación combinada `launches * 5 + UserAssist`).
  - **Últimas usadas** (ordenado por `max(launches.last_used_ms, UserAssist.last_run_ms)` descendente).
  - **Fijadas** (apps fijadas en el menú/barra).
  - **Categorías** (con soporte para categorías personalizadas definidas en `shell.json`, además de la clasificación automática).
  - **Todas (A–Z)** (lista alfabética completa).
  - Persistir la pestaña predeterminada en `config.launcher.default_view`.
- **Sección "Recientes" (archivos/carpetas):**
  - Panel compacto debajo del grid principal (o accesible en el home) mostrando los 4–6 archivos recientes de Windows con clic para abrir y clic derecho para *Abrir ubicación del archivo*.
- **Barra inferior de accesos rápidos (Footer):**
  - Izquierda: avatar + nombre de usuario.
  - Derecha: botones con icono + tooltip para **Explorador de archivos**, **Configuración (Norbanner / Windows)**, y acciones de energía (**Bloquear, Suspender, Reiniciar, Apagar** — con confirmación o doble clic seguro para las destructivas).

---

### 3.4 Popouts individuales de estado en la barra

Todos los popouts siguen el mismo patrón visual (burbuja líquida anclada junto al icono de estado, cierre al clic fuera o `Esc`, acciones asíncronas sin bloquear el hilo UI).

1. **Wi-Fi (`apps/shell/src/modules/wifi.rs` + `crates/norbanner-shell/src/wifi.rs`)**
   - Auditar apertura desde `bar.rs` (`Action::ToggleWifi`), encendido/apagado de radio y escaneo de redes.
   - Añadir al detalle de red: botón **Olvidar red** (para redes guardadas), indicador de banda/frecuencia y estado de conexión, y toggle de **Modo Avión** en el encabezado/pie.
2. **Bluetooth (`apps/shell/src/modules/bluetooth.rs` + `crates/norbanner-shell/src/bluetooth.rs`)**
   - Auditar encendido/apagado de radio y emparejamiento/conexión de audio.
   - Leer y mostrar el **porcentaje de batería** de dispositivos Bluetooth cuando Windows lo expone vía PnP/Device Properties (`DEVPKEY_Bluetooth_Battery` / `PKEY_Devices_BatteryLevel`).
3. **Audio (`apps/shell/src/modules/audio.rs` — integrando `mixer.rs` + `audio_devices.rs`)**
   - Cambiar clic izquierdo en `Status::Audio` ([bar.rs](file:///D:/Disco%20D/Proyectos/Norbanner-Letras-Fijas/apps/shell/src/modules/bar.rs#L1487)) de `Action::ToggleMute` a `Action::ToggleAudio` (mantener clic medio o clic en el icono dentro del popout para mutear rápido).
   - Contenido del popout:
     - Slider de volumen maestro + botón de silencio.
     - Lista desplegable/radio de **Dispositivos de salida** (`audio_devices::Flow::Output`) para cambiar altavoces/audífonos con 1 clic.
     - **Mezclador por aplicación** (reutilizando `norbanner_shell::mixer`) con sliders individuales.
4. **Micrófono (`apps/shell/src/modules/mic.rs` + `crates/norbanner-shell/src/audio_devices.rs`)**
   - Cambiar clic izquierdo en `Status::Microphone` ([bar.rs](file:///D:/Disco%20D/Proyectos/Norbanner-Letras-Fijas/apps/shell/src/modules/bar.rs#L1491)) de `Action::OpenSoundSettings` a `Action::ToggleMic`.
   - Contenido del popout:
     - Botón de **Silenciar micrófono** + slider de ganancia de entrada (vía `IAudioEndpointVolume` sobre el dispositivo `eCapture` por defecto).
     - Selector de **Dispositivo de entrada** (`audio_devices::Flow::Input`).
     - Medidor de nivel en vivo (reutilizando el capturador de nivel existente en `audio_devices.rs`) y enlace a configuración de sonido de Windows.
5. **Batería (`apps/shell/src/modules/battery.rs` + `crates/norbanner-shell/src/power.rs`)**
   - Añadir selector de **Modo/Plan de energía** (*Ahorro de energía*, *Equilibrado*, *Alto rendimiento*) vía APIs de `Win32_System_Power` (`PowerSetActiveScheme` / overlay power modes).

---

## 4. Hoja de Ruta — Fase 2 (Toggles Rápidos + Diferenciador Next-Gen)

Una vez completada y validada la Fase 1, la Fase 2 introduce el factor diferenciador de Norbanner:

1. **Toggles rápidos del sistema:**
   - **Modo Avión**, **Luz Nocturna (Night Light)**, **No Molestar (Focus Assist)**, **Cafeína / Evitar suspensión** (`SetThreadExecutionState`) y **Brillo** (DDC/CI + WMI integrado).
2. **Dynamic Island / Isla Viva de Windows** *(evolución de `modules/lyrics.rs` + `spectrum.rs`)*:
   - Cápsula líquida expandible que muestra en vivo: reproducción multimedia + visualizador de espectro, **alerta de privacidad** (cuando una app activa cámara o micrófono), conexión de audífonos Bluetooth con batería, y temporizador Pomodoro.
3. **Modos Inteligentes ("Spaces / Perfiles en 1 clic"):**
   - Perfiles configurables (*Focus / Trabajo*, *Gaming*, *Estudio*, *Chill*) que con un clic o atajo combinan toggles rápidos, tema Material You, fondo de pantalla y grupo de aplicaciones.
4. **Command Hub en el Launcher (estilo Raycast):**
   - Búsqueda unificada de ventanas abiertas (saltar al instante), archivos recientes y **portapapeles visual** (texto, imágenes y códigos de color).

---

## 5. Criterios de Éxito (Fase 1)

- [x] Clic derecho en un icono de la barra muestra sus archivos fijados, recientes y tareas de Windows Jump List cuando existen, y abrir cualquiera de ellos lanza el archivo/tarea correctamente.
- [x] Clic derecho en cualquier icono de la burbuja de tareas en 2do plano abre su menú nativo en la posición del cursor (o el menú de respaldo de Norbanner si no tiene callback / con `Shift`).
- [x] Al presionar la tecla Windows, el usuario puede alternar entre **Más usadas**, **Últimas usadas**, **Fijadas**, **Categorías** y **A–Z**, ver archivos recientes y usar los accesos rápidos inferiores (incluyendo energía).
- [x] Hacer clic en **Wi-Fi, Bluetooth, Audio, Micrófono y Batería** abre su popout dedicado funcional, sin bloquear el hilo de renderizado.
- [x] `cargo test` y `cargo clippy` pasan sin errores ni warnings nuevos.
