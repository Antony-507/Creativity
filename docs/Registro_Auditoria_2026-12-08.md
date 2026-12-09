# Registro de la auditoría · 8 de diciembre de 2026

Respuesta a `Creativity_Auditoria_y_Cierre_para_Claude.md` (preparado por Codex sin acceso al código). Este registro sustituye las suposiciones de ese documento por evidencia del repositorio.

## Resumen

| Dato | Valor |
|---|---|
| Revisión | Repositorio git local en `C:\Users\amira\Downloads\Creativity\Creativity`, rama `main`, sin remoto. Commits `5173d21` (versión mezclada del 7-12-2026) y `437f0f7` (pruebas del recorrido). |
| Tecnología | Espacio de trabajo Rust con 28 paquetes (`Cargo.toml`). Escritorio con eframe/egui. Complemento de Studio en Luau (`integrations/roblox-plugin/src`). No hay CMake, frontend web ni núcleo en C activos: la decisión «conservar el stack que ya funciona» ya se cumple. |
| Ejecutable y arranque | `cargo run -p creativity-desktop --release`. Punto de entrada: `apps/desktop/src/main.rs` → `App::new` (`apps/desktop/src/app.rs`). Línea de órdenes: `apps/cli`. Servidor MCP: `crates/mcp`. |
| Instalador | `scripts/instalador.ps1` y luego `wix build scripts/msi/Creativity.wxs` (WiX 5) → `dist/Creativity.msi`. |
| Primer recorrido | Reproducido de punta a punta a través de la ventana, con un Studio simulado por HTTP: `apps/desktop/src/ui_tests.rs` · `hud_journey_inspector_luau_save_reopen_and_two_sends`. Pasos: plantilla HUD, texto cambiado desde el inspector, ancho cambiado desde Luau, guardar, reabrir, primer envío, cambio manual en Studio, cerrar y reabrir, segundo envío. Resultado: cada objeto aparece una sola vez, el segundo envío no crea ni borra nada y el cambio manual se conserva. **No se ha encontrado ningún bloqueo P0 en este recorrido.** Falta repetirlo con Studio real. |

## Defectos encontrados y corregidos en esta entrega

