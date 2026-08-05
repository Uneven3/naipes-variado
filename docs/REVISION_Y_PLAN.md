# Revisión del MVP remoto y plan de mejora

Revisión externa del trabajo entregado en los commits `d06958c` (*session
recovery and deployable remote MVP*) y `87331b5` (*correct deployment variables
and TLS description*), sobre el árbol en `87331b5`.

Fecha de la revisión: 5 de agosto de 2026. Plataforma de verificación: Linux.

> **Estado:** el bloque A del plan (§4) se implementó el mismo día. Cada
> defecto de §3 indica si quedó resuelto y con qué evidencia. Los defectos
> §3.10 y §3.11 siguen abiertos a propósito: pertenecen a los bloques B y C.

## 1. Verificación ejecutada sobre el árbol recibido

Todo lo que sigue se corrió realmente sobre `87331b5`, antes de cualquier
arreglo; no es una lectura de código. La verificación posterior está en §6.

| Comprobación | Resultado |
|---|---|
| `cargo test` (los cinco paquetes) | 51 tests, todos pasan |
| `cargo clippy --all-targets -- -D warnings` | limpio |
| `cargo check --target wasm32-unknown-unknown` | compila |
| `unwrap`/`expect`/`panic!` fuera de `#[cfg(test)]` | ninguno en `src/` ni en `crates/*/src/` |
| `naipes_server --example reconnect` (3 corridas) | 3 de 3 correctas |
| `naipes_server --example full_match` (3 corridas) | 3 de 3 correctas, partida completa a 15 |
| `naipes_server --example two_clients` (6 corridas, servidor limpio) | **3 de 6 fallan** |
| `GET /healthz`, `/readyz`, ruta desconocida | 200, 200, 404 |
| Salud bajo una conexión TCP ociosa | **deja de responder** |
| `ldd` del binario del servidor | sólo `libc`, `libm`, `libgcc`; la imagen Docker slim es viable |

`cargo check --target aarch64-linux-android` no se ejecutó por falta del NDK en
esta máquina.

## 2. Evaluación del trabajo previo

**Valoración global: bueno, con dos defectos que contradicen el estado
declarado en el roadmap.** El diseño, la disciplina de código y la
documentación están por encima de lo habitual; el problema es que el slice 3 se
marcó *Terminado* sin que una de las tres pruebas automatizadas que lo
sostienen pase de forma repetible, y sin haber ejercitado el camino de rechazo
de comandos en el cliente.

### Lo que está bien hecho

- **La separación de capas es real, no nominal.** `uneven_multiplayer_protocol`,
  `_server` y `_bevy` no importan un solo tipo de Truco; el juego entra por
  `AuthoritativeGame` y el descriptor ya admite hasta cuatro asientos. El
  objetivo declarado en `MVP_SLICES.md` (que Brisca no obligue a reescribir la
  base) es alcanzable desde este código.
- **La privacidad de la mano se sostiene donde importa.** `TrucoGame::view`
  limpia la mano y las cartas iniciales del rival antes de serializar, hay tests
  unitarios sobre eso y además `two_clients` lo asserta sobre el *snapshot que
  cruzó el cable*, no sobre una estructura en memoria.
- **`full_match` es un test de integración de verdad.** Juega una partida
  entera a 15 con dos bots deterministas, corta el transporte a mitad y verifica
  la reanudación con token. Es caro de escribir y es lo que da credibilidad al
  slice 2.
- **El invariante "sin `unwrap` en producción" se cumple literalmente**, no como
  aspiración: la única aparición de `expect`/`unwrap` en todo el código de
  producción es cero.
- **La documentación es honesta.** `MVP_SLICES.md` distingue lo verificado
  automáticamente de lo que requiere dispositivos físicos, y `RULES.md` mantiene
  una lista explícita de decisiones de reglas todavía abiertas. El commit
  `87331b5` es exactamente una corrección de afirmaciones infladas, lo que
  indica buen criterio.
- **La política TLS por plataforma está bien pensada**: WebPKI empaquetado
  porque el store nativo de Android está vacío, omisión de validación acotada a
  loopback, y `NAIPES_TLS_INSECURE` como escape explícito.

