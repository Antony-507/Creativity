# Creativity — Documento unificado

Une en un solo archivo los cuatro documentos de planificación que había en la raíz del proyecto:

- **Parte A** — Plan maestro de producto y desarrollo (antes `Creativity_Plan_Maestro.md`). Es el plan que sigue el código actual, en Rust.
- **Parte B** — Plan unificado de motor, integraciones y complementos (antes `Creativity_Plan_Unificado.md`). Propuesta alternativa con núcleo en C y ensamblador, y motor de relaciones y centro de complementos.
- **Parte C** — Texturizado de Quixel Mixer y simulación de Houdini (antes `Creativity_Mixer_y_Houdini.md`).
- **Parte D** — Implementaciones propias propuestas (antes `Creativity_Implementaciones_Propias.md`).

Los textos originales se conservan completos más abajo. Solo se han bajado un nivel sus títulos para que quepan dentro de este documento.

## Estado del proyecto (5 de diciembre de 2026)

### Hecho

**Plan maestro (Parte A): fases 0 a 8 implementadas en Rust**

- **Fase 0 — Viabilidad.** Aplicación de escritorio (egui) con lienzo, puente HTTP local con Roblox Studio (127.0.0.1:34880, emparejamiento por código), complemento *Creativity Bridge* para Studio, servidor MCP propio y prueba de carga.
- **Fase 1 — Núcleo (cerrada).** Proyecto en carpeta, comandos con inverso exacto, historial de deshacer, diario de recuperación, bloqueo, cola de trabajos, CLI. Recuperación tras cierre forzado probada con la ventana real.
- **Fase 2 — MVP de interfaces.** Editor de UI, componentes y variantes, tokens de diseño, ensayo de pantallas, plantillas, Luau, importación de Figma, mapa de fidelidad, imágenes y subida por Open Cloud.
- **Fase 3 — Gráficos (cerrada).** Vector, ráster, plantillas, salidas vinculadas, atlas y exportación por lotes; cambiar un icono actualiza sus usos con traza.
- **Fase 4 — Pipeline 3D.** Importación GLB/glTF/OBJ y FBX/.blend a través de Blender, contrato de recursos, variantes, rig, visor por software, exportación y envío de escenas.
- **Fase 5A y 5B — Animator.** Clips, curvas, capas, IK, retargeting, diagnóstico, horneado, exportación para Roblox, cinemática con marcadores.
- **Fase 5 — Motion y vídeo.** Reloj racional, línea de tiempo, mezcla de sonido, títulos, exportación con FFmpeg (probada con FFmpeg 9.1 real: las pruebas de la línea de tiempo pasan), atlas animado, entrega a Roblox y OTIO.
- **Fase 6 — Texturas y modelado.** Textura vinculada a un gráfico (desfasada → actualizar solo el material, en un paso de deshacer), pintura sobre el modelo por coordenadas UV, extrusión de caras sin tocar el archivo original.
- **Fase 7 — Extensiones y automatización (cerrada).** Menú *Automatizar* en la ventana: grabar, guardar con versión y reproducir macros con parámetros y parada ante conflictos. Extensiones como programas MCP aparte, con permisos de lectura o edición guardados en el usuario y atados a versión y huella. Extensión de ejemplo. También desde CLI y MCP.
- **Fase 8 — Madurez (cerrada).** Migraciones desde proyectos reales del esquema 1, recuperación tras un corte a mitad de guardado, proyecto de unas 13 000 piezas que abre en menos de 3 s.

**Entrega**

- Logo de la aplicación como icono de los `.exe`, de la ventana, de la barra de menús y de la bienvenida.
- Instalador propio en negro y blanco (`dist\Instalar-Creativity.exe`): por usuario, sin administrador, accesos directos, entrada en Aplicaciones y desinstalador que quita solo lo instalado. Instalado y comprobado en este equipo.
- Documentación: README, decisiones de arquitectura ADR-0001 a ADR-0009.
- Núcleo en C11 y ensamblador x86-64 (crate `native`): ABI C versionada (`creativity.h`), imagen opaca, sRGB/lineal, desenfoque, mezcla, transformación de vértices y bucle SSE elegido según la CPU (idéntico bit a bit a la ruta en C). Render offline por CPU: BVH, PBR GGX, sombras, teselas en varios hilos, determinista, PNG, progreso y cancelación.
- Interfaces a HTML/CSS y TSX (crate `webui`): exportación con ids estables, importación de ediciones como un solo paso que se deshace, informe de fidelidad por propiedad.
- Motor de relaciones (crate `relations`): uniones tipadas con anclas, límites y preajustes, grupos de colisión, ciclos y conflictos, asistente de unión por proximidad y alineación, equivalencias en Roblox con pérdidas. Conectores de Godot (glTF + `.tscn` + script GDScript) y de motor genérico (glTF + manifiesto).
- Texturizado por capas (crate `texturing`, M01, M03–M08, M10): pila PBR, máscaras procedurales, mezcla por altura, UV/triplanar con margen, conjuntos por pieza, horneado desde malla de detalle, inspector de canales y biblioteca de materiales.
- Vectores (crates `graphics` y `eps`): calco de imágenes, contornear y desplazar trazados, pinceles artísticos (caligráficos, de arte, de dispersión y de motivo, adaptados de vectorcraft) e importar y exportar EPS con un intérprete de PostScript (adaptado de craft-libs, sin PDF).
- Partículas y simulación (crate `particles`, H01–H11): emisores, atributos, fuerzas, colisiones con eventos, grafo tipado, distribución Poisson, cuerdas/telas/granos, humo y fuego con captura, fractura Voronoi, variantes por lotes y caché temporal con invalidación.
- Implementaciones propias (crate `proposals`, C01–C03, C05–C08): máscara que emite partículas con presupuesto para Studio, desgaste por contactos de bisagra, transferencia de efectos entre rigs, comparador local/exportable, procedencia y regeneración, reducción de coste conservando un rasgo, operadores de complementos con pruebas de semillas para MCP.
- Los crates nuevos están conectados: pestaña «Efectos» en la aplicación (texturas, partículas, render por CPU, interfaz web, uniones y propuestas), subcomandos `texturas`, `particulas`, `render`, `web`, `uniones` y `propuestas` en `creativity-cli`, y 9 herramientas MCP (`texture_bake`, `particles_simulate`, `particles_variants`, `render_cpu`, `webui_export`, `webui_import`, `relations_check`, `effect_reduce`, `seed_trials`).
- Segunda tanda de B, C y D: pintura multicanal (M02) y preajustes de exportación Studio/ORM/Unreal (M09), máscara desde mapa (el desgaste de C02 conserva su detalle), normales tangentes y horneado con BVH; flipbooks con rejillas de Studio y avisos de borde (H12), humo incompresible, cámara en perspectiva y fractura de mallas cóncavas; render por CPU con iluminación global, luces suaves, texturas, normales suavizadas, eliminación de ruido, render progresivo y la escena real del proyecto; ráfagas en marcas de animación con manifiesto y controlador Luau (C04). Todo conectado a la pestaña «Efectos» (que guarda en `effects/` del proyecto y usa la lista de trabajos), a `creativity-cli` (`render --proyecto`, `texturas pintar|exportar`, `particulas flipbook`, `propuestas marcas`) y al MCP (`render_cpu` con `document`, `texture_paint`, `texture_export`, `particles_flipbook`, `marker_fx`).
- Tercera tanda: render por CPU con transparencia, vidrio con refracción y Fresnel, reflectancia, `CastShadow`, luces de área visibles y Neon como luz directa; lectura de PNG de cualquier tipo y escritura comprimida; C04 traduce el emisor a propiedades de ParticleEmitter, el controlador crea los Attachment y emisores que falten, genera `emisores.rbxmx` y `creativity-cli propuestas marcas` acumula ráfagas en el mismo manifiesto.
- Trabajo en equipo sobre una carpeta compartida (unidad de red, OneDrive…), crate `team` y `creativity-cli team`: publicar solo si nadie publicó después (nunca se pisa una versión más nueva), traer con fusión a tres bandas por propiedad (conflictos visibles, se conserva lo tuyo salvo `--theirs`, un paso que se deshace), objetos y documentos nuevos y borrados, bloqueos de objetos que impiden publicar cambios sobre ellos, comentarios sobre objetos con resolución e historial de publicaciones. En la aplicación, pestaña «Equipo»: compartir el proyecto, abrir la copia de un equipo, estado por documento, traer cambios con la lista de conflictos y «Usar el del equipo», publicar con mensaje, bloquear la selección, comentar sobre ella e historial.
- Conectores bajo un contrato común (inspeccionar, validar, previsualizar, ejecutar, informar), crate `connectors` y `creativity-cli connect`: Adobe Premiere Pro (XML de Final Cut Pro 7 que Premiere importa, con script ExtendScript), OpenTimelineIO, Unity (glTF en metros, `creativity.json` y script de editor `CreativityImporter.cs` con glTFast) y Unreal Engine 5 (glTF en metros y script de Python con Interchange). Cada uno declara licencia, instalación y lo que no viaja; sin nada que llevar da error, nunca un éxito vacío.
- Asistencia local con ONNX (C022), desactivada hasta que el usuario la activa: crate `inference` con motor tract en Rust puro (CPU), paquetes de modelo con SHA-256, licencia, origen y esquema verificados; ejecución por mosaicos cancelable; sugerencias trazables (recurso, modelo, parámetros) que solo cambian el documento al aplicarlas, en un paso que se deshace. Modelo de prueba validado «quitar-fondo-verde». En la app: «Quitar fondo (IA local)» en las propiedades de una imagen; en la terminal: `creativity-cli ai`.

**Pruebas reales hechas el 5 de diciembre de 2026**

- 294 pruebas automáticas pasan; clippy sin avisos.
- **Blender 5.3:** el complemento envía la selección a `inbox/` del proyecto y rechaza carpetas que no son proyectos; `.blend` y `.fbx` se convierten e importan; extrusión de caras sobre la pieza importada.
- **Roblox Studio:** emparejamiento, primer envío (13 operaciones), reconexión que reconoce lo ya enviado, reenvío sin duplicados, un cambio = una operación, Ctrl+Z en Studio detectado como cambio propio sin reenviarlo, *Forzar Creativity*. Mallas de Blender: `Taller-mallas.glb` subido con el Importador 3D de Studio, «Vincular mallas seleccionadas» registró 3 mallas y el reenvío (8 operaciones) dejó las 3 «Bola» como MeshPart con su `MeshContent` publicado. Fase 6: la Caja con 2 caras extruidas 0,5 llegó a Studio con su malla propia (MeshSize 2,5 × 2 × 2 frente a 2 × 2 × 2) tras «Forzar Creativity» (6 operaciones, rev 5); la textura sin publicar se omite y se avisa. Texturas sin clave de Open Cloud: «Subir desde Studio» hace que el complemento publique el PNG con la sesión del usuario (`AssetService:CreateAssetAsync`); probado en vivo: publicada en 1 s sin diálogo, enviada (rev 6) y el SurfaceAppearance quedó con `ColorMapContent = rbxassetid://71398823650273`. Se corrigió otro aviso falso: un sitio guardado devuelve los colores en 8 bits por canal. Se corrigió un aviso falso de «cambios propios» causado por la precisión de los números en Studio.

**Otras partes, solo en parte**

- Parte B, centro de complementos: hay extensiones con permisos, complemento de Blender y complemento de Studio, pero no un centro único que instale y muestre el estado de los tres.
- Parte B, fase 3 (enviar, actualizar, deshacer y reconectar sin duplicados): cubierta por el puente de Studio en Rust.
- Parte C, M02 (pintura): se pinta un trazo de color por UV, sin rugosidad ni relieve. M09 (exportación): hay mapa de color para Studio, sin presets de canales.
- Parte C, H12 (flipbooks): el editor de vídeo exporta atlas animados con metadatos.
- Parte D, C04 (efectos y animador): hay marcadores del juego y paquete de cinemática, pero no emisores de efectos.

### No hecho

**Parte A**

- Validar en Roblox Studio real las puertas de las fases 0, 2, 4 y 5A: subir una imagen por Open Cloud con tu cuenta, prop con mallas publicadas, clip R15 comparado en Studio, Team Create y permisos HTTP denegados.
- Probar los conectores dentro de Premiere Pro, Unity y Unreal Engine (no están instalados en este equipo).
- Colaboración simultánea en tiempo real (varias personas editando a la vez): el equipo trabaja por turnos de publicar y traer.
- Probar en Roblox Studio el controlador Luau y el modelo `emisores.rbxmx` de las ráfagas en marcas (C04).

**Parte B (plan en C y ensamblador)**

- Hecho en buena parte (ver «Hecho»): núcleo C11 con ABI C y una ruta SSE en ensamblador, render por CPU completo, HTML/CSS y TSX, Godot y motor genérico, motor de relaciones y asistente de unión. Queda: SIMD/ensamblador en más bucles calientes, comparación SDL/Sokol/raylib del backlog, cgltf/ufbx y USD/MaterialX, y cáusticas en el vidrio.

**Parte C (Mixer y Houdini)**

- Completas M01–M10 y H01–H12. Queda afinar: `Mask::Map` con proyección triplanar, fragmentos de varias piezas separadas en la fractura de mallas y render de partículas en perspectiva.

**Parte D (implementaciones propias)**

- C01–C08 hechas. Queda validarlas dentro de Roblox Studio (sobre todo C04).

---

# Parte A — Plan maestro de producto y desarrollo

**Versión:** 1.1 · **Fecha:** 1 de diciembre de 2026 · **Estado:** en implementación. Fases 1 y 3 validadas y cerradas el 3 de diciembre de 2026; ver «Estado de validación» en el punto 16.

**Actualización 1.1:** ampliación de los puntos 5–9 con Figma, Spline, Adobe, Unity, UnrealSharp, ONNX y Cosmos; animador Roblox nativo; adaptación de arquitectura, pruebas y roadmap. Las funciones diferenciadoras son propuestas, no afirmaciones de exclusividad demostrada.

### 1. Visión

Creativity será una aplicación de escritorio construida principalmente en Rust para diseñar interfaces, crear gráficos, editar imágenes y video, trabajar con modelos 3D y texturas, y llevar esos recursos a Roblox Studio desde un mismo proyecto.

La experiencia central será **crear → previsualizar → enviar a Studio → ajustar → sincronizar**. Cada recurso conservará su identidad, dependencias y configuración de exportación, para evitar reconstruir interfaces o volver a configurar materiales con cada cambio.

La aplicación tendrá espacios de trabajo personalizables inspirados en la flexibilidad de Blender, una biblioteca compartida de recursos y un sistema común de comandos accesible desde la interfaz, atajos, macros, CLI y MCP.

**Objetivo inicial:** completar de principio a fin una interfaz de Roblox con elementos editables e imágenes publicadas, sincronizar cambios sin duplicados y poder deshacerlos en Studio. Los demás ámbitos crecerán sobre esa base.

### 2. Supuestos y decisiones iniciales — Assumption Ledger

| ID | Supuesto o decisión propuesta | Consecuencia y validación |
|---|---|---|
| A01 | Windows será la primera plataforma | Probar instalador, GPU, rutas, credenciales y comunicación con Studio en Windows; preparar macOS después. |
| A02 | Rust será el lenguaje del núcleo y de la interfaz de escritorio | El plugin de Roblox será Luau; un conector opcional de Blender podrá ser Python. Rust no sustituye los lenguajes exigidos por esas aplicaciones. |
| A03 | Uso local primero, sin cuenta propia obligatoria | Diseñar y guardar funcionará sin internet; publicar recursos dependerá de Roblox y de la conexión. |
| A04 | Integración nativa significa un flujo especializado para Studio | No significa incrustar Studio, acceder a su memoria ni utilizar APIs privadas. |
| A05 | Los repositorios son referencias, no dependencias aprobadas | Evaluar compilación, pruebas, licencias y mantenimiento antes de reutilizar código. |
| A06 | La sincronización inicial tendrá una dirección principal: Creativity → Studio | La lectura de propiedades compatibles desde Studio llegará después; el intercambio completo de cualquier contenido no se promete. |
| A07 | El proyecto editable será independiente del formato de Roblox | Permitirá otros destinos en el futuro sin rehacer los editores. |
| A08 | IA y proveedores externos serán opcionales | La edición, exportación y sincronización básicas no dependerán de una suscripción de IA. |
| A09 | Equipo, presupuesto y fecha de lanzamiento no están definidos | Las duraciones son estimaciones de planificación y deben ajustarse después de los prototipos. |
| A10 | Creativity Animator es un editor nativo dentro de la app | Su evaluación, curvas y guardado funcionan localmente; Studio se usa para integración y publicación. |
| A11 | Las organizaciones aportadas son catálogos de referencias | Elegir repositorios concretos; no asumir acceso al código de los productos comerciales. |
| A12 | Cosmos SDK no se incorpora al motor | Se conserva como referencia de modularidad; ONNX se integra como formato de modelos opcionales. |
| A13 | Innovación significa funciones diferenciadoras verificables | Comparar flujos y métricas; no declarar que ninguna aplicación del mercado las tiene sin un estudio específico. |

### 3. Referencias revisadas y aplicación al producto

Revisión documental de las páginas públicas indicadas; no se han compilado ni auditado sus bases de código. Las descripciones de cada proyecto son evidencia de su enfoque declarado, no una certificación de que todas sus funciones estén listas para producción.

