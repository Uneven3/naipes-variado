use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use aeronet::io::{Session, connection::LocalAddr, server::Server};
use aeronet_websocket::server::{Identity, ServerConfig, WebSocketServer, WebSocketServerPlugin};
use bevy::prelude::*;
use naipes_bevy::{
    model::Accion,
    network::{TrucoGame, TrucoView},
};
use uneven_multiplayer_bevy::logging::{LogRole, multiplayer_log_plugin};
use uneven_multiplayer_protocol::{
    ClientMessage, ConnectionId, ServerMessage, decode, encode, log_target,
};
use uneven_multiplayer_server::{Delivery, MatchPolicy, SingleMatchServer};

const DEFAULT_PORT: u16 = 25_570;
const DEFAULT_HEALTH_PORT: u16 = 25_571;
const DEFAULT_MESSAGE_TIMEOUT_SECS: u64 = 20;
const DEFAULT_HANDSHAKE_TIMEOUT_SECS: u64 = 10;
const DEFAULT_RESUME_TIMEOUT_SECS: u64 = 60;
/// Read/write deadline for a single health request.
const HEALTH_IO_TIMEOUT: Duration = Duration::from_secs(2);
/// Concurrent health requests served before new ones are refused.
const MAX_HEALTH_REQUESTS_IN_FLIGHT: usize = 32;

#[derive(Component, Debug, Clone, Copy)]
struct NetworkPeer(ConnectionId);

#[derive(Resource)]
struct ServerRuntime {
    core: SingleMatchServer<TrucoGame>,
    next_connection_id: u64,
    entities: HashMap<ConnectionId, Entity>,
}

impl Default for ServerRuntime {
    fn default() -> Self {
        let policy = MatchPolicy {
            message_timeout: Duration::from_secs(env_u64(
                "NAIPES_MESSAGE_TIMEOUT_SECS",
                DEFAULT_MESSAGE_TIMEOUT_SECS,
            )),
            handshake_timeout: Duration::from_secs(env_u64(
                "NAIPES_HANDSHAKE_TIMEOUT_SECS",
                DEFAULT_HANDSHAKE_TIMEOUT_SECS,
            )),
            resume_timeout: Duration::from_secs(env_u64(
                "NAIPES_RESUME_TIMEOUT_SECS",
                DEFAULT_RESUME_TIMEOUT_SECS,
            )),
        };
        Self {
            core: SingleMatchServer::with_policy(policy),
            next_connection_id: 1,
            entities: HashMap::new(),
        }
    }
}

/// Set to true once the WebSocket listener is bound and accepting connections.
#[derive(Resource)]
struct Readiness(Arc<AtomicBool>);

/// Set by the SIGTERM handler to request a graceful shutdown.
#[derive(Resource)]
struct TerminationSignal(Arc<AtomicBool>);

fn env_u64(name: &str, fallback: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(fallback)
}

fn env_true(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "yes"))
}

/// How the server exposes its WebSocket transport.
enum TlsMode {
    Plain,
    Files(Identity),
    SelfSigned(Identity),
}

fn main() -> AppExit {
    let readiness = Arc::new(AtomicBool::new(false));
    let terminate = Arc::new(AtomicBool::new(false));
    install_signal_handlers(&terminate);
    start_health_server(readiness.clone());
    App::new()
        .add_plugins((
            MinimalPlugins,
            multiplayer_log_plugin(LogRole::Server),
            WebSocketServerPlugin,
        ))
        .insert_resource(Readiness(readiness))
        .insert_resource(TerminationSignal(terminate))
        .init_resource::<ServerRuntime>()
        .add_systems(Startup, open_server)
        .add_systems(Update, (register_clients, exchange_messages).chain())
        .add_systems(Update, watch_termination_signal)
        .add_observer(log_server_opened)
        .run()
}

/// Routes `SIGINT` and `SIGTERM` into the same graceful-shutdown flag.
///
/// A second signal aborts immediately, which keeps `Ctrl+C` twice as the way
/// out if the Bevy loop ever stops running. Both signals share one path so the
/// readiness flag is always lowered before the process exits.
fn install_signal_handlers(terminate: &Arc<AtomicBool>) {
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        // Registered first so it only fires once the flag is already set.
        if let Err(error) =
            signal_hook::flag::register_conditional_shutdown(signal, 1, terminate.clone())
        {
            warn!(
                target: log_target::SERVER,
                signal,
                reason = %error,
                "cannot install the forced-shutdown handler"
            );
        }
        if let Err(error) = signal_hook::flag::register(signal, terminate.clone()) {
            warn!(
                target: log_target::SERVER,
                signal,
                reason = %error,
                "cannot install the graceful-shutdown handler; stops will not be graceful"
            );
        }
    }
}

