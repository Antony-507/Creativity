# Creativity — Plan maestro de producto y desarrollo

**Versión:** 1.1 · **Fecha:** 1 de diciembre de 2026 · **Estado:** en implementación. Fases 1 y 3 cerradas; 0, 2, 4 y 5A esperan a Roblox Studio; 5, 5B, 6, 7 y 8 con su puerta local cumplida. Ver «Estado por fases» en el punto 16 (4 de diciembre de 2026).

**Actualización 1.1:** ampliación de los puntos 5–9 con Figma, Spline, Adobe, Unity, UnrealSharp, ONNX y Cosmos; animador Roblox nativo; adaptación de arquitectura, pruebas y roadmap. Las funciones diferenciadoras son propuestas, no afirmaciones de exclusividad demostrada.

## 1. Visión

Creativity será una aplicación de escritorio construida principalmente en Rust para diseñar interfaces, crear gráficos, editar imágenes y video, trabajar con modelos 3D y texturas, y llevar esos recursos a Roblox Studio desde un mismo proyecto.

La experiencia central será **crear → previsualizar → enviar a Studio → ajustar → sincronizar**. Cada recurso conservará su identidad, dependencias y configuración de exportación, para evitar reconstruir interfaces o volver a configurar materiales con cada cambio.

La aplicación tendrá espacios de trabajo personalizables inspirados en la flexibilidad de Blender, una biblioteca compartida de recursos y un sistema común de comandos accesible desde la interfaz, atajos, macros, CLI y MCP.

**Objetivo inicial:** completar de principio a fin una interfaz de Roblox con elementos editables e imágenes publicadas, sincronizar cambios sin duplicados y poder deshacerlos en Studio. Los demás ámbitos crecerán sobre esa base.

## 2. Supuestos y decisiones iniciales — Assumption Ledger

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

## 3. Referencias revisadas y aplicación al producto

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

## 4. Experiencia general y personalización

### 4.1 Espacios de trabajo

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

### 4.2 Comportamiento transversal

- Paneles acoplables, pestañas, división de vistas y presets de distribución por proyecto.
- Temas, escala de interfaz, colores de selección y atajos completamente configurables; preset de navegación parecido a Blender.
- Paleta de comandos, búsqueda de recursos y menú contextual según selección.
- Arrastrar archivos, importación por carpetas, favoritos, etiquetas y colecciones.
- Deshacer/rehacer, guardado automático, recuperación y versiones nombradas.
- Acciones rápidas: «Enviar selección», «Actualizar vinculados», «Exportar lote» y «Abrir destino en Studio» cuando el adaptador lo permita.
- Información visible del recurso: editable, conversión necesaria, subida pendiente, listo, conflicto o error.
- Atajos con detección de conflictos, navegación por teclado, contraste y soporte de métodos de entrada.

El usuario configurará un destino una vez y podrá repetir el envío con un atajo. La primera conexión sí requerirá instalar o habilitar el conector y conceder los permisos correspondientes.

## 5. Interfaces: diseño basado en Figma y especializado para Roblox

### 5.1 Referencias y estrategia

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

### 5.2 Herramientas de autoría

- Canvas infinito, artboards, guías, snapping, rulers, selección múltiple y edición numérica.
- Componentes, instancias, variantes, overrides, slots, propiedades y bibliotecas de equipo futuras.
- Tokens de color, tipografía, espaciado, radios y movimiento; modos claro/oscuro y por tema del juego.
- Auto layout horizontal/vertical, listas, grids, tamaños ajustados al contenido y constraints.
- Prototipos con estados, eventos, transiciones y datos simulados; navegación por teclado, touch y gamepad.
- Simulación de pantallas, safe areas, texto traducido y contenido dinámico.
- Plantillas: HUD, inventario, tienda, barra de vida, selector de personajes y habilidades con cooldown.

### 5.3 Funciones diferenciadoras propuestas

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

### 5.4 Importación y exportación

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

## 6. Gráfico, vector, imagen y composición 2.5D/3D inspirada en Spline

### 6.1 Alcance y repositorios

Se conserva la edición raster/vector de la versión anterior y se amplía con un canvas espacial: combinar imagen, texto, vectores, profundidad y objetos 3D sencillos. El modelado especializado pertenece al punto 8; ambos espacios compartirán escena y materiales.

