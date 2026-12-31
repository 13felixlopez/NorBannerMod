# Norbanner Fase 1 — Paridad Nativa de Windows (Plan de Implementación)

**Estado:** Completado (entregado en `v0.2.10`–`v0.2.12`)

**Goal:** Implementar los 4 pilares de paridad nativa de Windows en Norbanner (Jump Lists en clic derecho de la barra, clic derecho nativo confiable en la burbuja de tareas en 2do plano, Menú de inicio con ordenamiento por uso/recientes + archivos recientes + accesos rápidos, y popouts funcionales para Audio, Micrófono, Wi-Fi, Bluetooth y Batería) con cobertura de pruebas unitarias y `cargo clippy` limpio.

**Architecture:** Toda la integración Win32/COM/WinRT vive en `crates/norbanner-shell` (módulos puros y testeables: `jumplist.rs`, `recent_files.rs`, mejoras en `userassist.rs`, `power.rs`, `bluetooth.rs` y `audio_devices.rs`). La capa de UI e interacción vive en `apps/shell` (`app.rs`, `tray_host.rs`, `modules/{bar,tray,launcher,wifi,bluetooth,battery,mixer}.rs`), manteniendo una interfaz 100% Material 3 / Liquid Glass y disparando el menú nativo del proceso dueño únicamente en iconos del System Tray.

**Tech Stack:** Rust (workspace `norbanner-core`, `norbanner-config`, `norbanner-shell`, `apps/shell`), `windows` crate (Win32 COM StructuredStorage, Shell, CoreAudio, Power, Radios, WiFi), Direct2D/DirectWrite + Direct3D11/DirectComposition, `serde_json`.

---

## Bloque 1: Jump Lists nativas en clic derecho de la barra

- [x] **1.1 — Crear módulo `crates/norbanner-shell/src/jumplist.rs` con CRC-64 y pruebas unitarias**
  - Archivo: `crates/norbanner-shell/src/jumplist.rs` y exportar en `crates/norbanner-shell/src/lib.rs`.
  - Implementar `app_id_hash(input: &str) -> u64` (CRC-64/WE de Windows sobre UTF-16LE en minúsculas) y generador de candidatos (`AppUserModelID`, ruta normalizada con carpetas conocidas).
  - Escribir tests unitarios que verifiquen el cálculo de hash y el parseo binario de `DestList` (cabecera Win10/11 de 32 bytes, `pin_status`, `access_time`, `entry_id`, y tolerancia a buffers truncados/inválidos sin `unwrap()`).
  - Comando: `cargo test -p norbanner-shell jumplist`

- [x] **1.2 — Implementar lectura de `AutomaticDestinations` (`StgOpenStorage` + `IShellLinkW`)**
  - Archivo: `crates/norbanner-shell/src/jumplist.rs`.
  - Abrir `%APPDATA%\Microsoft\Windows\Recent\AutomaticDestinations\{hash:016x}.automaticDestinations-ms` con `StgOpenStorage(STGM_READ | STGM_SHARE_DENY_NONE)`.
  - Leer stream `DestList`, abrir cada stream `{entry_id:x}`, cargar `IShellLinkW` vía `IPersistStream::Load`, extraer título, ruta destino, argumentos y directorio de trabajo.
  - Separar en `pinned` (ordenados por `pin_status`) y `recent` (ordenados por `access_time` descendente, filtrando rutas locales inexistentes).
  - Comando: `cargo test -p norbanner-shell jumplist`

- [x] **1.3 — Implementar lectura de `CustomDestinations` (Tareas propias de cada app) y lanzador `launch_item`**
  - Archivo: `crates/norbanner-shell/src/jumplist.rs`.
  - Leer `%APPDATA%\Microsoft\Windows\Recent\CustomDestinations\{hash:016x}.customDestinations-ms` para extraer categorías personalizadas y bloques `IShellLinkW` de tareas.
  - Implementar `launch(item: &JumpItem) -> bool` usando `ShellExecuteW`.
  - Comando: `cargo test -p norbanner-shell jumplist`

