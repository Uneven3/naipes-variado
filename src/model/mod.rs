pub mod carta;
pub mod mazo;
pub mod partida;
pub mod ronda;

pub use carta::Carta;
pub use partida::{ObjetivoPartida, Partida};
pub use ronda::{
    Accion, CantoEnvido, CantoFlor, EstadoEnvido, EstadoFlor, Jugador, ModoJuego, NivelTruco, Ronda,
};
