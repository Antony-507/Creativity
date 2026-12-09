# Creativity — Fases 0 a 8, interfaz tipo Roblox Studio

Aplicación de escritorio en Rust para diseñar interfaces y sincronizarlas con
Roblox Studio, según `Creativity.md` (Parte A, plan maestro). Incluye las fases 0 a 8 (con 5A y 5B). La
**Fase 0 / primer incremento (§20)** es un HUD de vida, un botón de habilidad y
una imagen que se editan en Creativity, se envían al mismo `ScreenGui` de
Studio, se deshacen en Studio y sobreviven a desconectar/reconectar sin
duplicarse.

> Los archivos anteriores de esta carpeta (`index.html`, `editor.js`,
> `model.js`, `desktop/`) no se modificaron.

## Probar en 5 minutos (Windows)

**Instalar:** ejecuta `dist\Instalar-Creativity.exe`. Se instala solo para tu usuario, sin
permisos de administrador, en `%LOCALAPPDATA%\Programs\Creativity`, con acceso en el menú Inicio
(y en el escritorio si lo dejas marcado). Se desinstala desde Configuración › Aplicaciones o con
`desinstalar.exe` en la carpeta de instalación; tus proyectos no se tocan.

Los ejecutables sueltos también están en `dist/`.

1. **Instalar el plugin de Studio**
   En Creativity, pestaña *Studio → Instalar plugin*, o
   `dist\creativity-cli.exe plugin install`
   (copia `CreativityBridge.rbxmx` a `%LOCALAPPDATA%\Roblox\Plugins`; también
   puedes copiar a mano `dist\CreativityBridge.rbxmx`). Reinicia Studio.
2. **Abrir Creativity**: `dist\Creativity.exe` → *Nuevo proyecto con la
   plantilla HUD…* y elige una carpeta vacía.
3. **Conectar**: en Studio abre un place, pestaña *Plugins → Creativity →
   Bridge*, escribe el código de 6 dígitos que muestra Creativity y pulsa
   *Conectar*. La primera vez Studio pedirá permiso HTTP para `127.0.0.1`:
   acéptalo.
4. **Enviar**: en Creativity pulsa *Enviar a Studio*. Aparece
   `StarterGui > CreativityHUD`.
5. **Ciclo completo**: cambia el texto, tamaño o color (inspector o arrastrando
   en el canvas) y vuelve a enviar tres veces; en Studio no debe haber copias.
   Pulsa Ctrl+Z en Studio: se deshace el lote entero y Creativity lo marca como
   «Studio tiene N cambios propios» sin reenviarlo; *Forzar Creativity* lo
   reaplica. Desconecta y vuelve a conectar: solo se envía lo que cambió.

La imagen del botón se previsualiza localmente. Para publicarla en Roblox:
guarda una API key de Open Cloud (permisos `asset:read` y `asset:write`) con
`creativity-cli set-key` (se guarda en el Administrador de credenciales de
Windows), escribe el propietario (`user:<id>` o `group:<id>`) en el inspector
de `AbilityIcon` y pulsa *Subir a Roblox y asignar ID*.

## Interfaz

Distribución de Roblox Studio: cinta con pestañas (*Inicio, Interfaz,
Diseño, Gráfico, Escena 3D, Animación, Vídeo, Ver, Studio*), Explorador, Propiedades por categorías, Salida y
barra de estado. El panel izquierdo sigue a la pestaña activa: *Inicio* → Objetos, *Interfaz* → Código, *Diseño* → Diseño,
*Gráfico* → Gráficos, *Escena 3D* → Escenas, *Animación*, *Vídeo* y *Studio* → su panel; *Ver* mantiene el actual. Los
paneles se redimensionan y se ocultan en *Ver*.

*Archivo → Configuración…* guarda escala de la interfaz, abrir el último proyecto, autoguardado, cuadrícula, ajuste,
pausa del código y puerto del puente. *Archivo → Opciones avanzadas* abre las carpetas del proyecto, comprueba el
documento, vacía la caché de imágenes, restablece los paneles y copia información para soporte. Cada menú de clic
derecho termina en *Opciones avanzadas* (copiar id, nombre, propiedades o Luau; ver en el código; quitar propiedades).

