use std::collections::{HashMap, HashSet};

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
use uneven_multiplayer_server::{Delivery, SingleMatchServer};

const DEFAULT_PORT: u16 = 25_570;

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
        Self {
            core: SingleMatchServer::new(),
            next_connection_id: 1,
            entities: HashMap::new(),
        }
    }
}

fn main() -> AppExit {
    App::new()
        .add_plugins((
            MinimalPlugins,
            multiplayer_log_plugin(LogRole::Server),
            WebSocketServerPlugin,
        ))
        .init_resource::<ServerRuntime>()
        .add_systems(Startup, open_server)
        .add_systems(Update, (register_clients, exchange_messages).chain())
        .add_observer(log_server_opened)
        .run()
}

fn open_server(mut commands: Commands) {
    let port = std::env::var("NAIPES_SERVER_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let identity = match Identity::self_signed(["localhost", "127.0.0.1", "::1"]) {
        Ok(identity) => identity,
        Err(error) => {
            error!(
                target: log_target::SERVER,
                reason = %error,
                "cannot create development TLS identity"
            );
            return;
        }
    };
    let config = ServerConfig::builder()
        .with_bind_default(port)
        .with_identity(identity);
    info!(
        target: log_target::SERVER,
        port,
        tls = "self_signed_development",
        "opening multiplayer listener"
    );
    commands.spawn_empty().queue(WebSocketServer::open(config));
}

fn log_server_opened(trigger: On<Add, Server>, servers: Query<&LocalAddr>) {
    let entity = trigger.event_target();
    match servers.get(entity) {
        Ok(address) => info!(
            target: log_target::SERVER,
            address = %**address,
            "multiplayer listener ready"
        ),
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
    mut runtime: ResMut<ServerRuntime>,
    mut clients: Query<(Entity, &NetworkPeer, &mut Session), With<ChildOf>>,
) {
    let active_entities: HashSet<_> = clients.iter().map(|(entity, _, _)| entity).collect();
    let disconnected: Vec<_> = runtime
        .entities
        .iter()
        .filter_map(|(connection, entity)| {
            (!active_entities.contains(entity)).then_some(*connection)
        })
        .collect();

    let mut deliveries = Vec::new();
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
