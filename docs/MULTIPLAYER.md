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

Es un `App` headless con `MinimalPlugins`. Abre el listener WebSocket (TLS
directo con PEM, `ws://` por loopback o autofirmado de desarrollo, según la
configuración), traduce cada entidad de sesión a un `ConnectionId` y entrega
mensajes al núcleo común.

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

### Heartbeat y reconexión

El cliente envía `Ping` cada 5 segundos y espera el `Pong` dentro de 15
segundos. Si el `Pong` no llega, se fuerza el cierre del transporte y se entra
en reconexión sin esperar a que la red informe el error (un blackhole de red
puede no fallar por sí solo). El RTT medido se registra como `rtt_ms` y sólo
existe un ping en vuelo a la vez.

Una caída inesperada reserva el asiento en el servidor durante la ventana de
reanudación (60 segundos por defecto). El cliente reintenta con backoff
exponencial acotado (1s, 2s, 4s, …, tope 30s) y conserva el token en memoria;
el botón **Reintentar** acelera el siguiente intento y **Menú/Salir** abandona
la sesión y detiene el reintento. Los comandos quedan pausados hasta que todos
los asientos están conectados (lo impone el servidor y `send_command` exige
`Connected`).

Al reanudar, el servidor rota el token: el `Welcome` devuelve un token nuevo y
el anterior deja de ser válido (`resume_token_invalid`). Superada la ventana de
reanudación, el asiento queda abandonado y un intento posterior se rechaza con
`resume_token_expired`. Una partida nueva desde el menú limpia el token y la
revisión, de modo que nunca reanuda una sesión vieja.

El servidor también cierra las conexiones que dejan de enviar mensajes durante
`message_timeout` (20 segundos por defecto; los pings lo evitan) y libera sus
transportes. Una conexión que abre el transporte y nunca envía su `Hello` tiene
un presupuesto propio y mucho más corto, `handshake_timeout` (10 segundos): sin
él, un socket mudo retendría recursos indefinidamente. Los tres timeouts son
configurables con `NAIPES_MESSAGE_TIMEOUT_SECS`, `NAIPES_HANDSHAKE_TIMEOUT_SECS`
y `NAIPES_RESUME_TIMEOUT_SECS`.

Un comando rechazado no se responde con un snapshot, así que el cliente publica
el rechazo como un evento propio (`last_command_rejection` y su contador). La
mesa lo consume para volver a habilitar las acciones legales: sin eso, quien
envió el comando quedaría esperando una confirmación que nunca llega.

### TLS y URL del servidor

El servidor termina TLS de tres formas, según su configuración:

- `NAIPES_TLS_PLAIN=1`: sirve `ws://` sin cifrar, pensado para loopback tras un
  proxy que termina TLS.
- `NAIPES_TLS_CERT` + `NAIPES_TLS_KEY`: carga una cadena PEM y una clave
  privada y sirve `wss://` directamente.
- Sin ninguna: genera una identidad autofirmada de desarrollo (`wss://` local).

En nativo el cliente valida los certificados por defecto contra las raíces
WebPKI (también en Android, cuyo store nativo está vacío). La validación se
omite para hosts loopback (server autofirmado de desarrollo), con
`NAIPES_TLS_INSECURE=1` en cualquier host, o cuando la URL usa `ws://`. En
navegador la validación la hace el browser.

La URL del servidor se configura por plataforma:

- Windows/Linux: `NAIPES_SERVER_URL`, con un override en build-time vía
  `option_env!` para Android (los APKs no ven variables de entorno).
- Navegador: `?server=wss://…`, luego el mismo origen (`https://<host>` →
  `wss://<host>`), y por último `wss://localhost:25570` de desarrollo.

Junto al listener WebSocket, el servidor expone un endpoint HTTP de salud en
`NAIPES_HEALTH_PORT` (`GET /healthz` siempre 200; `GET /readyz` 200 recién
cuando el listener está bindeado). Maneja `SIGINT`/`SIGTERM` con cierre
ordenado. El procedimiento de despliegue y las variables completas están en
[`DEPLOY.md`](DEPLOY.md).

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
- El token se rota al reanudar y expira al vencer la ventana de reanudación;
  reutilizar uno viejo o vencido produce un rechazo controlado.
- Un `Ping` de una conexión que el servidor ya descartó no mantiene viva la
  sesión; recibe un rechazo `session_dropped` para que el cliente reconecte.
- Una conexión que nunca completa el handshake se cierra por
  `handshake_timeout`, sin ocupar un asiento.
- Un comando rechazado devuelve el control al jugador en lugar de dejar la mesa
  esperando una confirmación que no va a llegar.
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
comando, cierra una conexión y comprueba que la otra recibe el aviso de
desconexión. Los asientos se asignan por orden de llegada del `Hello`, que es
una carrera entre dos conexiones simultáneas: el ejemplo identifica a cada
cliente por el `player_id` que recibió en su `Welcome`, nunca por el orden en
que se creó localmente.

El escenario de recuperación completa se ejecuta con una ventana de reanudación
corta:

```bash
# Terminal 1: servidor con ventana de 3s y mensajes tolerantes
NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server

# Terminal 2
cargo run -p naipes_server --example reconnect
```

`reconnect` une dos clientes, aplica una acción, corta el transporte de uno,
verifica la pausa, lo reconecta con su token (misma silla y revisión, token
rotado), continúa jugando, y comprueba que el token viejo se rechaza con
`resume_token_invalid` y que el token vencido se rechaza con
`resume_token_expired`.

Una partida completa a 15 con caída forzada a mitad se ejecuta con el ejemplo
`full_match`:

```bash
# Terminal 1: servidor con ventana de 3s y mensajes tolerantes
NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server

# Terminal 2
cargo run -p naipes_server --example full_match
```

`full_match` juega la partida entera con dos bots deterministas (aceptan
cantos, declaran la flor forzada del modo estricto y tiran la carta más baja),
fuerza un corte del transporte a mitad, verifica la reanudación con el token y
termina cuando un cliente alcanza 15 puntos.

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

El servidor carga certificados desde archivos (`NAIPES_TLS_CERT`/`NAIPES_TLS_KEY`)
o sirve `ws://` por loopback para que un proxy termine el TLS, y publica
endpoints de salud para orquestación. El cliente valida certificados reales por
defecto. El despliegue completo —variables, Caddy, systemd, Docker y WASM— está
documentado en [`DEPLOY.md`](DEPLOY.md).
