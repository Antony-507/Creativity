# Registro de la auditoría · 8 de diciembre de 2026

Respuesta a `docs/auditoria/Creativity_Auditoria_y_Cierre_para_Claude.md` (preparado por Codex sin acceso al código). Este registro sustituye las suposiciones de ese documento por evidencia del repositorio.

## Resumen

| Dato | Valor |
|---|---|
| Revisión | Repositorio git local en `C:\Users\amira\Downloads\Creativity\Creativity`, rama `main`, sin remoto. Historial con `git log`: parte de `5173d21` (versión mezclada del 7-12-2026). Cada tramo de esta auditoría es un commit propio. |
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
| F01 Inicio, abrir, recientes | Verificado tras D-02 | `crates/document/src/project.rs` · `project_roundtrip_and_path_guard`: rutas relativas; rechaza rutas que salen del proyecto. Bloqueo de proyecto abierto en otra ventana: `crates/session/src/lock.rs`. | «Guardar una copia» ya existe (D-05). Probar a mano una carpeta movida a otra unidad. |
| F02 Guardado atómico, recuperación y migración | Verificado | `crates/document/src/persist.rs` · `write_atomic` (temporal, sincronizado y renombrado) y `rejects_future_schema`. Diario previo a cada cambio en `crates/session/src/lib.rs`: `interrupted_edits_are_recovered`, `torn_last_line_is_ignored_and_discard_keeps_a_copy`. `apps/cli/tests/phase8.rs` · `recovery_survives_a_crash_mid_write`. `crates/session/tests/phase8.rs` · `a_project_from_the_first_schema_is_migrated_and_kept`, que guarda una copia `.v<N>.bak`. | Solo lectura: probado tras D-04. Disco lleno: mismo camino de error, sin prueba propia. |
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

## Catálogos M, H y C (§6)

Cada fila tiene una prueba propia con su identificador en el nombre. Archivos: `crates/texturing/tests/texturing.rs` y `m02_m09.rs`, `crates/particles/tests/phases.rs` y `h12_limits.rs`, `crates/proposals/tests/proposals.rs` y `c04_marker_fx.rs`. El estado distingue si el usuario la alcanza desde la ventana (panel **Efectos**, `apps/desktop/src/fxpanel.rs`), desde la línea de órdenes (`creativity texturas|particulas|propuestas`) o solo desde código.

| ID | Prueba | Entrada en la ventana | Estado |
|---|---|---|---|
| M01 Pila PBR | `m01_stack_order_opacity_isolation` | Sí: Efectos → Texturas (capas) | Verificado |
| M02 Pintura multicanal | `m02_stroke_changes_several_channels_and_undo_redo` | Sí: trazo con presión y canales | Verificado |
| M03 Máscaras | `m03_masks` | Sí: Efectos → Laboratorio de texturas (ruido, pendiente, curvatura, oclusión, material y combinación, con su peso sobre una esfera de prueba) | Verificado |
| M04 Mezcla por altura | `m04_height_blend_and_relief_normals` | Sí: umbral y transición por capa; normales del relieve | Verificado |
| M05 Proyección y costuras | `m05_projection_and_margin` | Sí: UV o triplanar; horneado con margen (también `texturas hornear`) | Verificado |
| M06 Conjuntos por pieza | `m06_piece_sets` | Sí: conjuntos con resolución y excepción propias, guardados en `effects/laboratorio.json` | Verificado |
| M07 Horneado desde detalle | `m07_detail_bake_reports_misses`, `m07_occlusion_and_curvature` | Sí: normales, curvatura y oclusión; lista las caras con rayos sin intersección | Verificado |
| M08 Inspector de canales | `m08_inspector` | Sí: canal, sRGB o lineal, OpenGL o DirectX y luz móvil | Verificado |
| M09 Presets de exportación | `m09_studio_and_orm_presets` | Sí: Studio, ORM y Unreal | Verificado |
| M10 Biblioteca de materiales | `m10_library`, `library_png_thumbnail_keeps_alpha_and_reads_legacy_ppm` | Sí | Verificado |
| H01 Emisores | `h01_determinism_and_density` | Sí: punto, superficie o máscara pintada; cambia la simulación de «Partículas» | Verificado |
| H02 Atributos por partícula | `h02_stable_ids_and_inspection` | Sí: seguir una partícula 10 pasos (tiempo, edad, altura, velocidad, tamaño) | Verificado |
| H03 Fuerzas y campos | `h03_forces_and_field` | Sí: gravedad, arrastre, viento y vórtice; dibujo del campo | Verificado |
| H04 Colisión y eventos | `h04_bounce_events_secondary` | Sí: suelo plano o malla, salpicaduras y registro del primer choque (objeto, punto, normal, instante) | Verificado |
| H05 Grafo procedural | `h05_graph_types_and_invalid_node` | Sí: ejecuta la simulación como grafo y señala el primer nodo con un valor no válido | Verificado |
| H06 Distribución | `h06_poisson_and_cost` | Sí: siembra con distancia mínima y coste en instancias frente a horneado | Verificado |
| H07 Cuerdas, telas y granos | `h07_pbd_rope_cloth_grains` | Sí: simula y dice cómo se exporta | Verificado |
| H08 Humo y fuego | `h08_smoke_fire_capture_atlas` | Sí: humo capturado a flipbook | Verificado |
| H09 Fragmentación | `h09_voronoi_fracture` | Sí: fragmentos, grupos, triángulos y volumen | Verificado |
| H10 Variantes por lotes | `h10_variant_sweep` | Sí | Verificado |
| H11 Caché temporal | `h11_cache_invalidation` | Sí: añadir viento en un segundo invalida solo lo posterior y recalcula lo justo | Verificado |
| H12 Flipbooks | `h12_flipbook_particles_atlas_png_playback`, `h12_layouts_limits_and_edge_warnings` | Sí | Verificado |
| C01 Máscara que emite | `c01_mask_feeds_emitter_and_budgeted_points` | Sí: puntos para Studio según presupuesto; «usar como emisor» conecta con H01 | Verificado |
| C02 Contactos a desgaste | `c02_hinge_contacts_become_editable_wear_layer` | Sí: simula la puerta y añade el desgaste como capa editable | Verificado |
| C03 Efecto entre rigs | `c03_intent_transfers_with_score_and_acceptance` | Sí: sugiere sockets del rig de la escena (o uno R15 de ejemplo) y permite aceptar | Verificado |
| C04 Efectos en marcas | `c04_marker_fx.rs` (7 pruebas, incluido el controlador Luau) | Sí: Efectos → Propuestas | Verificado (falta Studio) |
| C05 Original frente a jugable | `c05_compare_same_clock_and_studio_slot` | Sí: compara con el mismo reloj y semilla; falta la captura desde Studio | Verificado |
| C06 Procedencia | `c06_provenance_lists_exact_regeneration` | Sí: rastrea el proyecto abierto y dice qué se regenera al retocar cada recurso | Verificado |
| C07 Reducir coste | `c07_picks_cheapest_variant_keeping_trait` | Sí; también `propuestas reducir` y MCP | Verificado |
| C08 Recetas por complementos y MCP | `c08_registry_and_mcp_seed_trials` | Sí; también `propuestas semillas` y MCP | Verificado |

