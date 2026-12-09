# ADR-0007 — Animator avanzado de la Fase 5B: huesos, IK, retargeting, capas y multirig

**Estado:** aceptada · **Fecha:** 2026-12-03

## Decisiones

1. **Todo sigue en el documento del clip**: `Layer`, `Constraint`, `ClipRef`, `Actor` y `Cue`
   son nodos más, con el mismo historial, journal y comprobaciones. Un clip de la 5A se abre igual.
2. **Orden de evaluación fijo**: clips usados → claves propias → capas, en su orden →
   restricciones. Al posar con una capa activa se guarda lo que *falta* para llegar a la pose.
3. **Bone**: cada hueso es su propia unión (`C0` = su `CFrame`, `C1` identidad, sin pieza). La
   piel viaja con la malla (4 influencias por vértice) y se deforma en el visor. glTF con piel se
   importa y se exporta; los nombres de hueso repetidos se rechazan.
4. **IK analítica por plano fijo.** La cadena dobla siempre en el plano de la pose de reposo más
   el polo: no da la vuelta al pasar por recta. Con más de dos uniones, iterativa. *Apuntar* y
   *Limitar* completan las restricciones; *Bloquear* es una IK con objetivo fijo y peso animado.
5. **Clips no destructivos**: `ClipRef` guarda el id del otro clip, no una copia. Recorte,
   velocidad, repeticiones, fundidos y mezcla cruzada. Un clip que ya usa otros no se puede usar
   hasta hornearlo (un solo nivel; sin ciclos).
6. **Retargeting por papeles** (cadera, brazo izquierdo…) y después por nombre; las parejas a
   mano ganan. Crea **otro clip**, que recuerda su origen y se puede actualizar sin perder capas.
   Se niega si los lados o la jerarquía no cuadran, o si menos de la mitad de lo que se mueve
   tiene pareja. Dice qué se pierde y qué queda en reposo.
7. **Multirig**: los actores son otros modelos de la misma escena, con sus clips y su recorrido.
   Se hornea una secuencia por rig.
8. **Horneado adaptativo**: las menos claves lineales que dejan cada pieza dentro de la
   tolerancia del clip (editable; por defecto 0,01 studs y 0,5°), repartida por la cadena.
   Claves, marcadores, fundidos y cortes son instantes obligados: los marcadores no se mueven.
9. **Diagnóstico medido, no estimado**: deslizamiento de pies, hundimiento en el suelo,
   penetración (cajas), objetivos fuera de alcance y error de horneado por unión. Lo corregible
   (bloquear el pie, enderezar la curva) se corrige con un botón y se puede deshacer.
10. **Paquete de cinemática**: una `KeyframeSequence` por rig, y un `ModuleScript` con cámara,
    objetos, recorridos, avisos (partículas, sonido, luz, foco) y `M.start(config)` → `step(dt)`.
    Es un dato que aplica tu código: Creativity no mueve nada en tu juego.
11. **Un error dice quién**: rig cambiado, clip de otro rig, clip borrado, restricción que sigue a
    lo que arrastra. Mirar se puede siempre; exportar o enviar, no.
12. **Sin dependencias nuevas.**

## Límites conocidos

- La penetración usa cajas orientadas, no la malla.
- Las dos manos de un mismo objeto son dos IK independientes: no hay resolución conjunta.
- El controlador interpola la escena por fotograma; los avisos se lanzan por tiempo.

## Puerta de la fase

«Bake dentro de tolerancias, marcadores estables y rigs incompatibles detectados»:
`crates/animation/tests/phase5b.rs`.

## Qué falta confirmar en Studio real

1. Una malla con piel: súbela con el Importador 3D, vincúlala y *Compara* un clip suyo.
2. *Enviar clip* con varios rigs: selecciónalos todos en Studio antes.
3. El paquete `*.cinematica.rbxmx` en un juego: requiere `Controlador`, pásale tus
   `AnimationTrack` y llama a `run:step(dt)` en `RunService.Heartbeat`.