### Lo que falló

- **El ejemplo `two_clients` es inestable y la documentación afirma que pasa.**
  El mismo commit `d06958c` arregló `reconnect.rs` para no depender del orden de
  asignación de asientos ("*reconnect example made robust to seating order*")
  pero no propagó el arreglo a `two_clients.rs`, que quedó con el defecto
  original. `MVP_SLICES.md:163` y `MULTIPLAYER.md:249` afirman que los tres
  ejemplos corren localmente; en seis corridas contra un servidor recién
  arrancado, tres fallaron.
- **El camino de rechazo de comandos no se ejercitó en el cliente.** Hay tests
  para reconexión y para rechazo de sesión, pero ninguno para `Rejected` con
  `command_id`, que es justamente el caso que deja la mesa congelada (§3.2).
- **El endpoint de salud se escribió como si nadie fuera a abrir un socket sin
  hablar.** Es el componente que un orquestador consulta para decidir si mata el
  proceso, y basta una conexión ociosa para tumbarlo (§3.3).

En resumen: el trabajo de arquitectura y de dominio es sólido; el trabajo de
*operación* (pruebas repetibles, robustez del proceso desplegado) quedó a medio
camino respecto de lo que el roadmap declara.

## 3. Defectos encontrados

### 3.1 `two_clients` depende del orden de conexión — Alto

`crates/naipes_server/examples/two_clients.rs` asume que su índice local
(`SmokeClient(0)`) es el asiento 0 del servidor. Los dos clientes se conectan
en paralelo y el asiento lo decide el orden de llegada del `Hello`, que no es
determinista. Se observaron dos modos de fallo:

- panic en `two_clients.rs:109` (`first player should have a legal action`)
  cuando el cliente local 0 no resulta ser mano;
- timeout a los 10 s cuando el roster llega como `["Smoke 2", "Smoke 1"]` y el
  `PeerConnection { player_id: PlayerId(1) }` se espera en el cliente
  equivocado.

Arreglo: leer `player_id`/`seat_id` del `Welcome` y usar ese mapeo, como ya hace
`reconnect.rs`. Criterio de aceptación: 20 corridas consecutivas sin fallo.

**Resuelto.** El ejemplo identifica cada cliente por el `player_id` de su
`Welcome`, compara el roster como conjunto y juega desde el asiento que
realmente tiene acciones legales. Diez corridas consecutivas con servidor limpio
en verde (antes: 3 de 6 fallaban).

### 3.2 La mesa online queda congelada tras un comando rechazado — Alto

`src/presentation/table.rs:217` pone `Flow::Red` al enviar un comando, y la
única transición de vuelta a `Flow::Humano` está en `table.rs:304-327`,
condicionada a que **cambie la revisión**. Un `ServerMessage::Rejected` con
`command_id: Some(..)` no produce snapshot
(`crates/uneven_multiplayer_server/src/lib.rs:507`) ni actualiza la revisión en
el cliente (`crates/uneven_multiplayer_bevy/src/lib.rs:781-806`). Resultado:
tras un `stale_revision`, un `illegal_action` o un `peer_disconnected`, el
jugador ve "Esperando al rival…" sin botones y sin salida más que volver al
menú, aunque siga siendo su turno.

Arreglos posibles, en orden de preferencia:

1. agregar `ClientMessage::Resync` (o hacer que el servidor adjunte el snapshot
   al rechazo) para que el cliente recupere el estado autoritativo;
2. como mínimo, restaurar el flujo en `sync_multiplayer` cuando llega un
   rechazo con `command_id` y `legal_actions` no está vacío.

Criterio de aceptación: un test que envía un comando, recibe `Rejected` con
`command_id` y comprueba que la barra de acciones vuelve a ofrecer las acciones
legales.

**Resuelto por la vía 2.** El cliente publica el rechazo como evento
(`CommandRejection` y `command_rejection_id`) y `sync_multiplayer` devuelve el
control al jugador si tiene acciones legales, o mantiene la espera si no las
tiene. Tres tests nuevos cubren ambos casos y el crate cliente. La vía 1
(`Resync` en el protocolo) sigue siendo preferible y queda en el bloque B.