**Conclusión (actualizada en el tercer tramo):** las 30 filas tienen implementación, prueba de biblioteca y entrada en la ventana. Las 20 entradas añadidas están en `apps/desktop/src/fxpanel/lab.rs` y se prueban pulsando sus controles reales: `texture_tools_m03_to_m08_work_from_the_window_and_are_saved`, `simulation_tools_h01_to_h11_work_from_the_window` y `own_functions_c01_c02_c03_c05_c06_work_from_the_window`. Solo C04 y C05 conservan una parte pendiente, que necesita Studio real.

## Segundo tramo: defectos corregidos el 8-12-2026

| ID | Estado | Problema reproducido | Cambio | Evidencia |
|---|---|---|---|---|
| D-04 (F02) | Corregido · P0 | Con el documento sin permiso de escritura, el autoguardado reintentaba **en cada fotograma**: 30 avisos iguales en 30 fotogramas, en inglés («io error: Acceso denegado»). | `apps/desktop/src/app.rs` · `save_inner` y `autosave`: un solo aviso en español, que remite a «Guardar una copia», y reintento cada 10 s. El atajo Ctrl+S sigue avisando siempre. | `a_document_that_cannot_be_written_keeps_the_edits_and_warns_once` |
| D-05 (F01, F02) | Corregido · P0 | No existía «Guardar como copia». Ante un destino sin escritura no había forma de llevarse el trabajo a otra carpeta. | `crates/document/src/project.rs` · `Project::copy_to` (sin el bloqueo, el diario ni el estado de Studio; quita el solo lectura). Menú Archivo → Guardar una copia… (`save_copy_to`), que también lleva a la copia lo que no se pudo guardar. | `a_copy_opens_elsewhere_without_the_session_files`, `save_a_copy_continues_in_the_copy_and_keeps_the_original`, `a_copy_rescues_edits_that_could_not_be_saved` |
| D-06 (§4) | Corregido · P1 | El ajuste «Puerto del puente» dice que se usa al abrir el siguiente proyecto, pero solo se leía al arrancar la aplicación. | `apps/desktop/src/settings.rs` · `apply_changes`. | `a_new_port_is_used_by_the_next_project_without_restarting` |

**Revisión de controles (§4 y paso 5 de la auditoría):** los 7 ajustes de Configuración se usan fuera de su ventana. Las 49 acciones de la cinta y de la paleta de órdenes (`apps/desktop/src/shell.rs`) tienen quien las ejecute. No hay botones cuyo clic se descarte.

## Tercer tramo: entradas en la ventana para los catálogos

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-07 (F14, F18, F27) | Corregido · P1 | 16 funciones de los catálogos no tenían control en la ventana y otras 4 lo tenían a medias. | Tres secciones nuevas en Efectos: «Laboratorio de texturas», «Simulación avanzada» y «Funciones propias». Trabajan sobre la receta y la simulación reales del panel. Los ajustes nuevos se guardan en `effects/laboratorio.json`. | Las tres pruebas de ventana citadas arriba. |
| D-08 (F28) | Corregido · P1 | Al escribirlas, la comprobación de accesibilidad de las pruebas detectó desplegables y un campo de texto sin nombre accesible. | Cada control lleva una etiqueta que un lector de pantalla puede anunciar. | Las pruebas fallan si falta un nombre accesible. |
| D-09 | Corregido · P2 | La marca «✔» no existe en las fuentes de la aplicación y se vería como un cuadro vacío. | Sustituida por el texto «Aceptada:». Se revisaron los demás símbolos especiales de la interfaz: tienen fuente. | Las pruebas fallan si falta un carácter. |

## Revisión del informe de faltantes

Contraste de `docs/auditoria/Creativity_Informe_de_Faltantes.md` (escrito sin acceso al código) con el repositorio a fecha de este registro. «Cerrado» significa que hay una prueba automática que lo demuestra. «Bloqueado» significa que necesita algo que no hay en este equipo.

### §1 · Faltantes confirmados

| Falta según el informe | Estado | Evidencia o requisito |
|---|---|---|
| Identificar la versión evaluada | Cerrado | Resumen de este registro: repositorio, comando de arranque, ejecutable e instalador. |
| Resultados de las pruebas funcionales | Cerrado en local | Filas P0, catálogos M/H/C y defectos D-01 a D-09. Batería completa: 471 pruebas aprobadas, ninguna fallida. |
| Sincronización real con Studio | Bloqueado | Probada con un Studio simulado por HTTP (recorrido HUD, reenvío sin confirmación, conflictos). Falta Studio real. |
| Medir el modo ligero | Medidor listo; falta el equipo de referencia | `scripts/medir.ps1` y `Creativity.exe --medir`. Primera medición en un portátil con gráfica integrada: `docs/mediciones/medicion-2026-12-08-2327.md`. |
| Validar la distribución Windows | Bloqueado | El MSI se genera; falta instalarlo en un Windows limpio. |

### §2 · Orden de cierre para una versión utilizable