- [x] **1.4 — Integrar Jump Lists en el clic derecho de iconos de la barra**
  - Archivos: `apps/shell/src/app.rs` (`app_menu`), `apps/shell/src/menu.rs`, `apps/shell/src/strings.rs`.
  - Cachear `JumpList` en memoria indexado por `(app_id, file_mtime)` para evitar I/O repetido.
  - En `app_menu`: mostrar secciones **Fijados**, **Recientes** (máx. 6) y **Tareas** en la parte superior del menú; mantener las acciones de Norbanner (*Fijar/Desfijar*, *Nueva ventana*, *Ejecutar como admin*, *Carpetas*, *Cerrar*, *Finalizar tarea*) y agrupar el `IContextMenu` de Explorer bajo un submenú **"Más opciones de Windows"** para que el menú sea compacto y claro.
  - Comando: `cargo check --workspace`

---

## Bloque 2: Clic derecho nativo en iconos de tareas en 2do plano (System Tray)

- [x] **2.1 — Diagnosticar y robustecer `tray_host.rs` para descubrimiento y envío de clic derecho**
  - Archivo: `apps/shell/src/tray_host.rs`.
  - Revisar `TrayHost::start`, `TaskbarCreated` y `click(path, Click::Menu)`.
  - Asegurar que `click` soporte coincidencia por `(hwnd, id)` además de `path` normalizado, invoque `AllowSetForegroundWindow(pid)`, posicione/use las coordenadas exactas del cursor y envíe la secuencia Win32 correcta tanto para `NOTIFYICON_VERSION_4` (`WM_RBUTTONDOWN` + `WM_RBUTTONUP` + `WM_CONTEXTMENU` con `MAKELPARAM(x, y)` y `MAKELPARAM(msg, id)`) como para iconos legacy (`< 4`).
  - Comando: `cargo test --workspace`

- [x] **2.2 — Corregir hit-test y estabilidad de foco al hacer clic derecho en la burbuja del tray**
  - Archivos: `apps/shell/src/modules/tray.rs`, `apps/shell/src/app.rs`.
  - En `app.rs`: evitar que `screen.tray` se cierre por hover/foco antes de despachar el clic derecho sobre un icono del tray.
  - Al dar clic derecho en un icono del tray:
    - Si `tray_host::has_icon(&path)` y no se mantiene `Shift`, disparar directamente `tray_host::click(&path, Click::Menu)` en las coordenadas del cursor para abrir el **menú nativo de la app** inmediatamente.
    - Si el icono no tiene callback capturado (o se mantiene `Shift`), mostrar el menú de respaldo de Norbanner (*Abrir*, *Mostrar en carpeta*, *Cerrar*).
  - Comando: `cargo check --workspace`

---

## Bloque 3: Menú de Inicio (Launcher) con ordenamiento, recientes y accesos rápidos

- [x] **3.1 — Extender `userassist.rs` con timestamp de último uso y crear `recent_files.rs`**
  - Archivos: `crates/norbanner-shell/src/userassist.rs`, `crates/norbanner-shell/src/recent_files.rs`, `crates/norbanner-shell/src/lib.rs`.
  - En `userassist.rs`: extraer `last_run_ms` desde los bytes `60..68` (`FILETIME`) del registro de 72 bytes de UserAssist, con tests unitarios de conversión `FILETIME -> unix_ms`.
  - En `recent_files.rs`: enumerar `%APPDATA%\Microsoft\Windows\Recent\*.lnk`, resolver destinos con `IShellLinkW`, ordenar por fecha descendente, deduplicar y filtrar inexistentes.
  - Comando: `cargo test -p norbanner-shell`

