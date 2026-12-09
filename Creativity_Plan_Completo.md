# Creativity · Plan completo de la aplicación

**Fecha:** 8 de diciembre de 2026 · **Base:** versión combinada (trabajo + copia del 4 de diciembre), 456 pruebas aprobadas.

Este documento reúne **todo lo que necesita Creativity para ser una aplicación terminada y distribuible**, no solo las funciones creativas. Sustituye a `Creativity_Pendiente.md` (del 4 de diciembre, ya desfasado: M01–M10, H01–H12, C01–C08, HTML/TSX, Godot y el núcleo C se hicieron después). El detalle de producto sigue en `Creativity.md` y `Creativity_Plan_Maestro.md`.

Leyenda: ✅ hecho · 🟡 parcial · ⬜ no hecho · 🔒 necesita al usuario (cuenta, programa o equipo que aquí no hay).

---

## 1. Producto y alcance

| # | Necesidad | Estado | Nota / siguiente paso |
|---|---|---|---|
| 1.1 | Visión y caso central: crear → previsualizar → enviar a Studio → ajustar → sincronizar | ✅ | `Creativity.md` §1 |
| 1.2 | Usuario objetivo y escenarios de uso por perfil (UI, 3D, animación, vídeo) | 🟡 | Escribir 4 recorridos de principio a fin, uno por perfil, y usarlos como pruebas de aceptación |
| 1.3 | Alcance de la versión 1.0 congelado (qué entra y qué no) | ⬜ | Decidir: propuesta abajo en §15 |
| 1.4 | Licencia del producto y de terceros | 🟡 | ADR-0001 cubre el stack; falta el archivo `THIRD_PARTY_NOTICES` generado (cargo-about) y revisar tract/ONNX, rbx_*, vello |

## 2. Arquitectura y código

| # | Necesidad | Estado | Nota / siguiente paso |
|---|---|---|---|
| 2.1 | Espacio de trabajo Rust por módulos (núcleo, documento, comandos, escena, gráficos, animación, línea de tiempo, MCP, puente…) | ✅ | 24 crates + 3 apps |
| 2.2 | Una sola capa de comandos para UI, CLI, MCP y macros | ✅ | `creativity-commands` |
| 2.3 | Núcleo C11 con ABI C y ruta SSE en ensamblador | ✅ | `crates/native` |
| 2.4 | SIMD/ensamblador en más bucles calientes, con medición previa | ⬜ | Perfilar render CPU y horneado; solo optimizar lo que pase de un 10 % |
| 2.5 | Una sola implementación por función tras la mezcla | 🟡 | Hecho en macros, extensiones, texturas, instalador; revisar duplicados residuales (`theme::logo` y `brand::image` sin usar) |
| 2.6 | Avisos del compilador y clippy a cero | 🟡 | Quedan 2 avisos en el escritorio; pasar `cargo clippy --workspace -- -D warnings` |
| 2.7 | Control de versiones | ⬜ | El proyecto **no está en git**. Iniciar repositorio, `.gitignore` (target, dist, out) y primer commit — es la red de seguridad de todo lo demás |
| 2.8 | Documentación de decisiones (ADR) | ✅ | ADR-0001 a 0013 (0009 de trabajo; 0012 código ↔ diseño; 0013 logo) |

## 3. Funciones creativas

### 3.1 Interfaces (UI de Roblox)
| Necesidad | Estado | Nota |
|---|---|---|
| Lienzo, inspector, capas, componentes, diseño con tokens | ✅ | |
| Código ↔ diseño en Luau declarativo | ✅ | Pestaña Código (de la copia) |
| Resaltado, autocompletado y subrayado de errores en el editor de código | ⬜ | |
| Fusión a tres vías código/lienzo; propiedades calculadas; `Instance.new` como entrada | ⬜ | |
| HTML/CSS y TSX ida y vuelta | ✅ | `crates/webui` |
| SurfaceGui, BillboardGui, ViewportFrame | ⬜ | |
| Estados hover/pressed/disabled, UIGradient, sombras, UIFlexItem | ⬜ | |
| Animación de UI (Tween) y navegación entre pantallas | ⬜ | |

### 3.2 Gráficos e imagen
| Necesidad | Estado | Nota |
|---|---|---|
| Vectores, texto, capas, exportación de imagen | ✅ | |
| Backend GPU y teselas para lienzos grandes | ⬜ | Hoy todo CPU (vello_cpu) |