| Paso | Estado | Evidencia |
|---|---|---|
| 1 · Arranque, guardado y recuperación (F01–F04, F29, T06) | Cerrado | Filas F01–F04 y F29; D-01, D-02, D-04 y D-05. |
| 2 · Diseño visual ↔ Luau (F06–F07, T01) | Cerrado | `hundred_alternating_edits_keep_ids_and_comments`, `code_goes_both_ways_and_errors_change_nothing`, recorrido HUD. |
| 3 · Exportación a Roblox (F19–F20, T01) | Cerrado en local; Play en Studio bloqueado | `emitted_code_is_real_luau`, `module_runs_in_luau`, recorrido HUD con Studio simulado. |
| 4 · Reenvío, conflicto y deshacer (F20–F21, T02) | Cerrado en local; Studio real bloqueado | `a_batch_applied_without_confirmation_is_not_duplicated_after_a_restart`, `concurrent_edit_is_a_conflict`, `conflict_can_be_kept_as_a_hidden_copy`. La persistencia que el informe llama «dependencia crítica» está en `journal/sync-<lugar>.json`. |
| 5 · Uso en un PC limpio (F28–F30, T07) | Bloqueado | Necesita un Windows sin Rust. |

### §3 · Plan completo por áreas

| Área | Estado | Evidencia en el código | Lo que falta |
|---|---|---|---|
| Interfaz, configuración y propiedades (F05–F08, F28, F32) | Parcial | `several_selected_objects_show_mixed_values_and_change_together`, `token_change_updates_bound_properties_in_one_step`, `tokens_bind_by_type_and_follow_modes`, `missing_or_broken_settings_fall_back_to_defaults`, `untouched_tsx_round_trips_with_no_changes`, `simple_tsx_edits_become_commands`. Los paneles se redimensionan y se muestran u ocultan desde Ver → Paneles. | Paneles que se puedan desacoplar y recolocar libremente. Escala de Windows al 150 y 200 % (revisión manual). |
| Diseño gráfico y recursos (F09–F10) | Cerrado en local | `imports_shapes_styles_and_reports_the_rest`, `export_reads_back_the_same_picture`, `text_follows_a_curve`, `masks_clip_only_what_is_above`, `decodes_all_color_types_to_rgba`, `graphics_are_edited_and_their_uses_updated`, `import_dedupes_by_content_and_searches`, `a_shared_texture_moved_from_creativity_keeps_both_models_and_the_interface`, `a_texture_moved_by_hand_is_found_by_its_content_and_repaired`, `a_library_image_moves_with_its_uses_and_a_hand_move_is_repaired`. | — |
| Escena, modelado y render (F11–F13) | Cerrado en local | `glb_round_trip_keeps_geometry_and_material`, `rigid_part_is_separated_from_scale_and_mirror`, `reimport_keeps_sockets_overrides_and_deletions`, `grouping_and_pivots_leave_the_world_alone`, `extruding_faces_keeps_the_mesh_closed`, `every_scene_panel_renders_and_the_camera_moves`. | — |
| Animator, relaciones y física (F15, F17, T03) | Cerrado en local | `a_rig_is_posed_with_its_handles_and_each_drag_is_one_undo_step`, `templates_are_valid_rigs_at_rest_on_the_floor` (R6 y R15), `parts_follow_their_joints_and_props_follow_their_welds`, `motor_relation_holds_on_an_asymmetric_rig`, `studio_previews_compares_and_receives_the_clip`. | Recibir el clip en Studio real. |
| Vídeo, imágenes y audio (F16, T05) | Cerrado en local | `videos_are_edited_exported_and_cancelled`, `exports_run_apart_show_progress_and_can_be_cancelled`, `cancelling_leaves_nothing_and_keeps_what_was_there`, `a_video_is_made_and_exported_without_the_app`. | Comparar a mano la sincronía de audio de una exportación larga. |
| Texturizado (F14, M01–M10, T04) | Cerrado | Las 10 filas M con prueba de biblioteca y entrada en la ventana. | Ver los mapas exportados dentro de Studio. |
| Partículas y simulación (F18, H01–H12, T04) | Cerrado en local | Las 12 filas H con prueba de biblioteca y entrada en la ventana. | Reproducir en Studio. |
| Funciones propias (F27, C01–C08, T04) | Cerrado en local | Las 8 filas C con prueba de biblioteca y entrada en la ventana. | C04 y C05 en Studio real. |
| Publicación y herramientas externas (F22–F25, T08) | Parcial | `writes_refused_while_desktop_holds_the_project` (un único escritor), `owner_keys`, `example_extension_respects_versions_and_permissions`, `client_handshakes_lists_tools_and_calls_over_stdio`, `handshake_and_tool_list`, `rejects_browser_origin_and_missing_token`. | Rojo: exportar e importar están cerrados en local (`a_hud_goes_to_rojo_and_comes_back_with_the_same_ids`, `a_rojo_project_is_written_and_its_changes_come_back_once`); falta probarlo con `rojo serve` y Studio. Publicar recursos en Roblox requiere una cuenta y Studio. |
| Otros motores y módulos futuros (F26, F31) | Parcial | `registered` y `scripts_and_scene` (destinos de motor), `foreign_files_need_blender_and_never_run_their_scripts`, `glb_round_trip_keeps_geometry_and_material`. El paquete `crates/inference` es opcional. | Escena patrón importada en cada motor anunciado, con la tabla de pérdidas. |

### Siguiente orden de trabajo

1. **Con Studio** (lo que más decide la primera versión): T01 tramo Studio, T02, F20–F23, C04 y C05. Instrucciones en «Pruebas bloqueadas».
2. **Con un Windows limpio:** T07 y F30 con el `dist/Creativity.msi` de esta revisión.
3. **Medir en el equipo de referencia** (8 GB, sin gráfica dedicada): `powershell -ExecutionPolicy Bypass -File scripts\medir.ps1`.
4. **Revisión manual:** dos monitores, escalado al 150 y 200 %, y foco por teclado.

## Limpieza del 8-12-2026

