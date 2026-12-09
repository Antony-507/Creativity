# ADR-0009 — Texturas y modelado, extensiones y macros, madurez (Fases 6, 7 y 8) e instalador

**Estado:** aceptada · **Fecha:** 2026-12-05

## Fase 6 — Texturas y modelado

1. **Una textura es un gráfico vinculado.** Un `SurfaceAppearance` (o una pieza con mapa de color)
   guarda en `NodeMeta.graphic` qué documento gráfico y qué salida usa, con la huella del PNG que
   tiene puesto. Editar el gráfico deja la textura **desfasada**, nunca la cambia sola.
2. **Actualizar solo toca el material.** «Actualizar texturas» vuelve a dibujar la salida, la guarda
   en `assets/derived/` con un nombre por contenido y cambia `ColorFile` y la imagen local de los
   materiales que la usan, en un solo paso de deshacer. El resto de la escena no se toca.
3. **Pintar sobre el modelo** lanza un rayo desde el visor, calcula la coordenada UV del punto con
   baricéntricas sobre la cara tocada y añade una pincelada a la capa de pintura del gráfico. La
   pintura es vector (trazo), así que se puede deshacer, mover o borrar como cualquier otro nodo.
4. **Extruir caras nunca modifica el archivo original.** La malla resultante se escribe como un
   `.glb` nuevo en `assets/derived/` y la pieza pasa a usarla (con su `Size` corregido). Deshacer
   vuelve a la malla anterior. Las caras se sueldan por posición para que la malla siga cerrada.

## Fase 7 — Extensiones y automatización

5. **Macros = comandos grabados.** Se graban los mismos comandos que ya pasan por el historial; un
   arrastre o un deslizador cuenta como un solo paso (se queda el último valor). Se guardan en
   `macros/<nombre>.json` con versión: guardar otra vez conserva la anterior como `.v<N>.json`.
6. **Parámetros por texto** (`{{nombre}}`), sustituidos como cadena JSON escapada: un valor con
   comillas no puede romper un paso. Los nodos que crea una macro reciben ids nuevos en cada uso.
7. **Ensayo antes de aplicar.** La macro se aplica primero a una copia; si un paso no encaja, se
   detiene, dice qué paso y por qué, y el documento no cambia. Si encaja, es un solo paso de deshacer.
8. **Las extensiones son programas aparte** que hablan MCP por la entrada y salida estándar, descritos
   en `extensions/<carpeta>/extension.json`. Nunca se cargan dentro de Creativity.
9. **Permisos del usuario, no del proyecto.** El permiso (solo lectura o edición) se guarda en
   `%APPDATA%\Creativity\extensiones.json`, atado al nombre, la versión y la huella SHA-256 del
   programa: una versión nueva o un programa cambiado piden permiso otra vez. Un proyecto copiado de
   otra persona no trae permisos. Un manifiesto que apunta fuera de su carpeta se ignora.
10. **Lo que devuelve una extensión son comandos**, comprobados sobre una copia y aplicados como un
    solo paso con origen `ext:<nombre>` en el diario. Con permiso de solo lectura, devolver cambios
    es un error y no se cambia nada.

## Fase 8 — Madurez

11. **Migraciones probadas con proyectos reales de cada versión del esquema** guardados en
    `crates/session/tests/fixtures`. Abrir uno antiguo lo migra en memoria; guardar escribe el
    esquema actual y deja una copia `creativity.v<antiguo>.bak`.
12. **Recuperación tras un corte a mitad de guardado**: el diario previo a cada escritura permite
    reabrir sin perder cambios ni dejar archivos a medias.
13. **Carga**: un proyecto de unas 13 000 piezas debe abrir en menos de 3 segundos (prueba incluida).

## Instalador

14. **Programa propio en Rust**, sin herramientas de terceros: la ventana (negro y blanco, con el
    logo) y la lógica están en `apps/installer`. Los archivos van comprimidos con deflate dentro del
    propio `.exe` (`CREATIVITY_PAYLOAD` al compilar; `scripts/instalador.ps1` lo hace todo).
15. **Por usuario y sin administrador**: `%LOCALAPPDATA%\Programs\Creativity`, acceso en el menú
    Inicio, en el escritorio si se pide y entrada en Configuración › Aplicaciones (HKCU).
16. **Desinstalar quita solo lo instalado**, según `instalacion.json`: otros archivos de la carpeta y
    los proyectos del usuario no se tocan. El instalador se copia como `desinstalar.exe`.
17. **El logo** está en `assets/brand/`: icono de los `.exe` (incrustado con `windres` o `rc.exe`
    desde los `build.rs`), icono de la ventana y de la barra de tareas, barra de menús y bienvenida.