| Acción | Atajo |
|---|---|
| Seleccionar, Mover, Escalar | Ctrl+1, Ctrl+2, Ctrl+3 |
| Zoom, desplazar, encajar | rueda, botón central o espacio+arrastrar, F |
| Mover 1 px o 10 px | flechas, Mayús+flechas |
| Cambiar nombre | F2 o doble clic en el Explorador |
| Editar texto | doble clic en el lienzo |
| Enviar a Studio | Ctrl+Enter |
| Comandos | Ctrl+K |

**En vivo** envía cada cambio a Studio automáticamente. Usa el mismo lote con
fusión que *Enviar*: no pisa lo editado en Studio, se detiene ante conflictos y
espera durante Play. Empieza desactivado en cada proyecto.

## Fase 1 — núcleo

Puerta del plan: **guardar, reabrir y recuperar una edición interrumpida**.

- **Recuperación**: cada cambio se escribe primero en `journal/edits-<documento>.jsonl`.
  Si Creativity se cierra sin guardar (corte de luz, cuelgue), al reabrir el
  proyecto aparece «Recuperar cambios» con *Recuperar* o *Descartar* (se guarda
  copia). Desde la terminal: `creativity-cli recover <proyecto>` (o `--discard`).
- **Un solo escritor**: el proyecto queda bloqueado mientras está abierto
  (`.creativity.lock`, se libera solo si el proceso muere). Una segunda ventana o
  el MCP pueden leer, pero no escribir.
- **Trabajos en segundo plano**: subidas y exportaciones corren fuera de la UI,
  con progreso y botón *Cancelar* (panel inferior).
- **Biblioteca de imágenes** (pestaña junto a la jerarquía): catálogo SQLite
  `catalog.sqlite` con hash, tamaño, dimensiones, usos y IDs publicados; una
  imagen idéntica se guarda una sola vez y una subida se reutiliza por
  (hash, tipo, propietario). `creativity-cli assets list|import`.
- **Paleta de comandos**: Ctrl+K.
- **Cliente del MCP oficial de Studio** (`creativity-cli studio-mcp [herramienta] [json]`):
  arranca `%LOCALAPPDATA%\Roblox\mcp.bat`, lista las herramientas y avisa de las que faltan.
  En Studio hay que activar «Enable Studio as MCP server» (Assistant → Manage MCP Servers).
- **Servidor MCP propio** (`creativity-cli mcp <proyecto>`, stdio) con
  `project_inspect`, `assets_search`, `document_apply_commands` (devuelve el
  comando inverso para revertir), `export_preview`, `export_run` (solo a
  `exports/`), `compatibility_report`, `roblox_diff`, `jobs_status`,
  `jobs_cancel`. Cada llamada queda en `journal/mcp.log` sin el contenido completo.

Para usarlo desde Claude Desktop, en `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "creativity": {
      "command": "C:\\Users\\<tú>\\Documents\\Creativity\\dist\\creativity-cli.exe",
      "args": ["mcp", "C:\\ruta\\a\\tu\\proyecto"]
    }
  }
}
```

Mientras el proyecto esté abierto en la app de escritorio, el MCP solo lee
(las escrituras devuelven un error claro).

## Fase 2 — MVP de interfaces

Puerta del plan: **HUD completo sincronizado sin duplicados, con conflictos y
deshacer** (`crates/ui-editor/tests/phase2.rs`, contra un Studio simulado).

- **Componentes**: cambiar el original actualiza sus instancias; lo que editas en
  una instancia queda marcado y se respeta hasta restablecerlo. Variantes con nombre.
- **Contrato Luau**: `creativity-cli luau <proyecto>` escribe en `exports/luau` un
  `.gen.luau` que se regenera y un `.luau` para tu lógica que no se vuelve a tocar.