- [x] **3.2 — Actualizar `launches.json` y modos de ordenamiento en `modules/launcher.rs`**
  - Archivos: `apps/shell/src/modules/launcher.rs`, `crates/norbanner-config/src/lib.rs`, `apps/shell/src/strings.rs`.
  - Hacer retrocompatible la lectura de `launches.json` (soporta `u32` legado y `{ count, last_used_ms }`).
  - Agregar modos de vista en `View`: **Más usadas**, **Últimas usadas**, **Fijadas**, **Categorías** (con soporte de categorías personalizadas en `shell.json`) y **Todas (A–Z)**, con selector interactivo de pestañas en la cabecera del home del launcher.
  - Añadir tests unitarios en `launcher.rs` para el ordenamiento por frecuencia, por último uso y deserialización retrocompatible.
  - Comando: `cargo test --workspace`

- [x] **3.3 — Añadir sección de Archivos Recientes y barra inferior de accesos rápidos en el Launcher**
  - Archivos: `apps/shell/src/modules/launcher.rs`, `apps/shell/src/app.rs`, `apps/shell/src/state.rs`.
  - Cargar archivos recientes en hilo de fondo al abrir el launcher (sin bloquear la UI) y renderizar sección compacta "Recientes" con clic para abrir y clic derecho para *Mostrar en carpeta*.
  - Añadir barra inferior (footer) con perfil de usuario, Explorador, Configuración y accesos directos de energía (**Bloquear, Suspender, Reiniciar, Apagar**).
  - Comando: `cargo check --workspace`

---

## Bloque 4: Popouts individuales de estado en la barra (Audio, Micrófono, Wi-Fi, Bluetooth, Batería)

- [x] **4.1 — Conectar `Status::Audio` y `Status::Microphone` en la barra al popout de Audio/Mezclador + control de volumen maestro y mute de micrófono**
  - Archivos: `crates/norbanner-shell/src/audio_devices.rs`, `apps/shell/src/modules/bar.rs`, `apps/shell/src/modules/mixer.rs`, `apps/shell/src/app.rs`, `apps/shell/src/actions.rs`.
  - En `audio_devices.rs`: exponer lectura/escritura de mute y volumen de entrada del micrófono por defecto (`IAudioEndpointVolume` sobre `eCapture`).
  - En `bar.rs`: cambiar clic izquierdo en `Status::Audio` a `Action::ToggleMixer` (conservando clic derecho/medio para mutear rápido) y clic izquierdo en `Status::Microphone` a `Action::ToggleMixer` (enfocando/mostrando controles de micrófono: mute, ganancia, selector de entrada y medidor en vivo).
  - En `mixer.rs`: añadir fila de **Volumen maestro** en la cabecera y botón de **Mute + slider de ganancia** en la sección de Entrada (Micrófono).
  - Comando: `cargo check --workspace`

- [x] **4.2 — Auditar y enriquecer Wi-Fi, Bluetooth y Batería**
  - Archivos: `crates/norbanner-shell/src/bluetooth.rs`, `crates/norbanner-shell/src/power.rs`, `apps/shell/src/modules/wifi.rs`, `apps/shell/src/modules/bluetooth.rs`, `apps/shell/src/modules/battery.rs`, `apps/shell/src/app.rs`.
  - **Wi-Fi:** verificar apertura/cierre del popout y escaneo; asegurar que el botón **Olvidar red** y el switch de radio funcionen y reporten estado claro.
  - **Bluetooth:** leer porcentaje de batería de dispositivos emparejados cuando Windows lo expone y mostrarlo junto al nombre del dispositivo.
  - **Batería:** agregar selector rápido de plan de energía (*Ahorro / Equilibrado / Alto rendimiento*) en `power.rs` y `modules/battery.rs`.
  - Comando: `cargo check --workspace`

---

## Bloque 5: Verificación final de Fase 1

- [x] **5.1 — Ejecutar suite completa de pruebas, formato y Clippy**
  - Comandos:
    - `cargo fmt --all -- --check`
    - `cargo test --workspace`
    - `cargo clippy --workspace --all-targets -- -D warnings`
  - Corregir cualquier advertencia o fallo antes de dar por completada la Fase 1.