- Quitadas cuatro dependencias que el código no usaba: `uuid` en `creativity-sync` y, solo en pruebas, `creativity-session` en `creativity-animation` y `creativity-timeline`, y `creativity-roblox` en `creativity-bridge`.
- El vídeo renderizado `assets/brand/promo/remotion/out/Creativity-motion.mp4` (17 MB) deja de estar en git: se regenera con `npm run render`. El archivo sigue en disco.
- Los zips de entrega (`*.zip`) quedan fuera de git.
- Los tres documentos de Codex y GPT pasan de la raíz a `docs/auditoria/`.

## Cuarto tramo: lo que faltaba sin Studio ni hardware

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-10 (F10) | Corregido · P1 | Mover o renombrar un recurso rompía sus usos, y un archivo movido fuera de Creativity dejaba referencias rotas sin aviso. | `crates/assets/src/relocate.rs`: mover reescribe cada referencia (`meta.local_image` y propiedades de ruta: mallas, mapas de material, clips de vídeo). Los documentos abiertos lo reciben por su historial y se puede deshacer; el catálogo y los enlaces publicados siguen al archivo, así que no se vuelve a subir. «Reparar referencias rotas» busca por contenido el archivo movido a mano. Biblioteca → «Mover o renombrar» y «Reparar referencias rotas». | `a_shared_texture_moved_from_creativity_keeps_both_models_and_the_interface`, `a_texture_moved_by_hand_is_found_by_its_content_and_repaired`, `a_lost_file_is_reported_and_bad_targets_are_refused`, `a_library_image_moves_with_its_uses_and_a_hand_move_is_repaired` |
| D-11 (F07) | Corregido · P1 | El editor de interfaz solo admitía un objeto seleccionado. | Ctrl+clic en el Explorador añade o quita objetos. El inspector muestra las propiedades comunes, marca con «≠» las que tienen valores distintos y aplica cada cambio a todos en un paso de deshacer. | `several_selected_objects_show_mixed_values_and_change_together` |
| D-12 (§7) | Corregido · P1 | No había forma reproducible de medir el rendimiento. | `Creativity.exe --medir` abre una ventana real (OpenGL, sin sincronía vertical) y mide arrastre, reposo, código y escena por CPU. `scripts/medir.ps1` añade memoria, equipo, pantalla y tamaños, y compara con las metas del plan. | `the_pieces_of_the_measurement_run_and_report_what_the_plan_asks`; informe `docs/mediciones/medicion-2026-12-08-2327.md` |
| D-13 (§7) | Corregido · P1 | La primera medición dio 14,4 FPS en la escena por CPU (meta: 15). | `crates/scene/src/render.rs`: el mapa de sombras y la conversión final de color pasan a varios hilos, y cada triángulo se proyecta una vez y solo se dibuja en las franjas que toca. Misma imagen: pasan todas las pruebas de dibujo, sombras incluidas. | 29 FPS en el mismo equipo (de 52 a 32 ms por imagen fuera de la ventana). |
| D-14 (F24) | Corregido · P1 | No había intercambio con proyectos Rojo. | `crates/roblox/src/rojo.rs`: exportar escribe `default.project.json` (o añade solo sus entradas a uno existente), un `.rbxmx` por interfaz y el Luau. Importar lee los `.rbxmx` de `StarterGui`, conserva los identificadores, invierte las conversiones de formato de Roblox (`FontFace` → `Font`, radio por esquina → `CornerRadius`) y lista lo que no puede traer. `crates/ui-editor/src/merge.rs` lo aplica como un paso de deshacer, sin borrar nada. Archivo → «Exportar a proyecto Rojo…» e «Importar cambios de un proyecto Rojo…». | `a_hud_goes_to_rojo_and_comes_back_with_the_same_ids`, `an_existing_rojo_project_is_kept_and_exporting_again_does_not_pile_up`, `what_cannot_be_imported_is_listed`, `an_import_creates_updates_and_never_deletes`, `a_rojo_project_is_written_and_its_changes_come_back_once` |
| D-15 (F24) | Corregido · P2 | Al leer un `.rbxmx`, los atributos de texto vuelven como cadenas binarias y no se reconocía el identificador de Creativity. | Se aceptan los dos tipos de cadena. | Cubierto por `a_hud_goes_to_rojo_and_comes_back_with_the_same_ids`. |
| D-16 | Corregido · P2 | En el panel lateral, el campo de nueva ruta y sus botones no cabían en una fila y «Mover aquí» quedaba fuera de la vista. | Botones bajo el campo. | La prueba de ventana pulsa el botón. |

**Medición en este equipo** (i7-8650U, 32 GB, Intel UHD 620, 1920 × 1080 al 125 %): editor en reposo 114 MB; HUD de 510 objetos arrastrando a 158 FPS con p95 de 7 ms; vista válida tras editar 3.251 líneas de código en 4,6 ms p95, más los 400 ms de espera configurados; escena por CPU de 20.400 triángulos a 640 × 360, 29 FPS; ejecutable de 64,6 MB. La escena con iGPU no aplica: el visor 3D dibuja por CPU. Este portátil tiene 32 GB: la medición del equipo de 8 GB sigue pendiente.

## Bloque 1 del objetivo: interfaz como Figma (9-12-2026)