| Referencia | Enfoque observado | Aplicación propuesta en Creativity |
|---|---|---|
| [Blender, organización](https://github.com/blender) y [repositorio principal](https://github.com/blender/blender) | Suite creativa 3D; el enlace proporcionado corresponde a una organización | Espacios de trabajo, atajos, paneles, modificadores y conexión externa para operaciones avanzadas. |
| [rea](https://github.com/morluto/rea) | Ingeniería inversa asistida por agentes | Inspiración para inspección y diagnóstico de flujos autorizados; no será el motor creativo ni una vía de acceso privado a Studio. |
| [anicraft](https://github.com/storytold/anicraft) | Editor de animación 2D en Rust | Fotogramas, onion skin, exposición y exportación de secuencias. |
| [effectcraft](https://github.com/storytold/effectcraft) | Composición y motion graphics en Rust | Capas de efectos, keyframes, máscaras y composición. |
| [filmcraft](https://github.com/storytold/filmcraft) | Edición no lineal de video en Rust | Timeline, pistas, cortes, imágenes y exportaciones. |
| [artcraft](https://github.com/storytold/artcraft) | Creación dirigida con canvas, escenas y generación asistida | Referencias visuales y adaptadores opcionales de IA; mantener control manual sobre el resultado. |
| [craft-libs](https://github.com/storytold/craft-libs) | Bibliotecas compartidas en un workspace de Rust | Evaluar utilidades comunes y UI; fijar revisiones y dependencias en lugar de seguir main automáticamente. |
| [lightcraft](https://github.com/storytold/lightcraft) | Edición fotográfica no destructiva | Ajustes reversibles, perfiles y revelado posterior. |
| [designcraft](https://github.com/storytold/designcraft) | Diseño de páginas y composición | Artboards, guías, grids y plantillas de composición. |
| [photocraft](https://github.com/storytold/photocraft) | Editor fotográfico en Rust | Capas raster, selección, máscaras y retoque. |
| [texturecraft](https://github.com/storytold/texturecraft) | Pintura de texturas 3D en Rust | Pintura sobre malla, UV y exportación de mapas. |
| [figcraft](https://github.com/storytold/figcraft) | Diseño de interfaces y prototipos; comandos compartidos entre UI, CLI y MCP | Componentes, layout, variantes y un registro único de operaciones. |
| [vectorcraft](https://github.com/storytold/vectorcraft) | Arte vectorial en Rust | Curvas, formas y exportación de iconos. |

**Política de incorporación:** primero tomar ideas de interacción; después seleccionar bibliotecas concretas. No unir todos los repositorios como aplicaciones embebidas: eso duplicaría modelos de documento, renderizadores, historial y dependencias. Registrar para cada incorporación el commit, licencia, atribuciones, dependencias transitivas y responsable de actualización. La revisión de licencias deberá cubrir también Blender, codecs y binarios redistribuidos.

### 4. Experiencia general y personalización

#### 4.1 Espacios de trabajo

| Espacio | Panel central | Paneles auxiliares |
|---|---|---|
| Inicio | Proyectos recientes y plantillas | Estado de Studio, recuperaciones y recursos recientes |
| UI | Canvas con dispositivos simulados | Jerarquía, inspector, componentes y tokens |
| Gráfico | Canvas vectorial y raster | Capas, herramientas, máscaras y paletas |
| Motion y Video | Monitor y timeline | Biblioteca, audio, efectos y curvas |
| 3D | Viewport | Outliner, transformaciones, materiales y modificadores |
| Texturas | Vista 3D y UV | Capas, pinceles y mapas PBR |
| Roblox | Vista previa del envío | Destino, diferencias, validación y cola de recursos |

**Espacio adicional — Animator:** viewport de rigs, dope sheet, curvas, poses y cues; comparte el reloj y documentos temporales con Motion y Video. El espacio Gráfico incorpora composición 2.5D/3D vinculada al editor de escena.

#### 4.2 Comportamiento transversal

- Paneles acoplables, pestañas, división de vistas y presets de distribución por proyecto.
- Temas, escala de interfaz, colores de selección y atajos completamente configurables; preset de navegación parecido a Blender.
- Paleta de comandos, búsqueda de recursos y menú contextual según selección.
- Arrastrar archivos, importación por carpetas, favoritos, etiquetas y colecciones.
- Deshacer/rehacer, guardado automático, recuperación y versiones nombradas.
- Acciones rápidas: «Enviar selección», «Actualizar vinculados», «Exportar lote» y «Abrir destino en Studio» cuando el adaptador lo permita.
- Información visible del recurso: editable, conversión necesaria, subida pendiente, listo, conflicto o error.
- Atajos con detección de conflictos, navegación por teclado, contraste y soporte de métodos de entrada.

El usuario configurará un destino una vez y podrá repetir el envío con un atajo. La primera conexión sí requerirá instalar o habilitar el conector y conceder los permisos correspondientes.

### 5. Interfaces: diseño basado en Figma y especializado para Roblox

#### 5.1 Referencias y estrategia

El objetivo es alcanzar un flujo de diseño con componentes, variables, auto layout y prototipos, añadiendo conocimiento directo de Roblox. La organización [Figma](https://github.com/figma) publica herramientas de integración; sus repositorios no equivalen al código completo del editor comercial.

| Repositorio | Uso propuesto | Forma de incorporación |
|---|---|---|
| [figma/rest-api-spec](https://github.com/figma/rest-api-spec) | Importar estructura y metadatos disponibles mediante API | Generar/evaluar cliente Rust desde OpenAPI; probar autenticación, scopes, paginación y límites. |
| [figma/plugin-typings](https://github.com/figma/plugin-typings) | Contrato tipado del plugin exportador Creativity para Figma | Dependencia de desarrollo TypeScript del conector, fuera del núcleo Rust. |
| [figma/plugin-samples](https://github.com/figma/plugin-samples) | Referencias para selección, variables, vectores y exportación | Adaptar ejemplos concretos tras revisión; no integrar todos los ejemplos. |
| [figma/code-connect](https://github.com/figma/code-connect) | Referencia para asociar componentes visuales con componentes de código | Crear un registro propio de equivalencias Luau; no asumir soporte Roblox incorporado. |
| [storytold/figcraft](https://github.com/storytold/figcraft) | Editor nativo Rust, comandos y documento desacoplado | Evaluar módulos reutilizables y mantener un único modelo de documento. |
| [storytold/designcraft](https://github.com/storytold/designcraft) y [vectorcraft](https://github.com/storytold/vectorcraft) | Composición y geometría vectorial | Compartir canvas, selección y exportadores donde sea viable. |

El uso del servicio de Code Connect requiere las condiciones de acceso de Figma; el registro de componentes de Creativity funcionará por sí mismo. Importar mediante REST no implica poder escribir cualquier modificación de vuelta a Figma: la escritura compatible se ofrecerá mediante el plugin y con alcance explícito.

#### 5.2 Herramientas de autoría

- Canvas infinito, artboards, guías, snapping, rulers, selección múltiple y edición numérica.
- Componentes, instancias, variantes, overrides, slots, propiedades y bibliotecas de equipo futuras.
- Tokens de color, tipografía, espaciado, radios y movimiento; modos claro/oscuro y por tema del juego.
- Auto layout horizontal/vertical, listas, grids, tamaños ajustados al contenido y constraints.
- Prototipos con estados, eventos, transiciones y datos simulados; navegación por teclado, touch y gamepad.
- Simulación de pantallas, safe areas, texto traducido y contenido dinámico.
- Plantillas: HUD, inventario, tienda, barra de vida, selector de personajes y habilidades con cooldown.

#### 5.3 Funciones diferenciadoras propuestas

Estas son propuestas de innovación para Creativity; su exclusividad comercial no se ha verificado. Se medirán por la reducción de trabajo y fidelidad obtenida.

| Función | Experiencia del creador | Implementación y aceptación |
|---|---|---|
| **HUD con estados del juego** | Diseñar viendo escenarios como vida baja, inventario lleno o cooldown activo | Esquema tipado de datos simulados y adaptadores explícitos; variar 20 escenarios sin editar el layout manualmente. |
| **Mapa de fidelidad Roblox** | Colorear cada capa según exporte editable, horneada o con diferencias | Validador por propiedad; todas las pérdidas detectadas aparecen antes del envío. |
| **Diseño conectado a un frame de Studio** | Comparar el diseño y una captura del destino superpuestos | Captura manual o API habilitada; asociar viewport y versión, sin prometer igualdad de render entre motores. |
| **Cambio de tema multiformato** | Un color de rareza actualiza HUD, icono, material y título del trailer | Tokens con dependencias explícitas, preview del impacto y una transacción local reversible. |
| **Ensayo responsive de juego** | Reproducir una batería de resoluciones, idiomas y datos extremos | Informe de desbordes, contraste estimado y navegación; validación final en Studio. |
| **Componente con contrato Luau** | Arrastrar una barra de vida que expone propiedades y eventos claros | Plantilla auditable, separación de presentación/servidor y regeneración sin tocar lógica manual. |

Las vinculaciones de datos no accederán a información privada ni convertirán valores del cliente en autoridad de juego. Daño, compras y recompensas requerirán lógica validada por el servidor.

#### 5.4 Importación y exportación

Figma → selección mediante plugin o archivo accesible por API → documento intermedio de Creativity → informe de equivalencias → componentes Roblox. Guardar ID de origen, versión y overrides locales; una reimportación deberá presentar conflictos en lugar de borrar ajustes locales.

| Elemento | Destino Roblox | Condición |
|---|---|---|
| Pantalla / contenedor | ScreenGui / Frame | Elegir contenedor administrado en StarterGui o destino compatible. |
| Texto / botón | TextLabel / TextButton / ImageButton | Mantener edición; sustituir fuente o rasterizar si se elige fidelidad. |
| Imagen | ImageLabel | Resolver ID de imagen y permisos. |
| Auto layout compatible | UIListLayout / UIGridLayout / UIPadding | Traducir el subconjunto probado; no asumir equivalencia con CSS/Figma completo. |
| Constraints y proporción | UDim2, AnchorPoint, UIAspectRatioConstraint | Validar en varias resoluciones. |
| Bordes y esquinas | UIStroke / UICorner | Avisar limitaciones visuales. |
| Degradado / efecto complejo | UIGradient o imagen horneada | Conservar fuente editable en Creativity. |
| Componente con variante | Jerarquía + configuración de presentación | Mantener ID estable y overrides explícitos. |
| Prototipo | Controlador Luau acotado | Exportar eventos soportados; listar los omitidos. |

La importación desde Studio recuperará jerarquía y propiedades admitidas. Una imagen plana no permitirá reconstruir automáticamente todos los componentes originales.

**Aceptación:** importar una pantalla de prueba, cambiar una variante y actualizarla tres veces sin duplicados; comprobar tres resoluciones y dos idiomas; conservar una edición local ante reimportación; deshacer el último lote en Studio.

### 6. Gráfico, vector, imagen y composición 2.5D/3D inspirada en Spline

#### 6.1 Alcance y repositorios

Se conserva la edición raster/vector de la versión anterior y se amplía con un canvas espacial: combinar imagen, texto, vectores, profundidad y objetos 3D sencillos. El modelado especializado pertenece al punto 8; ambos espacios compartirán escena y materiales.

| Referencia | Uso en Creativity | Límite |
|---|---|---|
| [Spline](https://github.com/splinetool) y [react-spline](https://github.com/splinetool/react-spline) | Referencia para escenas interactivas, estados y control de objetos | El componente React permite mostrar escenas Spline; no es un editor completo ni un motor Rust. |
| [vectorcraft](https://github.com/storytold/vectorcraft) | Curvas, formas y edición vectorial | Evaluar algoritmos y licencias por módulo. |
| [photocraft](https://github.com/storytold/photocraft) y [lightcraft](https://github.com/storytold/lightcraft) | Capas, retoque y ajustes reversibles | Documento gráfico común, sin dos historiales aislados. |
| [artcraft](https://github.com/storytold/artcraft) | Composición dirigida y asistencia opcional | Mantener edición manual y proveedores desacoplados. |

La aplicación utilizará su viewport nativo en wgpu. Una vista web de una escena Spline podría añadirse como integración opcional; no será requisito del editor. Importar .splinecode como geometría editable no se considera resuelto por disponer de react-spline: deberá existir un formato exportable y una ruta permitida, o mantenerse como referencia visual.

#### 6.2 Herramientas

Vector: pluma Bézier, formas, booleanas, contornos, texto sobre curva y alineación. Raster: pinceles, selección, máscaras, recorte, ajustes por capas y gestión de transparencia. Espacial: planos con imágenes, extrusión de formas, bisel básico, cámaras, iluminación de preview, materiales y estados interactivos.

Presets de iconos, decals, banners, miniaturas, nueve segmentos, atlas, emblemas 3D y pantallas de presentación. Mantener originales y operaciones editables; las variantes optimizadas serán derivados regenerables.

#### 6.3 Funciones diferenciadoras propuestas

| Función | Resultado | Verificación |
|---|---|---|
| **Un diseño, cuatro salidas vinculadas** | Un emblema produce icono PNG, decal, prop 3D y animación de presentación | Cambiar la forma fuente invalida solo los derivados afectados. |
| **Profundidad reversible** | Convertir vector en relieve 3D y regresar a editar su curva | El volumen mantiene la referencia al vector; no prometer inversión de cualquier malla. |
| **Laboratorio de estados visuales** | Crear hover, seleccionado, bloqueado y daño sobre el mismo recurso | Exportar estados de UI o clips compatibles; efectos exclusivos del preview se hornean. |
| **Comparador por presupuesto** | Ver versiones móvil, estándar y alta con diferencias de calidad | Mostrar peso, resolución y geometría calculados, separados del FPS medido en Studio. |
| **Atlas con trazabilidad** | Reordenar imágenes de un atlas sin romper consumidores | Actualizar metadatos de rectángulos e IDs vinculados de forma conjunta. |

#### 6.4 Destino Roblox

Una composición saldrá como PNG, spritesheet, conjunto UI, malla o escena compatible, según el perfil. Para objetos en interfaces evaluar ViewportFrame con un subconjunto de apariencia; no asumir que reproduce iluminación y efectos del viewport de Creativity.

Materiales y efectos que Roblox no representa deberán hornearse o simplificarse con preview. Exportar SurfaceGui/BillboardGui será una variante explícita del exportador UI, no una captura plana obligatoria.

**Aceptación:** crear un emblema vectorial, extruirlo, renderizar su icono y colocarlo en una tarjeta UI; cambiar el color y actualizar los derivados y referencias sin reconstruirlos.

### 7. Video, composición y animador nativo de Roblox

#### 7.1 Referencias Adobe y herramientas abiertas

La organización [Adobe](https://github.com/adobe) se utilizará para localizar componentes e integraciones pertinentes. No contiene una licencia general para incorporar Premiere Pro, After Effects o sus motores a Creativity.

| Referencia | Aporte | Decisión |
|---|---|---|
| [Adobe-CEP/Samples](https://github.com/Adobe-CEP/Samples) | Ejemplos de paneles para Premiere y After Effects | Conectores externos opcionales; ejemplos antiguos que requieren validar la versión del host. |
| [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | Formato y API abiertos para edición temporal | Adaptador de cortes, duraciones y referencias; no transporta por sí solo los medios ni todos los efectos. No pertenece a Adobe. |
| [filmcraft](https://github.com/storytold/filmcraft) | Edición no lineal en Rust | Evaluar timeline, media y jobs. |
| [effectcraft](https://github.com/storytold/effectcraft) | Motion graphics y composición | Evaluar curvas y composición. |
| [anicraft](https://github.com/storytold/anicraft) | Animación 2D | Evaluar onion skin, exposición y secuencias. |
| [Eclipse Animator](https://create.roblox.com/store/asset/86116556258301/Eclipse-Animator) | Referencia solicitada de flujo de animación Roblox | La página no devolvió descripción legible en esta revisión; no se atribuyen funciones no verificadas. |
| [eclipse-video](https://github.com/riftkuro/eclipse-video) | Complemento de video de Eclipse Animator | Evaluar intercambio y sincronización, no tratarlo como el código del animador completo. |
| [eclipse-blender](https://github.com/riftkuro/eclipse-blender) | Complemento de Blender para Eclipse Animator | Evaluar intercambio de rigs, cámaras y transformaciones; no hacer Blender obligatorio. |

No se ha confirmado una licencia reutilizable del núcleo de Eclipse ni de todo el código de sus complementos. Diseñar **Creativity Animator** como módulo propio; cualquier compatibilidad con formatos Eclipse deberá documentarse y probarse sobre archivos autorizados. El nombre describe una función de Creativity, sin implicar afiliación con Eclipse.

#### 7.2 Editor de video y composición

Timeline multipista de video, imágenes, textos, audio y escenas; cortes, ripple, trim, velocidad, proxies, transiciones y keyframes; ajustes de color, máscaras, chroma key y composición por nodos en etapas posteriores. Audio con mezcla básica, fades, waveform y sincronización. Cola de exportación con presets y cancelación.

El reloj de proyecto usará tiempos racionales y framerate explícito. Distinguir posición temporal del clip, tiempo de fuente y muestras de audio; normalizar media de framerate variable para evitar deriva. Un cambio de FPS no desplazará silenciosamente marcadores de juego.

#### 7.3 Creativity Animator: requisito nativo

**El usuario animará dentro de Creativity.** Viewport, timeline, posing, curvas, clips, guardado y evaluación temporal vivirán en la aplicación Rust. Studio recibirá rigs, datos y animaciones mediante el conector. Eclipse, Blender y Studio no serán necesarios para editar un rig ya importado y con recursos disponibles localmente.

| Capacidad | Primera entrega del animador | Ampliación |
|---|---|---|
| Rigs | Importar R6/R15 y rigs Motor6D válidos; jerarquía y pose base | Bones y mallas skinned; rigs personalizados con validación |
| Posing | Gizmos locales/globales, FK, espejo y poses guardadas | IK, objetivos, restricciones y bloqueo de pies |
| Tiempo | Keyframes, copy/paste, escala temporal, loop y marcadores | Capas aditivas, mezclas, clips no destructivos y retargeting |
| Curvas | Easing, tangentes y vista por canales | Bake adaptativo con tolerancias de error |
| Escena | Props, cámaras y referencias de imagen/video | Cinemáticas multirig, focos y pistas de VFX compatibles |
| Revisión | Scrubbing, ghost poses y trayectoria de articulaciones | Diagnóstico de contactos, penetración aproximada y deslizamiento |
| Exportación | Datos compatibles para preview/publicación en Studio | Paquete de cinemática y controladores específicos |

#### 7.4 Modelo y traducción de animación

RigDocument almacenará IDs de articulación, padre, Part0/Part1, C0/C1 cuando corresponda, pose de reposo, unidades y ejes. AnimationDocument contendrá clips, canales, keys, tangentes, marcadores y versión del rig. La evaluación utilizará cuaterniones para orientación y ofrecerá edición Euler sin perder continuidad.

Para Motor6D, verificar la transformación local con fixtures y la relación entre Part0, Part1, C0, C1 y Transform. Para Bones, conservar jerarquía y bind pose. Las equivalencias se probarán con rigs asimétricos: una apariencia correcta en una pose neutra no basta.

IK, restricciones y capas se resolverán en Creativity; se hornearán a canales compatibles si Roblox no recibe esos controladores. Un exportador de KeyframeSequence o CurveAnimation deberá validar sus restricciones específicas. Publicar una animación, guardar datos editables y obtener un identificador temporal de preview son operaciones diferentes [R10].

Cámaras, UI, props, audio y VFX no caben automáticamente en un asset de animación de personaje. El exportador separará animación de rig y secuencia de escena, con controlador Luau explícito. Definir root motion como in-place o movimiento controlado del modelo; no asumir que un asset traslada por sí solo la autoridad del personaje.

#### 7.5 Flujo completo

1. Seleccionar y enviar un rig desde Studio, o importar uno compatible.
2. Validar articulaciones, escala, recursos accesibles y pose base.
3. Animar localmente en Creativity con audio/video de referencia opcional.
4. Comparar poses clave en el viewport propio y en un rig de preview de Studio.
5. Hornear restricciones y mostrar diferencias de exportación.
6. Enviar secuencia editable para revisión; publicar mediante la ruta soportada y permisos del propietario. Si requiere una acción en Studio, mostrarla como paso explícito.
7. Registrar el AnimationId publicado y las versiones del rig/clip. Actualizar únicamente vínculos administrados.

El preview utilizará un clon o contexto separado y restaurará el estado al terminar. Evitar competir con Animator por Motor6D.Transform; negociar un modo de reproducción de prueba y no modificar el rig de gameplay activo.

#### 7.6 Funciones diferenciadoras propuestas

- **Una actuación, dos entregables:** producir animación para el juego y trailer desde la misma toma, con cámaras y edición independientes.
- **Marcadores de habilidad vinculados:** al retimar un ataque, desplazar los cues visuales y sonoros asociados a contacto, preparación y recuperación. Los marcadores visuales no otorgarán daño desde el cliente.
- **Comparación de movimiento:** señalar articulaciones donde el bake exportado supera una tolerancia respecto a la pose fuente y permitir aumentar muestreo solo allí.
- **Tomas ramificadas:** mantener variantes de una habilidad en distintos rigs y seleccionar qué cambios de timing comparten.
- **Rastro de dependencias temporal:** mostrar qué títulos, clips, UI y efectos se afectan al mover un evento.

#### 7.7 Salidas y aceptación

| Salida | Destino | Requisito |
|---|---|---|
| MP4 / secuencia | Trailer | Render y codecs configurados |
| VideoFrame | Video en Roblox | Elegibilidad, carga y permisos [R4] |
| Atlas + metadatos | Animación 2D | Presupuesto de textura y reproductor acotado |
| Clip de rig | Animator | Ruta de publicación validada y rig compatible |
| Secuencia de cámara/UI/VFX | Controlador Luau | Propiedades soportadas y contexto de ejecución definido |
| OTIO | Intercambio editorial | Medios enlazados y reporte de efectos no traducidos |

**Aceptación del animador:** crear en Creativity un clip R15 de cinco segundos, guardar/reabrir sin Studio, exportar y comparar diez instantes en Studio con tolerancias fijadas; verificar loop, prioridad y marcadores. Una secuencia con cámara y audio deberá mantenerse sincronizada al cambiar la duración de un clip. El editor de video conservará además la prueba de 30 segundos de imágenes, texto y audio.

### 8. Escena 3D, modelado y texturas: Unity y UnrealSharp como referencias

#### 8.1 Repositorios y límites de adopción

| Referencia | Uso previsto | Encaje real |
|---|---|---|
| [Unity Technologies](https://github.com/Unity-Technologies) | Organización de escenas, assets y herramientas de producción | Seleccionar proyectos concretos; no supone acceso reutilizable a todo Unity. |
| [Unity glTFast](https://github.com/Unity-Technologies/com.unity.cloud.gltfast) | Intercambio glTF con proyectos Unity | Útil en conector Unity opcional; no es una crate Rust para el renderer propio. |
| [Advanced Animation Rigging](https://github.com/Unity-Technologies/animation-rigging-advanced-character-interaction) | Referencia de interacción entre personaje y props | Validar ejemplos y conceptos; no ejecutar constraints Unity dentro de Roblox. |
| [UnrealSharp](https://github.com/UnrealSharp/UnrealSharp) | Posible conector C# en Unreal Engine | Es un plugin de C# para Unreal, no Unreal Engine ni una biblioteca Rust de modelado. |
| [adobe/lagrange](https://github.com/adobe/lagrange) | Evaluar procesamiento geométrico | Candidato opcional mediante frontera nativa/proceso; medir costo de integración. |
| [Blender](https://github.com/blender/blender), [texturecraft](https://github.com/storytold/texturecraft) | Modelado, UV, pintura y referencia de interacción | Mantener edición básica nativa y usar intercambio para operaciones externas. |

La arquitectura de producción seguirá siendo Rust + wgpu. Los adaptadores Unity/Unreal serán opcionales y vendrán después del circuito Roblox. No exigir instalar ninguno de esos motores para usar Creativity.

#### 8.2 Escena y modelado

- Outliner, entidades con componentes tipados, colecciones, prefabs y variantes con overrides.
- Primitivas, selección de vértices/aristas/caras, extrusión, bisel, espejo, snapping y pivotes.
- Modificadores no destructivos progresivos; conservar la malla fuente y aplicar operaciones al exportar.
- UV, normales, triangulación, LOD, grupos de materiales y colisiones simplificadas.
- Asset browser, referencias entre escenas, reimportación controlada y visualización de recursos faltantes.
- Rigs y preview temporal compartidos con Creativity Animator; no desarrollar un segundo evaluador de animación.

#### 8.3 Texturizado

Pinceles en UV y sobre superficie, máscaras, capas, stencils y simetría; color, metalness, roughness y normales; horneado de mapas y atlas. Previsualización PBR con iluminación configurable, diferenciada del resultado medido en Studio.

Exportar mapas compatibles con SurfaceAppearance; transformar packing de canales cuando el origen lo requiera. Los materiales procedurales se hornean y las propiedades no traducibles aparecen en el reporte. Preservar color lineal frente a sRGB, orientación de normales y tratamiento de alpha.

#### 8.4 Funciones diferenciadoras propuestas

| Función | Beneficio | Criterio |
|---|---|---|
| **Contrato de asset Roblox** | Cada prop define pivote, colisión, presupuesto, sockets y perfil de destino | Una reimportación detecta incumplimientos antes de sobrescribirlo. |
| **Variantes por dispositivo** | Una fuente genera versiones móvil/estándar/alta | Medir memoria y geometría; rendimiento final validado en juego. |
| **Material con impacto visible** | Mostrar qué objetos, miniaturas y secuencias cambiarán al editar una textura | DAG de dependencias, preview y actualización selectiva. |
| **Montaje por intención** | Marcar mano, agarre, suelo o punto de efecto y reutilizar el contrato al animar | Correspondencia de sockets validada, con corrección manual. |
| **Diagnóstico de exportación localizado** | Seleccionar exactamente caras, UV o articulaciones problemáticas | Cada advertencia enlaza al elemento editable y a una corrección reversible. |

#### 8.5 Validación y aceptación

Validar unidades/studs, ejes, escala negativa, pivotes, UV, degenerados, normales, mapas y requisitos del perfil Roblox. Ninguna conversión de shaders Unity/Unreal ni de lógica C#/Blueprint será universal.

**Aceptación:** importar un prop de varias piezas, corregir su material, crear una variante móvil y enviarlo; reimportar una malla actualizada sin perder sockets/overrides compatibles. Probar sujeción del prop en una animación y documentar las diferencias visuales en Studio.

### 9. Interoperabilidad, ONNX y arquitectura modular

#### 9.1 Formatos creativos

| Formato o vía | Función | Condiciones |
|---|---|---|
| PNG / JPEG / SVG | Gráfico y UI | SVG por subconjunto; rasterizar lo no representable. |
| glTF / GLB / OBJ | Escena y geometría | Matriz por adaptador; OBJ sin equivalencia completa de rig/PBR. |
| FBX / .blend | Intercambio avanzado | Conversor evaluado o aplicación externa; no asumir parser completo. |
| MP4 / MOV / audio | Media | Codecs y requisitos de Roblox verificados por perfil. |
| OTIO | Cortes y referencias editoriales | No incluye automáticamente media ni efectos propietarios. |
| .rbxm / .rbxmx | Subconjunto de instancias | Evaluar rbx-dom; compatibilidad y carga se prueban por separado. |
| Figma API / plugin | Diseño estructurado | Tokens, permisos y equivalencias documentadas; .fig binario no prometido. |
| Escena Spline | Referencia o intercambio admitido | .splinecode no se declara un formato editable universal. |
| Datos de animación Creativity | Clips, rigs, cues y curvas | Esquema propio versionado y exportador Roblox. |
| Formatos Eclipse | Compatibilidad opcional | Pendiente de especificación, muestras autorizadas y derechos de reutilización. |
| JSON / carpeta observada | Proyectos y automatización | IDs, versiones, hashes y conflictos. |
| PSD / AEP / PRPROJ | Fuera del soporte completo inicial | Importar derivados o utilizar un adaptador explícito. |

#### 9.2 ONNX: modelos de asistencia local

[onnx/onnx](https://github.com/onnx/onnx) define un estándar de representación de modelos de aprendizaje automático. No es un formato de proyecto creativo ni proporciona por sí solo un motor de inferencia, pesos entrenados o un generador de imágenes.

Evaluar [ONNX Runtime](https://onnxruntime.ai/docs/) como backend separado, mediante su API C y una capa Rust auditada, o un proceso de inferencia aislado. Registrar versión del runtime, opset, operadores, dispositivo y memoria requerida. El CPU será una opción de respaldo únicamente para los modelos cuyo costo lo permita.

| Función candidata | Entrada / salida | Condición para incorporarla |
|---|---|---|
| Segmentación | Imagen → máscara editable | Modelo autorizado, benchmark y refinado manual |
| Búsqueda visual | Asset → embedding | Índice local; conservar nombres y búsqueda convencional |
| Pose de referencia | Video → articulaciones estimadas | Retargeting y corrección manual; no convertirlo en animación final garantizada |
| Mejora de resolución | Imagen → derivado | Comparación visual y memoria acotada |
| Sugerencia de regiones UI | Imagen → cajas propuestas | El usuario confirma semántica y componentes |

Cada paquete de modelo incluirá checksum, licencia, origen, pre/postprocesamiento y esquema de entrada/salida. No descargar modelos ni ejecutarlos al abrir un proyecto sin que hayan sido habilitados. La inferencia no modificará el documento hasta presentar un resultado aplicable mediante comandos reversibles.

**Innovación propuesta: asistencia con trazabilidad.** Una sugerencia guardará qué recurso, modelo y parámetros la originaron; podrá compararse con la versión manual, rechazarse o convertirse en una variante. Los resultados aceptados conservarán sus dependencias cuando sea posible. La IA local será opcional; no se promete que todos los modelos funcionen offline o en cualquier GPU.

#### 9.3 Cosmos SDK: referencia de modularidad, no dependencia creativa

[cosmos/cosmos-sdk](https://github.com/cosmos/cosmos-sdk) es un SDK para construir blockchains, con módulos, estado y permisos. No convierte imágenes, no ejecuta ONNX y no sincroniza Roblox Studio.

Tomar como referencia conceptual contratos de módulos, comandos, eventos, migraciones y permisos. Implementarlos con el núcleo Rust de Creativity sin incorporar consenso, tokens ni una blockchain al flujo local.

Si en el futuro aparece un requisito explícito de registro distribuido, evaluarlo como servicio independiente con un caso de uso, costo y alternativa convencional. Un historial de versiones, hashes o firma de paquetes no necesita Cosmos SDK. **Decisión actual: referencia arquitectónica; fuera de dependencias y MVP.**

#### 9.4 Herramientas auxiliares y responsabilidades

| Repositorio | Uso | Decisión |
|---|---|---|
| [cli/cli](https://github.com/cli/cli) | Releases, issues y automatización de GitHub del proyecto | Herramienta de desarrollo; no necesaria para crear arte. |
| [roblox-ts/roblox-ts](https://github.com/roblox-ts/roblox-ts) | Compilar TypeScript a Luau | Opción para conectores o código generado; Rust sigue siendo el motor y Luau la salida Roblox. |
| [rojo-rbx/rojo](https://github.com/rojo-rbx/rojo) | Integrar archivos y modelos con Studio | Adaptador opcional; no dos escritores sobre la misma jerarquía. |
| [rojo-rbx/rbx-dom](https://github.com/rojo-rbx/rbx-dom) | Tipos y serialización de instancias en Rust | Candidato prioritario para rbx_types, rbx_xml y rbx_binary; validar versión y licencias. |
| [vinegarhq/vinegar](https://github.com/vinegarhq/vinegar) | Ruta comunitaria de Studio en Linux | Investigación posterior; no cambia Windows como plataforma inicial ni garantiza soporte oficial Linux. |

Al utilizar Rojo, elegir por subárbol si escribe Rojo o Creativity Bridge. Emitir archivos para Rojo en su alcance y usar el puente para preview/selección o subárboles distintos. Distinguir cambios manuales, versiones de los archivos y ACK de Studio.

#### 9.5 Contrato de cada adaptador

Todo adaptador declarará versión, importación/exportación admitida, licencias, instalación necesaria, pérdidas conocidas, propiedad de los datos y posibilidad de escritura. Implementará inspect, validate, preview, execute y report; una función no disponible devolverá un estado explícito, nunca un éxito vacío.

**Aceptación:** un paquete con UI, imagen, prop y clip produce un reporte por recurso; exportar dos veces sin cambios reutiliza derivados; al cambiar una textura solo se recalculan sus dependencias. El adaptador ONNX deberá ejecutarse sobre un modelo de prueba validado y conservar el flujo manual cuando se desactive.


### 10. Arquitectura propuesta en Rust

#### 10.1 Componentes

```mermaid
flowchart TD
    UI["Interfaz y espacios de trabajo"] --> CMD["Comandos y documentos"]
    CLI["CLI y servidor MCP"] --> CMD
    CMD --> MOD["Editores 2D, video y 3D"]
    CMD --> JOB["Trabajos, caché y exportadores"]
    CMD --> SYNC["Planificador de sincronización"]
    JOB --> SYNC
    SYNC --> PLG["Plugin Luau de Studio"]
    SYNC --> MCP["Cliente MCP para Studio"]
    SYNC --> CLOUD["Adaptador de assets de Roblox"]
```

Los conectores compartirán el planificador y las identidades. Una sesión tendrá un único escritor activo por destino para que plugin y MCP no apliquen el mismo cambio simultáneamente.

#### 10.2 Stack candidato

| Capa | Elección propuesta | Validación antes de adoptarla |
|---|---|---|
| Lenguaje | Rust estable con toolchain fijado | Compatibilidad con dependencias y builds reproducibles. |
| Interfaz | egui/eframe | Probar docking, texto, DPI, IME, accesibilidad y canvas grande [R7]. |
| GPU | wgpu | Probar dispositivo, memoria, recuperación y convivencia con UI [R8]. |
| Comandos y modelos | Crates propios + serialización tipada | Núcleo independiente de la UI y de Roblox. |
| Concurrencia | Runtime asíncrono y pool de CPU | Separar I/O de renders y no bloquear el hilo de interfaz. |
| Almacenamiento | JSON versionado, blobs y catálogo SQLite | Escrituras atómicas, migraciones y recuperación. |
| Video | Backend de codecs como proceso externo | Evaluar FFmpeg u otra opción, distribución, licencias y aceleración. |
| Conectividad | HTTP local y cliente Open Cloud | Autenticación, reconexión, límites y observabilidad. |
| Extensiones | RPC por proceso; WASM evaluado después | Contratos versionados, aislamiento y límites de recursos. |

Estas son decisiones de diseño sujetas al prototipo, no afirmaciones de rendimiento ya medido. No fijar números de versión de bibliotecas hasta confirmar una combinación que compile y pase pruebas.

#### 10.3 Organización propuesta del workspace

| Carpeta / crate | Responsabilidad |
|---|---|
| apps/desktop | Ventana, workspaces y composición de módulos |
| apps/cli | Comandos sin interfaz y automatización |
| crates/core | IDs, tipos compartidos y errores |
| crates/document | Modelo, migraciones e historial |
| crates/commands | Registro, validación y ejecución |
| crates/render | Recursos GPU, canvas y viewport |
| crates/assets | Recursos, hashes y dependencias |
| crates/jobs | Cola, cancelación y progreso |
| crates/ui-editor | Diseño de interfaces |
| crates/graphics | Vector y raster |
| crates/timeline | Video, audio y animación |
| crates/scene | Escena 3D y operaciones de modelado |
| crates/materials | UV, pintura y mapas |
| crates/animation | Rigs, evaluación temporal, FK/IK, curvas y bake |
| crates/compatibility | Matrices de capacidades y pérdidas por destino |
| crates/inference | Modelos ONNX, ejecución opcional y resultados trazables |
| integrations/figma | Plugin TypeScript y adaptador REST |
| integrations/rojo | Escritura por subárbol y exportación de archivos |
| integrations/editorial | Adaptador OTIO y conectores Adobe opcionales |
| integrations/unity-unreal | Intercambio futuro, separado del núcleo |
| crates/export | Perfiles y conversiones |
| crates/roblox | Mapeo de tipos y validadores |
| crates/sync | Revisiones, patches y conflictos |
| crates/mcp | Servidor de Creativity y adaptador cliente |
| integrations/roblox-plugin | Código Luau, panel y pruebas en Studio |
| integrations/blender | Conector opcional y scripts de intercambio |
| schemas y fixtures | Contratos y proyectos de prueba |

Dependencias en una dirección: los editores dependen de core y document; core no depende de los editores. El backend de exportación y los comandos deben ejecutarse sin abrir una ventana.

#### 10.4 Extensiones arquitectónicas de la versión 1.1

El documento intermedio conservará identidad de origen Figma, objetos espaciales, rigs y clips sin hacer que cada conector defina un formato central distinto. Compartir un evaluador de animación entre timeline y 3D, y un grafo de dependencias entre tokens, imágenes, materiales y renders. Los procesos de codecs, inferencia y aplicaciones externas usarán trabajos cancelables con presupuesto de recursos.

La incorporación de TypeScript en Figma/roblox-ts, C# en conectores Unity/Unreal o Python en intercambio Blender no convierte el núcleo en una mezcla de motores: son adaptadores opcionales con contratos. Cosmos no añade procesos ni servicios en esta arquitectura.

### 11. Documento y persistencia

Durante edición, el proyecto será una carpeta con manifiesto, documentos y recursos. Un archivo empaquetado .creativity será una exportación portable del proyecto; no reescribir un archivo comprimido completo en cada autosave.

Campos esenciales: schema_version, project_id, document_id, node_id, asset_id, revision, source_hash, dependencies y export_profiles. Usar IDs estables que sobrevivan a cambios de nombre.

Separar:

- **Originales:** imágenes, video y modelos importados.
- **Documentos:** UI, escenas, materiales y timelines editables.
- **Derivados:** proxies, miniaturas, texturas horneadas y renders.
- **Vínculos:** universo/place de destino, instancia administrada, asset remoto y versión.
- **Operaciones:** trabajos pendientes, errores, reintentos y recibos.

Los derivados se regenerarán por hash; las credenciales permanecerán en el almacén seguro del sistema operativo. Migraciones con copia previa, guardado atómico y journal para recuperar operaciones interrumpidas. Limitar tamaños y rutas al abrir proyectos empaquetados.

### 12. Integración con Roblox Studio

#### 12.1 Tres vías complementarias

| Vía | Responsabilidad | Alcance |
|---|---|---|
| Plugin Creativity Bridge en Luau | Sincronizar instancias, propiedades, selección e historial | Ruta determinista de edición, con panel visible en Studio. |
| Cliente del MCP oficial de Studio | Automatización y herramientas expuestas por Studio | Adaptador opcional con negociación de capacidades [R5]. |
| Open Cloud o carga asistida | Subir recursos y consultar operaciones | Según tipo de asset, permisos y capacidades vigentes [R3]. |

El plugin puede comunicarse con servicios locales mediante HttpService, sujeto a permisos [R1]. Diseño inicial: Rust escucha exclusivamente en loopback; el plugin inicia solicitudes HTTP para recoger patches y enviar resultados. No asumir WebSockets disponibles ni que Rust pueda modificar el DataModel directamente.

El servidor MCP de Studio documentado usa un proceso local con transporte stdio [R5]. Creativity implementará su cliente respetando ese mecanismo; no confundirá ese transporte con el canal HTTP propio del plugin.

#### 12.2 Primera conexión

1. Instalar Creativity y abrir un proyecto.
2. Instalar/habilitar el plugin y elegir «Conectar» desde Studio.
3. Emparejar con un código temporal; emitir un token de sesión y rotarlo al desconectar.
4. Negociar versión de protocolo, funciones y tamaño máximo de lote.
5. Seleccionar sesión, place y carpeta o contenedor de destino. Para places locales usar identidad de sesión, sin exigir un placeId publicado.
6. Probar lectura y creación de un objeto temporal; retirarlo después.
7. Mostrar conectado, desconectado, solo lectura o permisos pendientes.

Las sesiones de Studio abiertas se mostrarán por separado. Nunca enviar al primer proceso encontrado sin verificar el destino activo.

#### 12.3 Estados y alcance de sincronización

Estados: desconectado → emparejado → listo → validando → preparando recursos → aplicando → confirmado. Salidas excepcionales: conflicto, fallo recuperable o intervención requerida.

| Contenido | V1 | Posterior |
|---|---|---|
| Jerarquías y propiedades UI admitidas | Envío incremental | Lectura y reconciliación bidireccional |
| Imágenes y mapas | Carga y asignación de referencias | Deduplificación y publicación por lotes |
| Mallas | Importación y actualización controlada | Mayor automatización según APIs disponibles |
| Scripts | Plantillas explícitas en destinos propios | Edición especializada con permisos y revisión |
| Cambios hechos en Studio | Detección de divergencia | Importación de propiedades admitidas |
| Juego completo | Fuera del alcance | No prometer round-trip universal |

#### 12.4 Contrato de cambios propuesto

```json
{
  "protocol_version": 1,
  "project_id": "project-example",
  "session_id": "studio-session-example",
  "batch_id": "batch-unique-example",
  "base_revision": 12,
  "target_revision": 13,
  "operations": [
    {
      "op": "set_property",
      "node_id": "health-label-example",
      "property": "Text",
      "value": { "type": "string", "value": "100 / 100" }
    }
  ]
}
```

Es un protocolo de Creativity por implementar, no una API existente de Roblox. Operaciones previstas: crear, cambiar propiedad, reubicar y eliminar dentro del contenedor administrado. Valores tipados para Color3, UDim2, CFrame, enums y referencias; nunca convertir texto recibido en código ejecutable.

Requisitos del receptor:

- Lista permitida de clases y propiedades; validar tipos y jerarquía antes de mutar.
- Identidad mediante atributos de proyecto/nodo y un registro; detectar IDs duplicados tras clonar objetos.
- Revisión base para rechazar patches obsoletos e identificador de lote para evitar aplicar reintentos dos veces.
- ACK con revisión confirmada y errores por operación; no asumir éxito por haber enviado una solicitud.
- Agrupar cambios en el historial de Studio con ChangeHistoryService [R6].
- No considerar el historial una transacción distribuida: guardar valores previos y aplicar compensaciones si ocurre un fallo parcial.
- Publicar la nueva revisión únicamente después de confirmar el lote completo.
- Pausar por defecto durante Play para evitar modificar accidentalmente una copia de ejecución.

#### 12.5 Conflictos y recuperación

Comparar la última base confirmada, el documento local y el estado actual de Studio. Si ambos cambiaron la misma propiedad, presentar «conservar Creativity», «conservar Studio» o «duplicar como variante». Los cambios fuera del subconjunto representable quedarán señalados.

Mantener journal de lotes y un identificador de origen para evitar bucles de sincronización. Si Studio se desconecta, preservar la cola y renegociar la base al volver. Si el usuario deshace en Studio, marcar divergencia y no reenviar automáticamente la operación deshecha.

#### 12.6 Assets y publicación

Exportar → validar → calcular hash → resolver permiso/propietario → subir → consultar operación → verificar disponibilidad → asignar ID → confirmar vínculo.

La clave de caché incluirá hash, tipo de asset, propietario y perfil; un archivo idéntico bajo otro propietario no garantiza acceso. Conservar distinción entre ID de decal e ID de imagen cuando corresponda. Los tipos sin actualización de contenido usarán un asset nuevo y actualizarán referencias controladas.

El botón «Enviar a Studio» modificará el documento abierto; no publicará automáticamente una nueva versión del juego. La publicación de assets y la publicación del place serán acciones diferenciadas.

#### 12.7 Animaciones, rigs y convivencia con Rojo

Negociar capacidades para importar el rig seleccionado, enviar poses a un clon de preview, instalar secuencias editables y consultar el resultado de publicación. Versionar la huella estructural del rig y rechazar clips incompatibles. El paquete distingue AnimationId publicado, datos editables locales y referencias temporales de prueba.

Rojo, MCP y Creativity Bridge compartirán un registro de ownership por subárbol; seleccionar una única ruta de mutación por lote. Un proyecto gestionado por Rojo recibirá los archivos generados en su ruta configurada; el puente no sobrescribirá esos mismos objetos en paralelo.

### 13. MCP y automatización

Creativity ofrecerá su propio servidor MCP para que clientes externos utilicen operaciones del editor. Además podrá actuar como cliente del MCP de Studio. Ninguno de esos papeles exige incorporar un modelo de IA dentro de la aplicación.

| Herramienta propuesta | Función | Control |
|---|---|---|
| project.inspect | Leer estructura y capacidades | Solo lectura |
| assets.search | Buscar recursos del proyecto | Alcance del proyecto |
| document.apply_commands | Ejecutar comandos tipados | Validación y undo |
| export.preview | Calcular conversiones y advertencias | Sin publicación |
| export.run | Producir archivos | Carpetas autorizadas |
| roblox.diff | Ver diferencias de un destino | Solo lectura |
| roblox.apply | Aplicar un lote validado | Permiso de sesión y destino |
| animation.inspect / animation.sample | Inspeccionar rig y pose en un tiempo | Solo lectura |
| animation.apply / animation.bake | Editar clips y hornear restricciones | Validación, undo y límites de duración |
| compatibility.report | Explicar pérdidas de exportación | Solo lectura |
| jobs.status / jobs.cancel | Consultar o cancelar trabajos | Identidad del trabajo |

La UI, CLI y MCP usarán los mismos manejadores; no implementar tres lógicas diferentes. Registrar autor, comando, parámetros filtrados y resultado. Macros grabables con parámetros, versiones y pausa ante conflictos.

Separar permisos de lectura, edición local, exportación, subida de assets y publicación. Si se habilita ejecución de Luau mediante Studio, tendrá un permiso específico y no será el mecanismo genérico de cada patch. Respetar carpetas y scopes configurados en Studio MCP [R9].

### 14. Rendimiento: objetivos medibles

Son objetivos de ingeniería. **Medido el 3 de diciembre de 2026** (i5-1335U, 16 GB, Intel UHD, compilación release, sin Studio): 1.000 nodos, fotograma p95 6,9 ms y p99 9,0 ms; comando p95 16,8 ms; abrir proyecto 72 ms; 100 propiedades por HTTP p95 43,6 ms (falta el ACK real de Studio); exportar vídeo con la ventana interactiva y cancelable. Equipo de referencia propuesto: Windows, SSD, 16 GB RAM, GPU compatible con el backend elegido; registrar modelo exacto y resolución antes de medir.

| Escenario | Objetivo inicial | Cómo medir |
|---|---|---|
| Canvas UI con 1.000 nodos simples | 60 FPS durante navegación habitual | Tiempo de frame p95 y p99 en fixture fijo |
| Comando sencillo | Respuesta visible p95 menor a 100 ms | Desde entrada hasta actualización del canvas |
| Patch de hasta 100 propiedades sin assets | ACK p95 menor a 1 s | Plugin conectado, red local y Studio en edición |
| Abrir proyecto pequeño de prueba | Menos de 3 s tras inicio | Definir cantidad de documentos y assets del fixture |
| Exportación larga | UI permanece interactiva | Navegar y cancelar mientras renderiza |

Implementar invalidación por cambios, carga diferida, listas virtualizadas, miniaturas y proxies, límites de memoria y priorización de tareas visibles. Agrupar cambios frecuentes con debounce configurable; no subir una textura completa por cada trazo.

«Inmediato» describirá la respuesta local y la preparación incremental. La moderación, la cola de Roblox, la red y el render de grandes archivos tendrán progreso visible y no un tiempo garantizado.

### 15. Escalabilidad y extensiones

Primero un monolito modular distribuido como aplicación; añadir servicios remotos solo ante una necesidad demostrada. El esquema de documento y la API de comandos serán la frontera estable.

SDK posterior con registro de comandos, herramientas, paneles, importadores y exportadores. Priorizar extensiones fuera de proceso con RPC versionado; no exponer una ABI Rust dinámica como contrato estable. Evaluar WASM para extensiones de cálculo acotado.

Evolución posible: conector Blender más completo, exportadores para otros motores, render distribuido, biblioteca de equipo, comentarios y control de versiones compartido. La colaboración simultánea llegará tras resolver correctamente IDs, revisiones y conflictos locales; no introducir CRDT en todos los documentos desde el MVP.

### 16. Hoja de ruta con puertas de aceptación

Estimaciones orientativas para un equipo pequeño experimentado, con revisión tras Fase 0. No son plazos garantizados ni deben sumarse como si todas las áreas avanzaran en paralelo. Una persona necesitará reducir el alcance y ampliar los tiempos.

| Fase | Duración orientativa | Entregable | Puerta para avanzar |
|---|---|---|---|
| 0 — Viabilidad | 2–3 semanas | Prototipo Rust + canvas + puente HTTP + pruebas MCP y carga | Crear/actualizar/deshacer una UI en Studio y subir una imagen con la ruta seleccionada. ⏳ Falta Studio real |
| ~~1 — Núcleo~~ | ~~3–5 semanas~~ | ~~Proyecto, comandos, historial, jobs y shell~~ | ~~Guardar/reabrir y recuperar una edición interrumpida.~~ ✅ |
| 2 — MVP de UI | 5–8 semanas | Editor UI, imágenes y plugin funcional | HUD completo sincronizado sin duplicados, con conflictos y undo. ⏳ Falta Studio real |
| ~~3 — Gráficos~~ | ~~4–7 semanas~~ | ~~Vector básico, raster, plantillas y exportación por lotes~~ | ~~Cambiar un icono y actualizar sus referencias con trazabilidad.~~ ✅ |
| 4 — Pipeline 3D | 6–10 semanas | Importación, transformaciones, materiales y exportación | Prop texturizado verificado en Studio; fallback de importación documentado. |
| 5 — Motion y Video | 6–10 semanas | Timeline de imágenes/video/audio, reloj compartido y render | Pieza de prueba exportada con sincronía y cancelación correctas. |
| 5A — Animator nativo | 6–12+ semanas adicionales | Rigs Motor6D, FK, curvas, clips y exportación Roblox | Clip R15 creado offline y comparado en diez instantes en Studio. |
| 5B — Animator avanzado | Por prototipos | Bones, IK, retargeting, capas y secuencias multirig | Bake dentro de tolerancias, marcadores estables y rigs incompatibles detectados. |
| 6 — Texturas y modelado | 8–16+ semanas | Pintura por capas, UV y operaciones de malla | Editar textura y actualizar material sin perder la escena. ✅ Local (falta Studio) |
| 7 — Extensiones y automatización | Incremental | SDK, MCP de edición completo y macros | Extensión de ejemplo compatible con versiones y permisos. ✅ |
| 8 — Colaboración y madurez | Según uso real | Equipos, optimización y más destinos | Pruebas de carga, recuperación y migraciones de versiones reales. ✅ |

MCP básico de inspección se puede introducir en Fase 1; el adaptador de Studio se valida en Fase 0. La Fase 7 amplía capacidades, no posterga toda automatización hasta el final.

#### Estado de validación (3 de diciembre de 2026)

Detalle y pruebas en `docs/validacion-fases-0-3.md` del proyecto.

- **Fase 1 — cerrada.** Con la ventana real: dos cambios sin guardar, proceso terminado a la fuerza, al reabrir «Recuperar» devuelve los dos. Proyectos dañados se rechazan sin cerrar la app.
- **Fase 3 — cerrada.** Cambiar un icono actualiza las imágenes que lo usan y deja la traza (prueba de integración con archivos reales, `crates/graphics/tests/phase3.rs`); gráficos y PNG también desde la CLI compilada.
- **Fase 0 — abierta.** Todo lo local funciona (canvas, puente HTTP, MCP propio, carga de 100 propiedades). Falta: crear/actualizar/deshacer en Studio real, subir una imagen por Open Cloud con tu cuenta. El cliente del MCP oficial de Studio ya está hecho (`creativity-cli studio-mcp`), pendiente de probar contra Studio.
- **Fase 2 — abierta.** Sincronización, conflictos, undo y reintentos sin duplicados probados contra el plugin real en Luau, pero sin Studio. Falta el HUD completo en Studio real.

#### Estado de las fases 6, 7 y 8 (5 de diciembre de 2026)

- **Fase 6.** Textura vinculada a un gráfico: editar el gráfico la marca desfasada y actualizarla cambia solo el material, en un paso de deshacer, sin tocar el resto de la escena (`crates/scene/tests/phase6.rs`). Pintura sobre el modelo por UV y extrusión de caras que no modifica el archivo original. Falta verla en Studio.
- **Fase 7 — cerrada.** La extensión de ejemplo solo actúa con permiso, el permiso de solo lectura rechaza cambios y una versión o un programa nuevos piden permiso otra vez (`crates/mcp/tests/extensions.rs`). Macros grabables desde la ventana, con parámetros, versiones y parada ante conflictos.
- **Fase 8 — cerrada.** Migraciones desde proyectos reales del esquema 1, recuperación tras un corte a mitad de guardado y un proyecto de unas 13 000 piezas que abre en menos de 3 s (`crates/session/tests/phase8.rs`).
- **Instalador** propio en `apps/installer` (decisiones en ADR-0009).

#### Prioridades añadidas en la versión 1.1

Fase 0: probar importación de una selección Figma, serialización con rbx-dom y pose Motor6D de referencia. Fase 2: mapa de fidelidad y componentes con contratos. Fase 3: canvas espacial y derivados vinculados básicos. Fase 4: contratos de assets y rig document. Fases 5/5A: un único reloj para video y animación nativa. Después: ONNX opt-in, conectores Adobe/Unity/Unreal y automatización avanzada.

El Animator es un entregable obligatorio del producto, no un complemento externo opcional; su entrega posterior al MVP de UI ordena la implementación. Las estimaciones anteriores de video no incluían el animador de personajes completo. La composición 3D del punto 6 depende del viewport de Fase 4: antes se implementará únicamente su subconjunto 2D.

#### Alcance exacto del MVP

Incluye: Windows, proyecto local, canvas UI, Frames/TextLabels/ImageLabels/botones, layout acotado, importación PNG/JPEG, exportación PNG, envío de jerarquía, cambios incrementales, undo, errores visibles y carga de imágenes por una ruta validada.

Posterga: reemplazo completo de Blender, escultura, rigging avanzado, edición profesional de video, colaboración simultánea, compatibilidad completa con PSD/Figma, mercado de plugins y generación IA obligatoria.

### 17. Backlog inicial priorizado

| ID | Prioridad | Trabajo | Dependencia | Resultado verificable |
|---|---|---|---|---|
| ~~C001~~ | ~~P0~~ | ~~Registrar decisiones de UI/render y licencias~~ | ~~Ninguna~~ | ~~Prototipo compilable y dependencias fijadas~~ ✅ |
| ~~C002~~ | ~~P0~~ | ~~Crear contratos de documento e identidad~~ | ~~C001~~ | ~~Serializar, migrar y reabrir fixture~~ ✅ |
| ~~C003~~ | ~~P0~~ | ~~Registro de comandos y undo~~ | ~~C002~~ | ~~Mismo resultado desde UI y CLI~~ ✅ |
| C004 | P0 | Bridge Rust–Luau y emparejamiento | C001 | Dos sesiones identificadas y destino correcto ⏳ probado sin Studio |
| C005 | P0 | Traductor de UI y lotes idempotentes | C002, C004 | Reintento sin duplicados ⏳ probado sin Studio |
| C006 | P0 | Integrar historial y compensación | C005 | Fallo parcial no deja una revisión confirmada incorrecta ⏳ probado sin Studio |
| C007 | P0 | Resolver carga y referencias de imágenes | C004 | Imagen visible con propietario y permisos correctos ⏳ falta Open Cloud con cuenta real |
| ~~C008~~ | ~~P0~~ | ~~Canvas con layout y presets de pantalla~~ | ~~C003~~ | ~~HUD responsive de prueba~~ ✅ |
| C009 | P0 | Conflictos, desconexión y reanudación | C005, C006 | Cambio simultáneo no sobrescribe en silencio ⏳ probado sin Studio |
| ~~C010~~ | ~~P1~~ | ~~Exportación local y formatos alternativos~~ | ~~C002~~ | ~~Recurso utilizable sin conexión directa~~ ✅ |
| ~~C011~~ | ~~P1~~ | ~~MCP de lectura y comandos acotados~~ | ~~C003~~ | ~~Cliente externo inspecciona y ejecuta una operación reversible~~ ✅ |
| ~~C012~~ | ~~P1~~ | ~~Biblioteca con hashes y dependencias~~ | ~~C002, C007~~ | ~~Reutilización sin subida duplicada innecesaria~~ ✅ |
| C013 | P1 | Instalador y actualización compatible | MVP integrado | Instalar, actualizar y recuperar versión previa ⏳ sin hacer |
| C014 | P2 | Pipeline 3D y conector Blender | C012 | Prop con materiales importado |
| C015 | P2 | Timeline y backend de render | C003, jobs | Render cancelable y reproductible |
| C016 | P1 | Conector Figma y equivalencias UI | C002, C008 | Selección importada y conflictos de reimportación visibles ✅ exportación del plugin probada en un archivo real de Figma (prueba `figma_plugin`); falta abrir la ventana del plugin en Figma de escritorio |
| ~~C017~~ | ~~P1~~ | ~~Mapa de fidelidad y reporte de exportación~~ | ~~C005, C010~~ | ~~Cada pérdida apunta a una capa o propiedad~~ ✅ |
| C018 | P1 | RigDocument y evaluator Motor6D | C002, C014 | Poses de referencia equivalentes en Studio |
| C019 | P1 | Animator nativo básico | C018, timeline | Clip editable offline, curvas, guardado y exportación |
| C020 | P2 | Derivados gráficos vinculados y canvas espacial | C012, C014 | Emblema actualiza icono, material y prop |
| C021 | P2 | Bake, IK y diagnóstico de movimiento | C019 | Error por articulación medido y corregible |
| C022 | P2 | Adaptador ONNX opcional | C012, jobs | Inferencia cancelable y flujo manual conservado ✅ |
| C023 | P2 | Convivencia Rojo y bridge | C004, C005 | Un solo escritor por subárbol |
| C024 | P3 | OTIO y conectores de otros editores | C015 | Reporte explícito de pérdidas de intercambio |

### 18. Calidad, pruebas y entrega

- **Núcleo:** serialización, migración, undo/redo, comandos deterministas y dependencias de assets.
- **Exportadores:** fixtures de texto, escalas, transparencias, normales, UV y audio/video.
- **Sincronización:** reintentos, lotes duplicados, ACK perdido, reconexión y revisiones obsoletas.
- **Studio real:** selección de destino, undo, dos sesiones, Play Mode, permisos denegados y conflicto con cambios manuales.
- **Visual:** comparar UI esperada y resultado de Studio con tolerancias explícitas de fuentes y rasterizado.
- **Robustez:** apertura de proyectos dañados, fallo del proceso de codecs, recuperación de autosave y GPU no disponible.
- **Entrega:** build reproducible, instalador, versión de protocolo compatible, notas de migración y diagnóstico exportable sin secretos.

Pruebas adicionales 1.1: importación y reimportación Figma con overrides; derivados que se invalidan por token; clips a distintas tasas de frames; retiming de cues; rigs con C0/C1 no triviales; rechazo por cambio de topología; bake con error angular/posicional; modos in-place/root motion; pérdida del ACK de una pose; desactivación de ONNX; y exclusión de doble escritura Rojo/Bridge.

Un CI podrá comprobar gran parte del núcleo, pero las pruebas reales con Studio requerirán un entorno habilitado y cuenta de prueba. No dar por cubierta la integración únicamente con mocks.

### 19. Riesgos concretos y respuesta

| Riesgo | Respuesta prevista |
|---|---|
| Alcance equivalente a varias suites profesionales | Priorizar el circuito UI → Studio y añadir módulos por puertas de aceptación. |
| Cambios de API o funciones beta de Roblox | Adaptadores versionados, pruebas de humo y exportación manual de respaldo. |
| Diferencias visuales entre Creativity y Studio | Perfiles de compatibilidad, comparación y rasterización selectiva. |
| Moderación, permisos o propiedad incorrecta | Estado explícito y conservar referencias anteriores hasta validar las nuevas. |
| Edición simultánea o Team Create | Revisiones por propiedad y conflictos; probar concurrencia antes de habilitar sincronización automática compartida. |
| Dependencias jóvenes o incompatibles | Prototipos aislados, revisiones fijas y plan de sustitución. |
| Pérdida de datos en una actualización | Migraciones con copia, journal y pruebas con proyectos anteriores. |
| Alto consumo de GPU/RAM | Presupuestos, proxies y cancelación; medir escenas reales. |
| Plugins o agentes que ejecutan acciones demasiado amplias | Comandos tipados, permisos por destino y trazabilidad de operaciones. |

### 20. Primer incremento recomendado

Construir una ventana de Creativity con canvas básico y un plugin de Studio que creen un **HUD de vida, un botón de habilidad y una imagen**. Editar texto, tamaño y color en Creativity; enviarlos al mismo ScreenGui; deshacer en Studio; desconectar y reconectar; confirmar que nada se duplica.

Ese incremento valida la identidad del producto: herramientas de creación conectadas con Roblox mediante un flujo breve, predecible y recuperable. Una vez superado, ampliar el editor y añadir los ámbitos gráfico, 3D, texturas y video sobre los mismos contratos.

### 21. Fuentes técnicas y alcance de verificación

Consultadas el 1 de diciembre de 2026. Los repositorios de referencia están enlazados en la sección 3. Este documento diferencia lo documentado por esas fuentes de las funcionalidades propuestas para Creativity. El estado y las restricciones deberán comprobarse de nuevo al implementar cada adaptador.

- **[R1]** [Roblox — HttpService y uso en plugins](https://create.roblox.com/docs/cloud-services/http-service): comunicación local y permisos.
- **[R2]** [Roblox — Importer](https://create.roblox.com/docs/studio/importer): formatos y flujo de importación.
- **[R3]** [Roblox — Usage guide for assets](https://create.roblox.com/docs/cloud/guides/usage-assets): tipos, operaciones y restricciones de carga.
- **[R4]** [Roblox — Video frames](https://create.roblox.com/docs/ui/video-frames): reproducción y requisitos de video.
- **[R5]** [Roblox — Connect to the Studio MCP server](https://create.roblox.com/docs/studio/mcp): servidor oficial, conexión y transporte.
- **[R6]** [Roblox — ChangeHistoryService](https://create.roblox.com/docs/reference/engine/classes/ChangeHistoryService): registro de cambios de plugins.
- **[R7]** [egui](https://github.com/emilk/egui): biblioteca de interfaz candidata.
- **[R8]** [wgpu](https://github.com/gfx-rs/wgpu): backend gráfico candidato.
- **[R9]** [Roblox — Open Cloud with the Studio MCP server](https://create.roblox.com/docs/studio/mcp-open-cloud): scopes, carpetas y requisitos por juego.

**Pendiente de validación práctica:** compilar los componentes elegidos, auditar dependencias incorporadas, medir rendimiento, verificar la ruta de publicación por tipo de asset y ejecutar los casos de integración en Studio. Este plan no presenta esas comprobaciones como ya realizadas.

#### Fuentes adicionales de la versión 1.1

Los repositorios concretos de cada integración están enlazados en los puntos 5–9. Las organizaciones Figma, Spline, Adobe, Unity y UnrealSharp fueron revisadas como catálogos; no se auditó exhaustivamente cada repositorio de sus organizaciones.

- **[R10]** [Roblox — Animation Editor](https://create.roblox.com/docs/animation/editor) y [KeyframeSequence](https://create.roblox.com/docs/reference/engine/classes/KeyframeSequence): rigs, edición, datos guardados y preview.
- [ONNX Runtime](https://onnxruntime.ai/docs/build/inferencing.html): runtime y opciones de inferencia, separado del estándar ONNX.
- [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO): formato editorial, API y límites del intercambio de medios.

La ficha de Eclipse no devolvió texto legible. Los README de eclipse-video y eclipse-blender los identifican como herramientas complementarias, no como el núcleo completo del animador. La revisión no demuestra compatibilidad de archivos ni autoriza copiar componentes sin una licencia adecuada. Tampoco constituye un estudio de exclusividad comercial de las funciones propuestas.

---

# Parte B — Plan unificado de motor, integraciones y complementos

El núcleo en C y el editor comparten la escena que se envía a Roblox Studio. El motor de relaciones describe cómo se unen y se mueven los objetos de esa escena. Los complementos pueden ampliar las operaciones disponibles en cada aplicación.

### Índice

 | Motor e integraciones | Complementos y relaciones |
|---|---|
| [1. Visión](#p1-s1) | [1. Visión](#p2-s1) |
| [2. Supuestos y decisiones iniciales — Assumption Ledger](#p1-s2) | [2. Supuestos y decisiones · Assumption Ledger](#p2-s2) |
| [3. Referencias revisadas y política de reutilización](#p1-s3) | [3. Referencias de implementación](#p2-s3) |
| [4. Experiencia general y personalización](#p1-s4) | [4. Centro de complementos](#p2-s4) |
| [5. Interfaces avanzadas con diseño visual, código y Luau](#p1-s5) | [5. Asistente visual de unión](#p2-s5) |
| [6. Ámbito gráfico, vector e imagen](#p1-s6) | [6. Preajustes, colisiones y controles](#p2-s6) |
| [7. Video, composición y animador nativo](#p1-s7) | [7. Integración con Creativity Animator](#p2-s7) |
| [8. Escenas 3D, modelos, render y motores de juego](#p1-s8) | [8. Motor de relaciones](#p2-s8) |
| [9. Formatos, lenguajes y compatibilidad](#p1-s9) | [9. Equivalencias de exportación](#p2-s9) |
| [10. Arquitectura propuesta en C y ensamblador](#p1-s10) | [10. Arquitectura](#p2-s10) |
| [11. Documento y persistencia](#p1-s11) | [11. Persistencia y ciclo de vida](#p2-s11) |
| [12. Integración con Roblox Studio](#p1-s12) | [12. Aplicación en Studio](#p2-s12) |
| [13. MCP y automatización](#p1-s13) | [13. MCP y automatización](#p2-s13) |
| [14. Rendimiento y equipos sin GPU dedicada](#p1-s14) | [14. Rendimiento en PC modestas](#p2-s14) |
| [15. Escalabilidad y extensiones](#p1-s15) | [15. SDK para nuevos complementos](#p2-s15) |
| [16. Hoja de ruta con puertas de aceptación](#p1-s16) | [16. Fases de entrega](#p2-s16) |
| [17. Backlog inicial priorizado](#p1-s17) | [17. Backlog inicial](#p2-s17) |
| [18. Calidad, pruebas y entrega](#p1-s18) | [18. Pruebas de aceptación](#p2-s18) |
| [19. Riesgos concretos y respuesta](#p1-s19) | [19. Riesgos y decisiones de recuperación](#p2-s19) |
| [20. Primer incremento recomendado](#p1-s20) | [20. Primer caso de extremo a extremo](#p2-s20) |
| [21. Fuentes técnicas y alcance de verificación](#p1-s21) | [21. Fuentes y estado de verificación](#p2-s21) |

### Parte 1 · Motor en C y ensamblador, integraciones y edición visual

Versión 1.0 · 2 de diciembre de 2026 · Documento complementario del Plan Maestro de Creativity.

Estado de la propuesta: investigación documental y diseño técnico. Las bibliotecas candidatas requieren pruebas de integración y rendimiento antes de adoptar una versión concreta.

<a id="p1-s1"></a>

#### 1. Visión

Construir un núcleo reutilizable en C para Creativity que reúna edición de interfaces, escenas 2D/3D, animación, materiales, previsualización y exportación. Integrar herramientas existentes mediante bibliotecas y adaptadores para reducir el trabajo desde cero. Añadir ensamblador en las operaciones donde las mediciones demuestren una mejora relevante.

El usuario podrá diseñar una interfaz visualmente, consultar su código, editar código compatible y observar el resultado en vivo. El destino principal será Roblox mediante Luau, con una arquitectura preparada para otros motores.

La unificación se realizará mediante documentos compartidos, contratos de recursos y exportadores. Cada motor conservará sus reglas de ejecución. Un proyecto de Unity, Unreal, Godot, CryEngine o Roblox necesitará un adaptador que declare qué contenido puede representar y qué transformaciones requiere.

El objetivo de hardware será funcionar sin tarjeta gráfica dedicada, aprovechando gráficos integrados cuando existan y ofreciendo un modo de edición por CPU. La complejidad de escenas, resolución y efectos se ajustará al equipo. La compatibilidad con cualquier PC y el rendimiento de escenas complejas en tiempo real quedan sujetos a límites físicos y a una matriz de hardware validada.

**Entregable central del producto:** una interfaz con componente 3D y animación creada dentro de Creativity, editable desde diseño y código, previsualizada localmente y exportada a Studio con IDs estables, dependencias resueltas y diferencias documentadas.

<a id="p1-s2"></a>

#### 2. Supuestos y decisiones iniciales — Assumption Ledger

| ID | Decisión o interpretación | Consecuencia |
|---|---|---|
| A01 | Este documento amplía el esquema de 21 secciones del plan maestro | Es un archivo independiente. El plan anterior aporta los módulos de producto y este detalla el motor y las integraciones. |
| A02 | C17 será el lenguaje del nuevo núcleo | API pública C, datos tipados, administración explícita de memoria y módulos pequeños. |
| A03 | «assamble» se interpreta como ensamblador | Rutinas x86-64 y, posteriormente, AArch64 seleccionadas por capacidades del procesador. |
| A04 | La aplicación original en Rust podrá consumir la API C | Migración por módulos. La shell Rust continúa siendo una opción mientras se valida una shell ligera basada en C. |
| A05 | Bibliotecas C++ reutilizables podrán quedar tras una API C o proceso externo | Luau, texto avanzado y optimizadores podrán aprovecharse sin reescribirlos. Su implementación se documentará como C++. |
| A06 | «Sin tarjeta gráfica» incluye dos escenarios | Perfil con GPU integrada y perfil de rasterización por CPU. Ambos tendrán presupuestos y pruebas diferentes. |
| A07 | «frame» se interpreta como Framer y el trabajo con frames | Componentes responsive, estados y animación. Esta interpretación puede ajustarse si se refería a otro producto. |
| A08 | «Cualquier código» se desarrollará mediante adaptadores de lenguaje | Un contrato de UI permite ampliar lenguajes. Cada adaptador documenta su subconjunto editable y su traducción. |
| A09 | La salida para Roblox será Luau | Un destino Lua genérico necesitaría un backend adicional para sus APIs de interfaz. |
| A10 | La vista previa local aproxima las capacidades del destino | La comprobación final de apariencia y comportamiento Roblox se realizará en Studio. |
| A11 | El software funcionará localmente para editar y guardar | Servicios externos se utilizarán cuando el flujo lo requiera, como publicar recursos o descargar un módulo opcional. |
| A12 | La innovación se evaluará por resultados medibles | Las funciones propuestas tienen criterios de aceptación. Su exclusividad frente a todo el mercado no está demostrada. |

El archivo del plan maestro creado anteriormente en Windows no está disponible en este entorno. Se utiliza su estructura y las decisiones documentadas en esta conversación. La revisión actual conserva los requisitos de Creativity Animator, MCP, sincronización y exportación modular.

<a id="p1-s3"></a>

#### 3. Referencias revisadas y política de reutilización

##### 3.1 Alcance de la investigación

Se revisaron repositorios y documentación primaria de plataforma, renderizado, texto, UI, formatos, compilación, animación y motores. El inventario permite seleccionar componentes para cada función. La revisión no incluyó compilar las bibliotecas, probar los plugins ni auditar todo el código de cada organización. La búsqueda es amplia y orientada a la arquitectura, con cobertura por subsistema.

Las tablas distinguen candidatos del núcleo, módulos opcionales y alternativas. Incorporar simultáneamente todas las alternativas aumentaría tamaño, mantenimiento y duplicación de funcionalidades.

##### 3.2 Plataforma, gráficos y edición

| Repositorio o recurso | Aporte documentado | Decisión propuesta |
|---|---|---|
| [SDL](https://github.com/libsdl-org/SDL) | Plataforma multimedia con API C | Base para ventana, entrada, portapapeles y presentación. Validar SDL3 en Windows. |
| [Sokol](https://github.com/floooh/sokol) | Cabeceras C multiplataforma y abstracción gráfica | Candidato para renderer acelerado. Integrar con la ventana SDL mediante un adaptador de contexto/dispositivo. |
| [raylib](https://github.com/raysan5/raylib) | Biblioteca C para gráficos y juegos | Alternativa de prototipo al conjunto SDL/Sokol. Decidir tras medir ambas rutas. |
| [bgfx](https://github.com/bkaradzic/bgfx) | Abstracción de APIs gráficas | Alternativa si hacen falta más backends. Implementación C++ con interfaz C disponible. |
| [Clay](https://github.com/nicbarker/clay) | Layout 2D en C | Candidato de layout de la shell y componentes simples. Requiere integrar texto, entrada y renderer. |
| [Nuklear](https://github.com/Immediate-Mode-UI/Nuklear) | Widgets inmediatos en C | Alternativa para paneles de herramientas y prototipos. Evaluar docking, accesibilidad y edición textual. |
| [PlutoVG](https://github.com/sammycage/plutovg) | Dibujo vectorial 2D en C | Candidato de rasterización CPU para canvas, curvas y composiciones. |
| [PlutoSVG](https://github.com/sammycage/plutosvg) | Render SVG en C | Lectura y rasterización de SVG dentro del subconjunto soportado. |
| [FreeType](https://github.com/freetype/freetype) | Procesamiento de fuentes | Rasterizar glifos y compartir un atlas de texto. |
| [HarfBuzz](https://github.com/harfbuzz/harfbuzz) | Shaping de texto | Texto multilingüe avanzado mediante su API C. Su implementación incorpora C++. |
| [Yoga](https://github.com/react/yoga) | Motor de layout orientado a estándares web | Candidato para Flexbox importado. Evaluar costo frente a Clay y mantener un solo evaluador por perfil. |
| [Scintilla](https://www.scintilla.org/index.html) | Componente nativo para edición de código | Candidato para el panel de código. Integración con ventana nativa y eventos de la shell. Fuente oficial fuera de GitHub. |
| [Tree-sitter](https://github.com/tree-sitter/tree-sitter) | Parseo incremental con runtime en C | CST, selección, errores sintácticos y actualizaciones por fragmento. |

##### 3.3 Escenas, recursos y ejecución

| Repositorio | Aporte documentado | Decisión propuesta |
|---|---|---|
| [cgltf](https://github.com/jkuhlmann/cgltf) | Lectura/escritura glTF en C99 | Primera ruta glTF/GLB. Gestionar buffers, imágenes y extensiones de forma explícita. |
| [ufbx](https://github.com/ufbx/ufbx) | Carga FBX en C, evaluación de escenas y animación | Primera ruta FBX de entrada. Verificar ejes, escalas y rigs de las muestras. |
| [Assimp](https://github.com/assimp/assimp) | Importación de múltiples formatos | Conversor opcional en proceso separado con solo importadores necesarios. |
| [meshoptimizer](https://github.com/zeux/meshoptimizer) | Optimización de geometría | Usar funciones necesarias por API compatible con C. Biblioteca implementada en C++. |
| [cglm](https://github.com/recp/cglm) | Matemática 2D/3D en C | Matrices, vectores y cuaterniones antes de implementar optimizaciones propias. |
| [Flecs](https://github.com/SanderMertens/flecs) | ECS para C/C++ | Evaluar para la escena de ejecución y simulación. Documento editable separado del estado efímero. |
| [ozz-animation](https://github.com/guillaumeblanc/ozz-animation) | Animación esquelética en C++ | Backend opcional de muestreo/mezcla, encapsulado por API C. |
| [Box2D](https://github.com/erincatto/box2d) | Física 2D | Módulo opcional, fijando una versión con API C adecuada. |
| [Jolt Physics](https://github.com/jrouwe/JoltPhysics) | Física 3D en C++ | Módulo opcional para simulación local y juego propio. |
| [miniaudio](https://github.com/mackron/miniaudio) | Audio en C | Elegir como motor de audio si SDL no cubre el mezclador requerido. |
| [stb](https://github.com/nothings/stb) | Bibliotecas pequeñas de recursos | Seleccionar decodificadores concretos, tamaños máximos y opciones de compilación. |
| [yyjson](https://github.com/ibireme/yyjson) | Procesamiento JSON en C | Manifiestos, comandos y contratos de intercambio. |
| [SQLite](https://github.com/sqlite/sqlite) | Almacenamiento embebido | Catálogo, índices y transacciones locales. |

##### 3.4 Render por CPU y producción avanzada

| Recurso | Función | Tratamiento |
|---|---|---|
| [Mesa LLVMpipe](https://docs.mesa3d.org/drivers/llvmpipe.html) | Rasterización software con LLVM | Evaluar como módulo de compatibilidad OpenGL. Medir tamaño, RAM y rendimiento real. Upstream oficial en infraestructura Mesa. |
| [SwiftShader](https://github.com/google/swiftshader) | Vulkan ejecutado en CPU | Alternativa a Mesa si el backend seleccionado y las funciones Vulkan son compatibles. |
| [TinyRenderer](https://github.com/ssloy/tinyrenderer) | Material educativo de rasterización | Referencia de algoritmos y pruebas, sin asumir robustez de producción. |
| [Embree](https://github.com/RenderKit/embree) | Kernels de trazado de rayos | Extensión de render offline. Requiere integrador, materiales, luces y gestión de imágenes. |
| [OpenUSD](https://github.com/PixarAnimationStudios/OpenUSD) | Descripción e intercambio de escenas | Conversor opcional para producciones complejas. |
| [MaterialX](https://github.com/AcademySoftwareFoundation/MaterialX) | Intercambio de materiales | Adaptador de un subconjunto con horneado y reporte de pérdidas. |
| [OpenColorIO](https://github.com/AcademySoftwareFoundation/OpenColorIO) | Gestión de color | Módulo avanzado para pipeline de producción. |
| [OpenImageIO](https://github.com/AcademySoftwareFoundation/OpenImageIO) | Lectura/procesamiento de imágenes de producción | Conversor opcional para formatos profesionales. |
| [FFmpeg](https://github.com/FFmpeg/FFmpeg) | Procesamiento multimedia | Worker de video con configuración de codecs fijada. |
| [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | Intercambio editorial | Cortes, duraciones y referencias a medios. |

##### 3.5 Código, interfaces y conectores

| Repositorio | Aporte | Uso propuesto |
|---|---|---|
| [Luau](https://github.com/luau-lang/luau) | Lenguaje, compilador, análisis y VM | Análisis de la salida y ejecución limitada del contrato de UI en preview. |
| [roblox-ts](https://github.com/roblox-ts/roblox-ts) | Compilación TypeScript a Luau | Adaptador TS/TSX con tipos y paquetes compatibles con Roblox. |
| [React Luau](https://github.com/Roblox/react-luau) | Implementación de React en Luau | Exportador opcional de componentes. Mantener salida básica con Instances. |
| [rbx-dom](https://github.com/rojo-rbx/rbx-dom) | Tipos y serialización Roblox en Rust | Aprovechar un worker Rust o wrapper de API C. |
| [Figma REST spec](https://github.com/figma/rest-api-spec) y [plugin-samples](https://github.com/figma/plugin-samples) | Contratos y ejemplos de integración | Importación de selección, componentes y variables. |
| [Motion](https://github.com/motiondivision/motion) | Animación para JavaScript/React | Referencia de interacción y easing para el adaptador web. |
| [react-spline](https://github.com/splinetool/react-spline) | Integración de escenas Spline con React | Referencia e integración web opcional. La edición nativa utiliza el documento de Creativity. |
| [LLVM/Clang](https://github.com/llvm/llvm-project) | Toolchain de compilación | Compilar C/C++ y generar ensamblado para análisis. Ejecutarlo como herramienta de desarrollo. |
| [NASM](https://github.com/netwide-assembler/nasm) | Ensamblador x86 | Rutinas x86-64 específicas después del benchmark. |
| [WAMR](https://github.com/bytecodealliance/wasm-micro-runtime) | Runtime WebAssembly | Evaluar plugins/generadores aislados con una API limitada. |
| [glslang](https://github.com/KhronosGroup/glslang), [SPIRV-Cross](https://github.com/KhronosGroup/SPIRV-Cross) y [DXC](https://github.com/microsoft/DirectXShaderCompiler) | Compilación y traducción de shaders | Herramientas opcionales del pipeline gráfico, seleccionadas según backend. |

##### 3.6 Selección y licencias

Para cada componente adoptado se registrará revisión exacta, licencia, avisos, dependencias, tamaño del binario, responsable, pruebas y método de actualización. Las licencias pueden variar por archivo o dependencia. La elección de una organización de GitHub no autoriza reutilizar todos sus productos.

Godot publica su motor bajo MIT con avisos de terceros. Blender aplica GPL a su código. UnityCsReference se ofrece para referencia. Unreal y CryEngine tienen condiciones propias de acceso y utilización. Estas diferencias orientan la selección inicial hacia bibliotecas reutilizables y conectores independientes. Antes de redistribuir código de esos motores se revisarán las condiciones concretas aplicables. Fuentes oficiales en la sección 21.

<a id="p1-s4"></a>

#### 4. Experiencia general y personalización

La ventana se organizará en espacios UI, Código, Gráfico, Escena, Animator, Materiales, Video e Integraciones. El usuario podrá dividir el área central para ver código y canvas simultáneamente, guardar distribuciones y mover inspectores a otro monitor.

| Área visible | Comportamiento |
|---|---|
| Árbol de elementos | Seleccionar nodos, filtrar, renombrar y localizar su código. |
| Canvas | Diseñar, arrastrar, alinear, editar curvas y probar estados. |
| Código | Sintaxis, diagnósticos, autocompletado y cambios mínimos. |
| Preview | Mostrar la revisión válida actual y simular dispositivo/datos. |
| Inspector | Propiedades visuales, tokens, bindings y equivalencias de destino. |
| Línea de tiempo | Animación de UI, rigs, cámaras y cues. |
| Compatibilidad | Ver conversiones, recursos pendientes y diferencias por destino. |

Cada workspace se cargará al abrirlo. El código, canvas e inspector utilizarán selección e historial compartidos. El estado de ejecución de una animación se restaurará al terminar la prueba.

Se desarrollará un diseño propio para Creativity, con patrones familiares de componentes, frames, layout y escenas espaciales. Se incluirán navegación por teclado, DPI, IME, textos largos y contraste desde el primer editor utilizable.

<a id="p1-s5"></a>

#### 5. Interfaces avanzadas con diseño visual, código y Luau

##### 5.1 Funcionalidad de diseño

Canvas infinito, frames anidados, componentes, variantes, slots, overrides, estilos, tokens, grids, Flexbox compatible, constraints y anclajes. Texto enriquecido por subconjunto, vectores, imágenes, clipping, esquinas, bordes, degradados y sombras. Estados hover/pressed/disabled, animaciones, navegación y simulación con datos.

La edición espacial permitirá asociar una UI a una superficie, un marcador del mundo o un modelo mostrado dentro de la interfaz. El backend Roblox traducirá esas intenciones a ScreenGui, SurfaceGui, BillboardGui o ViewportFrame cuando sea compatible.

##### 5.2 Modelo compartido

Un documento de UI mantendrá ID estable, tipo de componente, propiedades tipadas, hijos, tokens, restricciones, estado y procedencia de cada valor. El código fuente seguirá siendo un artefacto conservado, con mapeo entre nodos sintácticos y elementos visuales.

```mermaid
flowchart TD
    V["Edición visual"] --> C["Comandos de documento"]
    S["Código fuente"] --> P["Parser y análisis semántico"]
    P --> D["Documento UI tipado"]
    C --> D
    D --> R["Preview local"]
    D --> L["Generador Luau"]
    C --> E["Edición mínima del código"]
    E --> S
    L --> B["Roblox Studio"]
```

Tree-sitter resolverá estructura sintáctica e incrementalidad. La semántica, las equivalencias de UI y la generación de código deberán implementarse por adaptador. El análisis sintáctico por sí solo no aporta una traducción entre APIs.

##### 5.3 Contrato multilenguaje

| Entrada | Soporte planificado | Edición visual de vuelta al origen |
|---|---|---|
| JSON declarativo del esquema | Primera fase | Completa para los nodos admitidos. |
| Luau declarativo de Creativity | Primera fase | Propiedades, jerarquía y expresiones admitidas con mapeo estable. |
| Luau con Instances de Roblox | Fase siguiente | Subconjunto de creación y asignaciones analizables. |
| HTML/CSS | Fase siguiente | Layout, estilo y elementos del subconjunto exportable. |
| TypeScript/TSX | Fase siguiente | Contrato de componentes propio y cadenas compatibles con roblox-ts. |
| JavaScript/JSX | Adaptador posterior | Validación de semántica y conversión al contrato compatible. |
| Python, C, C++, C#, Rust | Generadores mediante SDK/RPC | Actualizar parámetros declarados por el generador o mantener overrides en el documento. |
| Otros lenguajes | SDK de adaptadores | Depende del parser, generador y contrato implementados. |

El SDK permitirá a un programa emitir el documento UI mediante JSON/RPC o API C. Eso permite crear interfaces desde muchos lenguajes. Para traducir lógica de negocio arbitraria se necesita una implementación semántica adicional por lenguaje y librería. Un programa que dibuja píxeles o usa una API de escritorio puede generar una referencia visual, aunque su estructura no sea recuperable automáticamente.

La UI del producto mostrará el nivel de soporte del archivo antes de editarlo y enlazará cada diagnóstico con la línea afectada.

##### 5.4 Reglas de sincronización visual/código

1. Al escribir, parsear con debounce configurable y mantener comentarios y formato mediante CST/source maps.
2. Producir una nueva revisión del documento solo cuando el fragmento relevante sea válido.
3. Con un error incompleto, mostrar la última vista válida con su estado visible. El usuario continúa escribiendo.
4. Al mover o editar un nodo visual, aplicar un comando que actualiza el documento y la propiedad fuente correspondiente.
5. Reparsear la edición mínima y confirmar que produce el resultado esperado antes de consolidar la transacción.
6. Marcar el origen de la operación para evitar ciclos de actualización.
7. Si cambia el archivo externamente, comparar revisión base, cambios del editor y cambios externos antes de reemplazar contenido.

Una propiedad calculada como `theme.spacing * 2` ofrecerá editar el token, el factor o añadir un override explícito. Las listas generadas por bucles se vincularán a una clave de datos. Al editar una instancia, el usuario podrá cambiar el dato o la plantilla. Esta decisión evita modificar una iteración y afectar todas sin avisar.

Funciones con efectos externos o valores imposibles de resolver se representarán como componentes controlados por código. El inspector permitirá editar las propiedades públicas que el componente exponga. Los comentarios, handlers y funciones auxiliares se conservarán en los cambios visuales.

##### 5.5 Ejemplo del flujo

Contrato propuesto de entrada Luau declarativa, pendiente de implementar como SDK de Creativity.

```lua
return UI.Screen({ id = "hud" }, {
    UI.Button({
        id = "play_button",
        text = "Jugar",
        size = { width = 220, height = 56 },
        position = { x = 24, y = 24 },
        onActivated = "start_game"
    })
})
```

Salida Roblox ilustrativa del exportador básico.

```lua
local screen = Instance.new("ScreenGui")
screen.Name = "HUD"
screen:SetAttribute("CreativityNodeId", "hud")

local button = Instance.new("TextButton")
button.Name = "PlayButton"
button:SetAttribute("CreativityNodeId", "play_button")
button.Text = "Jugar"
button.Size = UDim2.fromOffset(220, 56)
button.Position = UDim2.fromOffset(24, 24)
button.Parent = screen

button.Activated:Connect(function()
    actions.start_game()
end)
```

El ejemplo requiere que el controlador suministre `actions` y monte `screen` en el destino apropiado. El generador de producción incluirá un contrato de montaje y liberación de conexiones. Si se cambia visualmente el ancho a 260, se actualizará el literal correspondiente, el documento y la vista previa dentro de una operación de undo.

##### 5.6 Equivalencias y fidelidad

| Diseño | Luau/Roblox | Tratamiento |
|---|---|---|
| Contenedor | Frame | Tamaño, posición, anclaje y clipping compatibles. |
| Texto | TextLabel / TextButton | Medir y comparar fuentes disponibles en destino. |
| Layout | UIListLayout / UIGridLayout / UIPadding | Usar equivalencia solo para reglas compatibles. |
| Forma vectorial compleja | Imagen exportada | Mantener vector editable y vínculo con el derivado. |
| Estilo con efecto compatible | UICorner / UIStroke / UIGradient | Validar diferencias por propiedad. |
| Animación de UI | TweenService o controlador generado | Declarar tiempos, easing y reglas de interrupción. |
| Modelo en UI | ViewportFrame | Aplicar un perfil de iluminación/materiales admitidos. |
| Acción de negocio | Handler suministrado por el proyecto | Generar contrato y evento, con lógica del servidor cuando corresponda. |

Opciones de salida iniciales: jerarquía de Instances y módulo Luau. React Luau será un exportador opcional para proyectos que ya utilicen esa dependencia.

##### 5.7 Funciones diferenciadoras propuestas

- Selección enlazada entre capa visual, propiedad, fuente original y Luau generado.
- Vista de fidelidad por elemento con diferencias de layout, texto, materiales y eventos.
- Pruebas visuales de HUD ante vida baja, inventario lleno, textos largos y diferentes dispositivos.
- Cambio de un token que actualiza UI, iconos, materiales y títulos animados vinculados.
- Presupuesto de recursos junto al diseño, con medición y propuesta de simplificación reversible.
- Explicación del código del elemento seleccionado basada en su esquema y propiedades, utilizable sin IA.

**Aceptación:** 100 ediciones alternadas de código y canvas sobre el mismo documento conservan IDs, comentarios, handlers y estado consistente. La prueba incluye errores de sintaxis, bucles con claves, variantes y reimportación externa.

<a id="p1-s6"></a>

#### 6. Ámbito gráfico, vector e imagen

PlutoVG/PlutoSVG, texto y decodificadores seleccionados formarán la primera ruta CPU. Añadir una lista de dibujo común con rectángulos, paths, clipping, imágenes, glifos y transformaciones. Los backends podrán ejecutar esa lista mediante CPU o GPU según el perfil.

La previsualización espacial integrará planos, extrusión básica de vectores, cámaras y objetos 3D. Para la composición visual se compartirán materiales y escena con el punto 8.

La edición incluirá capas, máscaras, curvas Bézier, booleanas cuando exista una implementación validada, pinceles, cropping, nine-slice, atlas y presets de exportación. El documento guardará originales y operaciones. Las imágenes rasterizadas serán derivados con hashes y parámetros.

Optimizaciones propuestas para CPU: invalidar regiones modificadas, cachear glifos y paths, usar tiles en canvas grandes, limitar filtros costosos durante el arrastre y calcular calidad final al soltar. No regenerar todas las miniaturas por un cambio en un único recurso.

**Flujo de aceptación:** editar un emblema vectorial, generar icono/atlas/relieve y actualizar su tarjeta UI. Comprobar que una modificación de color recalcula únicamente dependencias afectadas y puede deshacerse.

<a id="p1-s7"></a>

#### 7. Video, composición y animador nativo

Creativity Animator seguirá siendo un editor dentro de la aplicación. La nueva API C ofrecerá rigs, clips, curvas, poses y evaluación temporal. Se estudiará ozz-animation para reducir trabajo de sampling y blending, conservando curvas editables propias y adaptadores Roblox.

El timeline compartirá un reloj racional para video y animación. Registrar framerate, timebase, tiempo local de clip y relación con muestras de audio. Los proxies mantendrán referencias al medio original y la conversión de framerate será explícita.

| Función | Implementación propuesta |
|---|---|
| Edición de rigs | R6/R15, Motor6D, pose base, FK y claves en primera entrega. |
| Curvas y capas | Curvas editables, clips, mezclas y luego IK/bake. |
| Video | Worker FFmpeg con proxies y render cancelable. |
| Audio | Mezclador seleccionado, waveform y sincronización al reloj. |
| Cinemática | Cámara, props, UI y cues con exportación por canal. |
| Intercambio | glTF/FBX compatible, OTIO editorial y adaptador Blender opcional. |

La correspondencia de rigs conservará jerarquía, bind/rest pose, unidades, C0/C1 y IDs. En Roblox el exportador deberá mapear por el contrato del rig, evitando depender solo de nombres de huesos. Se aplicarán tolerancias de error angular y posicional al bake.

El clip de personaje y las pistas de cámara/UI/audio tendrán salidas diferenciadas porque sus destinos Roblox utilizan mecanismos distintos. La publicación del asset y la previsualización local se rastrearán con estados independientes.

Los repositorios eclipse-video y eclipse-blender continuarán como referencias de integración del plan maestro. Las bibliotecas evaluadas en esta ampliación permitirán desarrollar el animador nativo. La compatibilidad con archivos Eclipse requerirá muestras y un esquema verificable.

**Aceptación:** un clip de cinco segundos editable offline coincide dentro de tolerancias con diez poses exportadas a Studio. Retimar un evento mueve sus cues asociados de forma coherente. Cancelar un render conserva proyecto y medios originales.

<a id="p1-s8"></a>

#### 8. Escenas 3D, modelos, render y motores de juego

##### 8.1 Documento de escena compartido

Definir nodos con ID, transformaciones, mallas, material, cámara, luz, rig, clip, colisión y metadatos de origen. Registrar unidades y base de coordenadas del archivo. La importación normaliza esos datos al convenio interno y conserva la información necesaria para exportar.

El grafo editable guardará estructura y procedencia. La escena de ejecución tendrá buffers compactos derivados para render y simulación. Mantener una transformación explícita entre ambas permite optimizar sin perder la editabilidad.

Material inicial: base color, alpha mode, normal, metalness, roughness, emissive y referencias de textura. Declarar espacios de color y convenios de normales. Las propiedades fuera del perfil se preservarán como metadata o se hornearán en un derivado.

##### 8.2 Integración por motor

| Motor/herramienta | Entrada a Creativity | Salida desde Creativity | Límites a validar |
|---|---|---|---|
| Roblox Studio | Plugin con selección y datos permitidos, rbx-dom para archivos | Instancias, Luau, recursos publicados y clips compatibles | APIs, permisos, tipos de assets y comportamiento del runtime. |
| Blender | Add-on o exportación glTF/FBX y datos de cámara | Escena de intercambio y recursos de producción | Modificadores, nodos y simulaciones requieren evaluar o bake. |
| Unity | Conector C# y formatos abiertos, glTFast como candidato | Prefabs/configuración generados por un adaptador | Shaders, scripts y paquetes requieren conversión específica. |
| Unreal | Plugin/exportador dentro de una instalación autorizada | Assets y metadata compatibles con el importador elegido | Materiales, Blueprints, física y features del renderer requieren tratamiento propio. |
| CryEngine | Herramientas de importación/exportación documentadas | Archivos de recursos y configuración admitidos | Acceso al SDK y pruebas contra una versión concreta. |
| Godot | Plugin de editor y formatos abiertos | Escenas/recursos generados por adaptador | Nodos, scripts y materiales con matriz de equivalencias. |

UnrealSharp puede facilitar un conector C# dentro de Unreal. Godot constituye una alternativa de motor completo reutilizable si se reconsidera el requisito de núcleo propio en C. Seleccionar y extraer un subsistema de un motor completo exige revisar dependencias internas, formatos y licencia.

##### 8.3 Juego y simulación propios

Para escenas jugables de Creativity se propone ECS, entradas, tiempo fijo, eventos, script, audio y física opcional. Definir límite de pasos por frame y política de interpolación para evitar una espiral de simulación si el equipo se ralentiza.

El runtime propio podrá ejecutar el comportamiento del contrato de Creativity. La lógica específica de cada motor necesitará adaptadores o reimplementación. La física local servirá para edición y pruebas del runtime propio, y su resultado deberá validarse de nuevo al exportar a Roblox.

##### 8.4 Dos entregas de render

La vista interactiva prioriza respuesta y reduce resolución/efectos según presupuesto. El render final utiliza la misma escena con más calidad y puede tardar más. Embree puede acelerar intersecciones por CPU en un módulo offline, mientras un integrador de iluminación sigue siendo trabajo adicional.

Los renderizadores externos como Blender podrán recibir escenas por un worker y devolver imágenes. Sus versiones y parámetros quedarán registrados para reproducibilidad. La existencia de un shader en un motor no garantiza una traducción visual idéntica en otro.

<a id="p1-s9"></a>

#### 9. Formatos, lenguajes y compatibilidad

##### 9.1 Perfiles declarados

Cada recurso tendrá estados de soporte: editable, traducible, horneado, preservado como metadata o pendiente de adaptación. El reporte indicará origen, destino, función afectada y solución disponible.

| Representación | Uso central |
|---|---|
| Documento UI versionado | Componentes, tokens, layout, estados y procedencia de código. |
| Documento de escena | Nodos, recursos, rigs y contratos de destino. |
| glTF/GLB | Intercambio inicial de escenas y mallas compatibles. |
| FBX mediante ufbx | Entrada de modelos/animaciones según fixtures. |
| PNG/JPEG/SVG | Recursos gráficos y derivados. |
| OTIO | Edición temporal enlazada a medios externos. |
| OpenUSD/MaterialX | Integración avanzada opcional. |
| Luau | Salida Roblox y contrato de scripting validado. |
| JSON/RPC/API C | Extensión del sistema desde otros lenguajes. |

##### 9.2 ABI C

Definir handles opacos, estructuras con tamaño/version, enteros de ancho fijo, strings UTF-8 con longitud y funciones de liberación del mismo módulo que asigna. Documentar ownership, afinidad de hilo y duración de buffers.

Cada llamada devuelve código de error y detalle estructurado. Ninguna excepción C++ cruzará la frontera C. Los callbacks no conservarán punteros prestados después de su duración permitida. Los plugins se negociarán por versión de interfaz.

##### 9.3 Compilación y ejecución de código

El editor analizará automáticamente texto para preview. La ejecución de generadores nativos tendrá una habilitación explícita y se realizará en workers con límites de tiempo, memoria y acceso a archivos. Un proceso independiente requiere controles del sistema operativo para constituir aislamiento efectivo.

Luau embebido podrá ejecutar la API de UI que Creativity implemente. Los servicios de Roblox se resolverán mediante mocks declarados o pruebas en Studio. El generador emitirá código fuente Luau portable para Studio, evitando depender de bytecode compilado externamente.

Para TS/TSX, la cadena de roblox-ts solo procesará paquetes y APIs compatibles con ese entorno. Para C/Python/C#/Rust, la ruta inicial será emitir UI declarativa y acciones tipadas. Los componentes dinámicos conservarán su fuente y sus propiedades expuestas.

<a id="p1-s10"></a>

#### 10. Arquitectura propuesta en C y ensamblador

##### 10.1 Componentes

```mermaid
flowchart TD
    A["Shell y espacios de trabajo"] --> B["Comandos y documentos"]
    C["Código y adaptadores"] --> B
    B --> D["Escena y UI evaluadas"]
    D --> E["Render CPU o GPU"]
    B --> F["Assets y trabajos"]
    F --> G["Workers opcionales"]
    B --> H["Sincronización y exportadores"]
    H --> I["Studio y motores externos"]
```

##### 10.2 Selección inicial del stack

| Área | Primera elección para prototipo | Alternativa condicionada |
|---|---|---|
| Plataforma | SDL3 | raylib como base integral del prototipo si reduce integración. |
| Render acelerado | Sokol gfx detrás de una API de renderer | bgfx si sus backends justifican el costo adicional. |
| UI por CPU | PlutoVG + texto + superficie SDL | Renderer 2D software SDL para primitivas simples. |
| Layout shell | Clay | Nuklear para paneles de prueba. |
| Layout documento | Subconjunto propio alineado con Roblox | Yoga para perfiles web y Flexbox adicionales. |
| Código | Scintilla + Tree-sitter | Componente alternativo si falla la integración de ventanas. |
| Assets | cgltf, ufbx, decodificadores seleccionados | Assimp y herramientas profesionales como workers. |
| Persistencia | yyjson + SQLite | Revisar solo si los perfiles muestran un problema concreto. |
| Matemática | cglm y funciones C | SIMD/ensamblador por rutina medida. |
| Luau | Herramientas oficiales con frontera C/worker | Componentes de análisis ejecutados externamente. |

La shell existente en Rust podrá alojar los mismos módulos C durante la transición. Para la distribución más ligera se comparará la shell C propuesta con la anterior midiendo memoria, tiempo de apertura, accesibilidad y costo de desarrollo. La decisión final se tomará con la misma escena y documento UI.

##### 10.3 Organización del código

| Directorio | Responsabilidad |
|---|---|
| core | IDs, errores, memoria, tipos y jobs. |
| document | Esquemas, cambios, undo, revisiones y migraciones. |
| ui | Componentes, layout, estados y accesibilidad. |
| code | Documentos fuente, parseo, diagnósticos y source maps. |
| render | Lista de dibujo, recursos y backends. |
| scene | Entidades, geometría y evaluación. |
| animation | Rigs, clips, curvas y bake. |
| assets | Importación, hash, caché y dependencias. |
| export | Generación Luau y perfiles de destino. |
| bridge | Protocolo, sesiones y aplicación de cambios. |
| workers | Media, conversión, compiladores e inferencia opcional. |
| asm/x86_64 y asm/aarch64 | Rutinas específicas seleccionadas por CPU. |
| integrations | Conectores por aplicación. |
| fixtures | Proyectos de compatibilidad y archivos de referencia. |

##### 10.4 Uso de ensamblador

Empezar con C portable y optimización del compilador. Medir tiempo total, fallos de caché, ancho de banda y costo de la rutina. Evaluar intrínsecos SIMD antes de una variante ensamblador escrita manualmente.

Candidatos: transformación masiva de vértices, skinning, mezcla de píxeles, resampling y algunas operaciones matemáticas por lotes. El parseo, el manejo de errores y la coordinación del documento permanecerán en código mantenible de alto nivel.

Toda variante ASM tendrá una implementación C de referencia, detección de instrucciones soportadas y pruebas diferenciales con tolerancias numéricas. x86-64 contará con una base compatible y variantes avanzadas solo cuando CPU y sistema operativo permitan usarlas. ARM64 tendrá su propia implementación, evaluada cuando se añada esa plataforma.

La incorporación exigirá una mejora medible del flujo completo y equivalencia funcional. Un ahorro de nanosegundos aislados no justifica complejidad sin impacto apreciable en el editor.

<a id="p1-s11"></a>

#### 11. Documento y persistencia

Proyecto como carpeta editable con manifiesto, fuentes, UI, escenas, originales y metadata. Paquete portable .creativity para compartir. El catálogo SQLite es regenerable a partir de documentos y metadatos necesarios, mientras el journal permite recuperar operaciones pendientes.

Campos obligatorios: schema_version, project_id, document_id, node_id, resource_id, revision, origin, dependencies y target_profiles. Las fuentes incluirán hash, dialecto, versión del adaptador y mapeo de spans a nodos.

Las transacciones agruparán edición de documento y parche de fuente. Escribir archivos temporales, confirmar contenido y reemplazar de forma atómica donde el sistema lo admita. Una recuperación no deberá combinar código de una revisión con preview persistido de otra sin marcar el desfase.

Originales, documentos editables y derivados tendrán ciclo de vida distinto. Los derivados podrán eliminarse de caché y regenerarse. La deduplicación considerará contenido, opciones, versión del algoritmo y destino.

<a id="p1-s12"></a>

#### 12. Integración con Roblox Studio

Plugin Luau con comunicación local mediante HttpService y servicio C/Rust en loopback. Emparejamiento por token de sesión, selección explícita del place y negociación de capacidades. El plugin inicia consultas de trabajo y devuelve ACK con revisión y errores.

Cada lote contendrá proyecto, sesión, batch_id, revisión base, revisión objetivo y operaciones tipadas. Aplicar únicamente clases y propiedades validadas. Repetir el mismo lote deberá devolver el resultado anterior sin duplicar instancias.

Identificar objetos mediante IDs estables. Registrar la última base confirmada y detectar modificaciones concurrentes. Ante conflicto, permitir conservar la versión local, la de Studio o crear una variante. No resolver silenciosamente una divergencia de propiedad.

La aplicación agrupará operaciones en el historial de Studio y conservará valores anteriores para compensar fallos parciales. Una operación de undo en Studio deberá notificarse y reconciliarse con el documento local.

| Contenido | Ruta |
|---|---|
| UI | Generar jerarquía o módulo Luau, según el proyecto. |
| Código de componente | Archivos con contratos y destino administrado. |
| Malla/textura | Exportar, subir por ruta admitida, resolver permisos y asignar ID. |
| Rig/clip | Validar estructura, preparar secuencia y publicar cuando corresponda. |
| Preview | Aplicar a una copia controlada y restaurar al finalizar. |

Si existe Rojo, un subárbol tendrá un único escritor seleccionado. En su alcance Creativity emitirá archivos para Rojo. En otros subárboles podrá usar su bridge. La publicación de assets y del juego se mostrará como acciones explícitas con resultados propios.

El modo ligero de Creativity permite crear y exportar offline. Ejecutar Studio sigue dependiendo de los requisitos de Studio y del equipo donde se realice la prueba.

<a id="p1-s13"></a>

#### 13. MCP y automatización

Una API de comandos común atenderá UI, CLI y servidor MCP. Operaciones de inspección, cambio de propiedad, importación, preview, exportación, validación y aplicación de lote compartirán lógica y resultados.

| Herramienta propuesta | Resultado |
|---|---|
| document.inspect | Estructura, revisión y capacidades. |
| ui.apply_commands | Cambios reversibles en el documento. |
| code.patch | Edición mínima con comprobación semántica. |
| preview.capture | Imagen y revisión del preview propio. |
| compatibility.report | Diferencias por destino y elemento. |
| animation.sample | Pose en un instante del clip. |
| export.run | Artefactos y recibos por recurso. |
| studio.diff / studio.apply | Comparación y aplicación de lote. |
| jobs.status / jobs.cancel | Estado y cancelación cooperativa. |

El MCP oficial de Studio será un adaptador adicional con su transporte y permisos documentados. El bridge y ese adaptador coordinarán la escritura. Registrar autor, origen, parámetros no sensibles y resultado de cada operación.

<a id="p1-s14"></a>

#### 14. Rendimiento y equipos sin GPU dedicada

##### 14.1 Perfiles de funcionamiento

| Perfil | Ruta | Capacidad objetivo |
|---|---|---|
| CPU básico | 2D en software y preview 3D simplificado | Diseño UI, edición de código, imágenes, transformaciones y escenas pequeñas. |
| CPU compatible | Rasterización software Mesa o equivalente validado | Mayor compatibilidad de preview 3D con costo adicional de CPU/RAM. |
| Gráficos integrados | Backend acelerado soportado por el dispositivo | Escenas moderadas y preview PBR acotado. |
| GPU dedicada | Backend acelerado con mayor presupuesto | Escenas más complejas y efectos adicionales. |

En CPU básico, elegir entre un pequeño rasterizador de propósito limitado y un módulo software existente tras medir tamaño y rendimiento. Un rasterizador propio de producción necesitaría clipping, profundidad, rasterización, sampling y manejo robusto de geometría. TinyRenderer sirve como referencia educativa para este prototipo. Mesa reduce trabajo de compatibilidad a costa de una dependencia más pesada.

##### 14.2 Presupuestos iniciales para validar

Los siguientes números son metas de ingeniería, sin mediciones realizadas. Registrar CPU, RAM, sistema, drivers y resolución exactos antes de aceptar resultados.

| Prueba | Equipo objetivo propuesto | Meta |
|---|---|---|
| Editor abierto con documento pequeño | x86-64, 8 GB RAM, sin GPU dedicada | Menos de 500 MB de memoria de proceso, excluyendo módulos externos. |
| Documento UI con 500 nodos simples | Perfil CPU básico, canvas 1280×720 | 30 FPS durante arrastre y actualización p95 menor a 200 ms. |
| Escritura en archivo UI de 1.000 líneas | Mismo equipo | Teclado fluido, preview válido p95 menor a 300 ms tras debounce. |
| Escena CPU de 20.000 triángulos visibles | Viewport interno 640×360, material simple | Objetivo 15 FPS, ajustar complejidad si falla. |
| Escena integrada de 100.000 triángulos visibles | iGPU identificada, 1280×720 | Objetivo 30 FPS con efectos acotados. |
| Paquete base de edición | Build release | Meta menor a 150 MB antes de módulos de media, modelos IA y conversores grandes. |

Un equipo con 4 GB se evaluará como perfil restringido después de estabilizar el de 8 GB. Las cifras de triángulos son fixtures, no límites universales. Overdraw, huesos, texturas y draw calls influyen también.

##### 14.3 Optimización del flujo

Redibujar por invalidación, dormir cuando no hay cambios, suspender previews ocultos, priorizar interacción sobre render, reducir resolución durante arrastre y reutilizar derivados. Aplicar carga diferida, LOD, culling, atlas y límites de caché. Registrar tiempo de CPU, memoria y latencia sin mezclar estimaciones con mediciones.

Si el proyecto supera el presupuesto, proponer proxies, tamaño de texturas menor, iluminación horneada o un preview simplificado. La fuente de máxima calidad se conserva para exportar o renderizar después.

<a id="p1-s15"></a>

#### 15. Escalabilidad y extensiones

La API C será el contrato para shells, lenguajes y plugins. Cada extensión declarará capacidades, versión, recursos necesarios y formato de entrada/salida. Los procesos opcionales se iniciarán bajo demanda y finalizarán cuando queden inactivos.

El SDK multilenguaje empezará con C, Luau y JSON/RPC. Otros lenguajes podrán generar documentos sin incorporarse al proceso del editor. La edición bidireccional avanzada requerirá un plugin semántico específico.

Distribuir paquetes de funciones bajo demanda: importadores adicionales, media, render offline, integración con otros motores e IA local. ONNX podrá añadirse para asistencia en imágenes o búsqueda cuando exista un modelo validado. El núcleo de edición no dependerá de esos modelos.

Las migraciones del plan Rust se realizarán por límites de módulo. Primero exportación y recursos, después evaluación/render si los benchmarks lo justifican. Mantener una única fuente de datos por documento durante la transición.

<a id="p1-s16"></a>

#### 16. Hoja de ruta con puertas de aceptación

Estimaciones orientativas para un equipo de 3–5 personas con experiencia en gráficos, compiladores y herramientas. Cada fase se reestima al cerrar su prototipo. La cobertura completa de varios motores, lenguajes y edición avanzada es un programa de desarrollo de varios trimestres.

| Fase | Estimación | Entregable | Puerta de aceptación |
|---|---|---|---|
| 0 | 3–4 semanas | Prototipos de shell, CPU/GPU, código y bridge | Elegir stack con mediciones y riesgos de integración visibles. |
| 1 | 4–6 semanas | API C, documento UI, comandos, persistencia | Recuperar cambios, conservar IDs y ejecutar CLI. |
| 2 | 6–10 semanas | Diseño visual + Luau declarativo + preview | Edición bidireccional del subconjunto y 100 cambios sin pérdida. |
| 3 | 4–6 semanas | Exportación Roblox y bridge incremental | Enviar, actualizar, deshacer y reconectar sin duplicados. |
| 4 | 6–10 semanas | HTML/CSS y TS/TSX por subconjunto | Fixtures documentados y diagnósticos sobre funciones no traducidas. |
| 5 | 8–12 semanas | glTF/FBX, escena, materiales y perfiles ligeros | Misma escena reproducible en CPU/iGPU y exportación validada. |
| 6 | 8–14 semanas | Animator nativo y video básico | Rigs, clips, timing, preview y exportación con tolerancias. |
| 7 | 6–10 semanas | Blender/Godot y un conector comercial piloto | Intercambio de ida/vuelta sobre el subconjunto declarado. |
| 8 | Incremental | SIMD/ASM, SDK ampliado y render offline | Mejoras medidas con equivalencia y fallbacks. |

Las fases pueden solaparse cuando sus contratos estén estables. La prioridad funcional inicial será diseño/código/preview/Luau. El resto de motores se incorporará después de probar esa base.

<a id="p1-s17"></a>

#### 17. Backlog inicial priorizado

| ID | Prioridad | Tarea | Dependencia | Resultado comprobable |
|---|---|---|---|---|
| I001 | P0 | Fijar requisitos de perfiles CPU/iGPU | Ninguna | Hardware y fixtures definidos. |
| I002 | P0 | Comparar SDL/Sokol y raylib | I001 | Build, memoria y tiempos del mismo escenario. |
| I003 | P0 | Diseñar documento UI y ABI C | Ninguna | Esquema versionado y ownership documentado. |
| I004 | P0 | Integrar panel de código y parseo | I002 | Errores y spans estables durante escritura. |
| I005 | P0 | Adaptador Luau declarativo | I003, I004 | Fuente → UI → fuente equivalente. |
| I006 | P0 | Canvas, inspector y comandos | I003 | Undo y selección enlazada. |
| I007 | P0 | Preview CPU de UI | I002, I006 | UI usable con renderer software forzado. |
| I008 | P0 | Generador Instances/Luau | I005 | Salida comprobable en Studio. |
| I009 | P0 | Bridge con ACK e idempotencia | I008 | Reintentos sin duplicación. |
| I010 | P1 | Layout y simulación responsive | I006 | Resoluciones e idiomas de prueba. |
| I011 | P1 | HTML/CSS y TSX acotados | I005 | Reporte de equivalencias por propiedad. |
| I012 | P1 | Persistencia transaccional y cambios externos | I003, I005 | Recuperación y conflictos reproducibles. |
| I013 | P1 | cgltf/ufbx y contrato de materiales | I003 | Modelos de referencia normalizados. |
| I014 | P1 | Escena CPU/iGPU y LOD | I013 | Presupuestos medidos. |
| I015 | P1 | RigDocument y Animator | I013, I014 | Clip equivalente en Studio. |
| I016 | P2 | Conectores Blender/Godot | I013 | Intercambio con metadata de origen. |
| I017 | P2 | Conector Unity/Unreal/CryEngine por versión | I016 | Matriz validada del motor elegido. |
| I018 | P2 | API MCP y SDK de generadores | I003, I009 | Mismo comando desde UI, CLI y MCP. |
| I019 | P2 | Perfilado y optimizaciones SIMD/ASM | I007, I014 | Mejora del flujo completo documentada. |
| I020 | P3 | USD/MaterialX/render offline | I013 | Conversión con pérdidas explícitas. |

<a id="p1-s18"></a>

#### 18. Calidad, pruebas y entrega

La aceptación comprobará los recorridos completos del usuario y casos de fallo concretos.

- Edición bidireccional con comentarios, funciones, propiedades calculadas y bucles. Verificar que una modificación visual cambia solo los nodos previstos.
- Comparación semántica fuente → documento → fuente, con IDs estables y tolerancias de layout especificadas.
- Recuperación tras cierre durante guardado, error de parseo, worker caído o pérdida de conexión.
- Equivalencia visual con capturas por perfil y comparación adicional en Studio. Diferencias de texto y antialiasing tendrán tolerancias justificadas.
- Validación de archivos grandes, corruptos y referencias externas, con límites de recursos y cancelación.
- Pruebas diferenciales C/SIMD/ASM, incluyendo entradas límite y CPUs sin las extensiones opcionales.
- ASan/UBSan y análisis estático en builds de desarrollo cuando el toolchain lo permita. Verificar ownership y uso de memoria a través de la ABI.
- Fixtures FBX/glTF con ejes diferentes, escalas negativas, rigs asimétricos y materiales transparentes.
- Carga en equipos reales con gráficos integrados y ejecución software forzada. Registrar p50/p95/p99 y percentiles de frames.
- Pruebas de montaje/desmontaje de UI generada para detectar conexiones o recursos que quedan vivos.

Cada release incluirá matriz de capacidades, paquetes instalados, versiones de adaptadores y un diagnóstico exportable sin credenciales. La entrega del plan actual no constituye un benchmark ni una implementación de estas pruebas.

<a id="p1-s19"></a>

#### 19. Riesgos concretos y respuesta

| Riesgo | Respuesta de diseño |
|---|---|
| Intentar ejecutar la lógica específica de todos los motores | Contratos comunes y adaptadores semánticos con alcance medible. |
| Expectativa de cualquier lenguaje con conversión perfecta | Publicar dialectos, subconjuntos y modo de generación para otros lenguajes. |
| Perder código escrito a mano al editar visualmente | CST, source maps, parches mínimos y pruebas de equivalencia. |
| Peso excesivo por reutilizar muchas bibliotecas | Seleccionar una opción por función y descargar módulos grandes bajo demanda. |
| CPU insuficiente para escenas complejas | Perfiles, proxies, resolución dinámica y render final diferido. |
| Ensamblador difícil de mantener | Referencia C, detección de CPU y aceptación por benchmark. |
| Desfase entre preview local y Studio | Reporte de fidelidad y pruebas en el destino. |
| Componentes con restricciones de distribución | Revisar licencia y dependencias de la revisión incorporada. |
| Interoperabilidad parcial de materiales o física | Horneado, simplificación y validación por motor. |
| Doble escritura entre bridge, Rojo y MCP | Propietario único por subárbol y revisión de lote. |

<a id="p1-s20"></a>

#### 20. Primer incremento recomendado

Construir un documento con un panel, texto, imagen y botón. Mostrar código Luau declarativo a la izquierda y canvas a la derecha. Cambiar el ancho del botón desde el inspector y desde el código. Comprobar que ambas acciones actualizan la vista y que un error temporal conserva la última revisión válida.

Exportar esa UI a Studio, editar el texto, actualizar el mismo objeto y deshacer. Repetir en modo de render por CPU forzado. Guardar/reabrir el proyecto y verificar IDs, fuente y handlers.

Después añadir un modelo glTF pequeño en un panel de preview, un clip y una variante de material. Esa ampliación valida el paso hacia un motor común de UI, escena y animación sin depender de completar todos los conectores.

**Definición de terminado del primer incremento:** flujo completo visual ↔ código → preview → Luau → Studio, con recuperación de errores, un reporte de capacidades y resultados medidos en el equipo objetivo.

<a id="p1-s21"></a>

#### 21. Fuentes técnicas y alcance de verificación

Los enlaces de las tablas de la sección 3 constituyen el inventario principal de repositorios revisados. Los enlaces siguientes respaldan decisiones que requieren documentación de plataforma o condiciones específicas.

| Tema | Fuente primaria | Uso en el plan |
|---|---|---|
| Render 2D por software | [SDL_CreateSoftwareRenderer](https://wiki.libsdl.org/SDL3/SDL_CreateSoftwareRenderer) | Confirmar ruta de dibujo por CPU a una superficie. |
| Render 3D por CPU | [Mesa LLVMpipe](https://docs.mesa3d.org/drivers/llvmpipe.html) | Evaluar rasterización software y requisitos. |
| Luau y API del lenguaje | [Luau](https://github.com/luau-lang/luau) | Reutilizar VM/análisis y distinguirlos de APIs de Studio. |
| Comunicación con Studio | [HttpService en plugins](https://create.roblox.com/docs/cloud-services/http-service) | Comunicación local y permisos del plugin. |
| Importación Roblox | [Importer](https://create.roblox.com/docs/studio/importer) | Matriz de formatos del destino. |
| Publicación de recursos | [Assets usage guide](https://create.roblox.com/docs/cloud/guides/usage-assets) | Validar tipos y operaciones antes del envío. |
| Animación Roblox | [Animation Editor](https://create.roblox.com/docs/animation/editor) | Rigs, guardado y publicación de clips. |
| Godot | [Motor](https://github.com/godotengine/godot) y [licencias](https://docs.godotengine.org/en/stable/about/complying_with_licenses.html) | Alternativa de reutilización y avisos requeridos. |
| Unity | [UnityCsReference](https://github.com/Unity-Technologies/UnityCsReference) y [glTFast](https://github.com/Unity-Technologies/com.unity.cloud.gltfast) | Diferenciar referencia del motor y biblioteca concreta de intercambio. |
| Unreal | [Acceso oficial a código](https://www.unrealengine.com/ue-on-github) y [UnrealSharp](https://github.com/UnrealSharp/UnrealSharp) | Evaluar integración dentro del entorno autorizado. |
| CryEngine | [Repositorio público de acceso](https://github.com/CRYTEK/CRYENGINE_ReadMe) | Requisitos de acceso al código y validación posterior del conector. |
| Blender | [Código](https://github.com/blender/blender) y [licencia](https://docs.blender.org/manual/es/3.3/getting_started/about/license.html) | Intercambio, render externo y evaluación de reutilización. |

Las referencias Roblox ya revisadas en el plan maestro deberán comprobarse otra vez al implementar cada adaptador. Las consultas actuales cubren documentación pública y repositorios accesibles. La revisión no fija versiones por suposición ni garantiza que un enlace accesible sea suficiente para compilar o redistribuir el componente.

Antes de desarrollar cada módulo se completará una ficha con revisión exacta, build reproducible, tamaño, licencia, pruebas de entrada/salida y costo de integración. Los objetivos de ligereza, FPS y latencia se aceptarán únicamente tras medición.

### Parte 2 · Complementos y relaciones entre modelos

Plan complementario 1.0 · 3 de diciembre de 2026 · Diseño propuesto para el motor C y el editor de Creativity. Las funciones y pruebas descritas son objetivos de desarrollo.

<a id="p2-s1"></a>

#### 1. Visión

Un creador selecciona una mochila, pulsa **Unir al rig**, señala la espalda y elige **Fijo**. Después selecciona el llavero de la mochila, elige **Colgar** y activa **Chocar con el escenario**. Al reproducir una caminata, la mochila sigue al personaje y el llavero oscila. Puede ajustar el resultado en el visor y enviarlo a Studio.

El mismo editor ofrece un centro de complementos. Un complemento puede añadir un preajuste de unión, un importador o una herramienta del programa conectado. Cada ficha identifica dónde se instala, dónde se ejecuta y qué acciones se pueden iniciar desde Creativity.

<a id="p2-s2"></a>

#### 2. Supuestos y decisiones · Assumption Ledger

| Decisión | Efecto para el creador |
|---|---|
| Creativity, Blender y Studio son tres destinos de instalación | Cada proyecto registra qué herramientas necesita y en qué aplicación se habilitan. |
| Los complementos de terceros usan las APIs de su anfitrión | Blender ejecuta los que dependen de Python y bpy. Studio ejecuta los que utilizan su API de plugins. Las operaciones integradas requieren un adaptador explícito. |
| La primera versión admite objetos rígidos y articulados | Una tela deformable, una cadena de cuerpos y una animación horneada aparecen como opciones distintas. |
| Windows es el primer entorno de prueba | Las versiones concretas de Blender y Studio se registran al certificar cada flujo. |

<a id="p2-s3"></a>

#### 3. Referencias de implementación

| Recurso | Qué aprovechar | Primera decisión |
|---|---|---|
| [Blender](https://github.com/blender/blender) | Operadores Python, armaduras y gestión de extensiones en el anfitrión | Crear un complemento puente pequeño. |
| [Roblox Studio](https://create.roblox.com/docs/studio/plugins) | Instalación desde Creator Store y guardado de plugins locales | Usar el flujo oficial de Studio y desarrollar Creativity Bridge en Luau. |
| [Jolt Physics](https://github.com/jrouwe/JoltPhysics) | Cuerpos rígidos, articulaciones y consultas de contacto | Probar como backend local opcional detrás de la API C. |
| [cglm](https://github.com/recp/cglm) | Transformaciones y cuaterniones | Calcular anclajes locales y conservar la pose al unir. |
| [ufbx](https://github.com/ufbx/ufbx) y [cgltf](https://github.com/jkuhlmann/cgltf) | Importación de jerarquías y poses de referencia | Reconstruir el vínculo mediante identificadores de origen y un mapa de articulaciones. |
| [rbx-dom](https://github.com/rojo-rbx/rbx-dom) y [Rojo](https://github.com/rojo-rbx/rojo) | Serialización de modelos y flujo de archivos | Ofrecer exportación local para los proyectos administrados con Rojo. |

<a id="p2-s4"></a>

#### 4. Centro de complementos

La ficha muestra autor, procedencia, versión, anfitrión requerido, compatibilidad comprobada y acciones disponibles. La biblioteca se filtra por «Instalados», «Necesarios para este proyecto» y por destino.

| Origen | Acción desde Creativity | Cuándo mostrar «Listo» |
|---|---|---|
| Paquete propio de Creativity | Inspeccionar manifiesto, resolver dependencias e instalar en el perfil elegido | El cargador registra la versión y la capacidad solicitada. |
| Extensión moderna de Blender | Seleccionar instalación de Blender y repositorio. Validar el paquete y usar la operación de instalación disponible en esa versión | Blender confirma que la extensión está instalada y habilitada. |
| Add-on clásico de Blender | Identificar ZIP o archivo Python y guiar su instalación mediante el mecanismo admitido por esa versión | El usuario o el puente confirma su activación en Blender. Identificar cuál fue la comprobación. |
| Plugin publicado de Studio | Abrir la ficha correcta del Creator Store y completar instalación o adquisición con Studio | Para plugins cooperantes, verificar la conexión. Para otros, registrar «confirmado por el usuario». |
| Plugin local propio de Studio | Preparar el proyecto y guiar «Save as Local Plugin» dentro de Studio | El plugin arranca y, si ofrece integración, comunica su versión. |

Una herramienta instalada puede usarse en su anfitrión aunque no ofrezca comandos remotos. Por ejemplo, Creativity puede enviar un rig a Blender, abrirlo para edición manual y recuperar la selección exportada. Si existe un adaptador para una operación concreta, también podrá ofrecer un botón directo.

<a id="p2-s5"></a>

#### 5. Asistente visual de unión

1. **Seleccionar objeto.** El visor marca el objeto que se va a mover. Para un modelo de varias piezas propone una raíz y resalta las piezas incluidas.
2. **Elegir destino.** Pulsar sobre el hueso, pieza o punto de montaje. Mano, espalda y cabeza son sugerencias corregibles. Los rigs personalizados permiten guardar equivalencias.
3. **Elegir comportamiento.** Fijo, gira sobre un eje, cuelga o se deforma con el rig.
4. **Colocar.** Elegir «Mantener donde está» o «Encajar en el anclaje». Mover y girar el agarre en el visor. Una silueta muestra la pose anterior.
5. **Probar y aplicar.** Reproducir reposo, caminata o un clip del proyecto. Un solo paso de deshacer retira la unión y restaura la configuración anterior.

En modo sencillo aparecen **Movimiento**, **Recorrido**, **Peso** y **Con qué choca** según el comportamiento. El inspector avanzado expone valores, unidades, ejes y propiedades resultantes por destino. La opción de deformación abre un flujo de skinning que requiere una malla con pesos o una etapa explícita para asignarlos.

<a id="p2-s6"></a>

#### 6. Preajustes, colisiones y controles

| Elección del usuario | Configuración propuesta | Qué comprobar en el visor |
|---|---|---|
| Fijar una mochila | Anclaje dorsal y desplazamiento editable | Conserva su pose relativa cuando gira el torso. |
| Colgar un llavero | Cuerpo dinámico y articulación con límite angular | El arco visible muestra hasta dónde puede oscilar. |
| Abrir una tapa | Bisagra con eje local y topes | La flecha indica el sentido de apertura. |
| Añadir un colgante a una cadena | Cuerpos independientes y unión por eslabón | Resaltar contactos entre eslabones vecinos que produzcan vibración. |
| Vestir una manga | Deformación por huesos y pesos | Revisar el pliegue en el codo con dos poses extremas. |

La matriz de colisión distingue **propietario**, **otros personajes**, **escenario** y **accesorios**. «Ignorar solo al propietario» requiere identificar al personaje concreto. Un grupo global que ignore a todos los personajes cambiaría el comportamiento. En Studio se evaluarán exclusiones por pareja cuando haga falta esa distinción, con un presupuesto por avatar. Los colisionadores simples podrán verse y editarse por separado de la malla.

<a id="p2-s7"></a>

#### 7. Integración con Creativity Animator

El editor conserva la pose base y usa una copia del rig para probar. En cada paso evalúa la animación, coloca los anclajes cinemáticos, avanza la simulación y dibuja los objetos dinámicos. Cada cuerpo tiene un único responsable de su pose en ese paso.

Para una cinemática se podrá guardar el movimiento simulado en claves. Para un accesorio que deba reaccionar a una pared durante el juego, exportar la articulación física. El panel mostrará la ruta elegida y permitirá comparar un movimiento horneado con una nueva simulación.

<a id="p2-s8"></a>

#### 8. Motor de relaciones

Cada relación conecta dos extremos identificados mediante objeto, articulación y marco local. Mantener por separado jerarquía de transformación, deformación, restricciones físicas y filtros de contacto. Así se puede ignorar la colisión entre dos piezas sin cambiar su parentesco.

Al elegir «Mantener donde está», con matrices de vectores columna, calcular el desplazamiento como `inversa(anclaje_mundo) × objeto_mundo`. Al evaluar una unión fija, recomponer `anclaje_mundo × desplazamiento`. Para una bisagra o rótula se guardan marcos en ambos cuerpos y límites en coordenadas locales. Ante escala no uniforme o matriz singular, resaltar el extremo afectado y ofrecer corregir su transformación antes de simular.

Rechazar ciclos de parentesco y dos controladores incompatibles para un mismo cuerpo. Un lazo de restricciones físicas se evalúa según la capacidad del solver y se muestra como tal. Si se elimina un hueso, conservar el vínculo pendiente y ofrecer reasignarlo con vista previa.

<a id="p2-s9"></a>

#### 9. Equivalencias de exportación

| Intención | Blender | Roblox Studio |
|---|---|---|
| Seguir rígidamente una articulación | Parentesco al hueso con desplazamiento | WeldConstraint entre BaseParts o sistema de accesorio con attachments compatibles. |
| Girar en un eje | Restricción de cuerpo rígido tipo bisagra | HingeConstraint con dos attachments y ejes alineados. |
| Oscilar alrededor de un punto | Restricción puntual para giro libre. Para límites, evaluar una restricción angular apropiada | BallSocketConstraint con límites de inclinación y giro según el perfil. |
| Deformar la malla | Armature modifier y grupos de vértices | Malla con skinning y huesos compatibles tras importación. |
| Evitar contacto entre dos cuerpos | Desactivar colisión entre cuerpos vinculados si la configuración lo permite | NoCollisionConstraint entre las dos BaseParts. |

Un Bone de una malla deformable y un cuerpo físico tienen funciones distintas. Si se elige un Bone para colgar un objeto y el destino necesita BaseParts, proponer una pieza física del rig con anclaje compatible. Para un hueso que se mueve independientemente de esa pieza, ofrecer un proxy animado sujeto a validación o una salida horneada. Marcar cualquier pérdida antes de exportar.

<a id="p2-s10"></a>

#### 10. Arquitectura

El núcleo C gestiona identificadores, marcos locales, historial y comandos. Un adaptador de física recibe cuerpos y articulaciones a través de la ABI C. El escritorio Rust consume los mismos comandos que la CLI. Los conectores Python y Luau traducen la intención a operaciones del anfitrión.

El gestor distingue paquetes, instalaciones y sesiones. Una instalación existe en un anfitrión concreto. Una sesión expone comandos disponibles en ese momento. El editor puede abrir un proyecto con el anfitrión desconectado y preparar cambios para la siguiente conexión.

<a id="p2-s11"></a>

#### 11. Persistencia y ciclo de vida

Guardar por relación su ID, extremos, modo, desplazamientos, límites, masa o densidad elegida, forma de colisión, filtros y versión de esquema. Un archivo de dependencias registra identificador del complemento, versión requerida, origen y hash cuando existe un paquete verificable.

Preparar actualizaciones en una ubicación temporal, validar y activar. Para complementos propios, conservar la última versión válida. Para Blender o Studio usar la gestión de versiones disponible en el anfitrión e indicar si admite reversión. Al desactivar un proveedor, conservar sus datos como pendientes para reactivarlo después. Al desinstalar, mostrar qué proyectos dependen de él.

<a id="p2-s12"></a>

#### 12. Aplicación en Studio

El plugin recibe un lote con la revisión del rig. Primero valida extremos, cuerpos anclados y compatibilidad. Después crea attachments y restricciones dentro del alcance administrado, registra un único cambio en el historial y devuelve los IDs aplicados. Un reintento usa el mismo ID de lote.

Para un accesorio compuesto, unir internamente sus piezas rígidas y dejar libres las que deban articularse. Comprobar si una pieza anclada inmoviliza el conjunto y si el accesorio altera la masa o el movimiento del personaje. Probar el resultado en modo de juego con servidor y dos clientes cuando intervenga la física replicada.

<a id="p2-s13"></a>

#### 13. MCP y automatización

Exponer consultas de complementos activos, anclajes y relaciones. Ofrecer comandos tipados para previsualizar una unión, aplicar un preajuste y exportar el cambio. Una receta podrá equipar diez variantes de una mochila usando el mismo punto dorsal y devolver un resultado por modelo. Las operaciones remotas disponibles serán las que declare cada conector.

<a id="p2-s14"></a>

#### 14. Rendimiento en PC modestas

Usar cajas, cápsulas o envolventes simples para la previsualización. Simular solo la selección durante el ajuste y permitir congelar el resto. Medir por separado dibujo, actualización de huesos y simulación para saber qué limita la interacción.

Prueba propuesta en el perfil CPU del plan anterior, con 8 GB de RAM y sin GPU dedicada. Cargar un avatar, una mochila y ocho cuerpos articulados. Registrar latencia p95 al mover el anclaje y tiempo por paso durante una caminata de 30 segundos. Meta inicial de interacción inferior a 200 ms. La medición en Studio se hace por separado.

<a id="p2-s15"></a>

#### 15. SDK para nuevos complementos

El manifiesto de un complemento propio declara versión de API, anfitrión, comandos, dependencias y permisos solicitados. Los puntos de extensión iniciales serán preajustes, detectores de sockets, validadores y exportadores. Un preajuste puede ser un paquete de datos sencillo. Para una integración ejecutable, el adaptador devolverá una propuesta de cambio que el editor pueda visualizar y deshacer.

<a id="p2-s16"></a>

#### 16. Fases de entrega

| Fase | Resultado usable | Puerta de aceptación |
|---|---|---|
| 1 | Asistente local y unión fija | Equipar y retirar la mochila sin salto de pose. |
| 2 | Centro de complementos y dos puentes | Instalar un paquete de Creativity, una extensión de Blender y un plugin de Studio por sus rutas respectivas. Mostrar el estado real de cada uno. |
| 3 | Colisiones y articulaciones | El llavero cuelga, tiene límites visibles y respeta los contactos seleccionados. |
| 4 | Exportación, historial y recuperación | Reenviar sin duplicar, deshacer y reasignar una relación tras modificar el rig. |
| 5 | SDK de terceros y recetas | Un paquete externo añade un preajuste funcional sin modificar el núcleo. |

<a id="p2-s17"></a>

#### 17. Backlog inicial

Prioridad P0 para esquema de relaciones, conservación de pose, selección de anclajes, deshacer, detección del anfitrión y estado de instalación. P1 para rótulas, bisagras, formas de colisión y exportación. P2 para cadenas, horneado, equivalencias entre rigs y recetas por lotes. Cada incremento debe cerrar al menos un recorrido completo de la tabla anterior.

<a id="p2-s18"></a>

#### 18. Pruebas de aceptación

- Instalar una extensión compatible de Blender y distinguir una versión incompatible, un add-on clásico y una instalación deshabilitada.
- Abrir desde Creativity un plugin del Creator Store, completar su instalación en Studio y mostrar cómo se comprobó. Reabrir el proyecto con Studio cerrado.
- Unir el objeto desde una pose rotada, reproducir y deshacer. Comparar las matrices antes y después con tolerancia de 0,1° y 1 mm en la escena de referencia.
- Colgar un objeto que toque el suelo e ignore al propietario. Acercar otro personaje y comprobar la regla configurada para ese contacto.
- Guardar, renombrar el hueso, reimportar y conservar la unión por identidad cuando esté disponible. Pedir reasignación si la correspondencia es ambigua.
- Interrumpir un envío a mitad de un lote y reintentarlo. Debe quedar una sola articulación con sus dos extremos correctos.

<a id="p2-s19"></a>

#### 19. Riesgos y decisiones de recuperación

Si un plugin de terceros carece de interfaz de automatización, abrir el trabajo en su aplicación y ofrecer reimportación del resultado. Si cambian una versión o un permiso, mostrar la capacidad concreta que dejó de estar disponible. Para paquetes que ejecutan código, mostrar procedencia y permisos antes de activarlos. El aislamiento efectivo depende también del anfitrión.

Si una unión vibra, mostrar ejes, límites, cuerpos superpuestos y colisionadores implicados. Si la simulación difiere entre Blender y Studio, guardar ambas configuraciones por destino y ofrecer el horneado para tomas que necesiten movimiento reproducible.

<a id="p2-s20"></a>

#### 20. Primer caso de extremo a extremo

El proyecto de muestra incluye un R15, una mochila y un llavero. El creador instala un paquete de preajustes, elige la espalda, encaja la mochila y cuelga el llavero de un aro. Reproduce la caminata y reduce el ángulo desde el visor. Envía el resultado a Studio y activa la vista de colisionadores para revisarlo.

El incremento termina cuando puede cambiar de mochila, conservar el llavero en el aro equivalente y restaurar la configuración anterior con deshacer. Esta prueba une en una misma tarea instalación, relación, física, edición visual y sincronización.

<a id="p2-s21"></a>

#### 21. Fuentes y estado de verificación

Documentación del [gestor de extensiones de Blender](https://docs.blender.org/manual/id/dev/advanced/command_line/extension_arguments.html), [plugins de Roblox Studio](https://create.roblox.com/docs/studio/plugins), [WeldConstraint](https://create.roblox.com/docs/reference/engine/classes/WeldConstraint), [BallSocketConstraint](https://create.roblox.com/docs/reference/engine/classes/BallSocketConstraint) y [NoCollisionConstraint](https://create.roblox.com/docs/reference/engine/classes/NoCollisionConstraint).

Las rutas documentadas sustentan el diseño. La compatibilidad de paquetes concretos, la estabilidad de los accesorios y el rendimiento quedan pendientes de los prototipos en ambos anfitriones.

---

# Parte C — Texturizado de Quixel Mixer y simulación de Houdini

### Texturizado inspirado en Quixel Mixer

| ID | Función propuesta | Qué podrá hacer el creador |
|---|---|---|
| M01 | Pila de superficies PBR | Apilar metal, pintura y polvo. Reordenar capas, variar opacidad por canal y aislar una capa para inspeccionarla. |
| M02 | Pintura multicanal 3D | Pintar una raya que cambie color, rugosidad y relieve con un trazo. Guardar presión, pincel, semilla y canales para repetir o deshacer. |
| M03 | Máscaras procedurales | Combinar ruido, pendiente, curvatura, oclusión y selección por material. Mostrar el peso resultante sobre la malla. |
| M04 | Mezcla por altura | Rellenar grietas con barro usando umbral y transición. Derivar normales del relieve para el perfil Roblox. |
| M05 | Proyección y costuras | Elegir UV o proyección triplanar, ver la transición sobre una costura y hornear el resultado sobre las UV de destino con margen. |
| M06 | Conjuntos por pieza | Compartir la receta entre torso, placas y accesorios. Cada conjunto conserva resolución y excepciones propias. |
| M07 | Horneado desde malla de detalle | Transferir normales y producir mapas auxiliares de curvatura, posición y oclusión. Mostrar por cara los rayos sin intersección. |
| M08 | Inspector de canales | Aislar cada canal, distinguir color sRGB de datos lineales y comprobar orientación de normales con una luz móvil. |
| M09 | Presets de exportación | Exportar mapas separados para Studio o canales empaquetados para otro destino. Guardar resolución, convención de normales y espacio de color en la receta. |
| M10 | Biblioteca de materiales propios | Guardar una receta con miniatura, parámetros, procedencia y archivos requeridos. Distribuir ejemplos propios y registrar las condiciones de cada recurso externo. |

[Documentación de capas](https://docs.quixel.com/mixer/1/en/topic/surface-layer.html) · [Exportación de texturas](https://docs.quixel.com/mixer/1/en/topic/exporting.html)

### Partículas y simulación inspiradas en Houdini

| ID | Función propuesta | Qué podrá hacer el creador |
|---|---|---|
| H01 | Emisores por punto, superficie o máscara | Elegir un socket, una cara o una región pintada. Distribuir nacimientos con semilla y densidad por área. |
| H02 | Atributos por partícula | Editar vida, edad, velocidad, tamaño y color. Inspeccionar una partícula identificada mientras avanza la línea de tiempo. |
| H03 | Fuerzas y campos | Combinar gravedad, arrastre, viento y vórtices. Dibujar el campo y comparar trayectorias antes de hornear. |
| H04 | Colisión y eventos secundarios | Hacer que una gota rebote o genere salpicaduras. Registrar punto, normal, instante y objeto alcanzado. |
| H05 | Grafo procedural | Conectar emisión, fuerzas, integración, colisión y salida en puertos tipados. Mostrar el primer nodo que produzca un valor inválido. |
| H06 | Distribución e instancias | Sembrar piedras o remaches sobre una malla con distancia mínima. Convertir una selección en objetos editables y estimar su coste. |
| H07 | Cuerdas, telas y granos | Fijar extremos o vértices, ajustar rigidez y ensayar una simulación por restricciones. Elegir entre articulaciones admitidas, animación horneada compatible o uso local. |
| H08 | Humo y fuego volumétricos | Simular densidad, temperatura y velocidad sobre una región acotada. Capturar el volumen desde una cámara para generar un efecto de humo exportable. |
| H09 | Fragmentación preparada | Fracturar una pieza fuera de la ejecución del juego, agrupar fragmentos y generar una versión simplificada con pivotes identificables. |
| H10 | Variantes por lotes | Barrer semilla, viento o densidad, generar miniaturas y conservar la combinación elegida junto con su coste. |
| H11 | Caché temporal | Fijar paso de simulación y guardar puntos de recuperación. Al editar una fuerza en el segundo tres, invalidar los resultados posteriores afectados. |
| H12 | Generador de flipbooks | Capturar RGBA, reservar margen entre celdas, revisar bordes transparentes y reproducir el atlas con una disposición admitida por el perfil Studio. |

[Atributos de partículas](https://www.sidefx.com/docs/houdini/dopparticles/attributes.html) · [Vellum](https://www.sidefx.com/docs/houdini/vellum/overview.html) · [Generación de flipbooks](https://www.sidefx.com/docs/houdini/nodes/out/labs--flipbook_textures-1.0.html)

---

# Parte D — Implementaciones propias propuestas

| ID | Función propuesta | Qué podrá hacer el creador |
|---|---|---|
| C01 | Pintar dónde nace un efecto | Pintar óxido en las juntas y conectar esa máscara a partículas de polvo. En Studio, aproximar la distribución con puntos de emisión limitados por presupuesto. |
| C02 | Convertir contactos en desgaste | Reproducir una puerta articulada y acumular sus contactos sobre las UV del marco. Aceptar el resultado como capa editable y repetir con una bisagra distinta. |
| C03 | Transferir un efecto entre rigs | Guardar la intención «sale de la muñeca». Al cambiar de personaje, revisar el socket sugerido, su orientación y la escala antes de aceptar. |
| C04 | Vincular efectos al animador nativo | Colocar una ráfaga en una marca del clip. Emitir un manifiesto marca–emisor y ofrecer un controlador Luau que el creador pueda revisar y probar. |
| C05 | Comparar el original con la salida jugable | Sincronizar dos vistas con cámara y reloj comunes. Una reproduce el grafo local y otra su aproximación de exportación. Añadir una captura desde Studio para la verificación final. |
| C06 | Rastrear un cambio hasta Studio | Seleccionar un emisor o mapa generado y localizar su máscara, capa, rig y revisión de origen. Tras retocar el polvo, mostrar exactamente qué recursos se regenerarán. |
| C07 | Reducir coste conservando la silueta | Comparar variantes con menos partículas, menor atlas o menos emisores. El creador fija el rasgo prioritario, por ejemplo la duración del destello. |
| C08 | Completar recetas desde complementos y MCP | Un complemento registra un operador tipado. MCP solicita probar semillas y devuelve previsualizaciones, costes y un cambio aplicable desde el editor. |