- **Código ↔ diseño**: la pestaña *Código* muestra la interfaz en Luau declarativo
  (`UI.TextButton({ id = …, Size = UDim2.fromOffset(220, 56) })`) junto al lienzo. Lo que escribes
  se aplica al dejar de escribir, y lo que cambias en el lienzo o el inspector aparece en el código
  sin perder tus comentarios, también al añadir, borrar o mover objetos (cada objeto se lleva su texto y el comentario de encima). Con un error, el lienzo se queda en la última versión válida.
  `creativity-cli code <proyecto> [--apply]` y las herramientas MCP `code_read` y `code_patch` usan
  el mismo archivo `code/ui.luau` ([ADR-0012](docs/decisions/ADR-0012-codigo-diseno-luau.md)).
- **Tokens y modos**: colores y medidas compartidos; cambiar de modo es un solo paso
  que se puede deshacer.
- **Estados simulados**: ve el HUD con vida baja o inventario lleno. Es solo vista
  previa: nunca llega a Studio.
- **Ensayo**: cinco pantallas, todos los estados y texto alargado como el de una
  traducción; avisa de desbordes, contraste y tamaño. `creativity-cli rehearse <proyecto>`.
- **Mapa de fidelidad** por capa y **exportación PNG** con transparencia.
- **Plantillas**: vida, habilidades, inventario, tienda y selector de personajes.
  `creativity-cli template <proyecto> health|abilities|inventory|shop|characters`.
- **Figma**: carga `integrations/figma/manifest.json` como plugin de desarrollo en
  Figma, exporta la selección a JSON e impórtala en Creativity o con
  `creativity-cli figma <proyecto> <archivo>`. Al reimportar se conserva lo que
  editaste; si ambos lados cambiaron, lo decides tú (`--take-figma` elige Figma).

![Pestaña Diseño](docs/diseno.png)

## Fase 3 — gráficos

Puerta del plan: **cambiar un icono y actualizar sus referencias con trazabilidad**
(`crates/graphics/tests/phase3.rs`).

Los gráficos son documentos propios del proyecto y se abren en pestañas junto a la
interfaz. Panel izquierdo *Gráficos* → *Nuevo gráfico*, o *Archivo → Nuevo gráfico*.

- **Vector**: formas, pluma Bézier, edición de puntos, booleanas no destructivas,
  contornos, degradados, texto sobre curva, alinear y repartir, importar y exportar SVG.
- **Raster**: pincel y goma con dureza, marco y lazo, máscaras, recorte, ajustes por
  capa (brillo, contraste, saturación, tono, desenfoque), sombras y modos de fusión.
- **Plantillas**: icono con estados, emblema, botón de nueve segmentos, atlas,
  miniatura, calcomanía y banner.
- **Estados** (*Encima, Pulsado, Bloqueado…*): cada uno guarda solo lo que cambia.
- **Salidas vinculadas**: coloca una salida en un `ImageLabel`. Si el gráfico (o un token
  de color que use) cambia, el panel muestra qué imágenes quedaron atrás; *Actualizar
  usos* las pone al día en un paso que se puede deshacer y lo anota en
  `journal/derivados.jsonl`. Nada se mueve solo ni se publica solo.
- **Ya publicadas**: Roblox sigue mostrando la imagen anterior hasta que subas la nueva.
  Los recortes de atlas y los nueve segmentos esperan a esa subida para no descuadrarse.
- **Exportar todo**: salidas y atlas a `exports/<gráfico>/` con `manifest.json`, en
  segundo plano y cancelable. *Comparar salidas* muestra peso y memoria de cada una.