Plan: `docs/Plan_Objetivo_Figma_Framer_Blender.md`. El imán y la deducción de la disposición automática se adaptaron de FigCraft (MIT o Apache 2.0); origen exacto y licencia en `THIRD-PARTY-NOTICES.md`, que viaja en el instalador.

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-17 (F07) | Corregido · P1 | El lienzo solo alineaba a la cuadrícula, seleccionaba de uno en uno y no tenía alinear ni distribuir. | `crates/ui-editor/src/arrange.rs`: guías inteligentes (bordes y centros de vecinos y del contenedor, espaciado igual con sus distancias, imán de un punto al redimensionar; Ctrl lo desactiva), selección por recuadro, Mayús o Ctrl+clic, mover varios a la vez, alinear (Alt+A/H/D/W/V/S) y distribuir (Alt+Mayús+H/V) en el menú contextual. | `the_canvas_snaps_selects_by_rectangle_moves_and_aligns_several` y cinco pruebas del módulo |
| D-18 (F07) | Corregido · P1 | No había medidas entre objetos. | Con Alt, distancias al objeto bajo el puntero, al contenedor o a la pantalla. | `measure` en `arrange.rs` |
| D-19 (F07) | Corregido · P1 | La disposición en lista o con márgenes solo se editaba con números. | `crates/ui-editor/src/autolayout.rs`: Mayús+A crea la disposición automática (deduce dirección, espaciado y márgenes; en un marco suelto lo envuelve en uno que se ajusta a su contenido con `AutomaticSize`). Sobre el lienzo, el espaciado y los márgenes se arrastran. La vista previa calcula `AutomaticSize`, que el inspector, el esquema y el complemento de Studio ya conocen. | `shift_a_makes_an_auto_layout_whose_gap_is_dragged_on_the_canvas` y dos pruebas del módulo |
| D-20 (F07) | Corregido · P1 | Solo se veía una pantalla del ensayo de tamaños. | «Todas las pantallas»: los cinco dispositivos lado a lado; un clic en otra pantalla la activa y selecciona allí. | `all_devices_show_side_by_side_and_a_click_edits_on_that_one` |
| D-21 (F07) | Corregido · P1 | No se podía exportar una parte del diseño. | `crates/graphics/src/from_ui.rs` convierte lo seleccionado en capas vectoriales (fondos con esquinas y contorno, textos, imágenes); `crates/graphics/src/pdf.rs` escribe un PDF vectorial (trazados, transparencias, imágenes comprimidas con alfa) y avisa de lo que no puede llevar. Menú contextual y Archivo → «Exportar selección (PNG, SVG o PDF)…»; PNG a doble resolución. Aproximaciones declaradas: recorte de descendientes, tinte de imagen y fuentes de Roblox (se usa la del editor). | `the_selection_exports_to_png_svg_and_pdf`, `an_artboard_becomes_a_valid_one_page_vector_pdf`, `a_rounded_button_with_centred_text_renders_and_exports` |

Pendiente del bloque: reglas fijas en los bordes del lienzo, panel de comentarios. Abrir los PDF exportados en un lector externo queda para la revisión manual.

## Bloque 2 del objetivo: prototipos como Framer (9-12-2026)

Modelo propio escrito para Creativity a partir de cómo FigCraft organiza disparadores, acciones y transiciones (sin copiar código).

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-22 (F07) | Corregido · P1 | Un diseño no se podía probar como en el juego: no había interacciones entre pantallas. | `crates/document/src/proto.rs` y `Design.interactions`: disparadores (clic, entrar y salir el puntero, tiempo en pantalla, tecla), acciones (ir a una pantalla, volver, abrir y cerrar encima, mostrar u ocultar) y transiciones (al instante, fundido, deslizar, empujar, animación inteligente) con las curvas de TweenService. Una pantalla es un hijo directo de una ScreenGui; solo se turnan las que intervienen en una navegación, y lo demás (barra de vida, botones fijos) se queda como está. Con algo abierto encima, solo eso responde. `crates/ui-editor/src/prototype.rs` lo reproduce. | `a_click_pushes_the_next_screen_in_and_escape_brings_the_menu_back`, `an_overlay_fades_in_blocks_the_screen_below_and_closes`, `smart_animate_moves_the_same_object_and_a_delay_goes_on_by_itself`, `broken_references_are_reported_and_keys_map_to_roblox` |
| D-23 (F07, F22) | Corregido · P1 | Lo prototipado no llegaba a Roblox. | Archivo → «Exportar prototipo a Luau…»: un LocalScript para la ScreenGui que hace lo mismo con TweenService (también la animación inteligente, emparejando objetos por nombre) y avisa de rutas ambiguas o destinos borrados. | `the_luau_script_plays_the_same_prototype_in_a_simulated_roblox`: el script generado se ejecuta en Luau sobre un Roblox simulado (instancias, señales, tweens, reloj de `task.delay`) y navega, vuelve con Escape, abre y cierra encima, ignora la pantalla de abajo y anima por nombre. |
| D-24 (F07) | Corregido · P1 | No había dónde editar ni probar las interacciones. | Inspector → sección «Prototipo» (cuándo, qué, destino, cómo, duración, curva, pantalla de inicio, problemas); botón «Presentar» y Ctrl+Alt+Intro para jugar el diseño a tamaño real, con «Atrás», «Desde el principio» y Esc. Marca azul sobre los objetos que tienen interacciones. Las listas desplegables llevan su etiqueta para lectores de pantalla. | `a_button_opens_a_shop_in_the_presentation_and_exports_to_luau` |

Fallos encontrados por las pruebas y corregidos: el botón «Presentar» llevaba un símbolo que la fuente de la app no tiene; un HUD sin pantallas visibles que se turnan empezaba en la pantalla oculta de la tienda.

Pendiente del bloque: conectores dibujados sobre el lienzo, estados al pasar el ratón que se deshacen solos, y probar el LocalScript en Studio.

## Bloque 3 del objetivo: render como Blender, primera parte (9-12-2026)

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-25 (§render) | Corregido · P1 | Fuera de los objetos, el trazador solo veía un color de fondo: no había cielo ni iluminación por imagen. | `crates/native/src/look.rs`: `Environment` (cielo de día con sol, o mapa equirrectangular `.hdr`, PNG o JPEG, con intensidad y giro). Los rayos que escapan lo ven y los rebotes iluminan con él; con solo luz directa tiñe la luz ambiente. | `a_sky_lights_the_scene_and_a_map_turns_with_its_rotation` |
| D-26 (§render) | Corregido · P1 | Todo salía nítido y las luces fuertes se quemaban en blanco. | Profundidad de campo por lente delgada (`TraceOptions::aperture` y `focus`, 0 = el punto que mira la cámara). Exposición en pasos y curva fílmica (ajuste ACES) al revelar; cambiar la exposición revela de nuevo sin volver a trazar. | `a_wide_aperture_blurs_what_is_out_of_focus` (enfoca cerca y lejos y comprueba que se desenfoca lo otro), `the_filmic_curve_keeps_highlights_that_standard_clips` |
| D-27 (§render) | Corregido · P1 | No se podían componer los renders por capas. | `render_passes` devuelve también color base, normales y profundidad; «Guardar pasadas…» escribe tres PNG. Panel Efectos → Render por CPU: alrededor (color, cielo, HDRI), intensidad, giro, exposición, curva fílmica, apertura y distancia de enfoque. | `passes_give_depth_normals_and_colour`, `a_sky_render_is_developed_again_and_its_passes_saved` |

