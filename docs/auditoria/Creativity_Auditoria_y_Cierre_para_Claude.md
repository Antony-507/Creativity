# Creativity · Auditoría funcional y plan de cierre para Claude

**Carpeta de trabajo en Windows:** `C:\Users\amira\Downloads\Creativity`  
**Fecha de preparación:** 8 de diciembre de 2026  
**Primer recorrido que debe funcionar:** abrir Creativity, diseñar un HUD, editar su Luau, guardar, reabrir, enviarlo a un lugar de pruebas de Roblox Studio y modificarlo por segunda vez sin duplicar objetos ni borrar los cambios manuales.

## 1. Qué se pudo comprobar

| Evidencia disponible | Qué permite afirmar | Qué falta comprobar en Windows |
|---|---|---|
| Plan unificado, plan del motor en C y ensamblador, complementos y relaciones, catálogo Mixer/Houdini y funciones propias | Hay especificaciones de editor, persistencia, integración y pruebas. Los catálogos describen 10 funciones M, 12 H y 8 C. | Qué requisitos tienen implementación alcanzable, en qué revisión y con qué resultado. Un ejemplo de código dentro de un plan cuenta como documentación. |
| Archivo binario `Creativity_Windows.ico` | Se abrió como ICO y se leyeron diez entradas de 16, 20, 24, 32, 40, 48, 64, 96, 128 y 256 px. | Uso real en el ejecutable, acceso directo, producto instalado y actualización. |
| Espacio accesible durante esta revisión | Contenía los planes y recursos de identidad. La ruta del PC y su equivalente de montaje no estaban disponibles. | Fuentes, árbol real, manifiestos, configuración efectiva, versión, build, ventana ejecutable y sesión en Studio. |

**Estado inicial de las capacidades de software: pendiente de verificación local.** No se ha compilado ni ejecutado la aplicación del usuario. Ninguna fila de este documento demuestra por sí sola que una función falte. El instalador y los directorios de compilación se pueden regenerar al final. Para la auditoría inicial bastan las fuentes, los manifiestos, los recursos propios, la configuración de build y los ejemplos o pruebas existentes.

**Tres decisiones de producto que conviene resolver al abrir el repositorio**

- El plan unificado deja abierta la elección de la aplicación de escritorio al hablar de Rust y del núcleo en C (parte 1, §2, A04 y §15). Localizar el ejecutable que hoy abre el editor y seguir su ruta de arranque. Conservar el stack que ya funciona. Evaluar ensamblador solo ante un cuello medido con una referencia portable equivalente.
- El plan prioriza el puente I009 antes de la persistencia avanzada I012 (parte 1, §17). Para validar reintentos tras reiniciar, adelantar **la persistencia mínima** de identidad, revisión base y resultado de lote. El resto del sistema de archivos puede evolucionar después.
- El documento unificado y los dos catálogos especializados comparten M01–M10, H01–H12 y C01–C08. Abrir una tarea por ID y enlazar sus dependencias. Por ejemplo, C01 reutiliza la máscara M03 y el emisor H01. Crear tres motores de máscaras multiplicaría el trabajo.

## 2. Instrucción para Claude Code

> Abre la carpeta indicada y lee las instrucciones del proyecto, los manifiestos, el README, los scripts de compilación y la configuración de CI. Identifica el comando real de arranque y el punto de entrada del editor y del plugin. Reproduce primero el recorrido del HUD en una copia de prueba. Actualiza este documento con evidencia por ID y con los defectos descubiertos fuera de la lista. Corrige primero los fallos que bloqueen ese recorrido o pongan en riesgo el trabajo guardado. Trabaja en incrementos que puedan abrirse, probarse y revertirse. Reutiliza el modelo, los comandos y los adaptadores existentes. Ejecuta la prueba de aceptación correspondiente después de cada cambio. Al cerrar, indica cuáles pruebas requieren todavía Windows, Studio, un dispositivo o una cuenta con permisos.

### Primeros comandos en PowerShell

Ejecutar en la máquina que contiene la carpeta. El primer bloque identifica la revisión y los manifiestos incluso cuando el workspace contiene varios subproyectos.