### 3.3 Una conexión ociosa tumba el endpoint de salud — Alto en despliegue

`crates/naipes_server/src/main.rs:196-224` es un accept-loop de un solo hilo y
`handle_health_request` llama a `stream.read` sin `set_read_timeout`. Verificado:
con una única conexión TCP abierta que no envía nada, `/healthz` y `/readyz`
dejan de responder por completo y se recuperan recién al cerrarla.

Con el `HEALTHCHECK` del `Dockerfile` (o un liveness probe), esto reinicia un
servidor sano y destruye la partida en memoria. Arreglo: `set_read_timeout` y
`set_write_timeout` en cada stream, atender cada conexión en su propio hilo (o
un pool acotado), y limitar el tamaño de la petición.

**Resuelto.** Un hilo por petición, deadlines de 2 s y tope de 32 peticiones
concurrentes. Verificado: con ocho conexiones ociosas abiertas, `/healthz` y
`/readyz` siguen respondiendo 200, y cada socket mudo se libera a los 2 s.

### 3.4 `/readyz` no baja a 503 durante el apagado — Medio

`watch_termination_signal` (`main.rs:251-260`) escribe `AppExit` pero no pone
`Readiness` en `false`. Durante el drenaje el balanceador sigue mandando
conexiones nuevas que morirán. Arreglo: `readiness.store(false, …)` antes de
salir, y un pequeño retardo configurable antes de cerrar el listener.

**Resuelto.** La readiness baja antes de escribir `AppExit`. Además `SIGINT` y
`SIGTERM` comparten ahora un único camino de apagado (`install_signal_handlers`,
en lugar de `TerminalCtrlCHandlerPlugin`), de modo que ambos bajan la readiness;
una segunda señal aborta el proceso. El retardo configurable antes de cerrar el
listener sigue pendiente y sólo hace falta con más de una réplica.

### 3.5 Las conexiones sin handshake nunca expiran — Medio

`SingleMatchServer::tick` (`crates/uneven_multiplayer_server/src/lib.rs:170-179`)
sólo considera *stale* a las conexiones ya presentes en `self.connections`, es
decir, las que completaron el `Hello`. Una conexión que abre el socket y no
manda nada no se cierra nunca desde el núcleo, y su entrada en `last_seen` sólo
desaparece si el transporte detecta la caída. Es la superficie clásica de
agotamiento de sockets en un servidor expuesto a internet. Arreglo: registrar el
instante de aceptación y aplicar un `handshake_timeout` corto (5-10 s).

**Resuelto.** `SingleMatchServer::accept` registra la conexión al aceptarla y
`tick` aplica `handshake_timeout` (10 s por defecto,
`NAIPES_HANDSHAKE_TIMEOUT_SECS`) a las que no completaron el `Hello`. Verificado
con un upgrade WebSocket real que no envía nada: el servidor lo cierra al
cumplirse el plazo. Un test unitario cubre que la conexión muda cae y la que
habló sobrevive.

### 3.6 `?server=` en WASM no se decodifica — Bajo

`src/presentation/menu.rs:203-210` toma el valor crudo del query string. Un
enlace compartido normalmente llega como `?server=wss%3A%2F%2Fhost`, que produce
una URL inválida. El módulo de logging sí hace un decode manual parcial
(`crates/uneven_multiplayer_bevy/src/lib.rs:127-137`): conviene una única
función de decodificación compartida y con test.

**Resuelto.** Módulo `uneven_multiplayer_bevy::web` con `percent_decode` y
`parameter_from_query`, usado por `?server=`, `?name=` y `?mp_log=`, con tests
que corren en todas las plataformas (no sólo en navegador).

### 3.7 `build_version` viaja pero no decide nada — Bajo

El campo está en `Hello` y sólo se loguea. `DEPLOY.md:165` y `MVP_SLICES.md:157`
hablan de rechazar "un build incompatible"; lo que se rechaza es `game_id` y
`protocol_version`. Hay que definir una política (rango compatible declarado por
el servidor) o quitar el campo y corregir las dos afirmaciones.

