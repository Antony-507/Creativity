# Creativity · Contexto de repositorios para Claude

**Proyecto de trabajo:** `C:\Users\amira\Downloads\Creativity`  
**Documento compañero:** `Creativity_Auditoria_y_Cierre_para_Claude.md`. Sus IDs F identifican flujos, M materiales, H simulación, C funciones propias y T pruebas de aceptación.

## 1. Qué usar primero

Para el primer recorrido —diseñar un HUD, editar su Luau, guardarlo, reabrirlo y enviarlo dos veces a Studio—, empieza por **el editor que ya arranca en el repositorio local**. Localiza a los propietarios del documento, el historial, el exportador y el plugin. Consulta Luau para la salida de código, rbx-dom para modelos serializados y Rojo cuando el proyecto Roblox trabaje con archivos. El puente de Creativity debe saber qué revisión aplicó, a qué lugar y sobre qué objetos. Ninguno de esos proyectos externos implementa por sí solo ese contrato.

Este archivo reúne **92 repositorios de GitHub**, incluidos los 57 enlazados en los planes disponibles, los proyectos indicados en la conversación y herramientas adicionales para casos concretos. Cada fila enlaza el proyecto y propone una forma de comprobar su utilidad. Las URL se contrastaron con las páginas de los repositorios. **El inventario de dependencias instaladas en el PC sigue pendiente de lectura local.** Las revisiones de terceros no se compilaron para este documento. Los criterios de prueba son propuestas de Creativity.

| Si Claude está resolviendo… | Abrir primero | Decisión que corresponde a Creativity |
|---|---|---|
| F06–F08 y T01 · UI visual ↔ código | figma/rest-api-spec, storytold/figcraft, Tree-sitter con gramática Luau, luau-lang/luau | Diseñar el documento UI y asociarlo a rangos de código. Mantener comentarios y handlers tras cien ediciones alternadas. |
| F19–F23 y T02 · Enviar y actualizar en Studio | rojo-rbx/rbx-dom, rojo-rbx/rojo y Creator Hub | Elegir dueño por subárbol, usar IDs estables y conservar la revisión base. Repetir un envío después de perder la confirmación. |
| F15, F17 y T03 · Animator, rig y relaciones | ufbx, cgltf, ozz-animation, Jolt, eclipse-blender | Probar un avatar R15 con mochila fija y llavero articulado. La pose base, las claves editables y el comando deshacer son propios. |
| F14, F18, F27 y T04 · Texturizado y partículas | texturecraft, xatlas, OpenImageIO, SideFX Labs y OpenVDB | Crear una máscara editable que afecte al acabado y al lugar de emisión. El exportador traduce ese resultado a los recursos que Studio admite. |
| F16 y T05 · Video e imágenes | filmcraft, effectcraft, FFmpeg y OpenTimelineIO | Mantener el reloj del proyecto, correspondencia proxy/original y cola cancelable. Probar un corte con audio. |
| F24–F25 y T08 · Add-ons y MCP | blender/blender, ejemplos de plugins Figma, SDK Rust de MCP y documentación de Studio | Cada extensión corre en su anfitrión. El editor negocia capacidades, aplica comandos reversibles y conserva datos si falta un proveedor. |
| F28–F30 y T07 · Windows y entrega | Toolkit actual, AccessKit cuando corresponda y WiX si el empaquetador lo usa | Probar el editor instalado sin toolchain, su icono, una actualización y la reapertura de un proyecto. Generar el MSI al final. |

### Qué significan las decisiones del catálogo

**Base** señala la primera opción a contrastar para ese formato o lenguaje. **Candidato** requiere demostrar una ventaja sobre la implementación local. **Alternativa** compite con otra elección para un papel concreto. **Opcional** se incorpora cuando su función se entrega y puede cargarse bajo demanda. **Conector** opera en el límite con otro producto. **Desarrollo** identifica herramientas de compilación, validación o mantenimiento. **Referencia** y **Consulta** orientan una implementación propia. **Histórico** registra una ruta anterior. **Futuro** exige primero un caso de producto reproducible.

### Enlaces de organizaciones que entregó el propietario

