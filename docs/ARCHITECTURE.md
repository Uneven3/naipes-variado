# Arquitectura

## Objetivo

Este repositorio porta a Bevy 0.19 el Truco Argentino 1v1 de
`fbeltran/phaser-1`. El original ya establecía dos requisitos importantes:

1. el juego es un producto mantenible, no un prototipo descartable;
2. las reglas no dependen del motor y la presentación no decide resultados.

El port conserva ese contrato. Bevy reemplaza escenas, objetos visuales,
tweens e input de Phaser; las reglas se traducen a Rust puro y se prueban sin
crear una ventana ni un `App`.

## Stack

- Rust 2024 estable.
- Bevy 0.19.
- `rand` 0.9 únicamente para mezclar el mazo y decisiones probabilísticas de
  la IA.
- Sin física: una mesa de cartas no necesita cuerpos ni colisiones.

## Estructura

```text
assets/cartas/          PNG originales de la baraja española
assets/fonts/           Roboto Regular y su licencia Apache 2.0
src/
├── main.rs             composición de plugins y ventana
├── lib.rs              modelo y contrato de red compartidos con el servidor
├── app_state.rs        estados Menu/Jugando
├── model/              reglas puras; no conoce UI ni ECS
│   ├── carta.rs
│   ├── mazo.rs
│   ├── ronda.rs
│   └── partida.rs
├── ai/                 decisiones del oponente
└── presentation/       menú, mesa, layout responsive, tema y flujo temporal
crates/
├── uneven_multiplayer_protocol/ mensajes y tipos independientes del juego
├── uneven_multiplayer_server/   núcleo autoritativo de una partida
├── uneven_multiplayer_bevy/     cliente WebSocket reutilizable para Bevy
└── naipes_server/               servidor headless de Truco
```

La forma sigue el esqueleto observado en `breath-of-freedom`: `main.rs` sólo
compone plugins, cada dominio posee sus datos/sistemas, y los estados de Bevy
son responsables del ciclo de vida visual.

## Flujo

```text
Menu ──(15/30 · estricto/mentira)──> Jugando ──(Esc)──> Menu
                                         │
                                         ├─ acción humana
                                         ├─ interrupción de envido
                                         ├─ respuesta/turno IA
                                         ├─ resolución de apuestas
                                         └─ fin de ronda y nuevo reparto
```

`Partida` es la única dueña del marcador y de la ronda actual. En modo local
vive en `GameRuntime`; en multiplayer vive exclusivamente en el servidor.
`Ronda` valida y aplica acciones. `Ronda::acciones_legales` es la única fuente
de verdad para los botones, las decisiones de la IA y la validación de la
simulación. En red, el cliente recibe una `TrucoView` privada y envía una
`Accion`; nunca decide el resultado localmente.

## Multiplayer

El transporte inicial es WebSocket seguro mediante Aeronet. El protocolo,
la asignación de asientos y el control de revisiones viven en crates
reutilizables que no conocen las reglas de Truco.

El servidor acepta dos clientes compatibles, crea una única partida y procesa
los comandos en orden. Cada comando lleva un identificador y la revisión que
el cliente espera. Los duplicados no se vuelven a aplicar y las revisiones
atrasadas se rechazan.

`TrucoGame::view` clona el estado y elimina la mano y las cartas iniciales del
rival antes de serializar. Sólo conserva una mano rival cuando una regla
resuelta exige mostrarla. El diseño completo y las fases del host LAN están
en [`MULTIPLAYER.md`](MULTIPLAYER.md); el orden de implementación y sus
criterios de aceptación están en [`MVP_SLICES.md`](MVP_SLICES.md).

El roster multiplayer asigna los nombres sanitizados del handshake a los dos
asientos lógicos del modelo. La UI usa esos nombres para marcador, mano,
mensajes y avisos de presencia; `Vos`/`IA` queda limitado al modo local. Una
caída o salida voluntaria pausa la interacción mediante `PeerConnection`, sin
mutar la revisión de la partida.

Los tipos cerrados del dominio también evitan estados primitivos inválidos:

- `ValorCarta` representa únicamente 1–7, 10, 11 y 12;
- `ObjetivoPartida` representa partidas a 15 o 30;
- `ErrorRegla` enumera los rechazos de la simulación;
- `ModoJuego` y `ReglasJuego` concentran las variantes de mesa.

## Modos de reglas

- **Estricto:** quien tiene flor debe cantarla antes de jugar. No puede
  iniciar envido con esa mano y, si responde con flor a un envido rival, el
  envido queda anulado.
- **Con mentira:** se puede ocultar una flor, jugar envido y continuar la
  primera baza. El rival puede pedir que se muestre la mano: una flor oculta
  concede 3 puntos al reclamante y un reclamo falso concede 1 al acusado.
  Ambos valores viven en `ReglasJuego` para admitir variantes de mesa.

En ambos modos el envido puede iniciarse en cualquier momento mientras la
primera baza no haya terminado. Un envido o una flor iniciados como respuesta
a un truco se resuelven antes de retomar ese truco.

La descripción normativa completa, incluidos los valores que todavía deben
confirmarse, vive en [`RULES.md`](RULES.md).

## Reglas portadas

- Mazo español de 40 cartas y jerarquía argentina.
- Tres bazas y resolución completa de pardas.
- Envido, envido-envido, real envido y falta envido.
- Truco, retruco y vale cuatro.
- Flor, contraflor y contraflor al resto.
- Modos estricto y con ocultamiento/impugnación de flor.
- Irse al mazo.
- Puntos de envido/flor aplicados antes que los del truco.
- Alternancia de mano y partidas a 15 o 30 puntos.

## Invariantes de simulación

- Toda acción pasa primero por `Ronda::acciones_legales`.
- Una ronda terminada no acepta nuevas acciones.
- Sólo quien aceptó el último nivel de truco puede subir al siguiente.
- La presentación no calcula ganadores ni decide qué cantos son legales.
- Los premios resueltos se aplican una sola vez en `Partida`.
- Producción no usa `unwrap`, `expect`, `assert!` ni `unreachable!` para
  sostener invariantes del dominio.

## IA

La IA consulta la misma lista de acciones legales que la persona y aplica una
política separada para elegir entre ellas. En modo con mentira:

- canta una flor propia aproximadamente el 65 % de las oportunidades;
- puede reclamar una flor oculta con una probabilidad del 12 %;
- no consulta la mano humana para decidir si reclama.

## Alcance visual

Se reutilizan los 41 PNG del original. Todo el texto usa Roboto Regular
incluida en el binario, con cobertura de español, símbolos y nombres de
jugadores; no se depende de las fuentes instaladas en el dispositivo.

`UiLayout` calcula una única geometría desde el viewport lógico actual y
clasifica la interfaz como vertical compacta, horizontal compacta o
horizontal amplia. Menú y mesa consumen esa misma escala. Al redimensionar o
rotar la pantalla se reconstruye sólo el árbol visual, sin tocar el estado de
la partida. Las cartas, fuentes, separaciones y objetivos táctiles tienen
mínimos legibles para evitar que una ventana pequeña vuelva inutilizables los
controles.

El port prioriza que el juego completo sea jugable y testeable. Permanecen
como mejoras los mismos elementos de polish que `phaser-1/AHORA.md` dejaba
pendientes: audio, fichas animadas, partículas, perfiles de rival y una IA
con faroles configurables.
