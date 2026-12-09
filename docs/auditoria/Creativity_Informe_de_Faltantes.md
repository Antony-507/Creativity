# Creativity · Informe de faltantes según el plan

**Dictamen.** Falta demostrar que un creador puede diseñar una interfaz en Creativity, editar su código, guardar el proyecto y actualizarlo en Roblox Studio sin perder trabajo. Ese es el requisito que determina si la primera versión es utilizable. El documento de auditoría describe cómo probarlo, pero su registro de resultados sigue vacío.

Se revisaron los siete Markdown disponibles y el archivo de icono. La carpeta fuente indicada, `C:\Users\amira\Downloads\Creativity`, no está montada en el entorno de revisión. Por ello se puede identificar qué entregables y pruebas siguen pendientes de cierre. Determinar qué funciones requieren escribir código nuevo exige inspeccionar la versión local.

## 1. Faltantes confirmados en la entrega revisada

| Falta | Evidencia | Qué decisión impide tomar |
|---|---|---|
| Identificar la versión de la app que se evaluó | Siguen vacíos los campos de revisión, rama o fecha de copia, ejecutable y comando de arranque en el resumen de la auditoría. | Reproducir en otro equipo el mismo resultado o atribuir un fallo a una versión concreta. |
| Registrar resultados de las pruebas funcionales | Hay 32 revisiones previstas. La tabla de hallazgos conserva su fila de ejemplo. Las pruebas de extremo a extremo T01–T08 contienen instrucciones y resultados esperados. | Distinguir una función completa de una interfaz parcial o un requisito todavía ausente. |
| Mostrar una sincronización real con Studio | No se aportó el estado antes y después de reenviar un lote, ni el resultado de una edición simultánea en Studio. | Afirmar que es seguro usar el puente sobre un proyecto que ya contiene trabajo manual. |
| Medir el modo ligero | Los planes fijan carga de referencia, FPS, memoria y latencia. Faltan mediciones identificadas por equipo, resolución y backend. | Anunciar el rendimiento real en PC sin gráfica dedicada. |
| Validar la distribución Windows | Se comprobó el ICO con diez tamaños entre 16 y 256 px. Falta el resultado de instalación, actualización y reapertura de un proyecto desde el producto instalado. | Dar por lista la distribución MSI. Esta comprobación corresponde al final del desarrollo del incremento. |

Las 30 entradas M01–M10, H01–H12 y C01–C08 coinciden entre sus catálogos, el plan unificado y la auditoría. Esa parte de la especificación está conciliada. Los 92 repositorios del documento de contexto incluyen alternativas, herramientas de desarrollo y referencias. La selección de los que realmente usa Creativity se comprueba en los manifiestos, el código consumidor y las pruebas. Contar repositorios incorporados produciría una medida engañosa del avance.

## 2. Qué cerrar primero para obtener una versión utilizable

| Orden | Requisito | Prueba concreta y evidencia de cierre |
|---|---|---|
| 1 | **Arranque, guardado y recuperación** · F01–F04, F29, T06 | Crear un proyecto en Windows, duplicar un elemento con hijos, deshacer, guardar y reabrir. Interrumpir un guardado en una copia de prueba. Conservar el proyecto recuperado y verificar la jerarquía y sus IDs. |
| 2 | **Diseño visual ↔ Luau** · F06–F07, T01 | Crear una barra de vida con icono, texto y botón. Alternar cambios de posición y color entre canvas, inspector y código. Introducir un error y corregirlo. Guardar la fuente y comprobar que los comentarios, eventos y última vista válida sobreviven. El plan propone 100 ediciones alternadas. |
| 3 | **Exportación a Roblox** · F19–F20, T01 | Exportar solo el HUD a un lugar de prueba. Verificar en Play la jerarquía, el texto, el botón y su interacción. Registrar qué propiedades se trasladaron y qué conversiones hicieron falta. |
| 4 | **Reenvío, conflicto y deshacer** · F20–F21, T02 | Cambiar el color del HUD en Creativity y editar un objeto vecino en Studio. Cortar la conexión después de aplicar y antes de confirmar. Reiniciar y reenviar. Debe quedar una instancia por ID y el cambio manual debe conservarse. Repetir con una edición concurrente de la misma propiedad y revisar el conflicto. |
| 5 | **Uso en un PC limpio** · F28–F30, T07 | Generar el MSI de esa revisión. Instalar, abrir sin Studio, guardar un proyecto y actualizar desde una versión previa cuando exista. Registrar las versiones de Windows y del instalador, los errores y si el proyecto volvió a abrir. |

