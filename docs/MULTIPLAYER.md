# Multiplayer reutilizable

## Alcance inicial

- Una partida activa por proceso.
- Dos clientes de Truco 1v1.
- Servidor dedicado autoritativo.
- Windows, Linux, Android y navegador/WASM como clientes.
- WebSocket seguro como transporte común.
- Estado activo en memoria; reiniciar el servidor termina la partida.

El alcance, orden y criterios verificables de los siguientes incrementos
viven en [`MVP_SLICES.md`](MVP_SLICES.md). Este documento describe la
arquitectura actual; el roadmap es la fuente de verdad sobre estado y
prioridad.

## Capas

### `uneven_multiplayer_protocol`

Define tipos compartidos que no dependen de Bevy ni de un juego:

- `ConnectionId`, `PlayerId`, `SeatId` y `Revision`;
- roster nominal con jugador, asiento y nombre sanitizado;
- handshake con `game_id`, versión de protocolo y versión del build;
- comandos identificados y asociados a una revisión;
- bienvenida, espera, snapshots, rechazos y estado de pares;
- codificación JSON inspeccionable.

### `uneven_multiplayer_server`

`SingleMatchServer<G>` administra conexiones, asientos, reconexión, capacidad,
deduplicación y revisiones. El juego implementa `AuthoritativeGame`:

```rust
trait AuthoritativeGame {
    type Command;
    type View;

    fn descriptor() -> GameDescriptor;
    fn create(roster: &[PlayerInfo]) -> Self;
    fn apply(
        &mut self,
        player: PlayerId,
        command: Self::Command,
    ) -> Result<(), GameRejection>;
    fn view_for(&self, player: PlayerId) -> Self::View;
}
```

La interfaz admite ampliar el máximo a cuatro jugadores sin introducir
conceptos de Truco, equipos o IA en la capa común.

El servidor publica `Roster` antes del primer snapshot. Los juegos reciben ese
mismo roster al crearse, de modo que nombres como Alice y Bob no se convierten
en conceptos heredados del modo local (`Vos`/`IA`).

### `uneven_multiplayer_bevy`

Proporciona `MultiplayerClientPlugin<C, V>` y el recurso
`MultiplayerClient<V>`. Abre una sesión Aeronet, realiza el handshake,
mantiene la revisión recibida y transforma comandos tipados en mensajes de
red.

### `naipes_server`

Es un `App` headless con `MinimalPlugins`. Abre un servidor TLS, traduce cada
entidad de sesión a un `ConnectionId` y entrega mensajes al núcleo común.

### Adaptador de Truco

`TrucoGame` conserva la `Partida` completa. `TrucoView` contiene:

- el asiento que observa;
- su estado de partida privado;
- el número de cartas rivales;
- las acciones legales calculadas por el servidor;
- el último mensaje de la partida.

La mano rival se elimina antes de cruzar la red.

Si una conexión desaparece, el servidor pausa los comandos y envía
`PeerConnection { connected: false }` a quienes permanecen. El cliente conserva
el roster para poder mostrar, por ejemplo, “Bob se desconectó o se retiró. La
partida queda pausada”. Volver al menú o presionar `Esc` cierra deliberadamente
la sesión; cerrar la aplicación o perder la red produce el mismo aviso seguro.
Al reconectarse el asiento reservado, se publica `connected: true` y la partida
puede continuar.

## Debug y logs

El multiplayer usa `tracing` a través de `LogPlugin` de Bevy. Los targets son
parte de la interfaz de observabilidad y no dependen de la ruta interna de los
módulos; así una refactorización no rompe los filtros guardados.

| Categoría | Target | Responde |
|---|---|---|
| `server` | `uneven_multiplayer::server` | ¿el listener y la partida autoritativa arrancaron? |
| `client` | `uneven_multiplayer::client` | ¿el cliente pidió conexión y aplicó snapshots? |
| `session` | `uneven_multiplayer::session` | ¿quién entró, esperó, se reconectó o salió? |
| `command` | `uneven_multiplayer::command` | ¿qué id/revisión se recibió, aplicó o rechazó? |
| `wire` | `uneven_multiplayer::wire` | ¿qué tipo y tamaño de frame cruzó cada dirección? |
| `game` | `uneven_multiplayer::game` | ¿Truco creó o resolvió correctamente la partida? |