```powershell
$raizCreativity = 'C:\Users\amira\Downloads\Creativity'
Set-Location -LiteralPath $raizCreativity -ErrorAction Stop
Get-ChildItem -Force | Select-Object Mode, Name
if (Get-Command git -ErrorAction SilentlyContinue) {
    git rev-parse --is-inside-work-tree 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {
        git rev-parse --show-toplevel
        git rev-parse HEAD
        git status --short
    }
}
if (Get-Command rg -ErrorAction SilentlyContinue) {
    rg --files --hidden -g '!**/.git/**' -g '!**/target/**' -g '!**/node_modules/**' -g '!**/dist/**' |
        Select-String '(^|[/\\])(AGENTS\.md|CLAUDE\.md|README[^/\\]*|Cargo\.toml|rust-toolchain[^/\\]*|CMakeLists\.txt|CMakePresets\.json|package\.json|tauri\.conf\.json|[^/\\]*\.project\.json|[^/\\]*\.wxs|[^/\\]*\.slnx?|[^/\\]*\.csproj|[^/\\]*\.luau?)$'
}
```

Sin `rg`, usar el explorador del repositorio o `git ls-files --cached --others --exclude-standard` si está bajo Git. Examinar también workflows, pruebas, ejemplos, scripts de empaquetado y recursos de ejecución. Reutilizar lo que indiquen las instrucciones locales.

Si se encuentra un workspace Cargo, ejecutar desde la carpeta de su manifiesto. Usar las características y destinos que defina el proyecto y guardar el código de salida de cada comando. Si un comando falla, registrar el primer error y seguir con las comprobaciones independientes.

```powershell
cargo metadata --no-deps --format-version 1
cargo check --workspace
cargo test --workspace
```

Si hay CMake, usar el preset que utiliza CI. Si existe un frontend web, usar el gestor señalado por su lockfile y sus scripts reales. Si hay varios binarios, elegir el que cargue el documento editable. Localizar botones sin acción, comandos sin consumidor, importadores que devuelven datos de ejemplo, flags que ocultan módulos y controles que escriben en memoria sin persistir. Un marcador TODO orienta la búsqueda. Confirmar el resultado siguiendo **acción visible → comando → modelo → guardado o destino**, y probando el camino inverso al reabrir.

### Cómo registrar un hallazgo

| Estado | Evidencia mínima |
|---|---|
| Verificado | Versión o commit, entrada desde la interfaz o CLI pública, archivo y símbolo responsables, resultado de la prueba. |
| Parcial | Tramo que funciona y primer tramo que falla. Ejemplo de redacción: «El color cambia en el visor; al reabrir vuelve al anterior». |
| Ausente confirmado | Búsqueda en UI, registro de comandos, modelo y adaptador, con alcance anotado. Existe un requisito aplicable y falta un camino de uso. |
| Defecto reproducido | Pasos mínimos, esperado, observado, entorno y artefacto de prueba. |
| Bloqueado | Dependencia concreta, como Studio cerrado, versión incompatible o falta de hardware. Indicar qué parte se verificó por separado. |
| Pendiente / fuera de esta entrega | Pendiente requiere evidencia. Fuera de entrega requiere una decisión explícita sobre la versión objetivo. |

Copiar esta fila en el registro por cada hallazgo real. Conservar la evidencia posterior a la corrección junto a la inicial.

| ID | Estado / prioridad | Entrada y pasos | Archivo real, símbolo y revisión | Esperado / observado | Dependencias | Cambio mínimo | Evidencia de cierre |
|---|---|---|---|---|---|---|---|
| … | … | … | … | … | … | … | … |

## 3. Matriz de revisión funcional

**P0** bloquea el primer recorrido o compromete datos. **P1** completa los flujos creativos principales. **P2** amplía la edición avanzada y los destinos. Son prioridades de comprobación propuestas. Subir la prioridad de cualquier defecto que ya afecte datos de usuario. Las filas agrupadas se pueden dividir si sus operaciones tienen estados diferentes.

