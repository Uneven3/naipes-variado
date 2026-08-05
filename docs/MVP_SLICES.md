# Roadmap de MVP multiplayer

## Norte del proyecto

El objetivo no es construir un servidor exclusivo de Truco, sino una base
multiplayer reutilizable para juegos de Bevy. Truco 1v1 es la primera
integración real; Brisca con cuatro participantes será la prueba de que la
base no contiene supuestos ocultos de un juego o de dos asientos.

El resultado buscado se alcanza en tres hitos acumulativos:

1. **MVP remoto:** dos clientes compatibles completan una partida de Truco
   mediante un servidor dedicado y pueden recuperarse de una caída breve.
2. **MVP LAN:** un cliente nativo puede alojar la misma partida y otro puede
   encontrarla y jugar en la red local cuando el dedicado no está disponible.
3. **Servidor base v1:** una segunda integración conecta cuatro clientes sin
   introducir reglas del juego en los crates genéricos.

Cada hito conserva todo lo validado por el anterior.

## Restricciones aceptadas para v1

- Una sola partida activa por proceso.
- Entre dos y cuatro participantes, según el descriptor del juego.
- Clientes iniciales en Windows, Linux, Android y navegador/WASM.
- Servidor dedicado desplegado en Linux.
- Estado de partida únicamente en memoria.
- Los clientes de una partida usan un build compatible.
- El navegador puede ser cliente remoto, pero no abrir un servidor WebSocket.
- No habrá migración de host en el primer MVP LAN.

Quedan fuera por ahora las cuentas, matchmaking público, múltiples salas por
proceso, persistencia después de reiniciar el servidor, espectadores,
reemplazo por bots, voz, WebRTC y partidas con más de cuatro participantes.

## Qué significa “slice vertical”

Un slice entrega un recorrido demostrable de extremo a extremo. Si necesita
un cambio de protocolo, también incluye servidor, cliente, presentación,
logs, tests y documentación. No se considera terminado por tener sólo tipos o
una API sin un escenario ejecutable.

Todos los slices deben conservar estas condiciones:

- el servidor sigue siendo la única autoridad;
- una vista nunca revela información privada de otro asiento;
- los eventos operativos tienen una categoría de log estable;
- los errores esperables se muestran al jugador y no producen un panic;
- un error esperable devuelve el control al jugador; ninguna respuesta del
  servidor deja la mesa esperando indefinidamente;
- los tests nativos, Clippy y la compilación WASM continúan pasando;
- los smoke tests son repetibles: ninguno depende del orden en que el servidor
  asigna los asientos.

## Resumen

| Slice | Resultado jugable | Estado |
|---|---|---|
| 0. Base local portable | Truco completo contra IA con UI responsive | Terminado |
| 1. Truco dedicado 1v1 | Dos clientes juegan mediante un servidor local | Terminado |
| 2. Sesión recuperable | Una caída breve no destruye la partida | Terminado |
| 3. MVP remoto desplegable | La misma partida funciona en las cuatro plataformas cliente | Terminado |
| 4. Host LAN manual | Un cliente nativo aloja y otro entra por dirección | Siguiente |
| 5. Experiencia “cable” | Descubrimiento local y entrada simple entre dispositivos | Pendiente |
| 6. Servidor base v1 | Un segundo juego conecta cuatro clientes | Pendiente |

## Slice 0 — Base local portable

**Valor:** existe un juego completo que permite validar presentación y reglas
sin depender de la red.

Incluye reglas puras de Truco, IA, partidas a 15/30, modos estricto y con
mentira, mouse/touch, fuente embebida y layout basado en el viewport.

**Aceptación alcanzada:**

- una partida local puede comenzar, terminar y tener revancha;
- las reglas se prueban sin crear una ventana;
- la UI se adapta a vertical compacto, horizontal compacto y escritorio;
- el cliente compila en nativo y WASM.

## Slice 1 — Truco dedicado 1v1

**Valor:** dos personas con el mismo cliente pueden compartir una partida
autoritativa mediante un servidor dedicado de desarrollo.

Incluye handshake, asignación de asientos, roster, snapshots privados,
comandos con revisión, deduplicación, nombres de jugadores, logs por contexto
y aviso cuando el rival se retira o pierde la conexión.

**Aceptación alcanzada:**

- dos clientes reciben vistas distintas de la misma partida;
- una acción legal actualiza ambos clientes;
- la mano rival no cruza la red;
- una acción ilegal, duplicada o atrasada se rechaza;
- al desaparecer un cliente, el otro recibe el aviso y los comandos se
  pausan;