**Dependencia crítica.** Para que el reenvío del paso 4 funcione tras reiniciar, el editor y el plugin necesitan reconocer el proyecto, el destino, los objetos y la última revisión confirmada. Comprobar esa persistencia antes de ampliar el catálogo de exportadores.

## 3. Qué queda por acreditar para cubrir el plan completo

Todas las filas siguientes corresponden a funciones especificadas cuya ejecución está pendiente de comprobar en la copia del proyecto. Si el flujo ya existe, basta registrar una prueba reproducible. Si falla, el primer paso roto determina la corrección.

| Área | Capacidades comprometidas o propuestas | Evidencia útil para cerrar el área |
|---|---|---|
| Interfaz avanzada, configuración y propiedades | Paneles redistribuibles, atajos, layouts, variantes, propiedades heredadas y mixtas, unidades, ajustes de usuario/proyecto/destino y adaptadores de lenguajes por subconjunto. | Cambiar un token compartido, conservar una excepción local, editar varias selecciones y reabrir. Probar foco por teclado y escala de Windows. Documentar qué propiedades vuelven al código fuente. **F05–F08, F28, F32.** |
| Diseño gráfico y recursos | Vectores, curvas Bézier, máscaras, texto, PNG con alfa, biblioteca y relocalización de recursos. | Editar un vector usado por el HUD, mover una textura compartida por dos modelos y verificar que ambas referencias se recuperan. **F09–F10.** |
| Escena, modelado y render | Transformaciones locales y mundiales, pivotes, edición de malla y UV, materiales por selección, cámaras, luces y previsualización ligera. | Reimportar una malla de escala conocida, conservar sus UV y comparar la cámara activa del visor con la salida. **F11–F13.** |
| Animator nativo, relaciones y física | Claves, curvas, marcas, R6/R15, anclajes, conservación de pose, límites de articulación y colisiones por objeto. | Crear un clip de cinco segundos dentro de Creativity con Blender y Eclipse cerrados. Unir una mochila al torso R15, colgarle un llavero y comprobar diez poses, contacto con el suelo y deshacer. Probar R6 por separado. **F15, F17, T03.** |
| Video, imágenes y audio | Cortes, proxies, sincronización, composición, render cancelable y exportación desde originales. | Combinar dos imágenes y un clip con audio, cambiar el proxy, cancelar y reexportar. Comparar duración, último fotograma y sincronía. **F16, T05.** |
| Texturizado inspirado en Mixer | Diez funciones que abarcan capas PBR, pintura multicanal, máscaras, mezcla por altura, proyección, conjuntos por pieza, horneado, inspección, presets y biblioteca. | Pintar desgaste en una placa, reabrir la receta editable y verificar por separado los mapas exportados a Studio. **F14, M01–M10, T04.** |
| Partículas y simulación inspiradas en Houdini | Doce funciones de emisión, atributos, fuerzas, colisiones, grafos, instancias, restricciones, volúmenes, fractura, variantes, caché y flipbooks. | Emitir desde una máscara con semilla fija, repetir el resultado local, generar un atlas y comparar la reproducción en Studio. Registrar por separado los módulos pesados de tela, humo y fractura. **F18, H01–H12, T04.** |
| Funciones propias de Creativity | Emisión pintada, desgaste por contacto, transferencia entre rigs, efectos desde marcas, comparación con Studio, trazabilidad, reducción de coste y recetas por MCP. | En una torre TDM, pintar una junta, usarla como origen de vapor, disparar la ráfaga al girar y cambiar solo la rugosidad. Comprobar que la sincronización conserva el emisor. **F27, C01–C08, T04.** |
| Publicación y herramientas externas | Estados de assets, permisos, Rojo, complementos de Creativity/Blender/Studio, CLI, SDK y MCP. | Reintentar un recurso pendiente, identificar un único escritor por subárbol y ejecutar la misma operación desde el inspector y MCP. Abrir el proyecto con un complemento deshabilitado y conservar sus datos. **F22–F25, T08.** |
| Otros motores y módulos futuros | Intercambio con Blender, Godot, Unity, Unreal y CryEngine por versión. ONNX y Cosmos quedan sujetos al alcance de producto acordado. | Para cada destino anunciado, importar una escena patrón y anotar geometría, materiales, rig y pérdidas. Registrar qué módulos son opcionales y comprobar que se puede editar sin ellos. **F26, F31.** |