| ID | Prioridad | Herramienta o flujo que revisar | Prueba que permite cerrarlo |
|---|---|---|---|
| F01 | P0 | Inicio, proyecto nuevo, abrir, recientes, guardar como, cerrar con cambios | Crear con ruta que tenga espacios y tildes, guardar como copia, mover la carpeta y abrirla desde una sesión limpia. Cada proyecto conserva sus recursos relativos. |
| F02 | P0 | Guardado atómico, autoguardado, recuperación, migración y formato desconocido | En una copia, interrumpir el proceso durante el guardado, abrir el último estado íntegro y recuperar trabajo posterior. Abrir un proyecto anterior y uno con versión futura con diagnóstico legible. |
| F03 | P0 | Historial compartido y operaciones compuestas | Mover cinco objetos arrastrando el ratón, deshacer una vez, rehacer y comprobar propiedades y selección. El arrastre forma un único paso. |
| F04 | P0 | Árbol, selección, copiar, pegar, duplicar, buscar, bloquear, ocultar, reordenar y eliminar | Duplicar un componente con hijos: IDs nuevos y referencias internas correctas. Eliminar un padre y deshacer conserva las relaciones. |
| F05 | P1 | Distribución de paneles, pestañas, paleta de comandos, atajos y espacios de trabajo | Desacoplar el inspector a otro monitor, guardar la distribución, desconectar ese monitor y abrirlo en la pantalla disponible. |
| F06 | P0 | Canvas UI, frames, anclas, layouts, alineación, guías, capas y componentes | Crear un HUD de vida con icono izquierdo y texto derecho. Redimensionar de móvil a escritorio y comprobar anclas, orden y área interactiva. |
| F07 | P0 | Código ↔ diseño, diagnósticos, selección enlazada, Luau y vista previa | Editar un token por código y una propiedad en el inspector. Introducir un error de sintaxis y corregirlo. Revisar que sobreviven comentarios, handlers y última vista válida. |
| F08 | P1 | Soporte por lenguaje, fuentes generadas y propiedades calculadas | Probar JSON y Luau del subconjunto declarado. Para HTML/CSS, TSX y generadores, registrar entrada soportada, edición de vuelta y pérdida. Un valor calculado debe poder conservar su expresión. |
| F09 | P1 | Vector, imagen, texto y composición 2D | Editar puntos Bézier, relleno y máscara. Exportar un PNG con alfa, usarlo en el HUD, cambiar el vector original y comprobar qué derivado se actualiza. |
| F10 | P1 | Biblioteca, importación, reimportación y recursos perdidos | Importar una textura usada por dos modelos, renombrarla en disco, relocalizarla una vez y verificar los dos consumidores. Un archivo corrupto informa del error individual. |
| F11 | P1 | Visor y herramientas 3D | Crear o importar una malla, orbitar, encuadrar selección, mover/rotar/escalar en local y mundo, cambiar pivote y probar snap por eje. Verificar transformaciones tras reabrir. |
| F12 | P1 | Edición de malla, UV, normales y materiales asignados | Si se ofrece modelado, seleccionar vértice/arista/cara, extruir, asignar material a una selección, deshacer y revisar UV y normales. Identificar operaciones que dependen de un editor externo. |
| F13 | P1 | Escena interactiva y render | Añadir dos cámaras y una luz, elegir cámara activa y comparar visor con salida exportada. Aislar el objeto, cambiar sombreado y probar vista ligera en CPU. |
| F14 | P1 | Pintura y texturizado tipo Mixer | Probar M01–M10 según el catálogo del §6. Aplicar material y conservar receta editable, canales y conversiones al exportar. |
| F15 | P1 | Animator nativo, rigs, claves, curvas y marcadores | Crear un clip R15 de cinco segundos sin Blender abierto. Animar dos articulaciones, retimar una marca, reproducir e inspeccionar diez poses exportadas. Verificar R6 por separado. |
| F16 | P1 | Video, imágenes, audio y exportación | Mezclar dos imágenes y un clip con audio. Dividir, recortar, mover, fundir, silenciar, previsualizar con proxy y exportar con originales. Comparar duración, último fotograma y sincronía. |
| F17 | P1 | Asistente de relaciones, skinning y física | Adjuntar mochila a un R15 y colgar un llavero con límite. Probar «conservar posición» y «encajar». Deshacer, cambiar rig y revisar colisiones contra dueño, otro personaje y suelo. |
| F18 | P1 | Partículas, grafos y salidas horneadas | Probar H01–H12 según §6. Reproducir con semilla fija, emitir desde una máscara y producir un atlas con bordes limpios. Comparar la aproximación en Play. |
| F19 | P0 | Exportación rápida, perfiles, informe de pérdidas y cola | Exportar la selección sin objetos ajenos. Repetir, cambiar solo una textura y comprobar los recursos regenerados. Cancelar a mitad conserva la última exportación completa. |
| F20 | P0 | Plugin Studio, enlace, revisión, confirmación y reintentos | Seleccionar un lugar de pruebas, emparejar, enviar HUD, cortar la conexión después de aplicar y antes de confirmar. Reintentar incluso tras reiniciar. Comprobar una instancia por ID. |
| F21 | P0 | Ediciones en Studio, conflicto y deshacer | Modificar la misma propiedad en ambos lados. Comparar base y revisiones, elegir qué conservar y deshacer un lote en Studio. Respetar jerarquías de usuario y reconectar al lugar correcto. |
| F22 | P1 | Assets, permisos y publicación | Simular recurso pendiente, rechazado y disponible. Diferenciar archivo local, ID de recurso y objeto insertado. Las dependencias pendientes conservan la revisión anterior utilizable. |
| F23 | P1 | Integración con Rojo y exportación Luau | Sobre un proyecto de prueba, asignar escritor por subárbol. Verificar ubicación de la UI en StarterGui, módulos compartidos en ReplicatedStorage cuando proceda y scripts según contexto real. Probar dos envíos y un rename. |
| F24 | P1 | Complementos propios, de Blender y de Studio | Abrir, activar, desactivar y actualizar un paquete propio. Probar un add-on real en Blender y un plugin en Studio. Diferenciar instalado, habilitado, conectado y capaz de ejecutar un comando remoto. |
| F25 | P2 | CLI, MCP, SDK y trabajos en segundo plano | Consultar capacidades, inspeccionar la escena, previsualizar un cambio, aplicarlo y cancelarlo cuando corresponda. UI y MCP deben llegar al mismo comando y producir el mismo resultado. |
| F26 | P2 | Puentes de otros motores | Por cada destino anunciado —Blender, Godot, Unity, Unreal o CryEngine— registrar versión, formato, dirección y propiedades conservadas. Probar la misma escena en cada destino disponible. |
| F27 | P2 | Funciones distintivas de Creativity | Ejecutar C01–C08 del §6. Registrar qué combina dos módulos de forma comprobable, quién conserva la fuente editable y qué llega a Studio. |
| F28 | P1 | Accesibilidad, navegación y localización | Completar el HUD usando teclado, foco visible, atajos reasignados y zoom. Probar tildes, texto largo, pantallas 100/150/200 % DPI y contraste de errores. |
| F29 | P0 | Diagnóstico y recuperación de trabajos | Forzar un error de importación y la salida inesperada de un worker. Mostrar operación, archivo afectado y acción de recuperación. La ventana sigue respondiendo y permite guardar. |
| F30 | P1 | Entrega Windows y MSI regenerable | Instalar en Windows limpio sin toolchain. Abrir, guardar, actualizar desde una versión previa y desinstalar. Comprobar icono, accesos, dependencias y conservación de proyectos del usuario. |
| F31 | P2 | Capacidades opcionales y escalabilidad | Si el producto anuncia IA ONNX o procedencia con Cosmos, comprobar modelo o adaptador real, comportamiento sin red y coste de arranque. Registrar como futura la integración que siga siendo una propuesta. |
| F32 | P1 | Guía inicial y ayuda contextual | Desde instalación limpia, seguir la ayuda incluida para crear un proyecto, conectar Studio y resolver el primer permiso o recurso faltante. Registrar el paso exacto donde se requiere conocimiento externo. |

