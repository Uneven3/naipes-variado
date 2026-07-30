use bevy::log::{debug, info};
use serde::{Deserialize, Serialize};
use uneven_multiplayer_protocol::{GameDescriptor, PlayerId, PlayerInfo, log_target};
use uneven_multiplayer_server::{AuthoritativeGame, GameRejection};

use crate::model::{Accion, Jugador, ModoJuego, ObjetivoPartida, Partida, partida::Premio};

pub const TRUCO_GAME_ID: &str = "naipes.truco";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrucoView {
    pub partida: Partida,
    pub viewer: Jugador,
    pub opponent_card_count: u8,
    pub legal_actions: Vec<Accion>,
    pub message: String,
}

#[derive(Debug)]
pub struct TrucoGame {
    partida: Partida,
    player_names: [String; 2],
    message: String,
}

impl TrucoGame {
    fn jugador(player: PlayerId) -> Result<Jugador, GameRejection> {
        match player.0 {
            0 => Ok(Jugador::Humano),
            1 => Ok(Jugador::Ia),
            _ => Err(GameRejection::new(
                "invalid_seat",
                "Truco 1v1 only has two seats",
            )),
        }
    }

    fn player_name(&self, player: Jugador) -> &str {
        &self.player_names[player.indice()]
    }

    fn describe_awards(&self, premios: &[Premio]) -> String {
        premios
            .iter()
            .map(|premio| {
                format!(
                    "{} suma {} {}",
                    self.player_name(premio.ganador),
                    premio.puntos,
                    if premio.puntos == 1 {
                        "punto"
                    } else {
                        "puntos"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn view(&self, viewer: Jugador) -> TrucoView {
        let opponent = viewer.otro();
        let opponent_card_count = self.partida.ronda.manos[opponent.indice()]
            .len()
            .try_into()
            .unwrap_or(u8::MAX);
        let reveal_opponent = self
            .partida
            .ronda
            .reclamo_flor
            .is_some_and(|reclamo| reclamo.acusado == opponent);
        let legal_actions = self.partida.ronda.acciones_legales(viewer);
        let mut partida = self.partida.clone();
        partida.ronda.manos[opponent.indice()].clear();
        if !reveal_opponent {
            partida.ronda.manos_iniciales[opponent.indice()].clear();
        }

        TrucoView {
            partida,
            viewer,
            opponent_card_count,
            legal_actions,
            message: self.message.clone(),
        }
    }
}

impl AuthoritativeGame for TrucoGame {
    type Command = Accion;
    type View = TrucoView;

    fn descriptor() -> GameDescriptor {
        GameDescriptor::new(TRUCO_GAME_ID, 2, 2)
    }

    fn create(roster: &[PlayerInfo]) -> Self {
        let mut player_names = ["Jugador 1".to_owned(), "Jugador 2".to_owned()];
        for player in roster {
            if let Ok(jugador) = Self::jugador(player.player_id) {
                player_names[jugador.indice()] = player.display_name.clone();
            }
        }
        let partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::Estricto);
        let message = format!("{} es mano.", player_names[partida.mano.indice()]);
        info!(
            target: log_target::GAME,
            game_id = TRUCO_GAME_ID,
            players = roster.len(),
            target_score = 15,
            mode = "strict",
            "Truco match created"
        );
        Self {
            partida,
            player_names,
            message,
        }
    }

    fn apply(&mut self, player: PlayerId, command: Self::Command) -> Result<(), GameRejection> {
        let jugador = Self::jugador(player)?;
        debug!(
            target: log_target::GAME,
            player_id = player.0,
            player = self.player_name(jugador),
            action = ?command,
            "applying Truco action"
        );
        let action_description = format!("{}: {command:?}", self.player_name(jugador));
        let premios = self.partida.aplicar(jugador, command).map_err(|error| {
            debug!(
                target: log_target::GAME,
                player_id = player.0,
                reason = %error,
                "Truco action rejected"
            );
            GameRejection::new("illegal_action", error.to_string())
        })?;
        self.message = if premios.is_empty() {
            action_description
        } else {
            self.describe_awards(&premios)
        };

        if self.partida.ganador.is_none() && self.partida.ronda.terminada {
            let premio = self
                .partida
                .finalizar_ronda()
                .map_err(|error| GameRejection::new("round_resolution", error.to_string()))?;
            self.message = format!(
                "{} gana la ronda y suma {} {}",
                self.player_name(premio.ganador),
                premio.puntos,
                if premio.puntos == 1 {
                    "punto"
                } else {
                    "puntos"
                }
            );
            info!(
                target: log_target::GAME,
                winner = self.player_name(premio.ganador),
                points = premio.puntos,
                "Truco round resolved"
            );
        }
        Ok(())
    }

    fn view_for(&self, player: PlayerId) -> Self::View {
        let viewer = Self::jugador(player).unwrap_or(Jugador::Humano);
        self.view(viewer)
    }
}

#[cfg(test)]
mod tests {
    use uneven_multiplayer_protocol::{
        ClientMessage, ConnectionId, Hello, PROTOCOL_VERSION, Revision, SeatId, ServerMessage,
    };
    use uneven_multiplayer_server::SingleMatchServer;

    use super::*;

    fn roster() -> Vec<PlayerInfo> {
        vec![
            PlayerInfo {
                player_id: PlayerId(0),
                seat_id: SeatId(0),
                display_name: "Alice".to_owned(),
            },
            PlayerInfo {
                player_id: PlayerId(1),
                seat_id: SeatId(1),
                display_name: "Bob".to_owned(),
            },
        ]
    }

    #[test]
    fn each_view_hides_the_opponents_hand_and_initial_cards() {
        let game = TrucoGame::create(&roster());
        let first = game.view(Jugador::Humano);
        let second = game.view(Jugador::Ia);

        assert_eq!(first.partida.ronda.manos[Jugador::Ia.indice()].len(), 0);
        assert_eq!(
            first.partida.ronda.manos_iniciales[Jugador::Ia.indice()].len(),
            0
        );
        assert_eq!(first.partida.ronda.manos[Jugador::Humano.indice()].len(), 3);
        assert_eq!(second.partida.ronda.manos[Jugador::Ia.indice()].len(), 3);
        assert_eq!(
            second.partida.ronda.manos[Jugador::Humano.indice()].len(),
            0
        );
        assert_eq!(first.opponent_card_count, 3);
        assert_eq!(second.opponent_card_count, 3);
        assert_eq!(first.message, "Alice es mano.");
    }

    #[test]
    fn server_rejects_a_card_from_the_other_players_hand() {
        let mut game = TrucoGame::create(&roster());
        let opponents_card = game.partida.ronda.manos[Jugador::Ia.indice()][0];
        let result = game.apply(PlayerId(0), Accion::Tirar(opponents_card));
        assert!(result.is_err());
    }

    #[test]
    fn two_clients_connect_and_receive_the_authoritative_play() {
        let mut server = SingleMatchServer::<TrucoGame>::new();
        let connect = |name: &str| {
            ClientMessage::Hello(Hello {
                game_id: TRUCO_GAME_ID.to_owned(),
                protocol_version: PROTOCOL_VERSION,
                build_version: "test".to_owned(),
                display_name: name.to_owned(),
                resume_token: None,
            })
        };

        server.handle(ConnectionId(10), connect("Alice"));
        let started = server.handle(ConnectionId(11), connect("Bob"));
        let first_view = started
            .iter()
            .find_map(|delivery| match &delivery.message {
                ServerMessage::Snapshot { view, .. } if delivery.recipient == ConnectionId(10) => {
                    Some(view.clone())
                }
                _ => None,
            })
            .expect("first client should receive its initial snapshot");
        assert_eq!(first_view.message, "Alice es mano.");
        let action = first_view
            .legal_actions
            .first()
            .copied()
            .expect("the first player should have a legal action");

        let played = server.handle(
            ConnectionId(10),
            ClientMessage::Command {
                command_id: 1,
                expected_revision: Revision(1),
                command: action,
            },
        );

        assert_eq!(server.revision(), Revision(2));
        assert_eq!(
            played
                .iter()
                .filter(|delivery| matches!(
                    delivery.message,
                    ServerMessage::Snapshot {
                        revision: Revision(2),
                        ..
                    }
                ))
                .count(),
            2
        );
        for delivery in played {
            if let ServerMessage::Snapshot { view, .. } = delivery.message {
                let opponent = view.viewer.otro();
                assert!(view.partida.ronda.manos[opponent.indice()].is_empty());
                if let Accion::Tirar(card) = action {
                    assert_eq!(
                        view.partida
                            .ronda
                            .carta_pendiente
                            .map(|pending| pending.carta),
                        Some(card)
                    );
                }
            }
        }
    }
}
