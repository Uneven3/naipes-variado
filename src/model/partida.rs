use super::{
    mazo,
    ronda::{Accion, ErrorRegla, EstadoEnvido, EstadoFlor, Jugador, ModoJuego, ReglasJuego, Ronda},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjetivoPartida {
    Quince,
    Treinta,
}

impl ObjetivoPartida {
    pub const fn puntos(self) -> u8 {
        match self {
            Self::Quince => 15,
            Self::Treinta => 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lance {
    Envido,
    Flor,
    ReclamoFlor,
    Truco,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Premio {
    pub lance: Lance,
    pub ganador: Jugador,
    pub puntos: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Partida {
    pub puntos: [u8; 2],
    pub objetivo: ObjetivoPartida,
    pub reglas: ReglasJuego,
    pub mano: Jugador,
    pub ronda: Ronda,
    pub numero_ronda: u16,
    pub ganador: Option<Jugador>,
}

impl Partida {
    pub fn new(objetivo: ObjetivoPartida, modo: ModoJuego) -> Self {
        let mano = Jugador::Humano;
        let reglas = ReglasJuego::para(modo);
        Self {
            puntos: [0, 0],
            objetivo,
            reglas,
            mano,
            ronda: Ronda::con_reglas(mazo::repartir(), mano, reglas),
            numero_ronda: 1,
            ganador: None,
        }
    }

    pub fn puntos_para_resto(&self) -> u8 {
        self.objetivo
            .puntos()
            .saturating_sub(self.puntos[0].max(self.puntos[1]))
    }

    pub fn aplicar(&mut self, jugador: Jugador, accion: Accion) -> Result<Vec<Premio>, ErrorRegla> {
        if self.ganador.is_some() {
            return Err(ErrorRegla::PartidaTerminada);
        }
        let resto = self.puntos_para_resto();
        self.ronda.aplicar(jugador, accion, resto)?;
        Ok(self.aplicar_apuestas_resueltas())
    }

    pub fn finalizar_ronda(&mut self) -> Result<Premio, ErrorRegla> {
        if self.ganador.is_some() {
            return Err(ErrorRegla::PartidaTerminada);
        }
        if !self.ronda.terminada {
            return Err(ErrorRegla::RondaNoTerminada);
        }
        let Some(ganador) = self.ronda.ganador else {
            return Err(ErrorRegla::RondaSinGanador);
        };
        let premio = Premio {
            lance: Lance::Truco,
            ganador,
            puntos: self.ronda.nivel_truco.puntos(),
        };
        self.sumar(premio);

        if self.ganador.is_none() {
            self.mano = self.mano.otro();
            self.numero_ronda += 1;
            self.ronda = Ronda::con_reglas(mazo::repartir(), self.mano, self.reglas);
        }
        Ok(premio)
    }

    fn aplicar_apuestas_resueltas(&mut self) -> Vec<Premio> {
        let mut premios = Vec::with_capacity(2);

        let premio_flor = match &mut self.ronda.flor {
            EstadoFlor::SinOposicion {
                jugador,
                puntos,
                aplicado,
            } if !*aplicado => {
                *aplicado = true;
                Some(Premio {
                    lance: Lance::Flor,
                    ganador: *jugador,
                    puntos: *puntos,
                })
            }
            EstadoFlor::Aceptada {
                ganador,
                puntos,
                aplicado,
                ..
            }
            | EstadoFlor::Rechazada {
                ganador,
                puntos,
                aplicado,
                ..
            } if !*aplicado => {
                *aplicado = true;
                Some(Premio {
                    lance: Lance::Flor,
                    ganador: *ganador,
                    puntos: *puntos,
                })
            }
            _ => None,
        };
        if let Some(premio) = premio_flor {
            self.sumar(premio);
            premios.push(premio);
        }

        if self.ganador.is_none() {
            let premio_envido = match &mut self.ronda.envido {
                EstadoEnvido::Aceptado {
                    ganador,
                    puntos,
                    aplicado,
                    ..
                }
                | EstadoEnvido::Rechazado {
                    ganador,
                    puntos,
                    aplicado,
                    ..
                } if !*aplicado => {
                    *aplicado = true;
                    Some(Premio {
                        lance: Lance::Envido,
                        ganador: *ganador,
                        puntos: *puntos,
                    })
                }
                _ => None,
            };
            if let Some(premio) = premio_envido {
                self.sumar(premio);
                premios.push(premio);
            }
        }

        if self.ganador.is_none()
            && let Some(reclamo) = &mut self.ronda.reclamo_flor
            && !reclamo.aplicado
        {
            reclamo.aplicado = true;
            let premio = Premio {
                lance: Lance::ReclamoFlor,
                ganador: reclamo.ganador,
                puntos: reclamo.puntos,
            };
            self.sumar(premio);
            premios.push(premio);
        }

        premios
    }

    fn sumar(&mut self, premio: Premio) {
        self.puntos[premio.ganador.indice()] =
            self.puntos[premio.ganador.indice()].saturating_add(premio.puntos);
        if self.puntos[premio.ganador.indice()] >= self.objetivo.puntos() {
            self.ganador = Some(premio.ganador);
            self.ronda.terminada = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{
        Carta,
        carta::Palo,
        ronda::{CantoEnvido, EstadoEnvido, NivelTruco},
    };

    use super::*;

    fn c(valor: u8, palo: Palo) -> Carta {
        Carta::desde_numero(valor, palo).expect("valor válido de prueba")
    }

    #[test]
    fn envido_se_anota_inmediatamente() {
        let mut partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::Estricto);
        partida.ronda = Ronda::new(
            [
                vec![c(7, Palo::Oros), c(6, Palo::Oros), c(4, Palo::Copas)],
                vec![c(5, Palo::Copas), c(4, Palo::Copas), c(12, Palo::Bastos)],
            ],
            Jugador::Humano,
        );
        partida
            .aplicar(Jugador::Humano, Accion::CantarEnvido(CantoEnvido::Envido))
            .unwrap();
        let premios = partida.aplicar(Jugador::Ia, Accion::QuererEnvido).unwrap();
        assert_eq!(premios[0].ganador, Jugador::Humano);
        assert_eq!(partida.puntos, [2, 0]);
        assert!(matches!(
            partida.ronda.envido,
            EstadoEnvido::Aceptado { aplicado: true, .. }
        ));
    }

    #[test]
    fn rechazo_de_retruco_paga_el_truco_ya_aceptado() {
        let mut partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::Estricto);
        partida.ronda = Ronda::new(
            [
                vec![c(7, Palo::Oros), c(6, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(5, Palo::Copas), c(4, Palo::Oros), c(12, Palo::Bastos)],
            ],
            Jugador::Humano,
        );
        partida
            .aplicar(Jugador::Humano, Accion::CantarTruco)
            .unwrap();
        partida.aplicar(Jugador::Ia, Accion::CantarTruco).unwrap();
        assert_eq!(partida.ronda.nivel_truco, NivelTruco::Truco);
        partida
            .aplicar(Jugador::Humano, Accion::NoQuererTruco)
            .unwrap();
        let premio = partida.finalizar_ronda().unwrap();
        assert_eq!(premio.puntos, 2);
        assert_eq!(partida.puntos, [0, 2]);
    }

    #[test]
    fn la_mano_alterna_entre_rondas() {
        let mut partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::Estricto);
        partida.ronda = Ronda::new(
            [
                vec![c(7, Palo::Oros), c(6, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(5, Palo::Copas), c(4, Palo::Oros), c(12, Palo::Bastos)],
            ],
            Jugador::Humano,
        );
        partida
            .aplicar(Jugador::Humano, Accion::IrseAlMazo)
            .unwrap();
        partida.finalizar_ronda().unwrap();
        assert_eq!(partida.mano, Jugador::Ia);
        assert_eq!(partida.numero_ronda, 2);
    }

    #[test]
    fn el_reclamo_de_flor_oculta_se_anota_una_sola_vez() {
        let mut partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::ConMentira);
        partida.ronda = Ronda::con_reglas(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(7, Palo::Copas), c(6, Palo::Copas), c(4, Palo::Copas)],
            ],
            Jugador::Humano,
            partida.reglas,
        );
        partida
            .aplicar(Jugador::Humano, Accion::CantarEnvido(CantoEnvido::Envido))
            .unwrap();
        partida.aplicar(Jugador::Ia, Accion::QuererEnvido).unwrap();

        let premios = partida
            .aplicar(Jugador::Humano, Accion::PedirMostrarFlor)
            .unwrap();
        assert_eq!(premios.len(), 1);
        assert_eq!(premios[0].lance, Lance::ReclamoFlor);
        assert_eq!(premios[0].ganador, Jugador::Humano);
        assert_eq!(premios[0].puntos, 3);
        assert_eq!(partida.puntos, [3, 2]);
        assert!(
            partida
                .aplicar(Jugador::Humano, Accion::PedirMostrarFlor)
                .is_err()
        );
    }
}