## 4. Configuración que se debe revisar opción por opción

**Prueba común.** Para cada opción que exista, anotar ubicación visible, clave persistida, valor inicial real, precedencia y si requiere reinicio. Cambiarla, abrir otra ventana y reiniciar; probar restablecer su valor. Distinguir ajustes de usuario, configuración compartida del proyecto, estado temporal y perfil de destino. Registrar una opción visible que no cambia el comportamiento como un defecto reproducible.

| Grupo | Opciones para inspeccionar | Caso límite |
|---|---|---|
| Aplicación y sesión | Idioma, tema, contraste, escala UI, abrir recientes, recuperar sesión, disposición de paneles | Una ventana restaurada en otro monitor sigue siendo accesible. |
| Entrada | Mapa de atajos, conflictos, botón de órbita, navegación alternativa, sensibilidad, zoom, paso de snap y eje | Dos comandos comparten atajo en un contexto. Identificar el conflicto y permitir corregirlo. |
| Proyecto | Ubicación, unidades, eje vertical, FPS/base temporal, espacio de color, rutas de assets y fuentes | Mover el proyecto a otra letra de unidad sin perder archivos relativos. |
| Guardado | Intervalo y retención de copias, ubicación de recuperación, aviso de cambios externos y proyecto de solo lectura | Disco lleno o destino sin escritura. Informar y permitir guardar otra copia. |
| Visor | Backend automático/CPU/iGPU, resolución interna, antialiasing, cuadrícula, ejes, calidad de sombras y límite de FPS | Seleccionar un backend no disponible y recuperar el arranque con un perfil compatible. |
| Recursos | Directorio/tamaño de caché, proxies, concurrencia, memoria, miniaturas y limpieza de derivados | Limpiar caché y regenerar sin perder originales, recetas ni claves. |
| Editor de código y Animator | Tabulación, fuente, debounce de preview, autosnap temporal, FPS de visualización, bucle y reproducción | Cambiar FPS de visualización y comprobar que la duración en segundos se conserva. |
| Importación/exportación | Formato, selección/escena, ejes, escala, UV, canales, resolución, destino, sobrescritura y preset | Dos assets con el mismo nombre provenientes de carpetas distintas se identifican por separado. |
| Studio y conectores | Sesión, anfitrión detectado, lugar activo, capacidades, modo vista previa/aplicar y propiedad de subárboles | Con dos lugares abiertos, identificar el receptor. Revocar una sesión y comprobar su estado. |
| Complementos y MCP | Versión de API, dependencias, permisos por operación, origen del paquete y activación por proyecto | Abrir sin proveedor opcional y conservar nodos desconocidos hasta volver a habilitarlo. |
| Diagnóstico | Nivel de registro, historial de trabajos, copiar diagnóstico y privacidad del registro exportado | El informe permite reproducir el fallo con versiones y operación sin incluir tokens ni rutas privadas innecesarias. |