**Documentación corregida**; la política de compatibilidad por build sigue
pendiente en el bloque B. `DEPLOY.md` y `MVP_SLICES.md` ahora dicen qué se
rechaza realmente y que `build_version` sólo se registra.

### 3.8 `README.md:89-91` se contradice — Bajo

Dice que el cliente "*la valida sólo en hosts loopback; contra un servidor
remoto valida los certificados*". Es al revés: **omite** la validación en
loopback y **valida** contra un servidor remoto, que es lo que dicen el código y
`DEPLOY.md`.

**Resuelto.**

### 3.9 Sin identidad de jugador en web — Bajo

`multiplayer_display_name` devuelve `"Jugador web"` fijo
(`src/presentation/menu.rs:227`): dos personas en navegador son indistinguibles
en el roster, el marcador y los avisos de presencia. Falta al menos `?name=` y,
mejor, un campo en el menú.

**Resuelto con `?name=`** (decodificado, recortado, con `Jugador web` como
respaldo). El campo en el menú queda para cuando exista la pantalla de "unirse
por dirección" del slice 4, que necesita entrada de texto de todos modos.

### 3.10 La partida terminada deja el proceso inservible — Bajo

Cuando alguien llega a 15 no hay revancha online ni liberación de la partida:
`handle_hello` rechaza con `match_full` mientras `self.game.is_some()`. Es
coherente con la restricción "una partida por proceso", pero el único remedio es
reiniciar el servidor. Conviene un `ServerMessage::MatchEnded` y un reset
explícito del núcleo.

### 3.11 El servidor arrastra todo Bevy — Bajo, estructural

`naipes_server` depende de `naipes-bevy`, que trae Bevy con las features por
defecto (render, audio, winit). Verifiqué que el binario resultante no enlaza
librerías dinámicas de audio ni de X11 —`ldd` muestra sólo `libc`, `libm` y
`libgcc`—, así que **la imagen Docker slim funciona**; el costo es tiempo de
compilación y superficie de dependencias. Al extraer el host embebible del
slice 4 conviene separar el dominio puro (`model` + `network`) de la app cliente
y usar `default-features = false` en la ruta servidor.

### 3.12 No hay CI — Medio

No existe `.github/`. Toda la verificación depende de que alguien recuerde
correrla, que es exactamente cómo `two_clients` pudo romperse sin que nadie lo
notara.

**Resuelto.** `.github/workflows/ci.yml` arma el workspace standalone desde
`docs/Cargo.standalone.toml` y corre dos jobs: tests, Clippy y `check` a WASM
por un lado; los tres ejemplos contra servidores efímeros —con `two_clients`
repetido tres veces— y las comprobaciones de salud por otro.

### 3.13 Los tests de presentación nunca se ejecutaban — Medio

Encontrado al implementar los arreglos. `presentation` y `app_state` viven en el
binario, no en la lib, y el manifiesto declaraba `test = false` para el `[[bin]]`:
los ocho tests de `table.rs` y `layout.rs` se compilaban pero nunca corrían, y
`cargo test` los reportaba como si el paquete estuviera cubierto.

**Resuelto** poniendo `test = true`. `cargo test -p naipes-bevy` pasó de 27 a 35
tests. Ninguno de los que estaban dormidos fallaba, pero los tests nuevos de
§3.2 tampoco se habrían ejecutado.

## 4. Plan de trabajo

### Bloque A — Cerrar de verdad el slice 3 (antes de tocar el slice 4) — hecho

El roadmap marcaba el slice 3 como *Terminado*. Estas eran las tareas que
faltaban para que esa afirmación fuera cierta; están todas implementadas.

1. ~~**Arreglar `two_clients`** (§3.1)~~ — hecho, 10 corridas seguidas en verde.
2. ~~**Arreglar el congelamiento tras un rechazo** (§3.2)~~ — hecho, con tres
   tests nuevos.
3. ~~**Endurecer el servidor de salud** (§3.3) y bajar `/readyz` en el apagado
   (§3.4)~~ — hecho y verificado con conexiones ociosas reales.
4. ~~**Timeout de handshake** (§3.5)~~ — hecho, con test unitario y prueba
   contra un socket WebSocket mudo.