fn open_server(mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let port = std::env::var("NAIPES_SERVER_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let (config, tls) = match tls_setup() {
        Ok(TlsMode::Plain) => (
            ServerConfig::builder()
                .with_bind_default(port)
                .with_no_encryption(),
            "plain",
        ),
        Ok(TlsMode::Files(identity)) => (
            ServerConfig::builder()
                .with_bind_default(port)
                .with_identity(identity),
            "certificate_files",
        ),
        Ok(TlsMode::SelfSigned(identity)) => (
            ServerConfig::builder()
                .with_bind_default(port)
                .with_identity(identity),
            "self_signed_development",
        ),
        Err(reason) => {
            error!(
                target: log_target::SERVER,
                port,
                reason = %reason,
                "cannot open multiplayer listener with TLS"
            );
            exit.write(AppExit::from_code(1));
            return;
        }
    };
    info!(
        target: log_target::SERVER,
        port,
        tls,
        "opening multiplayer listener"
    );
    commands.spawn_empty().queue(WebSocketServer::open(config));
}

fn tls_setup() -> Result<TlsMode, String> {
    if env_true("NAIPES_TLS_PLAIN") {
        return Ok(TlsMode::Plain);
    }
    match (
        std::env::var("NAIPES_TLS_CERT"),
        std::env::var("NAIPES_TLS_KEY"),
    ) {
        (Ok(cert_path), Ok(key_path)) => Ok(TlsMode::Files(load_identity_from_files(
            &cert_path, &key_path,
        )?)),
        (Ok(_), Err(_)) => Err("NAIPES_TLS_CERT is set but NAIPES_TLS_KEY is missing".to_owned()),
        (Err(_), Ok(_)) => Err("NAIPES_TLS_KEY is set but NAIPES_TLS_CERT is missing".to_owned()),
        (Err(_), Err(_)) => Identity::self_signed(["localhost", "127.0.0.1", "::1"])
            .map(TlsMode::SelfSigned)
            .map_err(|_| "cannot generate a development self-signed identity".to_owned()),
    }
}

fn load_identity_from_files(cert_path: &str, key_path: &str) -> Result<Identity, String> {
    let cert_file = File::open(cert_path)
        .map_err(|error| format!("cannot open certificate {cert_path}: {error}"))?;
    let mut cert_reader = BufReader::new(cert_file);
    let cert_chain: Vec<_> = rustls_pemfile::certs(&mut cert_reader)
        .collect::<Result<_, _>>()
        .map_err(|error| format!("cannot parse certificate {cert_path}: {error}"))?;
    if cert_chain.is_empty() {
        return Err(format!("no certificates found in {cert_path}"));
    }
    let key_file = File::open(key_path)
        .map_err(|error| format!("cannot open private key {key_path}: {error}"))?;
    let mut key_reader = BufReader::new(key_file);
    let key = rustls_pemfile::private_key(&mut key_reader)
        .map_err(|error| format!("cannot parse private key {key_path}: {error}"))?
        .ok_or_else(|| format!("no private key found in {key_path}"))?;
    Ok(Identity::new(cert_chain, key))
}

/// Serves the health endpoints, one thread per request.
///
/// Every socket gets read and write deadlines and the number of concurrent
/// requests is capped: a client that opens a connection and never speaks must
/// not be able to stop an orchestrator from reading `/healthz`, because that
/// would restart a perfectly healthy process and destroy the in-memory match.
fn start_health_server(readiness: Arc<AtomicBool>) {
    let port = std::env::var("NAIPES_HEALTH_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_HEALTH_PORT);
    std::thread::spawn(move || {
        let listener = match std::net::TcpListener::bind(("0.0.0.0", port)) {
            Ok(listener) => listener,
            Err(error) => {
                warn!(
                    target: log_target::SERVER,
                    port,
                    reason = %error,
                    "health listener failed to bind"
                );
                return;
            }
        };
        info!(
            target: log_target::SERVER,
            port,
            "health listener ready"
        );
        let in_flight = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            if in_flight.load(Ordering::Relaxed) >= MAX_HEALTH_REQUESTS_IN_FLIGHT {
                warn!(
                    target: log_target::SERVER,
                    port,
                    in_flight = in_flight.load(Ordering::Relaxed),
                    "health request refused; too many concurrent connections"
                );
                continue;
            }
            in_flight.fetch_add(1, Ordering::Relaxed);
            let readiness = readiness.clone();
            let request_slot = in_flight.clone();
            let spawned = std::thread::Builder::new()
                .name("naipes-health".to_owned())
                .spawn(move || {
                    handle_health_request(&mut stream, readiness.load(Ordering::Relaxed));
                    request_slot.fetch_sub(1, Ordering::Relaxed);
                });
            if spawned.is_err() {
                in_flight.fetch_sub(1, Ordering::Relaxed);
                warn!(
                    target: log_target::SERVER,
                    port,
                    "cannot spawn a thread for a health request"
                );
            }
        }
    });
}