### 3.3 Escena 3D, modelado, texturas y render
| Necesidad | Estado | Nota |
|---|---|---|
| Importación glTF/FBX/OBJ, mallas, extrusión, modificadores | ✅ | |
| Texturizado PBR por capas M01–M10 | ✅ | `crates/texturing`; falta `Mask::Map` triplanar |
| Render CPU con trazado de rayos, transparencia, vidrio, neón | ✅ | Sin cáusticas |
| Visor GPU / iGPU y perfil «CPU compatible» | ⬜ | |
| USD / MaterialX, cgltf/ufbx | ⬜ | |

### 3.4 Animación y vídeo
| Necesidad | Estado | Nota |
|---|---|---|
| Animator nativo R15, IK, mezcla, retarget, exportación | ✅ | Falta validar en Studio 🔒 |
| Línea de tiempo de vídeo, audio, flipbooks, OTIO | ✅ | |

### 3.5 Partículas, relaciones y propuestas
| Necesidad | Estado | Nota |
|---|---|---|
| Partículas H01–H12 | ✅ | Falta render en perspectiva y fragmentos separados |
| Relaciones, uniones y asistente; exportar a Roblox | ✅ | |
| Propuestas C01–C08 (C04 ráfagas en marcas) | ✅ | Validar C04 en Studio 🔒 |

## 4. Integraciones

| Necesidad | Estado | Nota |
|---|---|---|
| Puente con Roblox Studio (plugin, emparejado, sincronización, imágenes) | ✅ | Validación real de fases 0/2/4/5A 🔒 |
| Subida por Open Cloud | 🟡 | Requiere la clave del usuario 🔒 (nunca la introduce el asistente) |
| MCP propio (herramientas de lectura/escritura) y cliente del MCP oficial de Studio | ✅ | Faltan `preview.capture` y `studio.apply` |
| Blender, Godot, motor genérico | ✅ | Probar Godot en el programa real 🔒 |
| Premiere, Unity, Unreal | 🟡 | Archivos generados; probar en los programas 🔒 |
| Figma (complemento) | ✅ | |
| Convivencia con Rojo | ⬜ | |
| Colaboración: publicar/traer, bloqueos, comentarios | ✅ | Tiempo real ⬜ |
| Asistencia local ONNX (opcional, apagada por defecto) | ✅ | |

## 5. Experiencia de uso

| Necesidad | Estado | Nota |
|---|---|---|
| Pantalla de bienvenida, proyectos recientes, abrir carpeta | ✅ | |
| Ajustes (pantalla de la copia) | ✅ | Revisar que cubra tema, idioma, atajos, rendimiento y privacidad |
| Deshacer/rehacer global, autoguardado y recuperación tras cierre | ✅ | Pruebas de fase 8 |
| Atajos de teclado editables y paleta de órdenes | 🟡 | Paleta existe; edición de atajos por confirmar |
| Distribución de paneles guardable, varios monitores | ⬜ | |
| Mensajes de error comprensibles y con acción (no trazas) | 🟡 | Revisar errores de E/S y de Studio |
| Primer uso guiado (proyecto de ejemplo y recorrido) | ⬜ | |
| Ayuda integrada (F1) enlazada a la documentación | ⬜ | |

## 6. Accesibilidad e idioma

| Necesidad | Estado | Nota |
|---|---|---|
| AccessKit (lectores de pantalla) | ✅ | |
| Navegación completa por teclado en todos los paneles | 🟡 | |
| IME (escritura en chino, japonés…) probado | ⬜ | |
| Contraste y tamaño de texto ajustable | 🟡 | |
| Textos de la interfaz extraídos a archivos de idioma (español primero, inglés después) | ⬜ | Hoy están en el código |

## 7. Datos y persistencia

| Necesidad | Estado | Nota |
|---|---|---|
| Formato de proyecto versionado y migraciones con copia del original | ✅ | Arreglado en la mezcla: el manifiesto ahora sube de esquema al guardar |
| Escritura atómica y recuperación | ✅ | |
| Paquete portable `.creativity` para compartir | ⬜ | |
| Copias de seguridad automáticas rotativas | ⬜ | |
| Límite y limpieza de cachés (derivados, miniaturas) | ⬜ | |

## 8. Rendimiento

| Necesidad | Estado | Nota |
|---|---|---|
| Presupuestos medidos: 1.000 nodos UI (p95 6,9 ms), proyecto grande | ✅ | La prueba de guardado roza los 2 s en depuración con el equipo cargado |
| Memoria < 500 MB, 20.000 triángulos a 15 FPS por CPU | ⬜ | Medir |
| Arranque < 2 s en el equipo objetivo | ⬜ | Medir con la compilación de lanzamiento |
| Trabajos largos en segundo plano con progreso y cancelación | ✅ | `creativity-jobs` |