`normal` es el perfil por defecto. Muestra el ciclo de vida y, en el servidor,
los comandos aceptados; `wire` y el detalle de snapshots quedan apagados. Como
en Breath of Freedom, el canal que puede inundar la consola sólo se prende
cuando existe una pregunta concreta.

En Linux, Windows y el servidor headless se configura al arrancar con
`UNEVEN_MP_LOG`:

```bash
# Silenciar completamente los targets multiplayer
UNEVEN_MP_LOG=off cargo run -p naipes_server

# Ciclo de vida normal más diagnóstico de comandos
UNEVEN_MP_LOG=normal,command cargo run -p naipes_server

# Metadata de cada frame; es intencionalmente muy ruidoso
UNEVEN_MP_LOG=wire cargo run -p naipes_server

# Todo el multiplayer
UNEVEN_MP_LOG=debug cargo run -p naipes_server
UNEVEN_MP_LOG=trace cargo run -p naipes_server

# Nivel distinto por categoría
UNEVEN_MP_LOG=session=info,command=trace,game=debug cargo run -p naipes_server
```

Las categorías disponibles son `server`, `client`, `session`, `command`,
`wire`, `game` y `all`. Una categoría sin nivel usa `debug`, excepto `wire`,
que usa `trace`. Para filtros avanzados, `RUST_LOG` conserva la sintaxis
`EnvFilter` y se aplica después del perfil:

```bash
RUST_LOG=uneven_multiplayer::command=trace cargo run -p naipes_server
```

En WASM, donde no hay variables de entorno del proceso, el equivalente es el
query parameter:

```text
https://juego.example/?mp_log=client,session,wire
```

Android y cualquier launcher propio pueden elegir el perfil antes de construir
el `App` con `multiplayer_log_plugin_with(LogRole::Client, "…")`.

Cada evento relevante lleva campos estables como `connection_id`, `player_id`,
`command_id`, `revision`, `direction`, `message_kind` y `bytes`. Nunca se
registran el payload JSON completo, las manos privadas ni el valor de
`resume_token`; sólo se indica si el token existe.

## Secuencia

```text
cliente                        servidor
   │ Hello(game/version)          │
   ├─────────────────────────────>│
   │ Welcome(asiento/token)       │
   │<─────────────────────────────┤
   │ Roster(jugadores/nombres)    │
   │<─────────────────────────────┤
   │ Waiting                      │
   │<─────────────────────────────┤
   │                              │ segundo cliente
   │ Snapshot(revisión 1)         │
   │<─────────────────────────────┤
   │ Command(id, revisión 1)      │
   ├─────────────────────────────>│ valida y aplica
   │ Snapshot(revisión 2)         │
   │<─────────────────────────────┤
```

## Seguridad y robustez ya cubiertas

- El servidor es la única autoridad.
- El cliente no recibe la mano contraria.
- Se rechazan juegos y versiones incompatibles.
- Se rechazan acciones ilegales mediante el modelo existente.
- Se rechazan comandos con revisiones atrasadas.
- Repetir un `command_id` no vuelve a aplicar la acción.
- Una desconexión pausa los comandos hasta la reconexión.
- Los mensajes mal formados producen un rechazo y no afectan la partida.

El recorrido WebSocket real se puede comprobar con el servidor y el cliente
headless de dos conexiones:

```bash
# Terminal 1
cargo run -p naipes_server

# Terminal 2
cargo run -p naipes_server --example two_clients
```

El smoke test espera roster y snapshots privados en ambos clientes, aplica un
comando, cierra la segunda conexión y comprueba que la primera recibe el aviso
de desconexión.

## Host LAN

Los slices 4 y 5 del roadmap ejecutarán el mismo núcleo de servidor dentro del
cliente host:

```text
cliente host -> loopback -> servidor embebido
otros clientes ---------> servidor por LAN
```

El descubrimiento utilizará DNS-SD/mDNS, con QR o dirección manual como
alternativa. Windows, Linux y Android podrán alojar. WASM seguirá usando el
servidor remoto hasta incorporar un transporte WebRTC; un navegador no puede
abrir un servidor WebSocket convencional.

No se implementa todavía migración de host: si el dispositivo que aloja sale,
la partida local termina.

## Producción

El certificado autofirmado del binario actual sirve para desarrollo nativo.
Un despliegue público y WASM debe cargar un certificado confiable y publicar
una URL `wss://`. La carga de certificados desde archivos o secretos será
parte de la fase de despliegue.