fn handle_health_request(stream: &mut std::net::TcpStream, ready: bool) {
    if stream.set_read_timeout(Some(HEALTH_IO_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(HEALTH_IO_TIMEOUT)).is_err()
    {
        return;
    }
    let mut buffer = [0u8; 4096];
    let Ok(count) = stream.read(&mut buffer) else {
        return;
    };
    if count == 0 {
        return;
    }
    let request = String::from_utf8_lossy(&buffer[..count]);
    let (status, body) = if request.starts_with("GET /healthz ") {
        ("200 OK", "ok")
    } else if request.starts_with("GET /readyz ") && ready {
        ("200 OK", "ready")
    } else if request.starts_with("GET /readyz ") {
        ("503 Service Unavailable", "not ready")
    } else {
        ("404 Not Found", "not found")
    };
    let _ = write!(
        *stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Turns a signal into a graceful exit.
///
/// Readiness drops first so a load balancer or an orchestrator stops sending
/// new connections while the process is on its way out; `/healthz` keeps
/// answering until the listener actually closes.
fn watch_termination_signal(
    signal: Res<TerminationSignal>,
    readiness: Res<Readiness>,
    mut exit: MessageWriter<AppExit>,
) {
    if signal.0.load(Ordering::Relaxed) {
        readiness.0.store(false, Ordering::Relaxed);
        info!(
            target: log_target::SERVER,
            reason = "signal",
            "shutting down gracefully"
        );
        exit.write(AppExit::Success);
    }
}

fn log_server_opened(
    trigger: On<Add, Server>,
    servers: Query<&LocalAddr>,
    readiness: Res<Readiness>,
) {
    let entity = trigger.event_target();
    match servers.get(entity) {
        Ok(address) => {
            readiness.0.store(true, Ordering::Relaxed);
            info!(
                target: log_target::SERVER,
                address = %**address,
                "multiplayer listener ready"
            );
        }
        Err(error) => warn!(
            target: log_target::SERVER,
            reason = %error,
            "listener opened without a readable local address"
        ),
    }
}

fn register_clients(
    mut commands: Commands,
    new_clients: Query<Entity, (Added<Session>, With<ChildOf>)>,
    mut runtime: ResMut<ServerRuntime>,
) {
    for entity in &new_clients {
        let connection = ConnectionId(runtime.next_connection_id);
        runtime.next_connection_id = runtime.next_connection_id.saturating_add(1);
        runtime.entities.insert(connection, entity);
        runtime.core.accept(connection);
        commands.entity(entity).insert(NetworkPeer(connection));
        info!(
            target: log_target::SESSION,
            connection_id = connection.0,
            entity = ?entity,
            "transport connection accepted"
        );
    }
}

fn exchange_messages(
    mut commands: Commands,
    mut runtime: ResMut<ServerRuntime>,
    mut clients: Query<(Entity, &NetworkPeer, &mut Session), With<ChildOf>>,
) {
    let active_entities: HashSet<_> = clients.iter().map(|(entity, _, _)| entity).collect();
    let mut deliveries = Vec::new();

    let outcome = runtime.core.tick(Instant::now());
    deliveries.extend(outcome.deliveries);
    for connection in outcome.dropped {
        if let Some(entity) = runtime.entities.remove(&connection) {
            commands.entity(entity).despawn();
            info!(
                target: log_target::SESSION,
                connection_id = connection.0,
                "transport released for heartbeat timeout"
            );
        }
    }

    let disconnected: Vec<_> = runtime
        .entities
        .iter()
        .filter_map(|(connection, entity)| {
            (!active_entities.contains(entity)).then_some(*connection)
        })
        .collect();

    for connection in disconnected {
        runtime.entities.remove(&connection);
        deliveries.extend(runtime.core.disconnect(connection));
        info!(
            target: log_target::SESSION,
            connection_id = connection.0,
            "transport connection closed"
        );
    }

    let mut incoming = Vec::new();
    for (_, peer, mut session) in &mut clients {
        for packet in session.recv.drain(..) {
            trace!(
                target: log_target::WIRE,
                direction = "client_to_server",
                connection_id = peer.0.0,
                bytes = packet.payload.len(),
                "received frame"
            );
            incoming.push((peer.0, packet.payload));
        }
    }

    for (connection, payload) in incoming {
        match decode::<ClientMessage<Accion>>(&payload) {
            Ok(message) => {
                trace!(
                    target: log_target::WIRE,
                    direction = "client_to_server",
                    connection_id = connection.0,
                    message_kind = message.kind(),
                    bytes = payload.len(),
                    "decoded frame"
                );
                deliveries.extend(runtime.core.handle(connection, message));
            }
            Err(error) => {
                warn!(
                    target: log_target::WIRE,
                    direction = "client_to_server",
                    connection_id = connection.0,
                    bytes = payload.len(),
                    reason = %error,
                    "invalid client frame"
                );
                deliveries.push(Delivery {
                    recipient: connection,
                    message: ServerMessage::<TrucoView>::Rejected {
                        command_id: None,
                        code: "invalid_message".to_owned(),
                        message: format!("Cannot decode client message: {error}"),
                        current_revision: runtime.core.revision(),
                    },
                });
            }
        }
    }

    send_deliveries(&runtime.entities, &mut clients, deliveries);
}

fn send_deliveries(
    entities: &HashMap<ConnectionId, Entity>,
    clients: &mut Query<(Entity, &NetworkPeer, &mut Session), With<ChildOf>>,
    deliveries: Vec<Delivery<TrucoView>>,
) {
    for delivery in deliveries {
        let message_kind = delivery.message.kind();
        let Some(entity) = entities.get(&delivery.recipient).copied() else {
            debug!(
                target: log_target::WIRE,
                direction = "server_to_client",
                connection_id = delivery.recipient.0,
                message_kind,
                "delivery dropped because connection is gone"
            );
            continue;
        };
        let Ok((_, _, mut session)) = clients.get_mut(entity) else {
            debug!(
                target: log_target::WIRE,
                direction = "server_to_client",
                connection_id = delivery.recipient.0,
                message_kind,
                "delivery dropped because transport session is unavailable"
            );
            continue;
        };
        match encode(&delivery.message) {
            Ok(bytes) => {
                trace!(
                    target: log_target::WIRE,
                    direction = "server_to_client",
                    connection_id = delivery.recipient.0,
                    message_kind,
                    bytes = bytes.len(),
                    "sending frame"
                );
                session.send.push(bytes.into());
            }
            Err(error) => error!(
                target: log_target::WIRE,
                direction = "server_to_client",
                connection_id = delivery.recipient.0,
                message_kind,
                reason = %error,
                "failed to encode server frame"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp_pem(name: &str, contents: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("naipes-tls-{}-{name}", std::process::id()));
        std::fs::write(&path, contents).expect("temp PEM file should be writable");
        path
    }

    fn generated_cert_and_key() -> (String, String) {
        let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .expect("key pair should generate");
        let params = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .expect("certificate params should build");
        let certificate = params
            .self_signed(&key_pair)
            .expect("certificate should sign");
        (certificate.pem(), key_pair.serialize_pem())
    }

    #[test]
    fn a_termination_signal_lowers_readiness_before_exiting() {
        let readiness = Arc::new(AtomicBool::new(true));
        let terminate = Arc::new(AtomicBool::new(false));
        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(Readiness(readiness.clone()))
            .insert_resource(TerminationSignal(terminate.clone()))
            .add_systems(Update, watch_termination_signal);

        app.update();
        assert!(
            readiness.load(Ordering::Relaxed),
            "readiness stays up while no signal arrived"
        );

        terminate.store(true, Ordering::Relaxed);
        app.update();

        assert!(
            !readiness.load(Ordering::Relaxed),
            "a load balancer must see 503 before the process goes away"
        );
    }

    #[test]
    fn identity_loads_a_pem_certificate_and_key() {
        let (cert, key) = generated_cert_and_key();
        let cert_path = temp_pem("identity.crt", &cert);
        let key_path = temp_pem("identity.key", &key);

        let identity =
            load_identity_from_files(cert_path.to_str().unwrap(), key_path.to_str().unwrap())
                .expect("identity should load");

        assert_eq!(identity.cert_chain.len(), 1);
        let _ = std::fs::remove_file(cert_path);
        let _ = std::fs::remove_file(key_path);
    }

    #[test]
    fn identity_load_rejects_a_missing_certificate() {
        let error = load_identity_from_files("/nonexistent/cert.pem", "/nonexistent/key.pem")
            .expect_err("missing certificate should fail");
        assert!(error.contains("cannot open certificate"), "got: {error}");
    }

    #[test]
    fn identity_load_rejects_a_key_without_a_matching_private_key() {
        let (cert, key) = generated_cert_and_key();
        let cert_path = temp_pem("missing-key.crt", &cert);
        let key_path = temp_pem("missing-key.key", &key);
        std::fs::write(&key_path, "not a private key\n").expect("key file should be writable");

        let error =
            load_identity_from_files(cert_path.to_str().unwrap(), key_path.to_str().unwrap())
                .expect_err("invalid key should fail");
        assert!(
            error.contains("no private key") || error.contains("cannot parse private key"),
            "got: {error}"
        );
        let _ = std::fs::remove_file(cert_path);
        let _ = std::fs::remove_file(key_path);
    }
}