## 5. Inspector de propiedades

El inspector debe poder responder **qué seleccioné, qué valor rige, de dónde procede y qué cambiará al editarlo**. Comprobar valores uniformes y mixtos, búsqueda, agrupación, unidades, rangos y mensajes de error. Probar restablecer valor, herencia/override, multiselección, posibilidad de animar y estado de solo lectura. Un ajuste de multiselección debe deshacerse de una vez. Probar teclado, arrastre y entrada numérica directa. Registrar si sobrevive guardar, duplicar y reimportar.

| Selección | Propiedades que Claude debe localizar y probar | Comprobación decisiva |
|---|---|---|
| Frame, botón, texto e imagen | Nombre/ID, visible, posición en escala y píxeles, tamaño, ancla, giro, Z, clipping, colores/alfa, texto, fuente, alineación, imagen e interacción | Al anclar al borde y redimensionar cambian los píxeles resultantes, se mantienen los parámetros editables. |
| Layout y componente | Dirección, separación, padding, distribución, proporción, límites, token heredado, variante y override local | Cambiar el token actualiza las instancias vinculadas; el override local se conserva. |
| Forma vectorial | Relleno, trazo, opacidad, uniones, extremos, nodos, tangentes y máscara | Mover un punto modifica la miniatura y el derivado relacionado. |
| Objeto, malla y UV | Transformación local/mundial, pivote, escala, ejes, material por submalla, normales, UV, LOD y visibilidad | Reparentar con preservación de pose y exportar bajo otra unidad sin doble escala. |
| Material y capa | Color, rugosidad, metalicidad, normales, intensidad, proyección, opacidad por canal, máscara y resolución | Cambiar rugosidad no vuelve a simular partículas cuando el grafo no consume ese valor. |
| Cámara y luz | Proyección, campo de visión, recorte, objetivo, intensidad, alcance, color y sombras | Elegir cámara activa y comprobar qué propiedades tienen equivalencia en el destino. |
| Rig y accesorio | Hueso, socket, pose base, espacio local, offset, pesos, padre, origen de pose y objetivo del vínculo | Renombrar un hueso conserva el enlace por identidad; eliminarlo muestra vínculo pendiente. |
| Física y colisión | Tipo de cuerpo, masa/densidad, fricción, restitución, forma, capas, pares ignorados, ejes y topes de unión | El llavero ignora al dueño, puede tocar el suelo y responde según la regla elegida para otro personaje. |
| Pista, clip y clave | Tiempo, duración, velocidad, curva, tangentes, mezcla, prioridad, peso, bucle y marcas | Retimar una marca actualiza su efecto; detener la vista previa restaura la pose de edición. |
| Partícula y efecto | Fuente, semilla, tasa, ráfaga, vida, velocidad, tamaño/color por edad, fuerza, textura y flipbook | Repetir la semilla en el mismo motor y versión da una muestra reproducible. Medir diferencias al exportar. |
| Video y audio | Entrada/salida de clip, transformación, opacidad, volumen, paneo, fundidos, mute/solo y origen/proxy | Render final y preview mantienen la relación entre imagen y audio al cambiar de proxy. |
| Recurso y exportación | Fuente, ID estable, hash, dependencias, versión publicada, conversión, propietario lógico y estado | Desde una instancia generada localizar el recurso y la revisión de origen. |