Pendiente del bloque: vista renderizada progresiva dentro de la ventana 3D, desenfoque de movimiento, animaciones a vídeo, materiales por nodos. Con un HDRI, la luz del entorno llega solo por los rebotes (sin muestreo por importancia), así que necesita más muestras que un cielo.

## Bloque 3 del objetivo: render como Blender, segunda parte (9-12-2026)

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-28 (§render) | Corregido · P1 | Para ver el resultado del trazador había que ir al panel Efectos y esperar a que terminara el render; la ventana 3D solo mostraba la imagen rasterizada. | Nuevo modo «Render» en el selector de la vista 3D (`apps/desktop/src/rview.rs`). El trazador corre en segundo plano con la cámara de la vista y la luz, el entorno y la lente del panel de render, y añade muestras pasada a pasada hasta 128. Mientras la cámara se mueve traza a un cuarto de resolución y al pararse a la mitad. Mover la cámara o editar empieza de nuevo; la escena solo se vuelve a convertir cuando cambia el documento. | `the_rendered_view_fills_in_and_starts_again_when_the_camera_moves` |
| D-29 (§render) | Corregido · P1 | Las animaciones no se podían renderizar con el trazador. | Botón «Renderizar» en la cinta de Animación (`apps/desktop/src/rmovie.rs`). Coloca el rig en cada fotograma, lo filma con la pista de cámara del clip o, si no tiene, con la cámara de la vista, y lo traza como trabajo en segundo plano que se puede cancelar. Lo guarda por ffmpeg en MP4 o MOV (H.264, o MPEG-4 si no hay x264), WebM o GIF, o como una serie de PNG numerados. Para vídeo el tamaño se ajusta a pares. | `frames_become_pictures_and_a_video` (también comprueba el MP4 con ffmpeg), `an_animation_renders_frame_by_frame_as_a_job` |
| D-30 (§render) | Corregido · P1 | Los materiales solo podían ser texturas importadas. | Materiales por nodos (`crates/texturing/src/graph.rs`, editor en `apps/desktop/src/matnodes.rs`, botón «Por nodos» en la cinta Escena 3D). Generadores que se repiten sin costuras: ruido, celdas, ladrillos, damero y degradado. Filtros: mezclar, multiplicar, rampa de color y niveles. Salida con color base, rugosidad, metálico y relieve; el mapa de normales se calcula a partir del relieve. Hay plantilla de ladrillo y se guarda y abre en JSON. «Aplicar a la selección» hornea los cuatro mapas en `assets/materials/` (con huella en el nombre) y los pone en el SurfaceAppearance de cada malla, que leen el trazador, la vista 3D y Roblox. Es un solo paso de deshacer. Se tomó la idea de materialcraft, sin copiar su código: su interfaz usa una versión modificada de egui 0.37 y su motor depende de unas veinte bibliotecas propias. | Pruebas `graph::tests::*` (bordes sin costura, juntas de ladrillo, bucles rechazados, plantilla completa, mezcla de colores) y `a_node_material_is_baked_onto_the_meshes_of_a_model` |

Pendiente: desenfoque de movimiento; los materiales por nodos van solo en mallas (MeshPart), igual que SurfaceAppearance en Roblox; en piezas básicas habría que usar MaterialVariant.

## Bloque 4 del objetivo: vectores, primera parte (9-12-2026)

Revisado antes de empezar: ya estaban hechos la pluma con curvas, la herramienta Puntos (mover puntos y asas, añadir, quitar, curvar o enderezar), el texto que sigue una forma, el pincel y la goma vectoriales y las booleanas con `i_overlay`, que es una biblioteca robusta. No hacía falta rehacerlos.

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-31 (§vectores) | Corregido · P1 | No se podía convertir una imagen en vectores. | `crates/graphics/src/trace.rs`. Reduce la imagen a sus colores principales (k-medias), saca el contorno de cada color recorriendo los bordes de los píxeles y corta la escalera por sus puntos medios. Después simplifica (Douglas–Peucker) y ajusta curvas, conservando las esquinas marcadas. Los colores se apilan, del más frecuente al menos frecuente, para que no queden rendijas entre ellos. Los píxeles transparentes quedan fuera y las motas pequeñas se descartan. `ops::place_trace` coloca el resultado en un grupo justo encima de la imagen, con su posición, tamaño y recorte. Botón «Calcar» en la cinta Gráfico y en el menú de la imagen (blanco y negro, 4, 8 o 16 colores); las fotos grandes se calcan a 1024 px como máximo. | `trace::tests::*` (anillo con agujero, transparencia y motas, manchas que se tocan en una esquina) y `a_traced_image_lands_over_it_at_the_same_size` |
| D-32 (§vectores) | Corregido · P1 | El trazo de una forma no se podía convertir en forma, ni crecer o encoger un contorno. | `ops::outline_stroke`: el trazo pasa a un trazado relleno de su color, con sus esquinas, y la forma se queda con su relleno; la imagen es la misma salvo el suavizado de un par de píxeles. `ops::offset_path`: una copia más grande (va debajo, como halo) o más pequeña (va encima), con esquinas redondeadas, centrada y con el mismo giro. Botones «Contornear» y «Desplazar» en la cinta y en el menú de la forma. | `a_stroke_becomes_a_shape_and_shapes_grow_and_shrink`, `a_picture_is_traced_and_a_shape_offset_from_the_ribbon` |

Pendiente: importar PDF y EPS y los pinceles artísticos. Para eso hace falta descargar vectorcraft (1,1 GB), y el plan pide permiso antes.

## Bloque 4 del objetivo: vectores, segunda parte (10-12-2026)