## 9. Seguridad y privacidad

| Necesidad | Estado | Nota |
|---|---|---|
| Claves guardadas en el almacén del sistema (keyring), nunca en el proyecto | ✅ | |
| Rutas del proyecto confinadas (no se sale de la carpeta) | ✅ | `Project::resolve` |
| Extensiones en proceso aparte, con permisos por versión | ✅ | |
| Límites de tiempo, memoria y archivos para extensiones | ⬜ | |
| Puente local: solo 127.0.0.1, emparejado por código, tokens | ✅ | Revisar caducidad de tokens |
| Revisión de dependencias (`cargo audit`, `cargo deny`) | ⬜ | Añadir a la verificación |
| Diagnóstico exportable sin credenciales | ⬜ | |
| Telemetría | — | Ninguna. Si algún día se añade: opcional, apagada por defecto |

## 10. Calidad y pruebas

| Necesidad | Estado | Nota |
|---|---|---|
| Pruebas unitarias e integración por crate | ✅ | 456 |
| Pruebas de interfaz (egui_kittest) | ✅ | 79 |
| Pruebas de Luau del plugin | ✅ | |
| Pruebas con datos reales de versiones anteriores (fixtures v1, v5) | ✅ | De la copia |
| Integración continua (compilar + pruebas + clippy en cada cambio) | ⬜ | Depende de 2.7 (git); GitHub Actions en Windows |
| Pruebas en equipo limpio (instalar el MSI en una máquina sin Rust) | ⬜ 🔒 | |
| Matriz de compatibilidad Windows 10/11, iGPU, pantalla 4K | ⬜ | |
| ASan/UBSan para el código C | ⬜ | |

## 11. Distribución

| Necesidad | Estado | Nota |
|---|---|---|
| Instalador MSI (WiX 5) y zip | ✅ | Regenerar tras la mezcla |
| Instalador propio `Instalar-Creativity.exe` | ✅ | |
| Firma de código (certificado) | ⬜ 🔒 | Sin firma, SmartScreen avisa al instalar |
| Actualizaciones automáticas (comprobar versión, descargar, verificar firma) | ⬜ | |
| Desinstalación limpia (conservar o borrar proyectos a elección) | 🟡 | |
| Notas de versión y numeración semántica | ⬜ | Hoy 0.1.0 |
| macOS y Linux | ⬜ | El código es multiplataforma salvo el instalador |

## 12. Documentación

| Necesidad | Estado | Nota |
|---|---|---|
| README técnico | ✅ | |
| Manual de usuario por espacio de trabajo, con capturas | 🟡 | Hay capturas en `docs/`; falta el texto |
| Guía de MCP y de extensiones para terceros | 🟡 | |
| Guía de contribución (compilar, probar, publicar) | ⬜ | |

## 13. Soporte y operación

| Necesidad | Estado | Nota |
|---|---|---|
| Registro de errores local rotativo | 🟡 | |
| Informe de fallos (minidump) que el usuario decide enviar | ⬜ | |
| Canal para sugerencias y errores | ⬜ 🔒 | Decisión del usuario |

## 14. Validaciones que dependen del usuario 🔒

1. Abrir Roblox Studio y validar las puertas de las fases 0, 2, 4 y 5A, el controlador Luau y `emisores.rbxmx` de C04.
2. Probar los conectores en Premiere, Unity, Unreal y Godot.
3. Instalar el MSI en un equipo limpio.
4. Decidir firma de código y canal de soporte.

## 15. Propuesta de alcance para la 1.0 y orden de trabajo

**Hito 0 — Higiene (1–2 días):** git (2.7), clippy y avisos a cero (2.6), `cargo audit`/`cargo deny`, regenerar MSI, aplicar la auditoría de Codex.

**Hito 1 — Validación real 🔒 (con el usuario):** §14 completo. Nada de 1.0 sin esto.

**Hito 2 — Pulido de uso (1–2 semanas):** primer uso guiado, ayuda F1, errores con acción, atajos editables, distribución de paneles, extraer textos a archivos de idioma.

**Hito 3 — Robustez (1 semana):** límites para extensiones, diagnóstico exportable, copias rotativas, limpieza de cachés, medir memoria y arranque.

**Hito 4 — Entrega (1 semana):** integración continua, firma 🔒, actualizaciones automáticas, notas de versión, manual de usuario. → **1.0**

**Después de la 1.0:** visor GPU, resaltado y autocompletado en el editor de código, UI espacial, Rojo, USD/MaterialX, colaboración en tiempo real, macOS/Linux.