Son directorios para encontrar proyectos concretos. En el catálogo aparecen los repositorios seleccionados y sus pruebas. La selección incluye el código de Blender para el puente, las APIs de Figma para diseño, los componentes web de Spline, herramientas de Adobe para interfaces y metadatos, glTFast para Unity, UnrealSharp como plugin y Rojo para proyectos Roblox. [Blender](https://github.com/blender) · [Figma](https://github.com/figma) · [Spline](https://github.com/splinetool) · [Adobe](https://github.com/adobe) · [Unity Technologies](https://github.com/Unity-Technologies) · [UnrealSharp](https://github.com/UnrealSharp) · [Rojo](https://github.com/rojo-rbx)

## 2. Catálogo por módulo


### Roblox Studio, Luau, sincronización y MCP

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [luau-lang/luau](https://github.com/luau-lang/luau) | Base | Analizar y compilar el Luau generado. La resolución de clases y servicios corresponde al adaptador Roblox. | Abrir el módulo del HUD en Studio y ejecutar su interacción. |
| [rojo-rbx/rbx-dom](https://github.com/rojo-rbx/rbx-dom) | Base | Leer y escribir modelos de Roblox desde Rust. Seleccionar las crates de formato que use el exportador. | Exportar un HUD, releerlo y comparar clases, propiedades y referencias internas. |
| [rojo-rbx/rojo](https://github.com/rojo-rbx/rojo) | Conector | Sincronizar archivos del proyecto con un subárbol administrado por Rojo. Coordinarlo con el puente propio. | Renombrar y reenviar dos veces. Debe quedar un objeto por ID y conservarse el vecino manual. |
| [Roblox/creator-docs](https://github.com/Roblox/creator-docs) | Consulta | Contrastar clases, permisos, publicación y ciclo de vida del plugin con la documentación de Creator Hub. | Anotar las clases y propiedades efectivamente probadas por la versión de Studio. |
| [Roblox/react-luau](https://github.com/Roblox/react-luau) | Opcional | Generar componentes React Luau cuando el proyecto de destino lo use. El repositorio es un espejo de lectura. | Montar y desmontar un botón verificando su callback. |
| [roblox-ts/roblox-ts](https://github.com/roblox-ts/roblox-ts) | Conector | Adaptador de TypeScript a Luau para un subconjunto de UI tipado. Conservar el mapa entre el componente y el nodo visual. | Editar un componente compatible y comprobar el resultado en Studio. |
| [modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk) | Opcional | Publicar inspección, preview y comandos del editor mediante MCP usando su implementación Rust. | La misma modificación desde inspector y cliente MCP produce el mismo cambio reversible. |
| [Roblox/studio-rust-mcp-server](https://github.com/Roblox/studio-rust-mcp-server) | Histórico | Servidor autónomo archivado. Consultar para compatibilidad con configuraciones antiguas; para equipos actuales consultar el MCP integrado de Studio. | Registrar qué capacidades anuncia la instancia de Studio realmente conectada. |

### Aplicaciones creativas de Storytold

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [storytold/craft-libs](https://github.com/storytold/craft-libs) | Candidato | Bibliotecas Rust compartidas. Leer el workspace y seleccionar una crate por función antes de añadir una dependencia. | Integrar una crate aislada y medir dependencias y peso añadidos al ejecutable. |
| [storytold/artcraft](https://github.com/storytold/artcraft) | Referencia | Estudiar cómo se organiza un flujo creativo alrededor de proyectos y recursos. | Comparar qué datos se necesitan para reabrir un proyecto de Creativity sin servicios externos. |
| [storytold/figcraft](https://github.com/storytold/figcraft) | Referencia | Diseño de interfaces y prototipos. Estudiar estados, selección y componentes para el editor visual. | Crear dos estados de un botón y conservar la identidad de la instancia en Luau. |
| [storytold/designcraft](https://github.com/storytold/designcraft) | Referencia | Maquetación de páginas, jerarquía y alineación. Aplicar al diseño gráfico y los frames. | Comparar distribución y alineación antes y después de cambiar el tamaño del frame. |
| [storytold/vectorcraft](https://github.com/storytold/vectorcraft) | Referencia | Edición vectorial. Estudiar selección de nodos, curvas y edición directa de paths. | Mover un nodo Bézier, deshacerlo y rasterizar el mismo icono en dos resoluciones. |
| [storytold/photocraft](https://github.com/storytold/photocraft) | Referencia | Edición de imágenes por capas y máscaras. Aplicar a iconos, sprites y atlas. | Editar una máscara sin alterar la imagen fuente y exportar PNG con alfa. |
| [storytold/lightcraft](https://github.com/storytold/lightcraft) | Referencia | Revelado y edición fotográfica no destructiva. Aplicar ajustes reutilizables a fuentes de textura. | Reabrir una receta de ajuste y comprobar que el original conserva su hash. |
| [storytold/texturecraft](https://github.com/storytold/texturecraft) | Referencia | Pintura de texturas sobre geometría en Rust. Examinar el paso de trazo en 3D a textura. | Pintar sobre una costura y verificar UV, margen y canales al exportar. |
| [storytold/anicraft](https://github.com/storytold/anicraft) | Referencia | Animación 2D, pistas y reproducción. Su utilidad para Animator es la edición temporal; el rig R6/R15 requiere un adaptador propio. | Retimar una clave 2D y comparar su instante con una marca del proyecto. |
| [storytold/filmcraft](https://github.com/storytold/filmcraft) | Referencia | Montaje no lineal. Estudiar cortes, medios fuente y timeline para el espacio Video. | Sustituir un proxy, cortar un clip con audio y comprobar duración y último fotograma. |
| [storytold/effectcraft](https://github.com/storytold/effectcraft) | Referencia | Motion graphics y composición. Examinar cómo se representan efectos y parámetros animados. | Exportar a flipbook una composición con alfa y comprobar bordes al reproducir en Studio. |

### Diseño de interfaces, código y accesibilidad

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [figma/rest-api-spec](https://github.com/figma/rest-api-spec) | Conector | Especificación OpenAPI para el importador remoto de Figma. Mapear solo campos que la cuenta y la API devuelvan. | Importar un frame autorizado con dos instancias y documentar los overrides conservados. |
| [figma/plugin-samples](https://github.com/figma/plugin-samples) | Referencia | Ejemplos de plugins para construir una exportación explícita de la selección desde Figma. | Seleccionar dos nodos y recibir solo esos nodos más sus dependencias. |
| [figma/plugin-typings](https://github.com/figma/plugin-typings) | Desarrollo | Tipos para el código del plugin que se ejecuta en Figma. | Verificación de tipos de la selección y del mensaje enviado al importador. |
| [splinetool/react-spline](https://github.com/splinetool/react-spline) | Conector | Visualizar escenas de Spline en superficies web/React cuando ese destino esté habilitado. | Cargar una escena de prueba y mostrar recurso pendiente cuando no esté disponible. |
| [splinetool/r3f-spline](https://github.com/splinetool/r3f-spline) | Alternativa | Acceso a escenas Spline desde React Three Fiber si la vista web ya utiliza ese stack. | Evaluar si permite la interacción requerida con una escena representativa. |
| [motiondivision/motion](https://github.com/motiondivision/motion) | Referencia | Referencia para transiciones, curvas y prototipos de interacción web vinculados al ámbito de Framer. | Replicar una transición mediante claves nativas y comparar tiempos. |
| [adobe/react-spectrum](https://github.com/adobe/react-spectrum) | Referencia | Patrones de foco, teclado, estados y accesibilidad para paneles complejos. | Completar un cambio de propiedad y un diálogo de exportación solo con teclado. |
| [AccessKit/accesskit](https://github.com/AccessKit/accesskit) | Candidato | Exponer el árbol de accesibilidad de los controles nativos si el toolkit actual lo necesita. | Un lector de pantalla identifica nombre, valor y rol del control de opacidad. |
| [tree-sitter/tree-sitter](https://github.com/tree-sitter/tree-sitter) | Candidato | Análisis sintáctico incremental para selección código–canvas y diagnósticos mientras se escribe. | Insertar una expresión incompleta y mantener la última vista válida. |
| [tree-sitter-grammars/tree-sitter-luau](https://github.com/tree-sitter-grammars/tree-sitter-luau) | Candidato | Gramática de Luau para Tree-sitter. Verificar compatibilidad entre gramática, runtime y dialecto admitido. | Analizar el corpus de HUD con comentarios y tipos; comparar spans tras edición. |

### Escritorio Rust, núcleo C y perfil ligero

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [emilk/egui](https://github.com/emilk/egui) | Alternativa | Shell Rust y widgets de edición si ya se utiliza o el prototipo demuestra una ventaja. | Probar inspector, entrada de texto y escala 150 % con el documento existente. |
| [gfx-rs/wgpu](https://github.com/gfx-rs/wgpu) | Alternativa | Backend acelerado desde Rust para canvas o viewport si encaja con el editor real. | Arrancar con una iGPU identificada y medir el coste de una escena pequeña. |
| [serde-rs/json](https://github.com/serde-rs/json) | Candidato | Serializar en Rust el documento versionado y los mensajes del puente cuando el esquema sea JSON. | Leer la versión anterior, guardar y comparar IDs y campos preservados. |
| [mozilla/cbindgen](https://github.com/mozilla/cbindgen) | Desarrollo | Generar cabeceras para una API C expuesta por Rust. Para consumir C desde Rust comprobar las cabeceras y bindings de la arquitectura existente. | Compilar un cliente C mínimo y verificar liberación de memoria en el lado que la asignó. |
| [libsdl-org/SDL](https://github.com/libsdl-org/SDL) | Candidato | Ventana, eventos, portapapeles y presentación para la ruta de plataforma en C. | Abrir un HUD en equipo de prueba y revisar DPI, teclado y render software. |
| [floooh/sokol](https://github.com/floooh/sokol) | Alternativa | Abstracción gráfica ligera en C. Si SDL posee la ventana, definir quién crea y destruye el dispositivo. | Redimensionar ventana y recuperar la presentación sin perder el documento. |
| [raysan5/raylib](https://github.com/raysan5/raylib) | Alternativa | Prototipo integrado para 2D/3D antes de combinar varios componentes de bajo nivel. | Medir el mismo HUD y la misma escena con idéntica calidad de salida. |
| [bkaradzic/bgfx](https://github.com/bkaradzic/bgfx) | Alternativa | Backend gráfico multiplataforma si los anteriores no cubren las plataformas objetivo. | Comparar tamaño del binario, drivers y diagnóstico de fallo de inicialización. |
| [nicbarker/clay](https://github.com/nicbarker/clay) | Candidato | Layout en C para paneles y contenedores. Aporta la geometría del layout; el editor aporta texto y comandos. | Redimensionar una fila de HUD con texto largo. |
| [Immediate-Mode-UI/Nuklear](https://github.com/Immediate-Mode-UI/Nuklear) | Alternativa | Widgets inmediatos en C para probar un inspector nativo. | Probar entrada numérica, foco y valor mixto en multiselección. |
| [react/yoga](https://github.com/react/yoga) | Candidato | Flexbox para el subconjunto de diseño responsive. Elegir un evaluador por perfil de layout. | Comparar separación y ajuste del HUD en móvil y escritorio. |
| [sammycage/plutovg](https://github.com/sammycage/plutovg) | Candidato | Rasterización vectorial en CPU para canvas y miniaturas. | Dibujar el icono de Creativity con clipping y alfa a tres tamaños. |
| [sammycage/plutosvg](https://github.com/sammycage/plutosvg) | Candidato | Render de SVG sobre el pipeline vectorial. Documentar el subconjunto de importación editable. | Rasterizar un SVG con transformaciones y registrar elementos no interpretados. |
| [freetype/freetype](https://github.com/freetype/freetype) | Candidato | Cargar fuentes y rasterizar glifos; el enlace es el espejo oficial. | Probar fuente ausente, acentos y escalas de Windows. |
| [harfbuzz/harfbuzz](https://github.com/harfbuzz/harfbuzz) | Candidato | Convertir texto en glifos posicionados para composición multilingüe. | Comparar ligaduras y escritura bidireccional entre medidas y dibujo. |
| [sqlite/sqlite](https://github.com/sqlite/sqlite) | Candidato | Índice local transaccional de recursos, revisiones y lotes. El enlace es el espejo oficial. | Reiniciar entre aplicar y confirmar un envío y recuperar una sola revisión. |
| [ibireme/yyjson](https://github.com/ibireme/yyjson) | Alternativa | Leer y escribir JSON en módulos C que necesiten manejar el esquema compartido. | Intercambiar un documento con el serializador Rust y comparar su significado. |
| [nothings/stb](https://github.com/nothings/stb) | Opcional | Seleccionar cabeceras concretas de carga de recursos en C cuando cubran los formatos usados. | Cargar imagen válida, corrupta y de dimensiones excesivas. |
| [recp/cglm](https://github.com/recp/cglm) | Candidato | Vectores, matrices y cuaterniones para cámara, rigs y anclajes del núcleo C. | Reparentar conservando la pose y medir el error angular y posicional. |

### Geometría, materiales, física y animación

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [jkuhlmann/cgltf](https://github.com/jkuhlmann/cgltf) | Candidato | Importar y escribir GLB/glTF desde C incluidas jerarquías, buffers y materiales del subconjunto elegido. | Reimportar una malla texturizada y comparar escala, nodos y UV. |
| [ufbx/ufbx](https://github.com/ufbx/ufbx) | Candidato | Leer FBX y evaluar las transformaciones y animaciones de entrada. | Importar un rig rotado con unidades conocidas y verificar diez poses. |
| [assimp/assimp](https://github.com/assimp/assimp) | Opcional | Worker para formatos adicionales. Activar importadores según los formatos comprometidos. | Informar qué campos se pierden en el archivo de muestra por formato. |
| [KhronosGroup/glTF-Validator](https://github.com/KhronosGroup/glTF-Validator) | Desarrollo | Validar los GLB/glTF que produce el exportador antes de probar un motor concreto. | Incorporar una muestra válida y otra con referencia de buffer errónea a las pruebas. |
| [zeux/meshoptimizer](https://github.com/zeux/meshoptimizer) | Opcional | Optimización de mallas y simplificación para los perfiles ligeros. | Medir triángulos y error visual manteniendo materiales y bordes UV. |
| [jpcy/xatlas](https://github.com/jpcy/xatlas) | Opcional | Desplegar UV y generar atlas para horneado. | Revisar márgenes al tamaño final y conservar correspondencia con las caras. |
| [jrouwe/JoltPhysics](https://github.com/jrouwe/JoltPhysics) | Opcional | Cuerpos y articulaciones 3D en el simulador local detrás de ABI C. | Oscilar un llavero con límites y comparar contactos con el resultado en Studio. |
| [erincatto/box2d](https://github.com/erincatto/box2d) | Opcional | Física de cuerpos 2D para escenas o efectos que la requieran. | Probar colisión entre sprites en la vista 2D. |
| [SanderMertens/flecs](https://github.com/SanderMertens/flecs) | Opcional | Organizar entidades y sistemas durante simulación. El documento persistente conserva su identidad independiente. | Iniciar/detener simulación sin cambiar la pose de edición. |
| [guillaumeblanc/ozz-animation](https://github.com/guillaumeblanc/ozz-animation) | Opcional | Sampling y mezcla de clips en C++ bajo una interfaz acotada. Creativity conserva sus curvas de autoría. | Evaluar diez poses, retimar una clave y comparar la exportación. |
| [riftkuro/eclipse-blender](https://github.com/riftkuro/eclipse-blender) | Referencia | Companion Blender de Eclipse. Estudiar armaduras, transformaciones, cámara y transporte para diseñar intercambios. | Reproducir con archivos propios un intercambio de rig y registrar las diferencias. |
| [riftkuro/eclipse-video](https://github.com/riftkuro/eclipse-video) | Referencia | Companion de video de Eclipse. Estudiar la relación entre reproductor, puente y sincronización. | Mover la línea de tiempo nativa y comprobar a qué fotograma salta el video. |
| [blender/blender](https://github.com/blender/blender) | Conector | Espejo del proyecto Blender. Implementar el puente en Python dentro de Blender y recuperar selección y cambios en Creativity. | Enviar un rig, modificarlo en Blender y reimportar conservando la pose base. |

### Video, imagen, texturizado y simulación

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [FFmpeg/FFmpeg](https://github.com/FFmpeg/FFmpeg) | Opcional | Worker para decodificación, proxies y render. Registrar codecs, configuración y licencia del binario distribuido. | Cancelar un render y luego exportar con el original conservando audio y duración. |
| [mackron/miniaudio](https://github.com/mackron/miniaudio) | Alternativa | Reproducción y captura en C si el backend de audio actual requiere esta capacidad. | Medir desfase audio–timeline tras saltar en el clip. |
| [AcademySoftwareFoundation/OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | Opcional | Intercambiar cortes, clips, tiempos y referencias a medios. Creativity resuelve y reproduce los archivos de medios. | Exportar dos clips y verificar la posición del corte tras reimportación. |
| [adobe/XMP-Toolkit-SDK](https://github.com/adobe/XMP-Toolkit-SDK) | Opcional | Leer o escribir metadatos XMP de imágenes y medios en los formatos elegidos. | Editar un campo de prueba preservando metadatos ajenos. |
| [AcademySoftwareFoundation/OpenImageIO](https://github.com/AcademySoftwareFoundation/OpenImageIO) | Opcional | Leer imágenes de producción, convertir y escribir mapas durante el horneado. | Comparar una carta de color y una textura de datos tras el ciclo de lectura/escritura. |
| [AcademySoftwareFoundation/OpenColorIO](https://github.com/AcademySoftwareFoundation/OpenColorIO) | Opcional | Configuraciones y transformaciones de color para producción. | Separar el tratamiento del albedo del tratamiento de rugosidad y normales. |
| [AcademySoftwareFoundation/MaterialX](https://github.com/AcademySoftwareFoundation/MaterialX) | Opcional | Importar o exportar grafos de material en un subconjunto explícito. | Hornear un nodo fuera del subconjunto y enumerar las pérdidas. |
| [AcademySoftwareFoundation/openvdb](https://github.com/AcademySoftwareFoundation/openvdb) | Opcional | Campos volumétricos dispersos para grabar y muestrear humo. Creativity implementa o integra el solver por separado. | Medir memoria, capturar un volumen desde cámara y exportar el flipbook. |
| [sideeffects/SideFXLabs](https://github.com/sideeffects/SideFXLabs) | Referencia | Herramientas de producción para Houdini. Estudiar procedimientos de preparación de recursos y diseñar operadores propios. | Generar localmente un atlas de humo sin iniciar Houdini. |

### Otros motores, CPU y compilación gráfica

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [godotengine/godot](https://github.com/godotengine/godot) | Conector | Probar importación de una escena de intercambio en Godot y comparar su semántica. | Importar un GLB con rig y comprobar jerarquía, unidades y material. |
| [Unity-Technologies/com.unity.cloud.gltfast](https://github.com/Unity-Technologies/com.unity.cloud.gltfast) | Conector | Usar glTFast del lado de Unity para el intercambio glTF. | Importar la escena de prueba y revisar material, orientación y animación. |
| [Unity-Technologies/UnityCsReference](https://github.com/Unity-Technologies/UnityCsReference) | Referencia | Consultar la superficie del editor C# y su licencia de referencia. Escribir el adaptador propio. | Identificar el API público exacto usado por el adaptador para la versión de Unity elegida. |
| [UnrealSharp/UnrealSharp](https://github.com/UnrealSharp/UnrealSharp) | Conector | Plugin C# dentro de Unreal Engine si el conector de ese equipo requiere .NET. | Crear/importar en el editor de Unreal y verificar la escena con el plugin habilitado. |
| [CRYTEK/CRYENGINE_ReadMe](https://github.com/CRYTEK/CRYENGINE_ReadMe) | Consulta | Punto de entrada a las instrucciones de acceso de CryEngine. Determinar SDK y versión antes de prometer compatibilidad. | Registrar una importación real o el requisito de acceso que impide probarla. |
| [PixarAnimationStudios/OpenUSD](https://github.com/PixarAnimationStudios/OpenUSD) | Opcional | Representación de escenas avanzadas, composición e intercambio mediante conversor. | Abrir con dependencias externas y documentar qué se aplana para el destino. |
| [RenderKit/embree](https://github.com/RenderKit/embree) | Opcional | Kernels de intersección para render CPU offline. Iluminación y materiales corresponden al integrador. | Comparar una imagen patrón, tiempo y RAM frente al render de referencia. |
| [google/swiftshader](https://github.com/google/swiftshader) | Alternativa | Vulkan por CPU para compatibilidad cuando el perfil de plataforma lo permita. | Arrancar en máquina sin GPU dedicada y medir HUD y viewport por separado. |
| [ssloy/tinyrenderer](https://github.com/ssloy/tinyrenderer) | Referencia | Fundamentos de rasterización CPU para construir casos mínimos de diagnóstico. | Comparar clipping y profundidad con una escena de dos triángulos. |
| [KhronosGroup/glslang](https://github.com/KhronosGroup/glslang) | Desarrollo | Compilar shaders GLSL/ESSL a SPIR-V en los backends que lo consuman. | Compilar el shader de prueba y correlacionar el error con línea fuente. |
| [KhronosGroup/SPIRV-Cross](https://github.com/KhronosGroup/SPIRV-Cross) | Desarrollo | Reflexión y conversión de SPIR-V para targets gráficos seleccionados. | Verificar que el shader mantiene la disposición esperada de sus recursos. |
| [microsoft/DirectXShaderCompiler](https://github.com/microsoft/DirectXShaderCompiler) | Desarrollo | Compilar HLSL cuando se habilite una ruta compatible, por ejemplo Direct3D. | Generar y cargar el shader del viewport en ese backend. |

### Extensiones, IA, empaquetado y herramientas auxiliares

| Repositorio | Papel | Uso en Creativity | Prueba de adopción |
|---|---|---|---|
| [bytecodealliance/wasm-micro-runtime](https://github.com/bytecodealliance/wasm-micro-runtime) | Opcional | WAMR, enlazado desde el plan por su ruta histórica. Evaluar ejecución Wasm de operadores con API limitada. | Desactivar un operador, conservar sus datos y reactivarlo. |
| [onnx/onnx](https://github.com/onnx/onnx) | Opcional | Formato de intercambio y contratos de modelos. Registrar modelo, forma de entrada, preprocesado y salida esperada. | Validar un modelo de muestra antes de ofrecer una herramienta de IA. |
| [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime) | Opcional | Motor de inferencia para ejecutar el modelo bajo demanda, comenzando con CPU. | Medir tiempo y memoria de una predicción y abrir el editor sin el modelo instalado. |
| [cosmos/cosmos-sdk](https://github.com/cosmos/cosmos-sdk) | Futuro | Framework de cadenas en Go. Evaluar un servicio aparte solo para un caso explícito de procedencia distribuida. | Demostrar la necesidad frente a un historial local y que se pueda editar sin red. |
| [llvm/llvm-project](https://github.com/llvm/llvm-project) | Desarrollo | Clang, LLVM y herramientas de análisis para módulos C/C++ y comparación de código generado. | Comparar una rutina optimizada con la implementación portable. |
| [netwide-assembler/nasm](https://github.com/netwide-assembler/nasm) | Desarrollo | Ensamblador x86 para una rutina que haya demostrado beneficio en el flujo completo. | Verificar igualdad de salida, detección de CPU y ruta de respaldo. |
| [wixtoolset/wix](https://github.com/wixtoolset/wix) | Desarrollo | Construir el MSI si corresponde al empaquetado real. Revisar condiciones de la versión y conservar la configuración del proyecto. | Instalar, actualizar y desinstalar en Windows limpio sin perder proyectos. |
| [cli/cli](https://github.com/cli/cli) | Desarrollo | GitHub CLI para mantenimiento, revisión y releases del equipo. | Preparar y revisar los artefactos de una release de prueba; el editor abre sin gh instalado. |
| [vinegarhq/vinegar](https://github.com/vinegarhq/vinegar) | Futuro | Ejecutar Studio en Linux para pruebas opcionales y acotadas por versión. | Registrar resultado en Linux por separado de la certificación del MSI de Windows. |
| [morluto/rea](https://github.com/morluto/rea) | Referencia | El proyecto se describe como herramienta de ingeniería inversa. Acotar su papel a documentación y análisis de comportamiento sobre artefactos propios. | Registrar una observación reproducible de un formato propio; queda fuera del runtime y del puente Studio. |

## 3. Recursos que no se resuelven instalando un repositorio de GitHub

| Recurso | Aplicación al proyecto | Fuente |
|---|---|---|
| Quixel Mixer | Referencia funcional para M01–M10. El equipo desarrolla capas PBR, pintura, máscaras y horneado en Creativity. Usar un material de prueba propio con color, rugosidad y desgaste. Una receta guarda sus originales aunque Studio reciba solo los mapas resultantes. | [Capas de superficie](https://docs.quixel.com/mixer/1/en/topic/surface-layer.html) · [Máscaras](https://docs.quixel.com/mixer/1/en/topic/mask-exports.html) · [Exportar mapas](https://docs.quixel.com/mixer/1/en/topic/exporting.html) |
| Houdini | Referencia funcional para H01–H12. Empezar con emisión por punto/máscara, atributos, fuerzas y captura en atlas. OpenVDB almacena el campo y SideFX Labs ilustra flujos de producción. Un solver, un inspector de atributos y el reloj de simulación siguen siendo piezas distintas. | [Atributos de partículas](https://www.sidefx.com/docs/houdini/dopparticles/attributes.html) · [Vellum](https://www.sidefx.com/docs/houdini/vellum/overview.html) · [Flipbooks](https://www.sidefx.com/docs/houdini/nodes/out/labs--flipbook_textures-1.0.html) |
| Eclipse Animator | La ficha del producto orienta el diseño de curvas, cámaras, poses y pistas. Las herramientas de riftkuro acompañan al plugin. **Creativity Animator debe permitir crear y editar un clip con Eclipse y Blender cerrados.** Una promesa de compatibilidad de sus archivos requiere muestras autorizadas y una prueba de equivalencia. | [Ficha de Eclipse Animator](https://create.roblox.com/store/asset/86116556258301/Eclipse-Animator) · [Animación en Studio](https://create.roblox.com/docs/animation/editor) |
| Roblox Studio | La escritura directa, el deshacer, la publicación de assets y el MCP integrado tienen contratos distintos. Crear un plugin Luau propio cuando se necesite confirmar lotes y reconciliar cambios del editor. Verificar permisos y clases en la versión de Studio de prueba. | [Plugins](https://create.roblox.com/docs/studio/plugins) · [Historial](https://create.roblox.com/docs/reference/engine/classes/ChangeHistoryService) · [Assets](https://create.roblox.com/docs/cloud/guides/usage-assets) · [MCP integrado](https://create.roblox.com/docs/studio/mcp) |
| Salida de materiales y efectos en Roblox | Comprobar qué mapa acepta SurfaceAppearance, qué parámetros puede expresar ParticleEmitter y cuándo hace falta un flipbook. Registrar qué propiedades conserva el documento y cuáles se hornean al exportar. | [PBR en mallas](https://create.roblox.com/docs/art/modeling/surface-appearance) · [Emisores](https://create.roblox.com/docs/effects/particle-emitters) |
| Mesa/LLVMpipe y Scintilla | Mesa es una alternativa de render por CPU que debe medirse en Windows. Scintilla es un candidato de editor de código nativo. Seguir los canales oficiales de ambos y registrar el origen exacto si se incorporan. | [Mesa](https://gitlab.freedesktop.org/mesa/mesa) · [LLVMpipe](https://docs.mesa3d.org/drivers/llvmpipe.html) · [Fuentes de Scintilla](https://www.scintilla.org/ScintillaDownload.html) |
| Unreal Engine y CryEngine | Consultar requisitos de acceso y probar en instalaciones autorizadas de los anfitriones. UnrealSharp aporta integración con C#; CRYENGINE_ReadMe es un punto de acceso documental. | [Acceso oficial a Unreal](https://www.unrealengine.com/ue-on-github) · [Punto de entrada Crytek](https://github.com/CRYTEK/CRYENGINE_ReadMe) |

## 4. Decisiones de integración que afectan a varios repositorios

1. **Un único documento editable.** Tree-sitter entrega estructura sintáctica. Luau comprueba o ejecuta código dentro de las capacidades habilitadas. El mapeo entre un botón del canvas, su rango de código, su ID y la Instance en Studio pertenece a Creativity. Para generadores Rust/C/Python, aceptar un esquema declarativo; declarar qué valores se pueden devolver al código.
2. **Un escritor por destino.** Para un subárbol gestionado con Rojo, emitir archivos y esperar a su sincronización. Para otro gestionado por el puente, enviar un lote identificado por proyecto, lugar, revisión y operación. Las herramientas MCP llaman a los mismos comandos y respetan ese dueño. Guardar la confirmación antes de presentar un reintento como completado.
3. **Elegir el stack visual después de inspeccionar el ejecutable.** Si la shell existente usa Rust y su backend cubre el HUD, probarla primero. Comparar SDL/Sokol o raylib en una rama experimental cuando exista una limitación reproducible. Para equipos con iGPU y equipos con render por CPU registrar mediciones distintas. Un resultado en wgpu con GPU habilitada no certifica la ruta CPU.
4. **Separar la autoría y el cálculo pesado.** Creativity guarda curvas de animación, capas, trazos, grafos y marcas. FFmpeg puede generar proxies; OpenVDB puede almacenar humo; el horneador puede generar atlas. El usuario debe poder cancelar la tarea y conservar el último archivo íntegro. ONNX Runtime, convertidores y herramientas de desarrollo se cargan o instalan según su función.
5. **Equivalencia por motor.** El intercambio glTF/FBX/USD preserva el subconjunto documentado. Comparar cámara, rig, materiales, ejes y escala en el destino. Si una característica requiere horneado, conservar la fuente y mostrar la pérdida. Implementar la integración por formato o API reduce el trabajo frente a mantener motores completos dentro del MSI.
6. **Complementos en su entorno real.** El código que usa bpy se ejecuta dentro de Blender. El que usa servicios de plugins de Studio se prueba en Studio. El gestor de Creativity distingue paquete instalado, activado, anfitrión conectado y comando remoto disponible. Un addon de terceros puede requerir uso manual.
7. **Materiales y partículas propios.** Para C01, la misma máscara controla el acabado y la distribución de nacimientos. Para C02, convertir contactos del solver en marcas UV. Para C04, una marca del animador dispara un emisor. C05–C08 comparan el resultado con Studio, rastrean el origen, ajustan el coste y automatizan recetas. C03 conserva la intención del socket entre rigs. Probar con un modelo de torre TDM y un accesorio R15.

## 5. Qué debe hacer Claude en el repositorio local

1. **Inventariar lo que ya existe.** Desde la raíz indicada, leer AGENTS.md o CLAUDE.md si existen, el README, CI y los scripts que generan el editor, el plugin y el MSI. Inspeccionar Cargo.toml/Cargo.lock, CMake y sus presets, manifiestos JS y su lockfile, .gitmodules, dependencias vendorizadas y archivos de Rojo/WiX cuando estén presentes. Identificar también ejecutables externos que se invocan como procesos.
2. **Distinguir tres evidencias.** Una mención en documentación expresa intención. Un manifiesto o lockfile prueba resolución en el alcance indicado. Un comando accesible desde el editor, con archivo/símbolo y prueba de usuario, acredita uso real. Para Cargo, ejecutar `cargo metadata --format-version 1 --no-deps` en el workspace y `cargo tree -e features` con el perfil de características relevante. Identificar dependencias directas, transitivas, de pruebas y de build.
3. **Seleccionar el cambio más pequeño.** Si ya hay una solución funcional, registrar la dependencia actual y su prueba. Si falta una capacidad, elegir un candidato del módulo, fijar versión o commit y ejecutar su prueba de adopción. Para bindings compartir tipos, unidades, propiedad de buffers, errores, hilos y versión de ABI explícitos.
4. **Registrar procedencia y redistribución.** Revisar LICENSE/NOTICE del tag elegido, recursos incluidos, dependencias transitivas y flags del binario. Rojo declara MPL-2.0 y rbx-dom declara MIT. UnityCsReference publica condiciones de referencia. La configuración de FFmpeg puede cambiar las condiciones aplicables; revisar también las condiciones publicadas para la versión de WiX usada al producir el MSI. Eclipse, los modelos de IA y las texturas de terceros requieren comprobar los derechos de sus archivos por separado. [Rojo](https://github.com/rojo-rbx/rojo) · [rbx-dom](https://github.com/rojo-rbx/rbx-dom) · [Unity](https://github.com/Unity-Technologies/UnityCsReference) · [FFmpeg](https://ffmpeg.org/legal.html) · [WiX](https://github.com/wixtoolset/wix)
5. **Resolver rutas históricas.** El enlace de WAMR del plan redirige al proyecto actual. Blender, SQLite, FFmpeg y FreeType identifican sus páginas GitHub como espejos. Fijar la fuente y revisión efectivas. El repositorio standalone del MCP de Roblox figura archivado; para una integración nueva partir de la documentación de Studio. [WAMR actual](https://github.com/wasm-micro-runtime/wasm-micro-runtime) · [Repositorio histórico MCP](https://github.com/Roblox/studio-rust-mcp-server) · [Conexión actual a Studio](https://create.roblox.com/docs/studio/mcp)
6. **Cerrar con evidencia.** Para cada dependencia adoptada adjuntar la ruta real y la prueba de la auditoría. Para una alternativa descartada anotar el motivo concreto, por ejemplo doble motor de layout, incompatibilidad de ABI o coste en RAM. Dejar explícitos los módulos opcionales que se distribuyen fuera del paquete base.

### Ficha breve para registrar una incorporación

| Repositorio y revisión | Estado local | Módulo / archivo consumidor | Forma de integración | Licencia / avisos | Prueba y resultado | Impacto en distribución |
|---|---|---|---|---|---|---|
| Propietario/proyecto · versión o SHA | Declarada, transitiva, usada y probada, candidata o descartada | Ruta, símbolo e ID de auditoría | Crate, ABI C, proceso, CLI de build o plugin de anfitrión | Archivo y condiciones de la revisión elegida | Comando o flujo, entorno y resultado | Windows x64, peso medido, arranque y modo offline |

**Primera decisión de cierre:** si el creador ya puede editar y guardar el HUD, probar T01 y T02 antes de sumar bibliotecas. Si falla, registrar el primer tramo roto y consultar la fila que atiende ese problema. Así el catálogo sirve para terminar el producto sin convertir cada referencia en una dependencia de instalación.