## 6. Pruebas individuales de Mixer, Houdini y funciones propias

Usar cada fila como unidad de auditoría. La tercera columna es una acción observable del catálogo original. Además, identificar el punto de entrada real y guardar el resultado con el estado definido en §2.

### Texturas y materiales

| ID | Herramienta | Operación que debe demostrar |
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

### Simulación procedural

| ID | Herramienta | Operación que debe demostrar |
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

### Funciones propias

| ID | Herramienta | Operación que debe demostrar |
|---|---|---|
| C01 | Pintar dónde nace un efecto | Pintar óxido en las juntas y conectar esa máscara a partículas de polvo. En Studio, aproximar la distribución con puntos de emisión limitados por presupuesto. |
| C02 | Convertir contactos en desgaste | Reproducir una puerta articulada y acumular sus contactos sobre las UV del marco. Aceptar el resultado como capa editable y repetir con una bisagra distinta. |
| C03 | Transferir un efecto entre rigs | Guardar la intención «sale de la muñeca». Al cambiar de personaje, revisar el socket sugerido, su orientación y la escala antes de aceptar. |
| C04 | Vincular efectos al animador nativo | Colocar una ráfaga en una marca del clip. Emitir un manifiesto marca–emisor y ofrecer un controlador Luau que el creador pueda revisar y probar. |
| C05 | Comparar el original con la salida jugable | Sincronizar dos vistas con cámara y reloj comunes. Una reproduce el grafo local y otra su aproximación de exportación. Añadir una captura desde Studio para la verificación final. |
| C06 | Rastrear un cambio hasta Studio | Seleccionar un emisor o mapa generado y localizar su máscara, capa, rig y revisión de origen. Tras retocar el polvo, mostrar exactamente qué recursos se regenerarán. |
| C07 | Reducir coste conservando la silueta | Comparar variantes con menos partículas, menor atlas o menos emisores. El creador fija el rasgo prioritario, por ejemplo la duración del destello. |
| C08 | Completar recetas desde complementos y MCP | Un complemento registra un operador tipado. MCP solicita probar semillas y devuelve previsualizaciones, costes y un cambio aplicable desde el editor. |

## 7. Pruebas de integración que deciden si se puede entregar

Trabajar con un proyecto de ejemplo y un lugar de prueba. Registrar versión del editor, plugin y Studio, equipo, datos de entrada, pasos y salidas. Una simulación del puente ayuda a reproducir fallos; conservar además una ejecución en Studio real.

