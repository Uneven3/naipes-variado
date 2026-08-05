# Despliegue del MVP remoto

Este documento describe cómo publicar el servidor dedicado de Truco y conectar
los clientes de Windows, Linux, Android y navegador/WASM.

## Topologías soportadas

- **Proxy TLS (recomendada):** un proxy (Caddy o nginx) termina HTTPS/WSS con
  certificados de Let's Encrypt y reenvía `wss://` al servidor en `ws://` por
  loopback. El servidor no administra certificados y la renovación es
  automática.
- **TLS directo:** el servidor termina TLS cargando certificado y clave desde
  archivos. Se usa cuando no se quiere un proxy o el proveedor de hosting no
  ofrece uno.

## Variables de entorno

### Servidor (`naipes_server`)

| Variable | Default | Descripción |
|---|---|---|
| `NAIPES_SERVER_PORT` | `25570` | Puerto del listener WebSocket. |
| `NAIPES_TLS_CERT` | — | Ruta a un certificado PEM (cadena). Con `NAIPES_TLS_KEY` activa TLS directo. |
| `NAIPES_TLS_KEY` | — | Ruta a la clave privada PEM (PKCS#8/PKCS#1/SEC1). |
| `NAIPES_TLS_PLAIN` | — | `1`/`true`/`yes` sirve WebSocket sin cifrar (loopback tras proxy). |
| `NAIPES_HEALTH_PORT` | `25571` | Puerto del endpoint HTTP de salud. |
| `NAIPES_MESSAGE_TIMEOUT_SECS` | `20` | Cierra conexiones que no envían mensajes (pings lo evitan). |
| `NAIPES_HANDSHAKE_TIMEOUT_SECS` | `10` | Cierra conexiones que no envían su `Hello`. |
| `NAIPES_RESUME_TIMEOUT_SECS` | `60` | Ventana de reanudación de un asiento caído. |

Si no se configuran certificados ni `NAIPES_TLS_PLAIN`, el servidor genera una
identidad autofirmada de desarrollo. Con `NAIPES_TLS_CERT` o `NAIPES_TLS_KEY`
pero no ambos, el arranque falla con un error claro.

### Cliente (aplicación)

| Variable | Default | Descripción |
|---|---|---|
| `NAIPES_SERVER_URL` | `wss://127.0.0.1:25570` | URL del servidor en Windows/Linux (en Android se fija en build-time). |
| `NAIPES_TLS_INSECURE` | — | `1`/`true`/`yes` omite la validación de certificados (solo desarrollo). |
| `NAIPES_PLAYER_NAME` | `Jugador` | Nombre de jugador en escritorio. |

En navegador la URL se toma de `?server=wss://…`, y si falta, se usa el
mismo origen (`https://` → `wss://<host>`). El default `wss://localhost:25570`
queda para desarrollo local. El nombre de jugador se elige con `?name=…`; sin
él, el cliente web se llama `Jugador web`. Ambos parámetros se decodifican, de
modo que un enlace compartido con `?server=wss%3A%2F%2F…` funciona.

### Validación TLS del cliente

- URL `ws://` → sin cifrado.
- Host loopback (`localhost`, `127.0.0.1`, `[::1]`) → sin validación de
  certificado (server autofirmado de desarrollo).
- Cualquier otra URL → validación contra las raíces WebPKI (funciona en
  Windows, Linux y Android; el store nativo de Android está vacío).
- `NAIPES_TLS_INSECURE=1` fuerza la omisión en cualquier host.

## Receta 1 — Caddy con auto-HTTPS (recomendada)

`naipes_server` en `ws://127.0.0.1:25570`:

```bash
NAIPES_TLS_PLAIN=1 cargo run --release -p naipes_server
```

Caddyfile:

```caddyfile
truco.ejemplo.com {
    reverse_proxy 127.0.0.1:25570
}
```

Caddy termina `wss://` (HTTPS con renovación automática) y reenvía al
WebSocket en loopback. El cliente se conecta a `wss://truco.ejemplo.com` y el
hosting WASM puede servirse del mismo Caddy para que el mismo origen sea
válido sin configuración adicional.

## Receta 2 — TLS directo con Let's Encrypt

1. Obtener certificado: `sudo certbot certonly --standalone -d truco.ejemplo.com`
2. Instalar un renew hook que haga `systemctl reload naipes-server` tras
   renovar.
3. Arrancar con los archivos PEM:

```bash
NAIPES_TLS_CERT=/etc/letsencrypt/live/truco.ejemplo.com/fullchain.pem \
NAIPES_TLS_KEY=/etc/letsencrypt/live/truco.ejemplo.com/privkey.pem \
cargo run --release -p naipes_server
```

El cliente nativo valida contra las raíces públicas y el navegador valida la
cadena de Let's Encrypt sin configuración.

## Servicio systemd

```ini
[Unit]
Description=Truco multiplayer server
After=network-online.target
Wants=network-online.target

[Service]
User=truco
ExecStart=/usr/local/bin/naipes_server
Restart=on-failure
Environment=NAIPES_SERVER_PORT=25570
Environment=NAIPES_HEALTH_PORT=25571
Environment=NAIPES_RESUME_TIMEOUT_SECS=60
Environment=NAIPES_HANDSHAKE_TIMEOUT_SECS=10
# Con TLS directo en lugar de proxy:
# Environment=NAIPES_TLS_CERT=/etc/letsencrypt/live/truco.ejemplo.com/fullchain.pem
# Environment=NAIPES_TLS_KEY=/etc/letsencrypt/live/truco.ejemplo.com/privkey.pem
# Para loopback tras proxy:
# Environment=NAIPES_TLS_PLAIN=1

[Install]
WantedBy=multi-user.target
```

El proceso maneja `SIGINT` y `SIGTERM` con cierre ordenado (exit 0).

## Docker

```bash
docker build -t naipes-server .
docker run -d --name truco --restart unless-stopped \
    -p 25570:25570 -p 25571:25571 \
    -e NAIPES_TLS_PLAIN=1 \
    naipes-server
```

El HEALTHCHECK consulta `http://127.0.0.1:25571/readyz` (200 cuando el
listener WebSocket ya está bindeado). Para TLS directo, montar los certificados
y usar `NAIPES_TLS_CERT`/`NAIPES_TLS_KEY` (recordar quitar `NAIPES_TLS_PLAIN`).

## Endpoints de salud

| Ruta | Respuesta | Significado |
|---|---|---|
| `GET /healthz` | `200` | El proceso está vivo. |
| `GET /readyz` | `200` / `503` | Listo para aceptar cuando el listener WebSocket está bindeado. Vuelve a `503` al recibir `SIGINT`/`SIGTERM`, antes de que el proceso salga. |

Cada petición de salud se atiende en su propio hilo, con deadline de lectura y
escritura de 2 segundos y un máximo de 32 peticiones concurrentes: una conexión
ociosa no puede impedir que el orquestador lea el estado y reinicie un proceso
sano.

## Hosting del cliente WASM

Servir `naipes-bevy` compilado a WASM desde cualquier sitio estático HTTPS.
La URL del servidor se toma de:

1. `?server=wss://truco.ejemplo.com` (recomendado para probar variantes);
2. mismo origen (`https://<host>` → `wss://<host>`);
3. fallback de desarrollo `wss://localhost:25570`.

Con el mismo Caddy sirviendo la app y el proxy de WebSocket, `wss://<host>`
apunta al servidor sin configuración adicional.

## Verificación de despliegue

```bash
# Salud
curl -fsS http://<host>:25571/healthz   # ok
curl -fsS http://<host>:25571/readyz    # ready

# Recorrido automatizado (local): partida completa a 15 con caída forzada
NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 \
    cargo run --release -p naipes_server &
NAIPES_SERVER_URL=wss://<host> cargo run --release -p naipes_server --example full_match
```

Un cliente de otro juego o de otra versión de protocolo se rechaza en el
handshake con `incompatible_client` y el cliente muestra la razón en la mesa.
El `build_version` del `Hello` se registra en los logs pero todavía no decide
compatibilidad: mantener el mismo build entre clientes sigue siendo una
convención operativa.