| Referencia | Uso en Creativity | Límite |
|---|---|---|
| [Spline](https://github.com/splinetool) y [react-spline](https://github.com/splinetool/react-spline) | Referencia para escenas interactivas, estados y control de objetos | El componente React permite mostrar escenas Spline; no es un editor completo ni un motor Rust. |
| [vectorcraft](https://github.com/storytold/vectorcraft) | Curvas, formas y edición vectorial | Evaluar algoritmos y licencias por módulo. |
| [photocraft](https://github.com/storytold/photocraft) y [lightcraft](https://github.com/storytold/lightcraft) | Capas, retoque y ajustes reversibles | Documento gráfico común, sin dos historiales aislados. |
| [artcraft](https://github.com/storytold/artcraft) | Composición dirigida y asistencia opcional | Mantener edición manual y proveedores desacoplados. |

La aplicación utilizará su viewport nativo en wgpu. Una vista web de una escena Spline podría añadirse como integración opcional; no será requisito del editor. Importar .splinecode como geometría editable no se considera resuelto por disponer de react-spline: deberá existir un formato exportable y una ruta permitida, o mantenerse como referencia visual.

### 6.2 Herramientas

Vector: pluma Bézier, formas, booleanas, contornos, texto sobre curva y alineación. Raster: pinceles, selección, máscaras, recorte, ajustes por capas y gestión de transparencia. Espacial: planos con imágenes, extrusión de formas, bisel básico, cámaras, iluminación de preview, materiales y estados interactivos.

Presets de iconos, decals, banners, miniaturas, nueve segmentos, atlas, emblemas 3D y pantallas de presentación. Mantener originales y operaciones editables; las variantes optimizadas serán derivados regenerables.

### 6.3 Funciones diferenciadoras propuestas

| Función | Resultado | Verificación |
|---|---|---|
| **Un diseño, cuatro salidas vinculadas** | Un emblema produce icono PNG, decal, prop 3D y animación de presentación | Cambiar la forma fuente invalida solo los derivados afectados. |
| **Profundidad reversible** | Convertir vector en relieve 3D y regresar a editar su curva | El volumen mantiene la referencia al vector; no prometer inversión de cualquier malla. |
| **Laboratorio de estados visuales** | Crear hover, seleccionado, bloqueado y daño sobre el mismo recurso | Exportar estados de UI o clips compatibles; efectos exclusivos del preview se hornean. |
| **Comparador por presupuesto** | Ver versiones móvil, estándar y alta con diferencias de calidad | Mostrar peso, resolución y geometría calculados, separados del FPS medido en Studio. |
| **Atlas con trazabilidad** | Reordenar imágenes de un atlas sin romper consumidores | Actualizar metadatos de rectángulos e IDs vinculados de forma conjunta. |

### 6.4 Destino Roblox

Una composición saldrá como PNG, spritesheet, conjunto UI, malla o escena compatible, según el perfil. Para objetos en interfaces evaluar ViewportFrame con un subconjunto de apariencia; no asumir que reproduce iluminación y efectos del viewport de Creativity.

Materiales y efectos que Roblox no representa deberán hornearse o simplificarse con preview. Exportar SurfaceGui/BillboardGui será una variante explícita del exportador UI, no una captura plana obligatoria.

**Aceptación:** crear un emblema vectorial, extruirlo, renderizar su icono y colocarlo en una tarjeta UI; cambiar el color y actualizar los derivados y referencias sin reconstruirlos.

## 7. Video, composición y animador nativo de Roblox

### 7.1 Referencias Adobe y herramientas abiertas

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

### 7.2 Editor de video y composición

Timeline multipista de video, imágenes, textos, audio y escenas; cortes, ripple, trim, velocidad, proxies, transiciones y keyframes; ajustes de color, máscaras, chroma key y composición por nodos en etapas posteriores. Audio con mezcla básica, fades, waveform y sincronización. Cola de exportación con presets y cancelación.

El reloj de proyecto usará tiempos racionales y framerate explícito. Distinguir posición temporal del clip, tiempo de fuente y muestras de audio; normalizar media de framerate variable para evitar deriva. Un cambio de FPS no desplazará silenciosamente marcadores de juego.

### 7.3 Creativity Animator: requisito nativo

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

### 7.4 Modelo y traducción de animación

RigDocument almacenará IDs de articulación, padre, Part0/Part1, C0/C1 cuando corresponda, pose de reposo, unidades y ejes. AnimationDocument contendrá clips, canales, keys, tangentes, marcadores y versión del rig. La evaluación utilizará cuaterniones para orientación y ofrecerá edición Euler sin perder continuidad.

Para Motor6D, verificar la transformación local con fixtures y la relación entre Part0, Part1, C0, C1 y Transform. Para Bones, conservar jerarquía y bind pose. Las equivalencias se probarán con rigs asimétricos: una apariencia correcta en una pose neutra no basta.

IK, restricciones y capas se resolverán en Creativity; se hornearán a canales compatibles si Roblox no recibe esos controladores. Un exportador de KeyframeSequence o CurveAnimation deberá validar sus restricciones específicas. Publicar una animación, guardar datos editables y obtener un identificador temporal de preview son operaciones diferentes [R10].

Cámaras, UI, props, audio y VFX no caben automáticamente en un asset de animación de personaje. El exportador separará animación de rig y secuencia de escena, con controlador Luau explícito. Definir root motion como in-place o movimiento controlado del modelo; no asumir que un asset traslada por sí solo la autoridad del personaje.

### 7.5 Flujo completo

1. Seleccionar y enviar un rig desde Studio, o importar uno compatible.
2. Validar articulaciones, escala, recursos accesibles y pose base.
3. Animar localmente en Creativity con audio/video de referencia opcional.
4. Comparar poses clave en el viewport propio y en un rig de preview de Studio.
5. Hornear restricciones y mostrar diferencias de exportación.
6. Enviar secuencia editable para revisión; publicar mediante la ruta soportada y permisos del propietario. Si requiere una acción en Studio, mostrarla como paso explícito.
7. Registrar el AnimationId publicado y las versiones del rig/clip. Actualizar únicamente vínculos administrados.

El preview utilizará un clon o contexto separado y restaurará el estado al terminar. Evitar competir con Animator por Motor6D.Transform; negociar un modo de reproducción de prueba y no modificar el rig de gameplay activo.

### 7.6 Funciones diferenciadoras propuestas

- **Una actuación, dos entregables:** producir animación para el juego y trailer desde la misma toma, con cámaras y edición independientes.
- **Marcadores de habilidad vinculados:** al retimar un ataque, desplazar los cues visuales y sonoros asociados a contacto, preparación y recuperación. Los marcadores visuales no otorgarán daño desde el cliente.
- **Comparación de movimiento:** señalar articulaciones donde el bake exportado supera una tolerancia respecto a la pose fuente y permitir aumentar muestreo solo allí.
- **Tomas ramificadas:** mantener variantes de una habilidad en distintos rigs y seleccionar qué cambios de timing comparten.
- **Rastro de dependencias temporal:** mostrar qué títulos, clips, UI y efectos se afectan al mover un evento.

### 7.7 Salidas y aceptación

| Salida | Destino | Requisito |
|---|---|---|
| MP4 / secuencia | Trailer | Render y codecs configurados |
| VideoFrame | Video en Roblox | Elegibilidad, carga y permisos [R4] |
| Atlas + metadatos | Animación 2D | Presupuesto de textura y reproductor acotado |
| Clip de rig | Animator | Ruta de publicación validada y rig compatible |
| Secuencia de cámara/UI/VFX | Controlador Luau | Propiedades soportadas y contexto de ejecución definido |
| OTIO | Intercambio editorial | Medios enlazados y reporte de efectos no traducidos |

**Aceptación del animador:** crear en Creativity un clip R15 de cinco segundos, guardar/reabrir sin Studio, exportar y comparar diez instantes en Studio con tolerancias fijadas; verificar loop, prioridad y marcadores. Una secuencia con cámara y audio deberá mantenerse sincronizada al cambiar la duración de un clip. El editor de video conservará además la prueba de 30 segundos de imágenes, texto y audio.

## 8. Escena 3D, modelado y texturas: Unity y UnrealSharp como referencias

### 8.1 Repositorios y límites de adopción

| Referencia | Uso previsto | Encaje real |
|---|---|---|
| [Unity Technologies](https://github.com/Unity-Technologies) | Organización de escenas, assets y herramientas de producción | Seleccionar proyectos concretos; no supone acceso reutilizable a todo Unity. |
| [Unity glTFast](https://github.com/Unity-Technologies/com.unity.cloud.gltfast) | Intercambio glTF con proyectos Unity | Útil en conector Unity opcional; no es una crate Rust para el renderer propio. |
| [Advanced Animation Rigging](https://github.com/Unity-Technologies/animation-rigging-advanced-character-interaction) | Referencia de interacción entre personaje y props | Validar ejemplos y conceptos; no ejecutar constraints Unity dentro de Roblox. |
| [UnrealSharp](https://github.com/UnrealSharp/UnrealSharp) | Posible conector C# en Unreal Engine | Es un plugin de C# para Unreal, no Unreal Engine ni una biblioteca Rust de modelado. |
| [adobe/lagrange](https://github.com/adobe/lagrange) | Evaluar procesamiento geométrico | Candidato opcional mediante frontera nativa/proceso; medir costo de integración. |
| [Blender](https://github.com/blender/blender), [texturecraft](https://github.com/storytold/texturecraft) | Modelado, UV, pintura y referencia de interacción | Mantener edición básica nativa y usar intercambio para operaciones externas. |

La arquitectura de producción seguirá siendo Rust + wgpu. Los adaptadores Unity/Unreal serán opcionales y vendrán después del circuito Roblox. No exigir instalar ninguno de esos motores para usar Creativity.

### 8.2 Escena y modelado

- Outliner, entidades con componentes tipados, colecciones, prefabs y variantes con overrides.
- Primitivas, selección de vértices/aristas/caras, extrusión, bisel, espejo, snapping y pivotes.
- Modificadores no destructivos progresivos; conservar la malla fuente y aplicar operaciones al exportar.
- UV, normales, triangulación, LOD, grupos de materiales y colisiones simplificadas.
- Asset browser, referencias entre escenas, reimportación controlada y visualización de recursos faltantes.
- Rigs y preview temporal compartidos con Creativity Animator; no desarrollar un segundo evaluador de animación.

### 8.3 Texturizado

Pinceles en UV y sobre superficie, máscaras, capas, stencils y simetría; color, metalness, roughness y normales; horneado de mapas y atlas. Previsualización PBR con iluminación configurable, diferenciada del resultado medido en Studio.

Exportar mapas compatibles con SurfaceAppearance; transformar packing de canales cuando el origen lo requiera. Los materiales procedurales se hornean y las propiedades no traducibles aparecen en el reporte. Preservar color lineal frente a sRGB, orientación de normales y tratamiento de alpha.

### 8.4 Funciones diferenciadoras propuestas

| Función | Beneficio | Criterio |
|---|---|---|
| **Contrato de asset Roblox** | Cada prop define pivote, colisión, presupuesto, sockets y perfil de destino | Una reimportación detecta incumplimientos antes de sobrescribirlo. |
| **Variantes por dispositivo** | Una fuente genera versiones móvil/estándar/alta | Medir memoria y geometría; rendimiento final validado en juego. |
| **Material con impacto visible** | Mostrar qué objetos, miniaturas y secuencias cambiarán al editar una textura | DAG de dependencias, preview y actualización selectiva. |
| **Montaje por intención** | Marcar mano, agarre, suelo o punto de efecto y reutilizar el contrato al animar | Correspondencia de sockets validada, con corrección manual. |
| **Diagnóstico de exportación localizado** | Seleccionar exactamente caras, UV o articulaciones problemáticas | Cada advertencia enlaza al elemento editable y a una corrección reversible. |

### 8.5 Validación y aceptación

Validar unidades/studs, ejes, escala negativa, pivotes, UV, degenerados, normales, mapas y requisitos del perfil Roblox. Ninguna conversión de shaders Unity/Unreal ni de lógica C#/Blueprint será universal.

**Aceptación:** importar un prop de varias piezas, corregir su material, crear una variante móvil y enviarlo; reimportar una malla actualizada sin perder sockets/overrides compatibles. Probar sujeción del prop en una animación y documentar las diferencias visuales en Studio.

## 9. Interoperabilidad, ONNX y arquitectura modular

### 9.1 Formatos creativos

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

### 9.2 ONNX: modelos de asistencia local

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

### 9.3 Cosmos SDK: referencia de modularidad, no dependencia creativa

[cosmos/cosmos-sdk](https://github.com/cosmos/cosmos-sdk) es un SDK para construir blockchains, con módulos, estado y permisos. No convierte imágenes, no ejecuta ONNX y no sincroniza Roblox Studio.

Tomar como referencia conceptual contratos de módulos, comandos, eventos, migraciones y permisos. Implementarlos con el núcleo Rust de Creativity sin incorporar consenso, tokens ni una blockchain al flujo local.

Si en el futuro aparece un requisito explícito de registro distribuido, evaluarlo como servicio independiente con un caso de uso, costo y alternativa convencional. Un historial de versiones, hashes o firma de paquetes no necesita Cosmos SDK. **Decisión actual: referencia arquitectónica; fuera de dependencias y MVP.**

### 9.4 Herramientas auxiliares y responsabilidades

| Repositorio | Uso | Decisión |
|---|---|---|
| [cli/cli](https://github.com/cli/cli) | Releases, issues y automatización de GitHub del proyecto | Herramienta de desarrollo; no necesaria para crear arte. |
| [roblox-ts/roblox-ts](https://github.com/roblox-ts/roblox-ts) | Compilar TypeScript a Luau | Opción para conectores o código generado; Rust sigue siendo el motor y Luau la salida Roblox. |
| [rojo-rbx/rojo](https://github.com/rojo-rbx/rojo) | Integrar archivos y modelos con Studio | Adaptador opcional; no dos escritores sobre la misma jerarquía. |
| [rojo-rbx/rbx-dom](https://github.com/rojo-rbx/rbx-dom) | Tipos y serialización de instancias en Rust | Candidato prioritario para rbx_types, rbx_xml y rbx_binary; validar versión y licencias. |
| [vinegarhq/vinegar](https://github.com/vinegarhq/vinegar) | Ruta comunitaria de Studio en Linux | Investigación posterior; no cambia Windows como plataforma inicial ni garantiza soporte oficial Linux. |

Al utilizar Rojo, elegir por subárbol si escribe Rojo o Creativity Bridge. Emitir archivos para Rojo en su alcance y usar el puente para preview/selección o subárboles distintos. Distinguir cambios manuales, versiones de los archivos y ACK de Studio.

### 9.5 Contrato de cada adaptador

Todo adaptador declarará versión, importación/exportación admitida, licencias, instalación necesaria, pérdidas conocidas, propiedad de los datos y posibilidad de escritura. Implementará inspect, validate, preview, execute y report; una función no disponible devolverá un estado explícito, nunca un éxito vacío.

**Aceptación:** un paquete con UI, imagen, prop y clip produce un reporte por recurso; exportar dos veces sin cambios reutiliza derivados; al cambiar una textura solo se recalculan sus dependencias. El adaptador ONNX deberá ejecutarse sobre un modelo de prueba validado y conservar el flujo manual cuando se desactive.


## 10. Arquitectura propuesta en Rust

### 10.1 Componentes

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

### 10.2 Stack candidato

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

### 10.3 Organización propuesta del workspace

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

### 10.4 Extensiones arquitectónicas de la versión 1.1

El documento intermedio conservará identidad de origen Figma, objetos espaciales, rigs y clips sin hacer que cada conector defina un formato central distinto. Compartir un evaluador de animación entre timeline y 3D, y un grafo de dependencias entre tokens, imágenes, materiales y renders. Los procesos de codecs, inferencia y aplicaciones externas usarán trabajos cancelables con presupuesto de recursos.

La incorporación de TypeScript en Figma/roblox-ts, C# en conectores Unity/Unreal o Python en intercambio Blender no convierte el núcleo en una mezcla de motores: son adaptadores opcionales con contratos. Cosmos no añade procesos ni servicios en esta arquitectura.

## 11. Documento y persistencia

Durante edición, el proyecto será una carpeta con manifiesto, documentos y recursos. Un archivo empaquetado .creativity será una exportación portable del proyecto; no reescribir un archivo comprimido completo en cada autosave.

Campos esenciales: schema_version, project_id, document_id, node_id, asset_id, revision, source_hash, dependencies y export_profiles. Usar IDs estables que sobrevivan a cambios de nombre.

Separar:

- **Originales:** imágenes, video y modelos importados.
- **Documentos:** UI, escenas, materiales y timelines editables.
- **Derivados:** proxies, miniaturas, texturas horneadas y renders.
- **Vínculos:** universo/place de destino, instancia administrada, asset remoto y versión.
- **Operaciones:** trabajos pendientes, errores, reintentos y recibos.

Los derivados se regenerarán por hash; las credenciales permanecerán en el almacén seguro del sistema operativo. Migraciones con copia previa, guardado atómico y journal para recuperar operaciones interrumpidas. Limitar tamaños y rutas al abrir proyectos empaquetados.

## 12. Integración con Roblox Studio

### 12.1 Tres vías complementarias

| Vía | Responsabilidad | Alcance |
|---|---|---|
| Plugin Creativity Bridge en Luau | Sincronizar instancias, propiedades, selección e historial | Ruta determinista de edición, con panel visible en Studio. |
| Cliente del MCP oficial de Studio | Automatización y herramientas expuestas por Studio | Adaptador opcional con negociación de capacidades [R5]. |
| Open Cloud o carga asistida | Subir recursos y consultar operaciones | Según tipo de asset, permisos y capacidades vigentes [R3]. |

El plugin puede comunicarse con servicios locales mediante HttpService, sujeto a permisos [R1]. Diseño inicial: Rust escucha exclusivamente en loopback; el plugin inicia solicitudes HTTP para recoger patches y enviar resultados. No asumir WebSockets disponibles ni que Rust pueda modificar el DataModel directamente.

El servidor MCP de Studio documentado usa un proceso local con transporte stdio [R5]. Creativity implementará su cliente respetando ese mecanismo; no confundirá ese transporte con el canal HTTP propio del plugin.

### 12.2 Primera conexión

1. Instalar Creativity y abrir un proyecto.
2. Instalar/habilitar el plugin y elegir «Conectar» desde Studio.
3. Emparejar con un código temporal; emitir un token de sesión y rotarlo al desconectar.
4. Negociar versión de protocolo, funciones y tamaño máximo de lote.
5. Seleccionar sesión, place y carpeta o contenedor de destino. Para places locales usar identidad de sesión, sin exigir un placeId publicado.
6. Probar lectura y creación de un objeto temporal; retirarlo después.
7. Mostrar conectado, desconectado, solo lectura o permisos pendientes.

Las sesiones de Studio abiertas se mostrarán por separado. Nunca enviar al primer proceso encontrado sin verificar el destino activo.

### 12.3 Estados y alcance de sincronización

Estados: desconectado → emparejado → listo → validando → preparando recursos → aplicando → confirmado. Salidas excepcionales: conflicto, fallo recuperable o intervención requerida.

| Contenido | V1 | Posterior |
|---|---|---|
| Jerarquías y propiedades UI admitidas | Envío incremental | Lectura y reconciliación bidireccional |
| Imágenes y mapas | Carga y asignación de referencias | Deduplificación y publicación por lotes |
| Mallas | Importación y actualización controlada | Mayor automatización según APIs disponibles |
| Scripts | Plantillas explícitas en destinos propios | Edición especializada con permisos y revisión |
| Cambios hechos en Studio | Detección de divergencia | Importación de propiedades admitidas |
| Juego completo | Fuera del alcance | No prometer round-trip universal |

### 12.4 Contrato de cambios propuesto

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

### 12.5 Conflictos y recuperación

Comparar la última base confirmada, el documento local y el estado actual de Studio. Si ambos cambiaron la misma propiedad, presentar «conservar Creativity», «conservar Studio» o «duplicar como variante». Los cambios fuera del subconjunto representable quedarán señalados.

Mantener journal de lotes y un identificador de origen para evitar bucles de sincronización. Si Studio se desconecta, preservar la cola y renegociar la base al volver. Si el usuario deshace en Studio, marcar divergencia y no reenviar automáticamente la operación deshecha.

### 12.6 Assets y publicación

Exportar → validar → calcular hash → resolver permiso/propietario → subir → consultar operación → verificar disponibilidad → asignar ID → confirmar vínculo.

La clave de caché incluirá hash, tipo de asset, propietario y perfil; un archivo idéntico bajo otro propietario no garantiza acceso. Conservar distinción entre ID de decal e ID de imagen cuando corresponda. Los tipos sin actualización de contenido usarán un asset nuevo y actualizarán referencias controladas.

El botón «Enviar a Studio» modificará el documento abierto; no publicará automáticamente una nueva versión del juego. La publicación de assets y la publicación del place serán acciones diferenciadas.

### 12.7 Animaciones, rigs y convivencia con Rojo

Negociar capacidades para importar el rig seleccionado, enviar poses a un clon de preview, instalar secuencias editables y consultar el resultado de publicación. Versionar la huella estructural del rig y rechazar clips incompatibles. El paquete distingue AnimationId publicado, datos editables locales y referencias temporales de prueba.

Rojo, MCP y Creativity Bridge compartirán un registro de ownership por subárbol; seleccionar una única ruta de mutación por lote. Un proyecto gestionado por Rojo recibirá los archivos generados en su ruta configurada; el puente no sobrescribirá esos mismos objetos en paralelo.

## 13. MCP y automatización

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

## 14. Rendimiento: objetivos medibles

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

## 15. Escalabilidad y extensiones

Primero un monolito modular distribuido como aplicación; añadir servicios remotos solo ante una necesidad demostrada. El esquema de documento y la API de comandos serán la frontera estable.

SDK posterior con registro de comandos, herramientas, paneles, importadores y exportadores. Priorizar extensiones fuera de proceso con RPC versionado; no exponer una ABI Rust dinámica como contrato estable. Evaluar WASM para extensiones de cálculo acotado.

Evolución posible: conector Blender más completo, exportadores para otros motores, render distribuido, biblioteca de equipo, comentarios y control de versiones compartido. La colaboración simultánea llegará tras resolver correctamente IDs, revisiones y conflictos locales; no introducir CRDT en todos los documentos desde el MVP.

## 16. Hoja de ruta con puertas de aceptación

Estimaciones orientativas para un equipo pequeño experimentado, con revisión tras Fase 0. No son plazos garantizados ni deben sumarse como si todas las áreas avanzaran en paralelo. Una persona necesitará reducir el alcance y ampliar los tiempos.

| Fase | Duración orientativa | Entregable | Puerta para avanzar |
|---|---|---|---|
| 0 — Viabilidad | 2–3 semanas | Prototipo Rust + canvas + puente HTTP + pruebas MCP y carga | Crear/actualizar/deshacer una UI en Studio y subir una imagen con la ruta seleccionada. ⏳ Falta Studio real |
| ~~1 — Núcleo~~ | ~~3–5 semanas~~ | ~~Proyecto, comandos, historial, jobs y shell~~ | ~~Guardar/reabrir y recuperar una edición interrumpida.~~ ✅ |
| 2 — MVP de UI | 5–8 semanas | Editor UI, imágenes y plugin funcional | HUD completo sincronizado sin duplicados, con conflictos y undo. ⏳ Falta Studio real |
| ~~3 — Gráficos~~ | ~~4–7 semanas~~ | ~~Vector básico, raster, plantillas y exportación por lotes~~ | ~~Cambiar un icono y actualizar sus referencias con trazabilidad.~~ ✅ |
| 4 — Pipeline 3D | 6–10 semanas | Importación, transformaciones, materiales y exportación | Prop texturizado verificado en Studio; fallback de importación documentado. ⏳ Falta Studio real |
| 5 — Motion y Video | 6–10 semanas | Timeline de imágenes/video/audio, reloj compartido y render | Pieza de prueba exportada con sincronía y cancelación correctas. ✅ prueba local; ⏳ vídeo publicado en Studio |
| 5A — Animator nativo | 6–12+ semanas adicionales | Rigs Motor6D, FK, curvas, clips y exportación Roblox | Clip R15 creado offline y comparado en diez instantes en Studio. ⏳ Falta Studio real |
| 5B — Animator avanzado | Por prototipos | Bones, IK, retargeting, capas y secuencias multirig | Bake dentro de tolerancias, marcadores estables y rigs incompatibles detectados. ✅ prueba local; ⏳ piel y multirig en Studio |
| 6 — Texturas y modelado | 8–16+ semanas | Pintura por capas, UV y operaciones de malla | Editar textura y actualizar material sin perder la escena. Puerta local cumplida (4 dic.) |
| 7 — Extensiones y automatización | Incremental | SDK, MCP de edición completo y macros | Extensión de ejemplo compatible con versiones y permisos. Puerta local cumplida (4 dic.) |
| 8 — Colaboración y madurez | Según uso real | Equipos, optimización y más destinos | Pruebas de carga, recuperación y migraciones de versiones reales. Puerta local cumplida (4 dic.); equipos y más destinos sin hacer |

MCP básico de inspección se puede introducir en Fase 1; el adaptador de Studio se valida en Fase 0. La Fase 7 amplía capacidades, no posterga toda automatización hasta el final.

### Estado por fases (4 de diciembre de 2026)

Detalle de 0–3 en `docs/validacion-fases-0-3.md`; de 4–8 en los ADR-0005 a 0011 del proyecto. 310 pruebas automáticas pasan y clippy no da avisos. Roblox Studio no está instalado en el equipo de desarrollo: nada que dependa de Studio se da por bueno.

| Fase | Estado | Qué falta |
|---|---|---|
| 0 — Viabilidad | ⏳ Abierta | Crear/actualizar/deshacer en Studio real y subir una imagen por Open Cloud con la API key del usuario. Lo local funciona (canvas, puente HTTP, MCP propio, 100 propiedades) y el cliente del MCP oficial de Studio está hecho (`creativity-cli studio-mcp`), sin probar contra Studio. |
| 1 — Núcleo | ✅ Cerrada (3 dic.) | Nada. Recuperación tras cierre forzado comprobada con la ventana real. |
| 2 — MVP de UI | ⏳ Abierta | HUD completo en Studio real. Sincronización, conflictos, undo y reintentos sin duplicados probados contra el plugin Luau real, sin Studio. |
| 3 — Gráficos | ✅ Cerrada (3 dic.) | Atlas (`ImageRect`, `SliceCenter`) por ver dentro de Studio. |
| 4 — Pipeline 3D | ⏳ Abierta | Prop texturizado en Studio (`CreateMeshPartAsync`, Ctrl+Z del lote, subida por Open Cloud) y Blender real. Prueba local: `crates/scene/tests/phase4.rs`. |
| 5 — Motion y Video | ✅ Puerta local cumplida | Pieza exportada y releída con sincronía y cancelación (`crates/timeline/tests/phase5.rs`). Falta un vídeo publicado en el `VideoFrame` y el atlas animado en un juego. |
| 5A — Animator nativo | ⏳ Abierta | Comparar un clip R15 en diez instantes en Studio real; vista previa y *Enviar clip* con un rig real. |
| 5B — Animator avanzado | ✅ Puerta local cumplida | Bake, marcadores e incompatibles (`crates/animation/tests/phase5b.rs`). Falta una malla con piel comparada en Studio y *Enviar clip* con varios rigs. |
| 6 — Texturas y modelado | ✅ Puerta local cumplida (4 dic.) | Pintar el mapa de color de un `SurfaceAppearance` con un gráfico, actualizar solo ese material y extruir caras (`crates/scene/tests/phase6.rs`). Solo el mapa de color; normal, metálico y rugosidad siguen siendo archivos. Falta ver el material en Studio. |
| 7 — Extensiones y automatización | ✅ Puerta local cumplida (4 dic.) | Extensiones MCP con manifiesto, API 1 y permisos fuera del proyecto atados a versión y binario (`apps/cli/tests/extensions.rs`); macros grabadas con parámetros. Las extensiones no se ejecutan por MCP. |
| 8 — Colaboración y madurez | ✅ Puerta local cumplida (4 dic.) | Proyecto real antiguo migrado con copia, formato actual congelado, recuperación tras corte y carga de 13.000 nodos (`apps/cli/tests/phase8.rs`). Corregido: el manifiesto no migraba. Equipos y más destinos, según uso real. |

Sin hacer y sin depender de Studio: instalador y actualización (C013), exportación empaquetada `.creativity` (§11), diagnóstico exportable sin secretos (§18), zona segura y navegación con mando o teclado en el prototipo (§5.2), sonda con objeto temporal al conectar (§12.2), atajos, temas y escala configurables (§4.2), ONNX (C022) y convivencia con Rojo por subárbol (C023).

Para cerrar 0, 2, 4 y 5A: instalar Roblox Studio con la cuenta del usuario, instalar el plugin de `dist/`, activar «Enable Studio as MCP server» y guardar la API key con `creativity-cli set-key`. Aplazado por el usuario el 4 de diciembre de 2026.

### Prioridades añadidas en la versión 1.1

Fase 0: probar importación de una selección Figma, serialización con rbx-dom y pose Motor6D de referencia. Fase 2: mapa de fidelidad y componentes con contratos. Fase 3: canvas espacial y derivados vinculados básicos. Fase 4: contratos de assets y rig document. Fases 5/5A: un único reloj para video y animación nativa. Después: ONNX opt-in, conectores Adobe/Unity/Unreal y automatización avanzada.

El Animator es un entregable obligatorio del producto, no un complemento externo opcional; su entrega posterior al MVP de UI ordena la implementación. Las estimaciones anteriores de video no incluían el animador de personajes completo. La composición 3D del punto 6 depende del viewport de Fase 4: antes se implementará únicamente su subconjunto 2D.

### Alcance exacto del MVP

Incluye: Windows, proyecto local, canvas UI, Frames/TextLabels/ImageLabels/botones, layout acotado, importación PNG/JPEG, exportación PNG, envío de jerarquía, cambios incrementales, undo, errores visibles y carga de imágenes por una ruta validada.

Posterga: reemplazo completo de Blender, escultura, rigging avanzado, edición profesional de video, colaboración simultánea, compatibilidad completa con PSD/Figma, mercado de plugins y generación IA obligatoria.

## 17. Backlog inicial priorizado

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
| C014 | P2 | Pipeline 3D y conector Blender | C012 | Prop con materiales importado ⏳ falta Blender real y Studio |
| C015 | P2 | Timeline y backend de render | C003, jobs | Render cancelable y reproductible ✅ prueba local |
| C016 | P1 | Conector Figma y equivalencias UI | C002, C008 | Selección importada y conflictos de reimportación visibles ⏳ falta el plugin en Figma real |
| ~~C017~~ | ~~P1~~ | ~~Mapa de fidelidad y reporte de exportación~~ | ~~C005, C010~~ | ~~Cada pérdida apunta a una capa o propiedad~~ ✅ |
| C018 | P1 | RigDocument y evaluator Motor6D | C002, C014 | Poses de referencia equivalentes en Studio ⏳ falta Studio real |
| C019 | P1 | Animator nativo básico | C018, timeline | Clip editable offline, curvas, guardado y exportación ✅ |
| C020 | P2 | Derivados gráficos vinculados y canvas espacial | C012, C014 | Emblema actualiza icono, material y prop ✅ |
| C021 | P2 | Bake, IK y diagnóstico de movimiento | C019 | Error por articulación medido y corregible ✅ |
| C022 | P2 | Adaptador ONNX opcional | C012, jobs | Inferencia cancelable y flujo manual conservado ⏳ sin hacer |
| C023 | P2 | Convivencia Rojo y bridge | C004, C005 | Un solo escritor por subárbol ⏳ sin hacer (solo puertos distintos) |
| C024 | P3 | OTIO y conectores de otros editores | C015 | Reporte explícito de pérdidas de intercambio ⏳ OTIO hecho con reporte; faltan otros editores |

## 18. Calidad, pruebas y entrega

- **Núcleo:** serialización, migración, undo/redo, comandos deterministas y dependencias de assets.
- **Exportadores:** fixtures de texto, escalas, transparencias, normales, UV y audio/video.
- **Sincronización:** reintentos, lotes duplicados, ACK perdido, reconexión y revisiones obsoletas.
- **Studio real:** selección de destino, undo, dos sesiones, Play Mode, permisos denegados y conflicto con cambios manuales.
- **Visual:** comparar UI esperada y resultado de Studio con tolerancias explícitas de fuentes y rasterizado.
- **Robustez:** apertura de proyectos dañados, fallo del proceso de codecs, recuperación de autosave y GPU no disponible.
- **Entrega:** build reproducible, instalador, versión de protocolo compatible, notas de migración y diagnóstico exportable sin secretos.

Pruebas adicionales 1.1: importación y reimportación Figma con overrides; derivados que se invalidan por token; clips a distintas tasas de frames; retiming de cues; rigs con C0/C1 no triviales; rechazo por cambio de topología; bake con error angular/posicional; modos in-place/root motion; pérdida del ACK de una pose; desactivación de ONNX; y exclusión de doble escritura Rojo/Bridge.

Un CI podrá comprobar gran parte del núcleo, pero las pruebas reales con Studio requerirán un entorno habilitado y cuenta de prueba. No dar por cubierta la integración únicamente con mocks.

## 19. Riesgos concretos y respuesta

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

## 20. Primer incremento recomendado

Construir una ventana de Creativity con canvas básico y un plugin de Studio que creen un **HUD de vida, un botón de habilidad y una imagen**. Editar texto, tamaño y color en Creativity; enviarlos al mismo ScreenGui; deshacer en Studio; desconectar y reconectar; confirmar que nada se duplica.

Ese incremento valida la identidad del producto: herramientas de creación conectadas con Roblox mediante un flujo breve, predecible y recuperable. Una vez superado, ampliar el editor y añadir los ámbitos gráfico, 3D, texturas y video sobre los mismos contratos.

## 21. Fuentes técnicas y alcance de verificación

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

### Fuentes adicionales de la versión 1.1

Los repositorios concretos de cada integración están enlazados en los puntos 5–9. Las organizaciones Figma, Spline, Adobe, Unity y UnrealSharp fueron revisadas como catálogos; no se auditó exhaustivamente cada repositorio de sus organizaciones.

- **[R10]** [Roblox — Animation Editor](https://create.roblox.com/docs/animation/editor) y [KeyframeSequence](https://create.roblox.com/docs/reference/engine/classes/KeyframeSequence): rigs, edición, datos guardados y preview.
- [ONNX Runtime](https://onnxruntime.ai/docs/build/inferencing.html): runtime y opciones de inferencia, separado del estándar ONNX.
- [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO): formato editorial, API y límites del intercambio de medios.

La ficha de Eclipse no devolvió texto legible. Los README de eclipse-video y eclipse-blender los identifican como herramientas complementarias, no como el núcleo completo del animador. La revisión no demuestra compatibilidad de archivos ni autoriza copiar componentes sin una licencia adecuada. Tampoco constituye un estudio de exclusividad comercial de las funciones propuestas.