- el smoke test levanta dos conexiones reales, aplica una acción y fuerza una
  desconexión.

Este slice usa TLS autofirmado y configuración de desarrollo; todavía no es
un despliegue público.

## Slice 2 — Sesión recuperable

**Valor:** una pérdida breve de Wi-Fi, suspensión o cambio de red no obliga a
abandonar una partida en curso.

**Aceptación alcanzada:**

- heartbeat del cliente (Ping cada 5s, timeout de Pong 15s) con RTT logueado y
  un solo ping en vuelo;
- timeout de mensajes del servidor (20s) que cierra conexiones inactivas y
  libera sus transportes;
- reintento automático con backoff exponencial acotado (1s→30s), botón
  `Reintentar` y salida voluntaria que cancela el reintento;
- el token se conserva en memoria, recupera el mismo asiento y se rota tras
  una reanudación exitosa;
- reutilizar el token anterior (`resume_token_invalid`) o superar la ventana de
  reanudación (`resume_token_expired`) produce un rechazo controlado y
  accionable;
- la UI muestra `Reconectando · intento N…` con acciones `Reintentar` y `Menú`,
  y mantiene los comandos pausados hasta que todos los asientos están
  conectados;
- un smoke test automatizado (`naipes_server --example reconnect`) corta el
  transporte, reanuda la misma sesión, continúa jugando y valida ambos rechazos.

**Comportamiento documentado:** si la ventana de reanudación expira, el asiento
queda abandonado pero no se libera ni se reemplaza en este slice: la partida
permanece pausada para quien espera, que puede salir por `Menú`. La sustitución
por bots o la liberación del asiento se evalúan junto con el matchmaking fuera
del alcance actual.

El escenario completo existe como smoke test automatizado además de la prueba
manual.

## Slice 3 — MVP remoto desplegable

**Valor:** una persona puede abrir el juego desde cualquiera de las
plataformas iniciales y completar una partida contra otra usando un servidor
real.

**Aceptación alcanzada:**

- el servidor carga certificado y clave PEM desde `NAIPES_TLS_CERT`/`NAIPES_TLS_KEY`,
  sirve `ws://` en loopback con `NAIPES_TLS_PLAIN=1` para un proxy TLS, o genera
  la identidad autofirmada de desarrollo;
- el cliente valida certificados por defecto (WebPKI, también en Android), y
  sólo omite la validación en hosts loopback, con `NAIPES_TLS_INSECURE=1` o en
  URLs `ws://`;
- la URL del servidor se configura en Windows/Linux con `NAIPES_SERVER_URL`,
  en Android en build-time (`option_env!`), y en WASM con `?server=` o el mismo
  origen;
- el servidor expone `GET /healthz` y `GET /readyz` y cierra ordenadamente con
  `SIGINT`/`SIGTERM`;
- empaquetado documentado con Dockerfile, systemd y recetas Caddy/Let's
  Encrypt en `docs/DEPLOY.md`;
- `naipes_server --example full_match` juega una partida completa a 15 con una
  caída forzada y reanudación a mitad;
- un cliente de otro juego o de otra versión de protocolo se rechaza en el
  handshake (`incompatible_client`) y el cliente muestra la razón en la mesa
  (el `build_version` se registra pero todavía no decide compatibilidad);
- una conexión que no completa el handshake se cierra por `handshake_timeout`;
- un comando rechazado devuelve el control al jugador en lugar de congelar la
  mesa;
- los endpoints de salud resisten conexiones ociosas y `/readyz` baja a 503 al
  recibir la señal de apagado;
- los tres ejemplos, los tests, Clippy y la compilación WASM corren en CI
  (`.github/workflows/ci.yml`), con `two_clients` repetido para descartar la
  carrera de asientos.

**Pendiente de validación en dispositivo real:** la matriz manual de
Windows/Android/navegador (conexión, turno, reconexión, salida, layout, touch y
suspensión) requiere equipos físicos. La compilación Android sigue verificándose
a mano, porque necesita el NDK.

Al terminar este slice se puede etiquetar el **MVP remoto**.

## Slice 4 — Host LAN manual

**Valor:** si el servidor dedicado no responde, un jugador puede crear una
partida local y compartir una dirección con el otro.

Trabajo de extremo a extremo:

- extraer el adaptador WebSocket del binario `naipes_server` como host
  embebible y genérico;