### Motor en Rust/C y equipos sin GPU dedicada

Queda por identificar qué ejecutable abre el editor, qué backend dibuja el canvas, qué módulos cruzan la interfaz entre Rust y C, y quién libera los recursos compartidos. Mantener la implementación que supere la prueba del producto. El ensamblador se justifica cuando una medición reproducible muestra un cuello de botella y una mejora frente a C portable con la misma salida.

| Escenario del plan | Meta con la que comparar la medición |
|---|---|
| Equipo de 8 GB, editor y documento pequeño | Proceso base por debajo de 500 MB. Registrar aparte los procesos auxiliares. |
| HUD de 500 nodos, CPU, 1280 × 720 | 30 FPS al arrastrar y latencia p95 inferior a 200 ms. |
| Código UI de 1.000 líneas | Vista válida en menos de 300 ms p95 tras la espera configurada para procesar la edición. |
| Escena CPU y escena iGPU | 15 FPS con 20.000 triángulos a 640 × 360 en CPU. En iGPU, 30 FPS con 100.000 triángulos a 1280 × 720. |
| Distribución de edición | Paquete base menor de 150 MB antes de los módulos opcionales. Medir también el tamaño instalado. |

## 4. Recomendación de cierre

**Empezar por una sola barra de vida y dos envíos a Studio.** Obtener la revisión exacta, el comando de arranque y el proyecto de muestra. Ejecutar T01, T02 y T06. Ante el primer fallo, registrar el archivo o símbolo afectado, el resultado esperado, el observado y la prueba repetida después de la corrección. Cuando pasen esas tres pruebas, preparar T07 para Windows. Ese conjunto permite decidir si se puede entregar la primera versión.

Para declarar cobertura completa, añadir las demostraciones de avatar y accesorios (T03), torre con materiales y efectos (T04), video y audio (T05) y complementos/MCP (T08), más la prueba de cada capacidad avanzada anunciada. El porcentaje de implementación sigue indeterminado mientras falte esa evidencia.

### Fuentes del proyecto

- Alcance, arquitectura, prioridades y rendimiento. [Plan unificado](https://chatgpt.com/library?file_id=libfile_9b80c3e57da881918af0dc1ccff08fe4&account_id=personal) · [Motor C y ensamblador](https://chatgpt.com/library?file_id=libfile_5c8ba398ad688191b895757b29dd3626&account_id=personal)
- Flujos especializados. [Complementos y relaciones](https://chatgpt.com/library?file_id=libfile_c6ef5651ea4081918e7731907c421bc8&account_id=personal) · [Mixer y Houdini](https://chatgpt.com/library?file_id=libfile_1b7c1f79b0dc81918af2d02526298bde&account_id=personal) · [Implementaciones propias](https://chatgpt.com/library?file_id=libfile_21c3ef1cc23081919a64e09ad1304acf&account_id=personal)
- Pruebas y dependencias candidatas. [Auditoría y cierre](https://chatgpt.com/library?file_id=libfile_dae6f3bf2bd48191ab6b40c7bd536469&account_id=personal) · [Contexto de repositorios](https://chatgpt.com/library?file_id=libfile_973269e0afa0819185e596cbd49a98ed&account_id=personal)