| Prueba | Preparación y operación | Resultado necesario |
|---|---|---|
| T01 · HUD de extremo a extremo | Crear barra de vida con icono, texto y botón. Alternar 100 ediciones de canvas/código, intercalar un error de sintaxis y reabrir. Aplicar a Studio y probar interacción en Play. | IDs, comentarios y handlers sobreviven. En la prueba de tamaño se anotan discrepancias de posición y tipografía. Editar solo un color modifica el objeto previsto. |
| T02 · Envío interrumpido | Enviar un lote con un alta y una modificación. Cortar conexión antes y después de aplicar, reiniciar el editor y repetir el mismo lote. Editar otro objeto manualmente en Studio. | Cada lote tiene un resultado trazable y un único efecto. Los objetos manuales se conservan. El historial permite revertir lo que se aplicó. |
| T03 · Avatar y accesorios | Importar un R15 rotado, unir mochila fija y llavero articulado. Caminar 30 s, tocar una pared, guardar y reenviar. Comparar posición local y orientación antes/después de deshacer. | La meta del plan para conservar pose es 1 mm y 0,1° tras normalizar unidades. Probar replicación con servidor y dos clientes si la física afecta el juego. |
| T04 · Torre TDM | Pintar la junta de una torre, usar la máscara para emisión, poner una ráfaga en una marca de giro y asignar mapas al modelo en Studio. | Reproducir, mover la marca y volver a enviar. Ver el efecto en el socket correcto y los mapas correspondientes en la pieza. Informar de pérdidas al hornear. |
| T05 · Medios y recuperación | Crear un clip con imágenes y audio, sustituir medios por proxies, cancelar un render y mover un archivo. Relocalizar y exportar en una carpeta con tildes. | Se conservan los originales y la última exportación válida. El resultado final usa las fuentes de calidad completa y el audio coincide con las marcas. |
| T06 · Migración y concurrencia | Abrir una copia de un proyecto anterior, modificar en dos sesiones, interrumpir un guardado y volver a abrir. | Se conserva una revisión íntegra, la edición concurrente se presenta como conflicto y es posible recuperar la otra versión. |
| T07 · Instalación real | Generar MSI tras superar las pruebas de fuentes. Instalar en un perfil Windows limpio, abrir sin Studio, crear proyecto, actualizar el producto, desinstalar y volver a abrir el archivo tras reinstalar. | Registrar versión del MSI, comando de build, Windows y resultado de cada paso. La edición offline funciona y el proyecto del usuario se conserva. |
| T08 · Extensiones y automatización | Instalar un preset propio, usarlo en el editor y repetir la misma operación con MCP. Cerrar el proceso del proveedor y volver a abrir el proyecto. | El resultado coincide por ID y propiedades; la caída deja la operación con estado conocido. Los datos se recuperan al habilitar el proveedor. |

### Rendimiento y modo ligero

Usar un build de distribución y documentar las dependencias activas. Separar métricas de Creativity, workers y Studio. Repetir con la misma escena, documentar calentamiento, resolución, RAM, GPU y controlador. Distinguir CPU forzada de iGPU. Las siguientes cifras provienen del plan y siguen siendo **metas pendientes de medición**.

| Escenario | Criterio de contraste |
|---|---|
| Documento pequeño, equipo de 8 GB | Menos de 500 MB en el proceso base. Anotar también consumo total con workers. |
| UI de 500 nodos, 1280 × 720 en CPU | 30 FPS durante arrastre y actualización p95 inferior a 200 ms. |
| 1.000 líneas en el editor | Latencia p95 desde el fin del debounce hasta el preview válido inferior a 300 ms. Registrar también el debounce configurado. |
| 20.000 triángulos, viewport 640 × 360 en CPU | 15 FPS con material simple. Informar si el backend requiere GPU. |
| 100.000 triángulos, iGPU a 1280 × 720 | 30 FPS con perfil de efectos documentado. |
| Torre con dos materiales de 512 × 512 y 1.000 partículas | En el perfil integrado de referencia, 30 FPS y respuesta del pincel inferior a 100 ms. |
| Distribución base | Comparar con la meta de 150 MB antes de módulos opcionales. Informar por separado de descarga, tamaño instalado y tamaño con media/IA. |