Se descargó de vectorcraft solo lo necesario (pinceles y EPS) y se tomó el EPS de craft-libs, que es donde vive el intérprete. A petición del usuario **no se trae nada de PDF**: ni la importación de PDF ni la salida a PDF del intérprete.

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-33 (§vectores) | Corregido · P1 | No se podían abrir archivos EPS. | Nuevo crate `crates/eps` con el contenedor y el intérprete de PostScript de craft-libs. Su salida a PDF se cambió por `read/out.rs`, que guarda rellenos, trazos, imágenes y recortes como datos. `crates/graphics/src/eps.rs` los pasa a trazados: y hacia abajo, CMYK y tintas planas a RGB, los recortes se aplican con booleanas (y se ignoran si no cortan nada), el relleno y el trazo del mismo trazado se juntan en una capa, y los trazos con extremos rectos o recortados pasan a contorno relleno para que se vean igual. Imágenes, degradados y discontinuos que no pasan se avisan. «Importar SVG o EPS…» (menú Archivo, cinta y paleta de órdenes) distingue el formato por su contenido. | `a_hand_written_eps_with_cmyk_a_clip_and_a_curve_is_read`, `something_that_is_not_an_eps_is_refused`, y las 66 pruebas propias del código copiado |
| D-34 (§vectores) | Corregido · P1 | No se podía guardar en EPS. | `eps::export`: una mesa de trabajo como EPS 3.0 vectorial (prólogo en su propio diccionario, recorte a la mesa, formas y texto como trazados, imágenes comprimidas en ASCII85). Lo que EPS no tiene (transparencia, sombras, desenfoque, modos de fusión, máscaras, degradados) se avisa; las imágenes con transparencia se mezclan con blanco. EPS está en «Exportar selección» y como formato de las salidas del gráfico. | `an_artboard_goes_out_as_eps_and_comes_back_as_the_same_shapes` (ida y vuelta por el propio intérprete), `a_picture_is_written_as_pixels_the_interpreter_reads_back`, `the_selection_exports_to_png_svg_pdf_and_eps` |
| D-35 (§vectores) | Corregido · P1 | No había pinceles artísticos. | `crates/graphics/src/brush`: caligráficos (plumilla elíptica que barre el trazado), de arte (un dibujo doblado a lo largo de todo el trazado, con guías para que la punta de una flecha no se estire), de dispersión (copias con tamaño, separación, desvío y giro al azar, siempre iguales para el mismo trazado) y de motivo (una pieza repetida en número entero). Biblioteca de 12 pinceles. `ops::apply_brush` deja el dibujo en un grupo de trazados rellenos justo encima de la forma, que conserva su relleno y pierde el trazo; un solo paso de deshacer. Menú «Pinceles» en la cinta Gráfico y «Pincel artístico» en el menú de la forma. | `brush::tests::*` (cápsula del ancho de la plumilla, plumilla plana fina a lo largo de su canto, arte doblado con la punta del mismo tamaño, dispersión repetible, motivo con piezas enteras, todos los pinceles sobre una curva), `a_brush_draws_the_stroke_as_filled_art_over_the_shape`, `a_picture_is_traced_and_a_shape_offset_from_the_ribbon` |

Pendiente: los pinceles de cerdas, la presión del lápiz y las esquinas de los motivos no se adaptaron. El pincel se aplica una vez y queda como formas; no se vuelve a calcular si después se edita el trazado. Las imágenes dentro de un EPS todavía no se importan.

## Bloque 5 del objetivo: fotos, vídeo y movimiento, primera parte (10-12-2026)

Revisado antes de empezar: las imágenes y las capas de ajuste tenían brillo, contraste, saturación y tono; el vídeo ya tenía recorte con ondulación, velocidad, transiciones, fotogramas clave y corrección de color básica. Esta parte se hizo sin descargar photocraft ni lightcraft.

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-36 (§fotos) | Corregido · P1 | Una foto solo se podía retocar con brillo, contraste, saturación y tono. | Etapa de revelado en `render::Adjust`, antes de los ajustes básicos y en el orden de un revelador de fotos: exposición en pasos y balance de blancos (temperatura y matiz) en luz lineal; altas luces y sombras, que mueven cada una su tercio de los tonos y dejan el negro y el blanco; niveles (punto negro, punto blanco y gamma); intensidad, que satura más los colores apagados; y viñeta, que en una imagen sigue la parte recortada y en una capa de ajuste la mesa entera. Grupo «Revelado» en el inspector (cerrado de entrada), botón «Niveles automáticos» (sale del histograma sin el medio por ciento más oscuro y más claro ni los píxeles transparentes) y «Restablecer revelado», cada uno un solo paso de deshacer. | `photos_develop_with_exposure_white_balance_tones_and_levels`, `a_vignette_darkens_the_corners_of_the_part_shown`, `automatic_levels_skip_stray_pixels_and_transparency`, `a_photo_gets_automatic_levels_and_its_development_reset` |
| D-37 (§fotos) | Corregido · P1 | Una foto no tenía curva de tonos, ni ajuste por color, ni aspectos de color de archivo. | `graphics/src/develop.rs`, adaptado de craft-develop (craft-libs, el núcleo de lightcraft y photocraft): curva por zonas (sombras, oscuros, claros y luces, que nunca baja), mezclador de ocho bandas con tono, saturación y luminancia en OkLCh (los grises no cambian) y LUT `.cube` 3D con consulta trilineal. En `render::Adjust`, después del revelado y los ajustes básicos, para imágenes y capas de ajuste. «Cargar LUT…» copia el archivo a `assets/luts/` con su huella en el nombre y lo aplica entero; «Cantidad» lo mezcla; «Quitar LUT». Una LUT que falta o no se lee deja la imagen como estaba. Grupos «Curva», «Color por tonos» y «LUT» en el inspector, cerrados de entrada. | `a_cube_lut_reads_and_looks_up_colours`, `the_curve_is_monotone_and_each_region_moves_its_tones`, `the_mixer_changes_its_own_band_and_leaves_greys`, `a_photo_takes_its_curve_mixer_and_lut`, `a_photo_gets_automatic_levels_and_its_development_reset` |
| D-38 (§vídeo) | Corregido · P1 | En la línea de tiempo solo se podía mover y recortar: para cambiar qué parte del original se ve, o dónde cae un corte, había que recortar dos veces. | `timeline::ops::{slip, slide, roll}`, adaptados de filmcraft-edit con sus límites (un fotograma como mínimo, nunca más allá del original), con lo enlazado moviéndose junto. Alt+Mayús+arrastrar un elemento desliza su contenido sin moverlo; Alt+Ctrl+arrastrar lo desliza entre sus vecinos, que crecen o encogen; Alt+Mayús en un borde mueve el corte. El menú contextual tiene «Ajuste fino» fotograma a fotograma. Cada uno es un paso de deshacer. | `cuts_trims_and_speed_show_the_right_frame_of_the_source` (fotograma exacto del original), `slip_and_roll_keep_the_cut_or_the_place` |
| D-39 (§vídeo) | Corregido · P2 | Solo había fundidos, barridos y deslizamientos horizontales. | Seis transiciones más, según las de deckcraft: barrido hacia arriba y hacia abajo, deslizar hacia arriba y hacia abajo, apertura desde el centro y acercamiento desde el centro. | `layers_keys_and_transitions_are_drawn_where_they_are` |

