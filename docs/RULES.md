# Reglas implementadas

Este documento describe la variante local que implementa actualmente el
juego. Es la fuente de referencia para continuar el trabajo; no pretende
declarar una única versión universal del Truco Argentino.

## Configuración de partida

- Dos jugadores: persona contra IA en local o dos personas en multiplayer.
- Mazo español de 40 cartas.
- Objetivo seleccionable de 15 o 30 puntos.
- La mano alterna después de cada ronda.
- Se elige modo estricto o con mentira antes de comenzar.
- El primer slice multiplayer usa partidas a 15 en modo estricto; ampliar su
  configuración está planificado después del MVP remoto.

## Bazas y Truco

- Cada ronda admite hasta tres bazas.
- La jerarquía es la argentina: ancho de espadas, ancho de bastos, siete de
  espadas, siete de oros, tres, dos, anchos falsos, figuras, sietes falsos,
  seis, cinco y cuatro.
- Las pardas se resuelven a favor de quien ganó primero; tres pardas favorecen
  al mano.
- Sin canto, la ronda vale 1 punto. Truco, Retruco y Vale Cuatro valen 2, 3 y
  4 puntos respectivamente.
- Rechazar un canto paga el último nivel aceptado.
- Después de aceptar Truco, sólo quien lo aceptó puede cantar Retruco.
  Después de aceptar Retruco, sólo quien lo aceptó puede cantar Vale Cuatro.
- Irse al mazo entrega la ronda al rival.

## Envido

- Puede iniciarse en cualquier momento durante la primera baza, incluso
  después de que uno de los jugadores haya tirado su primera carta.
- Puede interrumpir un Truco pendiente y se resuelve antes de volver al
  Truco.
- Se admiten Envido, Envido-Envido, Real Envido y Falta Envido.
- Los aumentos implican la aceptación de los niveles anteriores.
- Un canto rechazado paga el último nivel previamente aceptado.
- En empate de tantos gana el mano.
- La Falta Envido vale actualmente los puntos que le faltan al marcador más
  alto para alcanzar el objetivo de la partida.

## Flor

- La Flor se calcula sumando 20 y el valor de envido de las tres cartas.
- Una Flor sin oposición paga 3 puntos.
- Flor querida paga 3 puntos.
- Contraflor querida paga 6 puntos.
- Contraflor al resto querida paga los puntos para alcanzar el objetivo.
- Un rechazo paga el último nivel aceptado: 3 después de Flor y 6 después de
  Contraflor.
- Flor y Envido se resuelven antes que los puntos del Truco.

## Modo estricto

- La simulación conoce las manos reales.
- Quien tiene Flor debe cantarla antes de jugar una carta.
- Quien tiene Flor no puede iniciar Envido.
- Un rival sin Flor puede cantar Envido sin que la interfaz revele
  anticipadamente la Flor ajena.
- Si el jugador con Flor responde a ese Envido, la Flor lo anula y se conserva
  el historial del canto anulado.

## Modo con mentira

- Tener Flor no obliga a cantarla.
- Se puede ocultar la Flor, cantar o aceptar Envido y jugar normalmente.
- También se puede decidir mostrarla como respuesta antes de perder la
  oportunidad de cantarla.
- El rival puede ejecutar `PedirMostrarFlor` cuando el acusado ya jugó su
  primera carta o cuando el Envido quedó resuelto.
- Sólo se admite un reclamo por ronda.
- Si había Flor oculta, el reclamante gana actualmente 3 puntos.
- Si no había Flor, el acusado gana actualmente 1 punto.
- Al reclamar contra la IA se muestran sus tres cartas como prueba.
- Los puntos del Envido ya resuelto no se revierten al descubrir una Flor
  oculta; el premio del reclamo se suma por separado.

Los valores de reclamo viven en `ReglasJuego`:

```text
puntos_flor_oculta = 3
puntos_reclamo_falso = 1
```

## Decisiones pendientes

Estas reglas son provisionales y deben confirmarse antes de considerarlas
cerradas:

1. si una Flor oculta descubierta debe valer 3 puntos;
2. si un reclamo falso debe pagar 1 punto;
3. si descubrir una Flor oculta debe anular o devolver un Envido ya cobrado;
4. si debe permitirse reclamar también después de terminada la ronda;
5. si la Falta Envido a 30 usa directamente el objetivo 30 o distingue entre
   malas y buenas.

Cuando se confirme una decisión, debe moverse desde esta sección a la regla
correspondiente y agregarse un test de simulación.

## Verificación actual

La simulación incluye pruebas para:

- jerarquía, envido y flor;
- pardas y alternancia del mano;
- cadenas y propiedad de Truco/Retruco/Vale Cuatro;
- Envido iniciado después de jugar una carta en la primera baza;
- Flor que anula un Envido pendiente;
- ocultamiento, reclamo correcto y reclamo falso;
- rechazo de acciones después del final de ronda;
- aplicación única de premios;
- valores inválidos de carta.

Comandos de verificación:

```bash
# --lib cubre sólo el modelo; sin el flag se agregan los tests de presentación,
# que viven en el binario.
cargo test -p naipes-bevy
cargo clippy -p naipes-bevy --all-targets -- -D warnings
cargo check -p naipes-bevy --release
```