| Herramienta | Tecla |
|---|---|
| Seleccionar, Puntos, Pluma, Texto | V, N, P, T |
| Rectángulo, Elipse, Polígono | R, O, G |
| Pincel, Goma, Marco, Lazo, Recortar | B, E, M, L, C |
| Agrupar, desagrupar | Ctrl+G, Ctrl+Mayús+G |
| Subir, bajar capa | Ctrl+], Ctrl+[ |

Desde la terminal: `creativity-cli graphic list|new|import-svg|apply|render|export|update`
(`update --check` termina con 1 si algo no está al día). MCP: `graphics_list`,
`graphic_new`, `graphic_apply_commands`, `graphic_export`, `graphics_update`.

![Editor de gráficos](docs/graficos.png)

## Fase 4 — pipeline 3D

Puerta del plan: **prop texturizado verificado en Studio y fallback de importación
documentado**. Lo primero está probado con un Studio simulado
(`crates/scene/tests/phase4.rs`) y **falta que lo confirmes en Studio real**; lo segundo
está en [ADR-0005](docs/decisions/ADR-0005-pipeline-3d-fase-4.md).

Las escenas son documentos del proyecto, con clases de Roblox. Panel izquierdo *Escenas* →
*Nueva escena* o *Importar modelo…*

- **Importar** GLB, glTF y OBJ; FBX y .blend si Blender está instalado. Antes de aplicar ves
  qué entra, qué se pierde y qué incumple. *Actualizar…* trae otra versión del archivo sin
  perder lo que editaste, los sockets ni las uniones.
- **Visor**: mover, girar y escalar con ajuste, ejes locales, pivotes, agrupar, alinear,
  apoyar en el suelo; vistas sombreada, alambre, UV y normales.
- **Materiales** `SurfaceAppearance` con sus cuatro mapas, también en OpenGL o DirectX.
- **Contrato de asset** por modelo: triángulos, piezas, texturas, memoria, tamaño, pivote,
  colisión y sockets. Cada aviso te lleva a la pieza y a las caras.
- **Variantes** Móvil, Estándar y Alta vinculadas al original, con su coste comparado.
- **Montar por intención**: sockets (mano, agarre, suelo, efecto), soldaduras y `Motor6D`;
  *Exportar rig* guarda las uniones para la Fase 5.
- **De vector a volumen a icono**: *A 3D* extruye capas de un gráfico, una *Cámara* las
  fotografía y la imagen se coloca en la interfaz. Al cambiar el vector, *Actualizar* lo
  pone todo al día con traza y deshacer.
- **Entrega a Studio**: el panel dice qué mallas y texturas faltan por publicar. Súbelas con
  Open Cloud, o guarda el GLB, impórtalo con el Importador 3D y pulsa *Vincular mallas
  seleccionadas* en el plugin. Lo que falta no se envía ni se publica solo.
- **Blender**: `integrations/blender/creativity_export.py` es un complemento que deja la
  selección en `inbox/`; Creativity la ofrece en el panel.

| Herramienta | Tecla |
|---|---|
| Seleccionar, Mover, Escalar, Girar | Ctrl+1, Ctrl+2, Ctrl+3, Ctrl+4 |
| Orbitar, desplazar, acercar | botón derecho, botón central, rueda |
| Volar | botón derecho + WASD |
| Encajar | F |

Desde la terminal: `creativity-cli scene list|new|import|apply|check|render|export|extrude|update|show|meshes|rig`
(`check` y `update --check` terminan con 1 si hay algo que corregir). MCP: `scenes_list`,
`scene_new`, `scene_import` (solo desde `inbox/`), `scene_apply_commands`, `scene_check`,
`scene_export`, `scene_extrude`, `scenes_missing`, `scenes_update`.

![Editor de escenas](docs/escena.png)

## Fase 5A — Animator nativo

Puerta del plan: **clip R15 creado offline y comparado en diez instantes en Studio**. La
comparación está probada con el plugin real sobre un Studio simulado
(`integrations/roblox-plugin/tests/luau_animation.rs`) y **falta que la confirmes en Studio
real**: los pasos están en [ADR-0006](docs/decisions/ADR-0006-animator-fase-5a.md).

Los clips son documentos del proyecto, ligados a un modelo con `Motor6D` de una escena. Panel
izquierdo *Animación* → *Nueva animación*: elige un modelo, o una plantilla R15 o R6. En el
plugin, *Enviar rig seleccionado* trae uno de Studio.

- **Posar**: elige uniones en la vista o en el Explorador y gíralas o muévelas, en ejes
  locales o globales, con ajuste. Reflejar, poses guardadas, fantasmas y trayectorias.
- **Tiempo**: claves, copiar y pegar (también reflejado), escala, bucle, marcadores,
  aceleraciones y curvas por canal con tangentes Bézier.
- **Objetos, cámara e imágenes de referencia.** Cámara y objetos se exportan aparte, en un
  módulo de datos que aplica tu código.
- **Revisar exportación** dice qué se hornea y cuánto se desvía cada pieza (tolerancia
  0,01 studs y 0,5°).
- **Studio**: *Vista previa* posa un clon del rig, *Comparar* mide diez instantes y *Enviar
  clip* instala la secuencia editable en `ServerStorage/CreativityAnimations`. La publicas
  tú en Studio y pegas el `AnimationId`; Creativity avisa si el clip cambia después.
- **Si el rig cambia**, el clip lo detecta y no se exporta hasta que lo aceptes.

| Acción | Tecla |
|---|---|
| Seleccionar, Mover, Girar; ejes locales | Ctrl+1, Ctrl+2, Ctrl+4; Ctrl+L |
| Reproducir | Espacio |
| Insertar clave, marcador | K, M |
| Clave anterior, siguiente | coma, punto |
| Fotograma; de diez en diez; inicio y fin | flechas; Mayús+flechas; Inicio, Fin |

Desde la terminal: `creativity-cli anim list|new|inspect|sample|keys|apply|bake|export|relink|published`
(`bake` termina con 1 si una pieza se sale de la tolerancia). MCP: `animations_list`,
`animation_new`, `animation_inspect`, `animation_sample`, `animation_apply`, `animation_bake`.

![Editor de animación](docs/animacion.png)

## Fase 5B — Animator avanzado

Puerta del plan: **horneado dentro de tolerancias, marcadores estables y rigs incompatibles
detectados**. La cumple `crates/animation/tests/phase5b.rs`; lo que depende de Studio real está
en [ADR-0007](docs/decisions/ADR-0007-animator-avanzado-fase-5b.md).

- **Huesos y pieles**: importa un glTF o GLB con piel y anima sus `Bone` como cualquier unión.
- **Capas** aditivas o de reemplazo; las claves van a la capa elegida en la barra de la vista.
- **Restricciones**: con una unión elegida, *IK*, *Apuntar*, *Limitar* o *Bloquear* (la pieza se
  queda donde está). El cuadrado verde de la vista es el objetivo.
- **Clips usados**: otras animaciones como barras en la línea de tiempo, sin copiarlas. Se
  arrastran, se recortan, se repiten y se *mezclan*.
- **Escena**: otros rigs como actores, con sus clips y su recorrido, y avisos de partículas,
  sonido, luz y foco.
- **Adaptar a otro rig**: crea otro clip y dice qué uniones quedan sin pareja; las cambias a mano
  y *Actualizar* trae lo nuevo del original.
- **Diagnosticar**: pies que deslizan, suelo, penetración, alcance y error de horneado por unión,
  con su fotograma y, cuando se puede, *Corregir*.
- **Exportar** escribe una secuencia por rig y, si hay algo más que personajes,
  `*.controlador.luau` y `*.cinematica.rbxmx`. *Enviar clip* manda todas (elige los rigs en Studio).
- **Convertir todo en claves** hornea capas, restricciones y clips usados en el propio clip.

Desde la terminal: `creativity-cli anim edit|diagnose|retarget`. MCP: `animation_edit`,
`animation_diagnose`, `animation_retarget`.

![Escena con dos rigs](docs/fase-5b-escena.png)

## Fase 5 — Motion y Video

Puerta del plan: **pieza de prueba exportada con sincronía y cancelación correctas**. La cumple
`crates/timeline/tests/phase5.rs`, que exporta y vuelve a leer el archivo. Decisiones y límites en
[ADR-0008](docs/decisions/ADR-0008-motion-video-fase-5.md). Necesita FFmpeg en el `PATH`.

- **Secuencias** con pistas de imagen y sonido: vídeos, imágenes, textos, sonidos y los gráficos,
  escenas y animaciones del proyecto. Arrastra archivos a la ventana o usa el panel *Vídeos*.
- **Cortar, recortar, mover, cerrar huecos, velocidad, enlazar** imagen y sonido, imán, copiar y pegar.
- **Transiciones**, claves de posición, escala, giro, opacidad y volumen con su aceleración, color.
- **Sonido**: ondas, volumen, entradas y salidas graduales, silenciar, solo y nivel.
- **Copias ligeras** para editar; se exporta con los originales.
- **Marcadores** de montaje o del juego. Cambiar los fps no los mueve.
- **Exportar** en segundo plano, con progreso y *Cancelar*: MP4, MP4 para Roblox, MOV con
  transparencia, GIF, PNG, WAV y OpenTimelineIO.
- **Roblox**: `VideoFrame` con su reproductor y marcadores, o atlas animado. El vídeo lo subes tú en
  Creator Hub (2.000 Robux por subida) y anotas su id.

| Acción | Tecla |
|---|---|
| Reproducir | Espacio |
| Cortar; recortar inicio, final | S; Q, W |
| Eliminar; y cerrar el hueco | Supr; Mayús+Supr |
| Marcador; imán | M; N |
| Enlazar o desenlazar | Ctrl+L |
| Corte anterior, siguiente | coma, punto |
| Fotograma; de diez en diez; inicio y fin | flechas; Mayús+flechas; Inicio, Fin |
| Sin imán; hueco al revés (al arrastrar) | Alt; Ctrl |

Desde la terminal: `creativity-cli video`. MCP: `videos_list`, `video_inspect`, `media_probe`,
`video_new`, `video_edit`, `video_frame`, `video_export` (con `jobs_status` y `jobs_cancel`).

![Editor de vídeo](docs/fase-5-video.png)

## Fase 6 — texturas y modelado

- **Texturas vinculadas a gráficos.** En el panel de un `SurfaceAppearance`, *Pintar con un
  gráfico…* usa una salida de un documento gráfico como mapa de color. Si cambias el gráfico, la
  textura se marca como desfasada y *Actualizar* cambia solo el material, en un paso de deshacer.
- **Pintar sobre el modelo**: el punto que tocas en el visor se convierte en coordenada UV y la
  pincelada va a la capa de pintura del gráfico (vector, se puede deshacer o borrar).
- **Extruir caras** de una `MeshPart`: la malla nueva se guarda aparte en `assets/derived/`; el
  archivo original nunca se modifica.

Desde la terminal: `creativity-cli scene texture <proyecto> <escena> <material> <gráfico>`
(`--unlink` para soltarla), `scene paint ... --uv 0.5,0.5 --radius 8 --color #ff0000` y
`scene extrude-faces ... --faces 0,1 --distance 0.5`. `scene update` también pone al día las texturas.

## Fase 7 — extensiones y macros

- **Menú Automatizar** de la ventana: *Grabar macro* guarda como pasos los cambios que hagas
  (un arrastre cuenta como uno); *Detener y guardar* la deja en `macros/` del proyecto con versión.
  *Reproducir* la comprueba antes sobre una copia: si un paso no encaja, se detiene, dice cuál y no
  cambia nada. Si encaja, se deshace en un solo paso.
- **Extensiones**: programas aparte en `extensions/<carpeta>/extension.json` que hablan MCP. Hasta que
  les das permiso no hacen nada; el permiso (solo lectura o edición) se guarda en tu usuario, no en
  el proyecto, y se pide otra vez si cambia la versión o el programa. Viene una de ejemplo
  (`dist\extensions\ejemplo`): cuenta nodos y pasa los textos a mayúsculas o minúsculas.

Desde la terminal: `creativity-cli ext list|grant|revoke|run` y `creativity-cli macro
list|save|run|show` (`--param nombre=valor` al guardar, `--set nombre=valor` al reproducir). MCP:
`extensions_list`, `macros_list` y `macro_run`.

## Fase 8 — madurez

- Proyectos guardados con cada versión anterior del formato se abren y se migran (copia
  `creativity.v<N>.bak` al guardar); hay proyectos reales de prueba en `crates/session/tests/fixtures`.
- Un corte a mitad de guardado se recupera al reabrir, sin archivos a medias.
- Un proyecto de unas 13 000 piezas abre en menos de 3 segundos.

## Instalador y logo

- `apps/installer`: instalador propio en negro y blanco con el logo animado. Los programas van
  comprimidos dentro del `.exe`. Registra la instalación en `instalacion.json` y al desinstalar
  quita solo eso. Sin ventana: `Instalar-Creativity.exe --silencioso [--destino <carpeta>]`.
- Para regenerarlo: `powershell -ExecutionPolicy Bypass -File scripts\instalador.ps1`.
- El logo (`assets/brand/`) es el icono de los `.exe`, de la ventana y de la barra de tareas, y
  aparece en la barra de menús y en la pantalla de bienvenida.

![Instalador](docs/instalador.png)

![Bienvenida con el logo](docs/bienvenida.png)

## Qué hay

| Ruta | Contenido |
|---|---|
| `apps/desktop` | `Creativity.exe`: canvas con presets de pantalla, jerarquía, inspector tipado, mapa de fidelidad, undo/redo, autosave, panel de Studio |
| `apps/cli` | `creativity-cli.exe`: `new`, `inspect`, `apply`, `export`, `serve`, `upload-images`, `set-key`, `plugin build/install/schema` |
| `crates/core` | IDs estables, valores tipados (Color3, UDim2, Enum…) con el formato del protocolo |
| `crates/document` | Documento versionado, carpeta de proyecto, guardado atómico, migraciones con copia previa |
| `crates/commands` | Registro único de comandos con inverso exacto (UI, CLI y futuro MCP) |
| `crates/roblox` | Lista permitida de clases/propiedades, mapa de fidelidad, exportación `.rbxmx` (rbx-dom), plantilla HUD |
| `crates/sync` | Protocolo §12.4, planificador a tres vías, conflictos, divergencias, lotes idempotentes |
| `crates/bridge` | Servidor HTTP solo en 127.0.0.1:34880, emparejamiento por código, tokens, journal por place |
| `crates/assets` | Hash, caché por (hash, tipo, propietario), subida Open Cloud |
| `integrations/roblox-plugin` | Plugin Luau *Creativity Bridge* y pruebas que ejecutan su `Protocol.lua` real en Luau |
| `crates/session` | Sesión de edición única: bloqueo, journal de recuperación, guardado |
| `crates/jobs` | Cola de trabajos con progreso, cancelación y concurrencia limitada |
| `crates/mcp` | Servidor MCP de Creativity (stdio), cliente MCP de Studio, extensiones y macros |
| `crates/ui-editor` | Diseño de la Fase 2: componentes, tokens, ensayo, plantillas, Luau, código ↔ diseño, Figma |
| `crates/graphics` | Fase 3: geometría, dibujo (vello_cpu), SVG, plantillas, salidas vinculadas y atlas |
| `crates/scene` | Fase 4: mallas, importación, contrato, variantes, rig, visor por software y envío de escenas |
| `crates/animation` | Fases 5A y 5B: clips, curvas, capas, IK, retargeting, diagnóstico, horneado, exportación y datos para el plugin |
| `crates/timeline` | Fase 5: reloj racional, edición, mezcla, dibujo, exportación, entrega a Roblox y OTIO |
| `crates/scene` (`texture`, `modeling`) | Fase 6: texturas vinculadas a gráficos, pintura por UV y extrusión de caras |
| `crates/commands` (`macros`) y `crates/mcp` (`ext`) | Fase 7: macros con parámetros y versiones; extensiones con permisos |
| `apps/installer` | `Instalar-Creativity.exe`: instalador y desinstalador por usuario |
| `assets/brand` | Logo e icono de la aplicación |
| `integrations/blender` | Complemento de exportación y script de conversión para Blender |
| `integrations/figma` | Plugin exportador para Figma, sin acceso a red |
| `docs/decisions` | ADR-0001 (stack y licencias), ADR-0002 (núcleo de la Fase 1), ADR-0003 (MVP de UI), ADR-0004 (gráficos), ADR-0005 (pipeline 3D), ADR-0006 (Animator), ADR-0007 (Animator avanzado), ADR-0008 (Motion y Video), ADR-0009 (Fases 6, 7 y 8 e instalador) |

## Garantías implementadas (y probadas)

- Identidad por atributos `CreativityProject`/`CreativityNode`; las copias con
  Ctrl+D en Studio se detectan y se ignoran.
- Un lote en vuelo por sesión, reintentos con el mismo `batch_id`, ACK
  duplicado ignorado, revisión base para rechazar lotes obsoletos.
- Validación completa antes de mutar; compensación en orden inverso si algo
  falla a mitad; un único registro de ChangeHistoryService por lote.
- Cambios de Studio (deshacer o edición manual) = divergencia, nunca se
  sobrescriben ni se reenvían solos; si ambos lados cambian la misma propiedad
  hay conflicto con «Conservar Creativity / Conservar Studio / Duplicar como variante».
- El puente rechaza peticiones con cabecera `Origin` o `Host` ajeno
  (protección contra DNS rebinding) y renueva el código tras 5 intentos fallidos.
- Pausa durante Play; el plugin no corre en los DataModels de prueba.
- La CLI y el MCP rechazan clases, propiedades y tipos que Roblox no tiene, sin tocar nada.
- Con 1.000 nodos: fotograma p95 6,9 ms, comando 16,8 ms, abrir 72 ms (§14, en un i5-1335U).

Fases 1 y 3 validadas y cerradas el 3 de diciembre de 2026; la 0 y la 2 esperan a Studio real.
Fases 6, 7 y 8: puertas cumplidas en local el 4 de diciembre de 2026.
Detalle en [docs/validacion-fases-0-3.md](docs/validacion-fases-0-3.md).

`cargo test --workspace` incluye HTTP real, Luau real, la ventana completa con eventos de ratón y teclado, recuperación tras cierre forzado y el servidor MCP.

## Pendiente de validar en Studio (no lo puedo comprobar desde aquí)

- El flujo completo en Studio real (§18): dos sesiones abiertas, Team Create,
  permisos HTTP denegados y comportamiento exacto de la pausa en Play Solo.
- Si el ID que devuelve Open Cloud para una imagen (tipo *Decal*) funciona
  directamente en `ImageLabel.Image` o necesita resolverse al ID de imagen.
- El plugin de Figma en Figma real (la importación se prueba con archivos JSON).
- Imágenes con `ImageRect` y `SliceCenter` de atlas y nueve segmentos en Studio.
- **Fase 4:** enviar un prop con mallas publicadas (`CreateMeshPartAsync`, `ApplyMesh`), que
  Ctrl+Z en Studio deshaga ese lote, subir modelos por Open Cloud y *Vincular mallas
  seleccionadas* tras el Importador 3D.
- **Fase 5A:** *Comparar*, *Vista previa* y *Enviar clip* con un rig R15 real, y leer avatares con
  `AnimationConstraint`. Instala antes el plugin nuevo de `dist/`.
- **Fase 5B:** una malla con piel (`Bone`) comparada en Studio, *Enviar clip* con varios rigs y el
  paquete de cinemática dentro de un juego.
- **Fase 5:** un vídeo publicado en el `VideoFrame` exportado, y el atlas animado dentro de un juego.
- El complemento de Blender y la conversión de FBX y .blend en un Blender real.
- Medir los objetivos de rendimiento del §14 en tu equipo.

## Compilar desde el código

Requiere Rust estable (https://rustup.rs).

```
cargo test --workspace
cargo build --release -p creativity-desktop -p creativity-cli
powershell -ExecutionPolicy Bypass -File scripts\instalador.ps1
```

En Windows con la variante GNU de Rust hace falta `windres` (por ejemplo de WinLibs) para que los
`.exe` lleven el logo como icono; sin él se compilan igual, sin icono.

## Siguiente paso del plan

Cerrar en Studio real las puertas de la 0, la 2, la 4 y la 5A, y lo pendiente de la 5B y la 5. Las fases
6, 7 y 8 tienen sus puertas cubiertas por pruebas locales (`crates/scene/tests/phase6.rs`,
`crates/mcp/tests/extensions.rs`, `crates/session/tests/phase8.rs`); falta probar en Studio una
textura actualizada y una pieza extruida.