Se descargaron (con permiso) photocraft, lightcraft, filmcraft, effectcraft y deckcraft en `third_party/storytold/`. Las curvas, el mezclador y las LUT de lightcraft y photocraft vienen de craft-develop, que ya estaba en craft-libs.

## Bloque 5 del objetivo: tercera parte, máscaras de ajuste y efectos (10-12-2026)

| ID | Estado | Problema | Cambio | Evidencia |
|---|---|---|---|---|
| D-40 (§fotos) | Corregido · P1 | Una capa de ajuste actuaba sobre todo lo que tenía debajo; no se podía retocar solo el cielo o el centro de una foto. | La capa de ajuste tiene un grupo «Zona»: todo, degradado lineal (entero al inicio y nada al final) o radial (centro y borde, con suavizado), y «Invertir la zona». Las capas que hay dentro del ajuste hacen de máscara (solo cuenta su opacidad, no se dibujan): se arrastran dentro desde el árbol de capas, y con el ajuste seleccionado el pincel crea y pinta una «Máscara pintada» dentro de él; el borrador la borra. Las capas nuevas que no son pintura nunca caen dentro de un ajuste por accidente. | `adjustments_act_in_their_zone_and_under_their_mask_layers`, `the_brush_paints_the_mask_of_a_selected_adjustment` |
| D-41 (§efectos) | Corregido · P1 | Las capas solo tenían sombra y desenfoque normal. | `graphics/src/effects.rs`, adaptado de effectcraft: desenfoque de movimiento (con dirección), de acercamiento y de giro alrededor del centro de la capa; resplandor (umbral, radio, color e intensidad, con la σ de effectcraft); y distorsiones de remolino, abombado (o pellizco con intensidad negativa), ondas circulares y ondas, con un desplazamiento del centro. Se calculan sobre los píxeles de la capa ya dibujada, solo en su zona más lo que alcanzan, en varios hilos. En SVG la capa con efectos se guarda como imagen con margen para su luz y se avisa; en PDF y EPS se avisa de que no pasan. El inspector solo enseña los controles que aplican. | `blurs_spread_the_way_they_say`, `distortions_move_pixels_around_the_centre_only_inside_their_reach`, `a_glow_lights_around_bright_parts_and_skips_dark_ones`, `layers_glow_blur_and_distort_their_pixels`, `export_reads_back_the_same_picture` |

| D-42 (§fotos) | Corregido · P2 | La zona del ajuste solo se editaba con números. | Con el ajuste seleccionado y la herramienta de selección, el lienzo dibuja la zona (las dos líneas del degradado lineal o los círculos del radial, con el suavizado) y dos asas: el inicio mueve la zona entera y el final solo su borde. Cada arrastre es un paso de deshacer. | `the_brush_paints_the_mask_of_a_selected_adjustment` |
| D-43 (§vídeo) | Corregido · P1 | Las propiedades animadas de un elemento solo seguían sus claves. | `timeline/src/expr.rs`: un lenguaje propio de fórmulas (números, pares `[x, y]`, operaciones, `time`, `value`, `duration`, `pi`, trigonometría, `wiggle`, `noise`, `random`, `linear`, `ease`, `valueAt`), sin motor de guiones: no hay bucles ni acceso a archivos, con límite de longitud y de anidado. El ruido de `wiggle` viene de effectcraft. Grupo «Expresiones» en el inspector de vídeo (posición, escala, giro, opacidad y volumen); la propiedad con fórmula se marca con «ƒ», el inspector edita las claves de debajo y explica por qué una fórmula no se aplica, y entonces se ve el valor con claves. | `arithmetic_pairs_and_functions_work_like_a_calculator`, `wiggle_shakes_around_the_value_smoothly_and_the_same_each_time`, `mistakes_and_hostile_input_are_explained_not_run`, `layers_keys_and_transitions_are_drawn_where_they_are` |
| D-44 (§exportación) | Corregido · P3 | Un grupo con resplandor, distorsión o desenfoque de movimiento perdía los efectos en SVG, y al guardar una capa como imagen se perdían los nietos. | El grupo con efectos se guarda como imagen con todo lo que lleva dentro, a cualquier profundidad. | `export_reads_back_the_same_picture` |
| D-45 (§propiedades) | Corregido · P1 | Al escribir en un campo de propiedades que estaba en su valor por defecto, solo entraba la primera tecla: el botón «×» de restablecer aparecía y el campo cambiaba de identificador, perdiendo el teclado. Pasaba en Gráfico, Escena 3D e Interfaz (visto al grabar los vídeos de prueba). | El hueco del botón ocupa el mismo identificador automático cuando el botón no está (`gpanel.rs` y `inspector.rs`). | `a_field_keeps_the_keyboard_when_its_reset_button_appears`, `the_volume_button_opens_its_menu_and_extrudes` |