- mantener el núcleo `SingleMatchServer<G>` idéntico para dedicado y LAN;
- agregar `Crear partida local` y `Unirse por dirección`;
- conectar el cliente host por loopback y los invitados por la red local;
- ofrecer el fallback local después de un error remoto, siempre mediante una
  decisión visible del jugador;
- definir confianza para la identidad efímera del host sin desactivar
  globalmente la validación TLS;
- manejar puerto ocupado, interfaz sin red y permisos de firewall;
- excluir el código servidor del build WASM.

**Criterio de aceptación:**

- un host nativo y un invitado en otro dispositivo completan una ronda;
- desconexión, privacidad, revisiones y logs se comportan igual que en el
  dedicado;
- escribir una IP/dirección sigue funcionando sin descubrimiento;
- si el host cierra, el invitado recibe una explicación y la partida termina
  limpiamente.

## Slice 5 — Experiencia local “cable”

**Valor:** dos dispositivos en la misma red pueden encontrarse y jugar sin
conocer direcciones ni configurar un servidor externo.

Trabajo de extremo a extremo:

- anunciar y descubrir partidas mediante DNS-SD/mDNS;
- mostrar nombre del host, juego, versión, ocupación y compatibilidad;
- conservar dirección manual como fallback;
- ofrecer QR para dispositivos donde descubrir la LAN esté bloqueado;
- solicitar y explicar permisos de red local en Android;
- resolver anuncios duplicados, expirados e incompatibles.

**Criterio de aceptación:**

- un dispositivo crea una partida y otro la descubre;
- entrar requiere como máximo elegir la partida y confirmar;
- funciona al menos entre Windows/Linux y Android en la misma red;
- una partida de otro juego o versión no aparece como compatible;
- perder el anuncio no interrumpe una sesión ya conectada.

Al terminar este slice se puede etiquetar el **MVP LAN**. WASM continúa como
cliente remoto hasta que exista un slice separado de WebRTC.

## Slice 6 — Servidor base v1 con cuatro jugadores

**Valor:** otro juego Bevy reutiliza la infraestructura y demuestra que
Truco no definió accidentalmente el protocolo.

La integración objetivo es Brisca con cuatro participantes. Si su dominio aún
no está listo, un juego de referencia mínimo puede desbloquear el test de
infraestructura, pero no reemplaza la aceptación final con un juego real.

Trabajo de extremo a extremo:

- documentar una plantilla para `Command`, `View` y `AuthoritativeGame`;
- conectar cuatro clientes reales y publicar roster/asientos;
- mantener equipos, turnos y reglas dentro del adaptador del juego;
- probar desconexión y reanudación de cualquiera de los cuatro asientos;
- verificar que dedicado, host LAN y logs no requieran ramas específicas de
  Truco;
- registrar cualquier capacidad genérica faltante como cambio de protocolo,
  no como excepción del juego.

**Criterio de aceptación:**

- Brisca inicia con cuatro clientes y procesa un turno completo;
- cada cliente recibe únicamente su vista privada;
- un cliente puede reconectarse sin cambiar de asiento;
- integrar el juego no exige copiar el servidor ni el cliente de transporte;
- los crates genéricos no importan tipos de Truco ni Brisca.

Al terminar este slice se puede etiquetar el **servidor base v1**. El soporte
para más de cuatro jugadores, necesario para algunas variantes de Escoba, se
evalúa después con mediciones y un caso real.

## Próximo bloque de trabajo

El próximo bloque debe ser el Slice 4 (host LAN manual) y conviene
implementarlo en este orden:

1. extraer el adaptador WebSocket del binario `naipes_server` como host
   embebible y genérico;
2. mantener el núcleo `SingleMatchServer<G>` idéntico para dedicado y LAN;
3. agregar `Crear partida local` y `Unirse por dirección`;
4. conectar el cliente host por loopback y los invitados por la red local;
5. ofrecer el fallback local después de un error remoto, siempre mediante una
   decisión visible del jugador;
6. definir confianza para la identidad efímera del host sin desactivar
   globalmente la validación TLS;
7. manejar puerto ocupado, interfaz sin red y permisos de firewall;
8. excluir el código servidor del build WASM.

No conviene comenzar mDNS, múltiples partidas o Brisca antes de que el host
embebido y el unirse por dirección sean repetibles: todos ellos multiplicarían
el costo de una sesión que todavía no puede alojarse desde un cliente nativo.