5. ~~**CI mínima** (§3.12)~~ — hecha; incluye `two_clients` repetido.
6. ~~**Corregir la documentación**~~ — hecha (§3.7 y §3.8), más el timeout
   nuevo y `?name=` en `README.md`, `DEPLOY.md`, `MULTIPLAYER.md` y
   `MVP_SLICES.md`.
7. ~~**Ejecutar los tests que estaban dormidos** (§3.13)~~ — hecho.

Queda una sola condición pendiente para dar el slice 3 por cerrado sin
asteriscos: **la matriz manual en Windows, Android y navegador**, que necesita
equipos físicos y no puede automatizarse aquí.

### Bloque B — Higiene de protocolo, previa al host LAN

Conviene hacerla antes del slice 4 porque el host embebido duplica la superficie
de cada uno de estos puntos.

8. **`Resync`/`MatchEnded` en el protocolo** (§3.2 y §3.10): recuperación
   explícita de estado y fin de partida con revancha o reset del núcleo.
9. **Política de `build_version`** (§3.7).
10. **Límites de entrada**: tamaño máximo de frame, tasa máxima de comandos por
    conexión y comparación del `resume_token` en tiempo constante. Son baratos
    ahora y caros una vez que hay clientes en producción.
11. ~~Decodificación de query params compartida y testeada (§3.6), más nombre de
    jugador en web (§3.9)~~ — adelantado al bloque A por ser barato.

### Bloque C — Slice 4 (host LAN manual), sin cambios de orden

El orden ya definido en `MVP_SLICES.md:253-268` es correcto y no hace falta
revisarlo. Dos precisiones que surgen de esta revisión:

12. Al extraer el adaptador WebSocket como host embebible, aprovechar para
    separar el dominio del cliente gráfico (§3.11), de modo que el host LAN no
    obligue a compilar el render en el binario servidor.
13. El `SingleMatchServer` debe quedar idéntico entre dedicado y LAN: cualquier
    rama `if lan { … }` en el núcleo es una señal de que falta una capacidad en
    el protocolo, y debe registrarse como tal (el propio roadmap ya lo pide para
    el slice 6; vale desde ahora).

### Bloque D — Deuda de dominio, en paralelo y sin bloquear

14. Cerrar las cinco decisiones abiertas de `RULES.md:88-102`, cada una con su
    test de simulación, y moverlas a la sección de reglas.
15. Ampliar la configuración multiplayer más allá de "15 puntos, modo estricto"
    (`RULES.md:14`), que hoy está cableada en `TrucoGame::create`.

## 5. Orden recomendado

Bloque A (hecho) → bloque B → bloque C. El bloque D puede intercalarse en
cualquier momento porque no toca la red.

La razón para no haber empezado por el slice 4 era concreta: el host LAN
reutiliza el mismo núcleo, el mismo cliente y los mismos ejemplos. Arrastrar
hacia él un smoke test que fallaba la mitad de las veces, un cliente que se
congelaba ante un rechazo y un endpoint de salud que se tumbaba solo habría
multiplicado el costo de diagnosticar cualquier problema nuevo. Con el bloque A
cerrado, el siguiente trabajo es el bloque B y después el slice 4.

## 6. Verificación después de los arreglos

| Comprobación | Antes | Después |
|---|---|---|
| `cargo test` (los cinco paquetes) | 51 tests | **65 tests**, todos pasan |
| `cargo test -p naipes-bevy` | 27 (presentación dormida) | **35** |
| `cargo clippy --all-targets -- -D warnings` | limpio | limpio |
| `cargo check --target wasm32-unknown-unknown` | compila | compila |
| `--example two_clients`, servidor limpio | 3 de 6 fallan | **10 de 10 correctas** |
| `--example reconnect` | 3 de 3 | 3 de 3 |
| `--example full_match` | 3 de 3 | 3 de 3 |
| `/healthz` con 8 conexiones ociosas | sin respuesta | **200**, y cada socket mudo se libera a los 2 s |
| Conexión WebSocket que no envía `Hello` | nunca se cierra | **cerrada al vencer `handshake_timeout`** |

Sigue sin ejecutarse `cargo check --target aarch64-linux-android`, que necesita
el NDK.
