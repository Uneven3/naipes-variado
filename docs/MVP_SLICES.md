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
- los tests nativos, Clippy y la compilación WASM continúan pasando.

## Resumen

| Slice | Resultado jugable | Estado |
|---|---|---|
| 0. Base local portable | Truco completo contra IA con UI responsive | Terminado |
| 1. Truco dedicado 1v1 | Dos clientes juegan mediante un servidor local | Terminado |
| 2. Sesión recuperable | Una caída breve no destruye la partida | Siguiente |
| 3. MVP remoto desplegable | La misma partida funciona en las cuatro plataformas cliente | Pendiente |
| 4. Host LAN manual | Un cliente nativo aloja y otro entra por dirección | Pendiente |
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

Trabajo de extremo a extremo:

- enviar `Ping` periódicos y exigir `Pong` dentro de un timeout;
- distinguir transporte lento, caída inesperada y salida voluntaria;
- reintentar automáticamente con backoff acotado;
- conservar el token en memoria, recuperar el mismo asiento y rotar el token
  después de una reanudación exitosa;
- rechazar explícitamente builds incompatibles;
- mostrar en UI `Reconectando`, número de intento, `Reintentar` y `Salir`;
- mantener pausados los comandos hasta que todos los asientos estén
  conectados;
- agregar métricas/logs de intento, latencia, timeout y reanudación sin
  registrar el token.

**Criterio de aceptación:**

1. dos clientes comienzan una partida y aplican al menos una acción;
2. se corta por la fuerza el transporte de uno;
3. el otro cliente ve que la partida está pausada;
4. el cliente caído vuelve con el mismo jugador, asiento y revisión;
5. ambos continúan aplicando acciones;
6. reutilizar el token anterior o exceder el timeout produce un rechazo
   controlado.

El escenario completo debe existir como smoke test automatizado además de la
prueba manual.

## Slice 3 — MVP remoto desplegable

**Valor:** una persona puede abrir el juego desde cualquiera de las
plataformas iniciales y completar una partida contra otra usando un servidor
real.

Trabajo de extremo a extremo:

- cargar certificado y clave desde archivos o secretos;
- limitar la omisión de validación TLS a builds explícitos de desarrollo;
- configurar la URL del servidor en Windows, Linux, Android y WASM;
- exponer health/readiness y cerrar el proceso ordenadamente;
- documentar empaquetado, variables y procedimiento de despliegue;
- ejecutar una partida completa automatizada, no sólo una acción;
- verificar layout, touch, suspensión y reconexión en la matriz de
  plataformas.

**Criterio de aceptación:**

- servidor Linux publicado con certificado confiable;
- dos clientes completan una partida a 15;
- Windows, Linux, Android y navegador pasan conexión, turno, reconexión y
  salida;
- un build incompatible muestra una explicación accionable;
- los logs permiten reconstruir el ciclo de la partida sin revelar manos.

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

El próximo bloque debe ser el Slice 2 y conviene implementarlo en este orden:

1. política de heartbeat y timeouts con tests del núcleo;
2. estado de reconexión y backoff en el cliente Bevy;
3. reanudación segura y rotación de token en el servidor;
4. estados y acciones de recuperación en la UI de Truco;
5. smoke test real de caída, reingreso y continuación;
6. documentación operativa y revisión de logs.

No conviene comenzar mDNS, múltiples partidas o Brisca antes de que este
escenario sea repetible: todos ellos multiplicarían el costo de una sesión
que todavía no puede recuperarse sola.