| ID | Estado / prioridad | Entrada y pasos | Archivo y símbolo | Esperado / observado | Cambio aplicado | Evidencia de cierre |
|---|---|---|---|---|---|---|
| D-01 (F02, F29) | Corregido · P0 | Abrir un proyecto guardado por una versión más nueva, o con `creativity.json` dañado o ausente. | `apps/desktop/src/app.rs`: `open_project`, nueva función `explain_error` | Esperado: un diagnóstico legible. Observado: el aviso mostraba el error interno en inglés («unsupported schema version 9…», «serialization error…», «io error…»). | Los errores de apertura se traducen en un mensaje en español que dice qué pasó, si el archivo se tocó y qué hacer (actualizar, revisar la carpeta o recuperar el `.bak`). | Prueba `recent_tests::storage_errors_are_explained_in_spanish`. |
| D-02 (F01) | Corregido · P0 | Archivo → abrir un proyecto usado antes. | `apps/desktop/src/app.rs`: campo `recent`, `remember_recent`, `recent_projects`, `menu_bar`, `welcome` | Esperado: una lista de proyectos recientes. Observado: solo existía «abrir el último proyecto al iniciar». | Lista persistente de hasta 8 carpetas, sin repetidos, más reciente primero. Oculta las carpetas que ya no tienen proyecto. Está en Archivo → Proyectos recientes y en la pantalla de bienvenida. Guarda la ruta sin el prefijo `\\?\` de Windows. | Prueba `recent_tests::recent_projects_have_no_repeats_and_skip_missing_folders`, con ruta con espacios y tildes. |
| D-03 | Corregido · P0 de proceso | — | Raíz del proyecto | El proyecto no estaba bajo control de versiones. | Repositorio git local, sin remoto, con `dist/` y `target/` excluidos. | `git log`: commit `5173d21`. |

## Filas P0 de la matriz (§3)

| ID | Estado | Evidencia (archivo · prueba) | Lo que falta |
|---|---|---|---|
| F01 Inicio, abrir, recientes | Verificado tras D-02 | `crates/document/src/project.rs` · `project_roundtrip_and_path_guard`: rutas relativas; rechaza rutas que salen del proyecto. Bloqueo de proyecto abierto en otra ventana: `crates/session/src/lock.rs`. | «Guardar como copia» no existe como orden propia: se copia la carpeta. Probar a mano una carpeta movida a otra unidad. |
| F02 Guardado atómico, recuperación y migración | Verificado | `crates/document/src/persist.rs` · `write_atomic` (temporal, sincronizado y renombrado) y `rejects_future_schema`. Diario previo a cada cambio en `crates/session/src/lib.rs`: `interrupted_edits_are_recovered`, `torn_last_line_is_ignored_and_discard_keeps_a_copy`. `apps/cli/tests/phase8.rs` · `recovery_survives_a_crash_mid_write`. `crates/session/tests/phase8.rs` · `a_project_from_the_first_schema_is_migrated_and_kept`, que guarda una copia `.v<N>.bak`. | Disco lleno o carpeta de solo lectura: el aviso existe, pero no hay prueba automática. |
| F03 Historial y operaciones compuestas | Verificado | `crates/commands/src/lib.rs` · `coalesced_drag_is_one_undo_step`. `apps/desktop/src/ui_tests.rs` · `canvas_drag_moves_and_is_one_undo_step`. | Arrastre de cinco objetos a la vez: comprobar a mano. |
| F04 Árbol, duplicar y eliminar | Verificado | `crates/ui-editor/src/ops.rs` · `copy_subtree`: identificadores nuevos y referencias `Ref` internas reasignadas. `crates/commands/src/lib.rs` · `replaying_the_inverse_of_a_deletion_does_not_duplicate`. | — |
| F06 Lienzo, anclas y redimensionado | Verificado | `crates/ui-editor/src/layout.rs` · `anchor_and_scale`. `apps/desktop/src/edit.rs` · `anchored_resize_keeps_opposite_edges`. `apps/desktop/src/ui_tests.rs` · `canvas_handle_resizes_from_the_top_with_bottom_anchor`. | Revisión visual de móvil a escritorio en la ventana. |
| F07 Código ↔ diseño | Verificado | `crates/ui-editor/src/code.rs` · `hundred_alternating_edits_keep_ids_and_comments` (equivale a la parte local de T01), `file_keeps_comments_and_reports_errors`, `emitted_code_is_real_luau`. | — |
| F19 Exportación y cancelación | Verificado | `crates/timeline/tests/phase5.rs` · `cancelling_leaves_nothing_and_keeps_what_was_there`. `apps/desktop/src/vid_tests.rs` · `exports_run_apart_show_progress_and_can_be_cancelled`. | — |
| F20 Complemento de Studio, reintentos | Parcial | `apps/desktop/src/ui_tests.rs` · `a_batch_applied_without_confirmation_is_not_duplicated_after_a_restart`: Studio aplica un lote, la confirmación se pierde, Creativity se reinicia y el reenvío no duplica nada. `crates/sync/src/tests.rs`: `retried_batch_is_applied_once`, `create_then_three_updates_without_duplicates`, `reconnect_rebases_on_studio_snapshot_without_duplicates`. El estado por lugar se guarda en `journal/sync-<lugar>.json` (`crates/bridge/src/lib.rs` · `persist`). El complemento descarta un lote repetido por `batch_id` (`CreativityBridge.server.lua`). | El descarte por `batch_id` vive en la memoria del complemento: si Studio se reinicia a mitad, la recuperación depende de la reconexión con instantánea. **Falta ejecutarlo en Studio real (bloqueado).** |
| F21 Conflictos con Studio | Parcial | `crates/sync/src/tests.rs` · `concurrent_edit_is_a_conflict`, `stale_base_rebases_and_failed_batch_keeps_revision`. `apps/desktop/src/ui_tests.rs` · `conflict_can_be_kept_as_a_hidden_copy`. | Deshacer un lote dentro de Studio: requiere Studio (bloqueado). |
| F29 Diagnóstico y fallos de trabajos | Verificado tras D-01 | `crates/jobs/src/lib.rs`: cada trabajo corre con `catch_unwind`, de modo que un fallo no tumba la ventana. Pruebas `runs_reports_and_finishes` (incluye un trabajo que falla) y `cancel_running_and_queued`. | — |

## Pruebas bloqueadas y lo que requieren

| Prueba | Requiere | Siguiente acción concreta |
|---|---|---|
| T01 (tramo Studio), T02, F20, F21, F22, F23 | Roblox Studio abierto, un lugar de pruebas y el complemento instalado. | Instalar el complemento desde el MSI, emparejar con el código de 6 cifras, enviar el HUD de plantilla y cortar la red entre «aplicar» y «confirmar». |
| T07, F30 | Un perfil limpio de Windows sin Rust. | Instalar `dist/Creativity.msi` regenerado en esa máquina, abrir, crear un proyecto, desinstalar y reinstalar. |
| Rendimiento (§7) | Una compilación de distribución y un equipo de referencia con 8 GB e iGPU. | Medir con `scripts/` y anotar RAM, GPU y controlador. |
| F05 (otro monitor), F28 (DPI 150/200 %) | Hardware con dos pantallas y escalado. | Revisión manual. |

## Filas P1, P2 y catálogos M, H y C

El inventario de funciones por fase sigue en `Creativity_Plan_Completo.md` (leyenda ✅🟡⬜🔒). Las pruebas de los catálogos ya existen por identificador: `crates/texturing/tests/m02_m09.rs`, `crates/particles`, `crates/proposals/tests/c04_marker_fx.rs` y otras. En esta entrega no se han reclasificado una a una: queda como siguiente tramo de la auditoría, empezando por F14, F18 y F27.
