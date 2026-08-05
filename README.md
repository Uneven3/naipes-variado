# Naipes Bevy — Truco Argentino

Port a Rust + Bevy 0.19 del juego de Truco Argentino ubicado originalmente en
`fbeltran/phaser-1`. Incluye partidas locales contra la IA y un primer modo
multiplayer 1v1 con servidor autoritativo.

## Requisitos

- Rust estable 1.97 o posterior, instalado mediante
  [rustup](https://rustup.rs/).
- Las dependencias nativas que Bevy requiere para la plataforma; consultar la
  [guía oficial de configuración de Bevy](https://bevy.org/learn/quick-start/getting-started/setup/).

## Clonar como proyecto independiente

Los manifiestos de este repositorio heredan versiones y dependencias de un
workspace de Cargo. En el monorepo de desarrollo, dicho workspace es
`uneven/Cargo.toml`. Para compilar un clon independiente sin modificar los
archivos versionados, creá un workspace contenedor y copiá el manifiesto
incluido:

```bash
mkdir naipes-standalone
cd naipes-standalone
git clone git@github.com:Uneven3/naipes-variado.git naipes-bevy
cp naipes-bevy/docs/Cargo.standalone.toml Cargo.toml
cd naipes-bevy
cargo run
```

También podés clonar por HTTPS reemplazando la URL por
`https://github.com/Uneven3/naipes-variado.git`.

El `Cargo.toml` copiado queda fuera del repositorio. No agregues una sección
`[workspace]` al manifiesto raíz de `naipes-bevy`: eso impediría que este
proyecto siga siendo miembro del workspace compartido en la máquina de
desarrollo.

## Ejecutar

```bash
cargo run
```

El juego se controla con mouse o touch:

- elegí una carta para tirarla;
- usá los botones de la parte inferior para cantar o responder;
- `Esc` vuelve al menú.

La interfaz se adapta al tamaño y orientación de la ventana. Usa Roboto
Regular incluida en `assets/fonts/`, por lo que los acentos, signos y nombres
de jugadores no dependen de una fuente del sistema.

Se puede jugar a 15 o 30 puntos contra una IA básica, en modo estricto o con
mentira. En el segundo modo es posible ocultar una flor para jugar el envido y
pedir que el rival muestre la mano si se sospecha una flor no declarada.

### Modos

- **Estricto:** la simulación conoce las manos, obliga a cantar la flor antes
  de jugar y no permite que quien la tiene inicie un envido.
- **Con mentira:** se puede ocultar una flor, jugar el envido y continuar. El
  rival puede pedir que se muestre la mano y el reclamo también puede ser
  falso.

El envido se puede iniciar durante toda la primera baza. Si la persona ya
tiró y la IA está esperando para jugar, los botones de envido siguen
disponibles para interrumpir esa espera.

### Multiplayer 1v1

El primer vertical slice online usa un servidor autoritativo para una sola
partida a 15, en modo estricto.

Arrancá el servidor:

```bash
cargo run -p naipes_server
```

Después abrí dos clientes y elegí `Online 1v1 · A 15` en ambos:

```bash
NAIPES_PLAYER_NAME=Alice cargo run -p naipes-bevy
NAIPES_PLAYER_NAME=Bob cargo run -p naipes-bevy
```

El cliente nativo usa por defecto `wss://127.0.0.1:25570`. Omite la validación
del certificado sólo contra hosts loopback, que sirven la identidad
autofirmada de desarrollo; contra cualquier servidor remoto valida la cadena.
En navegador, la URL se toma de `?server=wss://…`, del mismo origen, o del
fallback de desarrollo, y `?name=` elige el nombre de jugador. El despliegue
(certificados, Caddy, systemd, Docker y WASM) está en
[Despliegue](docs/DEPLOY.md).

Los logs multiplayer arrancan en perfil `normal` y se filtran por contexto:

```bash
UNEVEN_MP_LOG=session,command cargo run -p naipes_server
UNEVEN_MP_LOG=wire cargo run -p naipes-bevy
```

El servidor cierra las conexiones que dejan de enviar mensajes, descarta las
que nunca completan el handshake y reserva el asiento de quien se cae para que
pueda reconectarse y continuar. Los tres timeouts se configuran por entorno:

```bash
NAIPES_RESUME_TIMEOUT_SECS=60 NAIPES_MESSAGE_TIMEOUT_SECS=20 \
    NAIPES_HANDSHAKE_TIMEOUT_SECS=10 cargo run -p naipes_server
```

El cliente reintenta solo con backoff acotado, muestra `Reconectando · intento
N…` con botones `Reintentar` y `Menú`, y rota su token al reanudar. El escenario
completo de caída y reingreso se comprueba con:

```bash
NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server
cargo run -p naipes_server --example reconnect
```

Una partida completa a 15 con caída forzada y reanudación a mitad se juega con:

```bash
NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server
cargo run -p naipes_server --example full_match
```

Perfiles, categorías, campos y configuración para WASM están documentados en
[Multiplayer](docs/MULTIPLAYER.md#debug-y-logs).

El estado del MVP y los próximos incrementos —host LAN, descubrimiento local y
validación con cuatro jugadores— están en
[Roadmap de MVP multiplayer](docs/MVP_SLICES.md).

## Verificación

```bash
cargo test -p naipes-bevy -p uneven_multiplayer_protocol \
  -p uneven_multiplayer_server -p uneven_multiplayer_bevy -p naipes_server
cargo clippy -p naipes-bevy -p uneven_multiplayer_protocol \
  -p uneven_multiplayer_server -p uneven_multiplayer_bevy -p naipes_server \
  --all-targets -- -D warnings
cargo check -p naipes-bevy --target wasm32-unknown-unknown
# Android (requiere el NDK y su toolchain en CC_aarch64_linux_android/AR_...):
cargo check -p naipes-bevy --target aarch64-linux-android
```

Documentación:

- [Reglas implementadas y decisiones pendientes](docs/RULES.md)
- [Arquitectura](docs/ARCHITECTURE.md)
- [Multiplayer](docs/MULTIPLAYER.md)
- [Despliegue del MVP remoto](docs/DEPLOY.md)
- [Slices verticales del MVP](docs/MVP_SLICES.md)
- [Revisión del MVP remoto y plan de mejora](docs/REVISION_Y_PLAN.md)

## Licencia

El código se distribuye bajo la
[GNU General Public License v3.0 o posterior](LICENSE). La fuente Roboto
incluida en `assets/fonts/` conserva su propia licencia Apache 2.0.