## 8. Orden de trabajo y definición de cierre

1. **Inventario y arranque.** Registrar árbol real por módulo, tecnología, comando de arranque, responsables de persistencia y plugin, resultado de las pruebas existentes y primera reproducción de T01. Si la app no abre, el primer ticket es el error reproducido que impide abrirla.
2. **Núcleo de edición.** Cerrar los huecos confirmados en F01–F04, F06–F07 y F29. Conservar una muestra de proyecto anterior. La misma edición debe aparecer en árbol, inspector, preview, archivo guardado y Luau.
3. **Roblox.** Cerrar F19–F23 según la versión objetivo. Ejecutar T01 y T02 con Studio y contrastar el historial local con el de Studio. Probar un lugar vacío y otro con objetos añadidos a mano.
4. **Flujos creativos.** Cerrar los módulos prometidos para la entrega. T03 prueba rigs y física, T04 cruza materiales, efectos y animación, y T05 comprueba el pipeline de medios. Elegir una operación completa por incremento.
5. **Configuración y acabado.** Revisar las tablas de ajustes y propiedades frente al inventario real de controles. Para cada control guardar comando asociado, estado, valor por defecto real y una prueba. Corregir primero acciones inertes, pérdida de datos y funciones inaccesibles.
6. **Distribución.** Medir perfiles CPU/iGPU, ejecutar T06–T08 y generar el MSI desde las fuentes de la revisión candidata. Adjuntar resultados en Windows. Mantener los fallos de otros motores o funciones futuras identificados individualmente.
7. **Entrega de Claude.** Devolver el registro actualizado, los cambios por módulo, los comandos reproducibles y una lista separada de bloqueos que requieren un entorno o credenciales del propietario. Indicar qué se puede hacer ya con la aplicación y qué queda pendiente.

**Una tarea se cierra** cuando la operación es accesible por la entrada prometida, modifica el documento o la salida correcta, explica errores al usuario, pasa su comprobación concreta y preserva el trabajo previo. Para las operaciones editables, demostrar deshacer y reabrir cuando corresponda. Para las operaciones de destino, comprobar el resultado en el destino anunciado.

**Dos hitos distintos.** «Primera versión utilizable» exige el flujo HUD → Luau → Studio, recuperación y distribución Windows probados. «Cobertura del plan completo» exige clasificar todas las filas F, M, H y C, resolver las comprometidas para esa versión y mostrar las limitaciones reales de las restantes. Una captura, una compilación correcta o un único porcentaje de avance no bastan para estos hitos.

### Resumen que debe completar Claude después de revisar el repositorio

| Dato de salida | Valor a completar en Windows |
|---|---|
| Revisión real, rama o fecha de copia, estado del árbol | … |
| Ejecutable, punto de entrada y comandos exactos | … |
| Primer flujo que funciona / primer punto de fallo | … |
| Defectos P0 con reproducción y alcance | … |
| Implementaciones, opciones y propiedades ausentes confirmadas | … |
| Funciones completas y parciales con evidencia | … |
| Cambios aplicados y pruebas ejecutadas antes/después | … |
| Pruebas bloqueadas, causa y siguiente acción concreta | … |
| Candidato MSI y resultados de instalación/actualización | … |

### Referencias para contrastar el resultado

- Documentación de producto consultada: `Creativity_Plan_Unificado.md` (partes 1–3), `Creativity_Plan_Integraciones_Motor_C_Assembly.md`, `Creativity_Complementos_y_Relaciones.md`, `Creativity_Mixer_y_Houdini.md` y `Creativity_Implementaciones_Propias.md`. La edición de los dos catálogos consultados ya está incorporada al §6 para que este archivo se pueda entregar solo.
- Inventario del workspace Rust. [Cargo metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html)
- Verificación del plugin, historial de Studio y material de la pieza. [Plugins de Studio](https://create.roblox.com/docs/studio/plugins) · [ChangeHistoryService](https://create.roblox.com/docs/reference/engine/classes/ChangeHistoryService) · [SurfaceAppearance](https://create.roblox.com/docs/reference/engine/classes/SurfaceAppearance)
