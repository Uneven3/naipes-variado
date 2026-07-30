use std::{error::Error, fmt};

use serde::{Deserialize, Serialize};

use super::carta::{Carta, calcular_envido, calcular_flor, tiene_flor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ModoJuego {
    #[default]
    Estricto,
    ConMentira,
}

impl ModoJuego {
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Estricto => "Estricto",
            Self::ConMentira => "Con mentira",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReglasJuego {
    pub modo: ModoJuego,
    pub puntos_flor_oculta: u8,
    pub puntos_reclamo_falso: u8,
}

impl ReglasJuego {
    pub const fn para(modo: ModoJuego) -> Self {
        Self {
            modo,
            puntos_flor_oculta: 3,
            puntos_reclamo_falso: 1,
        }
    }
}

impl Default for ReglasJuego {
    fn default() -> Self {
        Self::para(ModoJuego::Estricto)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Jugador {
    Humano,
    Ia,
}

impl Jugador {
    pub const fn otro(self) -> Self {
        match self {
            Self::Humano => Self::Ia,
            Self::Ia => Self::Humano,
        }
    }

    pub const fn indice(self) -> usize {
        match self {
            Self::Humano => 0,
            Self::Ia => 1,
        }
    }

    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Humano => "Vos",
            Self::Ia => "IA",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NivelTruco {
    #[default]
    Ninguno,
    Truco,
    Retruco,
    ValeCuatro,
}

impl NivelTruco {
    pub const fn siguiente(self) -> Option<Self> {
        match self {
            Self::Ninguno => Some(Self::Truco),
            Self::Truco => Some(Self::Retruco),
            Self::Retruco => Some(Self::ValeCuatro),
            Self::ValeCuatro => None,
        }
    }

    pub const fn puntos(self) -> u8 {
        match self {
            Self::Ninguno => 1,
            Self::Truco => 2,
            Self::Retruco => 3,
            Self::ValeCuatro => 4,
        }
    }

    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Ninguno => "Sin truco",
            Self::Truco => "Truco",
            Self::Retruco => "Re-Truco",
            Self::ValeCuatro => "Vale Cuatro",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CantoEnvido {
    Envido,
    EnvidoEnvido,
    RealEnvido,
    FaltaEnvido,
}

impl CantoEnvido {
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Envido => "Envido",
            Self::EnvidoEnvido => "Envido",
            Self::RealEnvido => "Real Envido",
            Self::FaltaEnvido => "Falta Envido",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaracionEnvido {
    pub canto: CantoEnvido,
    pub jugador: Jugador,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EstadoEnvido {
    #[default]
    NoCantado,
    Cantado {
        historial: Vec<DeclaracionEnvido>,
        cantado_por: Jugador,
    },
    Aceptado {
        historial: Vec<DeclaracionEnvido>,
        puntos: u8,
        ganador: Jugador,
        tantos: [u8; 2],
        aplicado: bool,
    },
    Rechazado {
        historial: Vec<DeclaracionEnvido>,
        puntos: u8,
        ganador: Jugador,
        rechazado_por: Jugador,
        aplicado: bool,
    },
    AnuladoPorFlor {
        historial: Vec<DeclaracionEnvido>,
    },
}

impl EstadoEnvido {
    pub fn pendiente(&self) -> Option<(Jugador, &[DeclaracionEnvido])> {
        match self {
            Self::Cantado {
                historial,
                cantado_por,
            } => Some((*cantado_por, historial)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CantoFlor {
    Flor,
    Contraflor,
    ContraflorAlResto,
}

impl CantoFlor {
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Flor => "Flor",
            Self::Contraflor => "Contraflor",
            Self::ContraflorAlResto => "Contraflor al Resto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaracionFlor {
    pub canto: CantoFlor,
    pub jugador: Jugador,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EstadoFlor {
    #[default]
    NoCantada,
    SinOposicion {
        jugador: Jugador,
        puntos: u8,
        aplicado: bool,
    },
    Cantada {
        historial: Vec<DeclaracionFlor>,
        cantado_por: Jugador,
    },
    Aceptada {
        historial: Vec<DeclaracionFlor>,
        puntos: u8,
        ganador: Jugador,
        tantos: [u8; 2],
        aplicado: bool,
    },
    Rechazada {
        historial: Vec<DeclaracionFlor>,
        puntos: u8,
        ganador: Jugador,
        rechazado_por: Jugador,
        aplicado: bool,
    },
}

impl EstadoFlor {
    pub fn pendiente(&self) -> Option<(Jugador, &[DeclaracionFlor])> {
        match self {
            Self::Cantada {
                historial,
                cantado_por,
            } => Some((*cantado_por, historial)),
            _ => None,
        }
    }

    pub const fn fue_cantada(&self) -> bool {
        !matches!(self, Self::NoCantada)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultadoBaza {
    pub cartas: [Carta; 2],
    pub ganador: Option<Jugador>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CartaPendiente {
    pub jugador: Jugador,
    pub carta: Carta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrucoPendiente {
    pub cantado_por: Jugador,
    pub nivel: NivelTruco,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclamoFlor {
    pub reclamado_por: Jugador,
    pub acusado: Jugador,
    pub tenia_flor: bool,
    pub ganador: Jugador,
    pub puntos: u8,
    pub aplicado: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accion {
    Tirar(Carta),
    CantarTruco,
    QuererTruco,
    NoQuererTruco,
    IrseAlMazo,
    CantarEnvido(CantoEnvido),
    QuererEnvido,
    NoQuererEnvido,
    CantarFlor(CantoFlor),
    QuererFlor,
    NoQuererFlor,
    PedirMostrarFlor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorRegla {
    PartidaTerminada,
    RondaTerminada,
    RondaNoTerminada,
    RondaSinGanador,
    AccionNoLegal,
    CantoPendiente,
    TurnoIncorrecto,
    CartaNoDisponible,
    CartaYaJugada,
    MaximoTruco,
    SinTrucoPendiente,
    CantoPropio,
    EnvidoFueraDePrimeraBaza,
    EnvidoAnuladoPorFlor,
    CantoInicialEnvidoInvalido,
    SubidaEnvidoInvalida,
    EnvidoResuelto,
    SinEnvidoPendiente,
    FlorFueraDePrimeraBaza,
    CantoInicialFlorInvalido,
    SinFlor,
    SubidaFlorInvalida,
    FlorResuelta,
    SinFlorPendiente,
}

impl fmt::Display for ErrorRegla {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PartidaTerminada => "La partida ya terminó",
            Self::RondaTerminada => "La ronda ya terminó",
            Self::RondaNoTerminada => "La ronda todavía no terminó",
            Self::RondaSinGanador => "La ronda terminó sin ganador",
            Self::AccionNoLegal => "La acción no es legal en el estado actual",
            Self::CantoPendiente => "Hay un canto pendiente de respuesta",
            Self::TurnoIncorrecto => "No es el turno de ese jugador",
            Self::CartaNoDisponible => "La carta no está en la mano del jugador",
            Self::CartaYaJugada => "El jugador ya tiró en esta baza",
            Self::MaximoTruco => "Vale cuatro es el máximo",
            Self::SinTrucoPendiente => "No hay truco pendiente",
            Self::CantoPropio => "No puede responder ni subir su propio canto",
            Self::EnvidoFueraDePrimeraBaza => "El envido sólo se canta en la primera baza",
            Self::EnvidoAnuladoPorFlor => "La flor anuló el envido de esta mano",
            Self::CantoInicialEnvidoInvalido => "Ese canto no puede iniciar el envido",
            Self::SubidaEnvidoInvalida => "Esa subida de envido no es legal",
            Self::EnvidoResuelto => "El envido ya fue resuelto",
            Self::SinEnvidoPendiente => "No hay envido pendiente",
            Self::FlorFueraDePrimeraBaza => "La flor sólo se canta en la primera baza",
            Self::CantoInicialFlorInvalido => "El primer canto debe ser Flor",
            Self::SinFlor => "No tiene flor",
            Self::SubidaFlorInvalida => "Esa subida de flor no es legal",
            Self::FlorResuelta => "La flor ya fue resuelta",
            Self::SinFlorPendiente => "No hay flor pendiente",
        })
    }
}

impl Error for ErrorRegla {}

pub type Resultado<T = ()> = Result<T, ErrorRegla>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ronda {
    pub manos_iniciales: [Vec<Carta>; 2],
    pub manos: [Vec<Carta>; 2],
    pub bazas: Vec<ResultadoBaza>,
    pub carta_pendiente: Option<CartaPendiente>,
    pub turno: Jugador,
    pub mano: Jugador,
    pub nivel_truco: NivelTruco,
    pub truco_pendiente: Option<TrucoPendiente>,
    pub puede_subir_truco: Option<Jugador>,
    pub envido: EstadoEnvido,
    pub flor: EstadoFlor,
    pub reclamo_flor: Option<ReclamoFlor>,
    pub reglas: ReglasJuego,
    pub terminada: bool,
    pub ganador: Option<Jugador>,
    pub fue_al_mazo: Option<Jugador>,
}

impl Ronda {
    #[cfg(test)]
    pub fn new(manos: [Vec<Carta>; 2], mano: Jugador) -> Self {
        Self::con_reglas(manos, mano, ReglasJuego::default())
    }

    pub fn con_reglas(manos: [Vec<Carta>; 2], mano: Jugador, reglas: ReglasJuego) -> Self {
        Self {
            manos_iniciales: manos.clone(),
            manos,
            bazas: Vec::with_capacity(3),
            carta_pendiente: None,
            turno: mano,
            mano,
            nivel_truco: NivelTruco::Ninguno,
            truco_pendiente: None,
            puede_subir_truco: None,
            envido: EstadoEnvido::NoCantado,
            flor: EstadoFlor::NoCantada,
            reclamo_flor: None,
            reglas,
            terminada: false,
            ganador: None,
            fue_al_mazo: None,
        }
    }

    pub fn acciones_legales(&self, jugador: Jugador) -> Vec<Accion> {
        if self.terminada {
            return Vec::new();
        }

        if let Some((cantado_por, historial)) = self.flor.pendiente() {
            if cantado_por == jugador {
                return Vec::new();
            }
            let mut acciones = vec![Accion::QuererFlor, Accion::NoQuererFlor];
            acciones.extend(
                siguientes_cantos_flor(historial)
                    .into_iter()
                    .map(Accion::CantarFlor),
            );
            return acciones;
        }

        if let Some((cantado_por, historial)) = self.envido.pendiente() {
            if cantado_por == jugador {
                return Vec::new();
            }
            let mut acciones = Vec::new();
            if self.puede_declarar_flor(jugador) {
                acciones.push(Accion::CantarFlor(CantoFlor::Flor));
                if self.reglas.modo == ModoJuego::Estricto {
                    return acciones;
                }
            }
            acciones.extend([Accion::QuererEnvido, Accion::NoQuererEnvido]);
            acciones.extend(
                siguientes_cantos_envido(historial)
                    .into_iter()
                    .map(Accion::CantarEnvido),
            );
            return acciones;
        }

        if let Some(pendiente) = self.truco_pendiente {
            if pendiente.cantado_por == jugador {
                return Vec::new();
            }
            let mut acciones = Vec::new();
            if self.puede_declarar_flor(jugador) {
                acciones.push(Accion::CantarFlor(CantoFlor::Flor));
                if self.reglas.modo == ModoJuego::Estricto {
                    return acciones;
                }
            }
            acciones.extend(
                self.cantos_iniciales_envido(jugador)
                    .into_iter()
                    .map(Accion::CantarEnvido),
            );
            acciones.extend([Accion::QuererTruco, Accion::NoQuererTruco]);
            if pendiente.nivel.siguiente().is_some() {
                acciones.push(Accion::CantarTruco);
            }
            return acciones;
        }

        let mut acciones = Vec::new();
        if self.turno == jugador && self.puede_declarar_flor(jugador) {
            acciones.push(Accion::CantarFlor(CantoFlor::Flor));
            if self.reglas.modo == ModoJuego::Estricto {
                return acciones;
            }
        }

        acciones.extend(
            self.cantos_iniciales_envido(jugador)
                .into_iter()
                .map(Accion::CantarEnvido),
        );

        if self.turno != jugador {
            return acciones;
        }

        acciones.extend(
            self.manos[jugador.indice()]
                .iter()
                .copied()
                .map(Accion::Tirar),
        );

        let puede_cantar_truco = match self.nivel_truco {
            NivelTruco::Ninguno => true,
            NivelTruco::ValeCuatro => false,
            NivelTruco::Truco | NivelTruco::Retruco => self.puede_subir_truco == Some(jugador),
        };
        if puede_cantar_truco {
            acciones.push(Accion::CantarTruco);
        }
        if self.puede_pedir_mostrar_flor(jugador) {
            acciones.push(Accion::PedirMostrarFlor);
        }
        acciones.push(Accion::IrseAlMazo);
        acciones
    }

    fn puede_declarar_flor(&self, jugador: Jugador) -> bool {
        self.bazas.is_empty()
            && matches!(self.flor, EstadoFlor::NoCantada)
            && self.manos[jugador.indice()].len() == 3
            && tiene_flor(&self.manos_iniciales[jugador.indice()])
            && !matches!(
                self.envido,
                EstadoEnvido::Aceptado { .. }
                    | EstadoEnvido::Rechazado { .. }
                    | EstadoEnvido::AnuladoPorFlor { .. }
            )
    }

    fn cantos_iniciales_envido(&self, jugador: Jugador) -> Vec<CantoEnvido> {
        if !self.bazas.is_empty()
            || !matches!(self.envido, EstadoEnvido::NoCantado)
            || self.flor.fue_cantada()
        {
            return Vec::new();
        }
        if self.reglas.modo == ModoJuego::Estricto
            && tiene_flor(&self.manos_iniciales[jugador.indice()])
        {
            return Vec::new();
        }
        siguientes_cantos_envido(&[])
    }

    fn puede_pedir_mostrar_flor(&self, jugador: Jugador) -> bool {
        if self.reglas.modo != ModoJuego::ConMentira
            || self.reclamo_flor.is_some()
            || !matches!(self.flor, EstadoFlor::NoCantada)
        {
            return false;
        }
        let acusado = jugador.otro();
        self.manos[acusado.indice()].len() < 3
            || matches!(
                self.envido,
                EstadoEnvido::Aceptado { .. } | EstadoEnvido::Rechazado { .. }
            )
    }

    pub fn aplicar(&mut self, jugador: Jugador, accion: Accion, puntos_resto: u8) -> Resultado {
        self.validar_activa()?;
        if !self.acciones_legales(jugador).contains(&accion) {
            return Err(ErrorRegla::AccionNoLegal);
        }
        match accion {
            Accion::Tirar(carta) => self.tirar_carta(jugador, carta),
            Accion::CantarTruco => self.cantar_truco(jugador),
            Accion::QuererTruco => self.querer_truco(jugador),
            Accion::NoQuererTruco => self.no_querer_truco(jugador),
            Accion::IrseAlMazo => self.irse_al_mazo(jugador),
            Accion::CantarEnvido(canto) => self.cantar_envido(jugador, canto),
            Accion::QuererEnvido => self.querer_envido(jugador, puntos_resto),
            Accion::NoQuererEnvido => self.no_querer_envido(jugador),
            Accion::CantarFlor(canto) => self.cantar_flor(jugador, canto),
            Accion::QuererFlor => self.querer_flor(jugador, puntos_resto),
            Accion::NoQuererFlor => self.no_querer_flor(jugador),
            Accion::PedirMostrarFlor => self.pedir_mostrar_flor(jugador),
        }
    }

    fn validar_activa(&self) -> Resultado {
        if self.terminada {
            Err(ErrorRegla::RondaTerminada)
        } else {
            Ok(())
        }
    }

    fn validar_sin_canto_pendiente(&self) -> Resultado {
        if self.truco_pendiente.is_some() {
            return Err(ErrorRegla::CantoPendiente);
        }
        if matches!(self.envido, EstadoEnvido::Cantado { .. }) {
            return Err(ErrorRegla::CantoPendiente);
        }
        if matches!(self.flor, EstadoFlor::Cantada { .. }) {
            return Err(ErrorRegla::CantoPendiente);
        }
        Ok(())
    }

    fn tirar_carta(&mut self, jugador: Jugador, carta: Carta) -> Resultado {
        self.validar_activa()?;
        self.validar_sin_canto_pendiente()?;
        if self.turno != jugador {
            return Err(ErrorRegla::TurnoIncorrecto);
        }

        let mano = &mut self.manos[jugador.indice()];
        let Some(indice) = mano.iter().position(|en_mano| *en_mano == carta) else {
            return Err(ErrorRegla::CartaNoDisponible);
        };
        mano.remove(indice);

        let Some(pendiente) = self.carta_pendiente.take() else {
            self.carta_pendiente = Some(CartaPendiente { jugador, carta });
            self.turno = jugador.otro();
            return Ok(());
        };
        if pendiente.jugador == jugador {
            return Err(ErrorRegla::CartaYaJugada);
        }

        let cartas = match jugador {
            Jugador::Humano => [carta, pendiente.carta],
            Jugador::Ia => [pendiente.carta, carta],
        };
        let ganador = match cartas[0].poder().cmp(&cartas[1].poder()) {
            std::cmp::Ordering::Greater => Some(Jugador::Humano),
            std::cmp::Ordering::Less => Some(Jugador::Ia),
            std::cmp::Ordering::Equal => None,
        };
        self.bazas.push(ResultadoBaza { cartas, ganador });
        self.ganador = determinar_ganador(&self.bazas, self.mano);
        self.terminada = self.ganador.is_some();
        if !self.terminada {
            self.turno = ganador.unwrap_or(self.mano);
        }
        Ok(())
    }

    fn cantar_truco(&mut self, jugador: Jugador) -> Resultado {
        if let Some(pendiente) = self.truco_pendiente {
            let Some(siguiente) = pendiente.nivel.siguiente() else {
                return Err(ErrorRegla::MaximoTruco);
            };
            self.nivel_truco = pendiente.nivel;
            self.puede_subir_truco = None;
            self.truco_pendiente = Some(TrucoPendiente {
                cantado_por: jugador,
                nivel: siguiente,
            });
            return Ok(());
        }
        let Some(siguiente) = self.nivel_truco.siguiente() else {
            return Err(ErrorRegla::MaximoTruco);
        };
        self.truco_pendiente = Some(TrucoPendiente {
            cantado_por: jugador,
            nivel: siguiente,
        });
        Ok(())
    }

    fn querer_truco(&mut self, jugador: Jugador) -> Resultado {
        let Some(pendiente) = self.truco_pendiente else {
            return Err(ErrorRegla::SinTrucoPendiente);
        };
        if pendiente.cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        self.nivel_truco = pendiente.nivel;
        self.truco_pendiente = None;
        self.puede_subir_truco = Some(jugador);
        Ok(())
    }

    fn no_querer_truco(&mut self, jugador: Jugador) -> Resultado {
        let Some(pendiente) = self.truco_pendiente else {
            return Err(ErrorRegla::SinTrucoPendiente);
        };
        if pendiente.cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        self.truco_pendiente = None;
        self.puede_subir_truco = None;
        self.terminada = true;
        self.ganador = Some(pendiente.cantado_por);
        self.fue_al_mazo = Some(jugador);
        Ok(())
    }

    fn irse_al_mazo(&mut self, jugador: Jugador) -> Resultado {
        self.validar_activa()?;
        self.terminada = true;
        self.ganador = Some(jugador.otro());
        self.fue_al_mazo = Some(jugador);
        Ok(())
    }

    fn cantar_envido(&mut self, jugador: Jugador, canto: CantoEnvido) -> Resultado {
        if !self.bazas.is_empty() {
            return Err(ErrorRegla::EnvidoFueraDePrimeraBaza);
        }
        if self.flor.fue_cantada() {
            return Err(ErrorRegla::EnvidoAnuladoPorFlor);
        }

        match &self.envido {
            EstadoEnvido::NoCantado => {
                if !siguientes_cantos_envido(&[]).contains(&canto) {
                    return Err(ErrorRegla::CantoInicialEnvidoInvalido);
                }
                self.envido = EstadoEnvido::Cantado {
                    historial: vec![DeclaracionEnvido { canto, jugador }],
                    cantado_por: jugador,
                };
            }
            EstadoEnvido::Cantado {
                historial,
                cantado_por,
            } => {
                if *cantado_por == jugador {
                    return Err(ErrorRegla::CantoPropio);
                }
                if !siguientes_cantos_envido(historial).contains(&canto) {
                    return Err(ErrorRegla::SubidaEnvidoInvalida);
                }
                let mut nuevo_historial = historial.clone();
                nuevo_historial.push(DeclaracionEnvido { canto, jugador });
                self.envido = EstadoEnvido::Cantado {
                    historial: nuevo_historial,
                    cantado_por: jugador,
                };
            }
            _ => return Err(ErrorRegla::EnvidoResuelto),
        }
        Ok(())
    }

    fn querer_envido(&mut self, jugador: Jugador, puntos_resto: u8) -> Resultado {
        let EstadoEnvido::Cantado {
            historial,
            cantado_por,
        } = &self.envido
        else {
            return Err(ErrorRegla::SinEnvidoPendiente);
        };
        if *cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        let tantos = [
            calcular_envido(&self.manos_iniciales[0]),
            calcular_envido(&self.manos_iniciales[1]),
        ];
        let ganador = ganador_por_tantos(tantos, self.mano);
        self.envido = EstadoEnvido::Aceptado {
            puntos: valor_querido_envido(historial, puntos_resto),
            historial: historial.clone(),
            ganador,
            tantos,
            aplicado: false,
        };
        Ok(())
    }

    fn no_querer_envido(&mut self, jugador: Jugador) -> Resultado {
        let EstadoEnvido::Cantado {
            historial,
            cantado_por,
        } = &self.envido
        else {
            return Err(ErrorRegla::SinEnvidoPendiente);
        };
        if *cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        self.envido = EstadoEnvido::Rechazado {
            puntos: valor_no_querido_envido(historial),
            historial: historial.clone(),
            ganador: jugador.otro(),
            rechazado_por: jugador,
            aplicado: false,
        };
        Ok(())
    }

    fn cantar_flor(&mut self, jugador: Jugador, canto: CantoFlor) -> Resultado {
        if !self.bazas.is_empty() {
            return Err(ErrorRegla::FlorFueraDePrimeraBaza);
        }

        match &self.flor {
            EstadoFlor::NoCantada => {
                if canto != CantoFlor::Flor {
                    return Err(ErrorRegla::CantoInicialFlorInvalido);
                }
                if !tiene_flor(&self.manos_iniciales[jugador.indice()]) {
                    return Err(ErrorRegla::SinFlor);
                }
                if let EstadoEnvido::Cantado { historial, .. } = &self.envido {
                    self.envido = EstadoEnvido::AnuladoPorFlor {
                        historial: historial.clone(),
                    };
                }
                let rival = jugador.otro();
                if tiene_flor(&self.manos_iniciales[rival.indice()]) {
                    self.flor = EstadoFlor::Cantada {
                        historial: vec![DeclaracionFlor { canto, jugador }],
                        cantado_por: jugador,
                    };
                } else {
                    self.flor = EstadoFlor::SinOposicion {
                        jugador,
                        puntos: 3,
                        aplicado: false,
                    };
                }
            }
            EstadoFlor::Cantada {
                historial,
                cantado_por,
            } => {
                if *cantado_por == jugador {
                    return Err(ErrorRegla::CantoPropio);
                }
                if !siguientes_cantos_flor(historial).contains(&canto) {
                    return Err(ErrorRegla::SubidaFlorInvalida);
                }
                let mut nuevo_historial = historial.clone();
                nuevo_historial.push(DeclaracionFlor { canto, jugador });
                self.flor = EstadoFlor::Cantada {
                    historial: nuevo_historial,
                    cantado_por: jugador,
                };
            }
            _ => return Err(ErrorRegla::FlorResuelta),
        }
        Ok(())
    }

    fn querer_flor(&mut self, jugador: Jugador, puntos_resto: u8) -> Resultado {
        let EstadoFlor::Cantada {
            historial,
            cantado_por,
        } = &self.flor
        else {
            return Err(ErrorRegla::SinFlorPendiente);
        };
        if *cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        let tantos = [
            calcular_flor(&self.manos_iniciales[0]),
            calcular_flor(&self.manos_iniciales[1]),
        ];
        let ganador = ganador_por_tantos(tantos, self.mano);
        self.flor = EstadoFlor::Aceptada {
            puntos: valor_querido_flor(historial, puntos_resto),
            historial: historial.clone(),
            ganador,
            tantos,
            aplicado: false,
        };
        Ok(())
    }

    fn no_querer_flor(&mut self, jugador: Jugador) -> Resultado {
        let EstadoFlor::Cantada {
            historial,
            cantado_por,
        } = &self.flor
        else {
            return Err(ErrorRegla::SinFlorPendiente);
        };
        if *cantado_por == jugador {
            return Err(ErrorRegla::CantoPropio);
        }
        self.flor = EstadoFlor::Rechazada {
            puntos: valor_no_querido_flor(historial),
            historial: historial.clone(),
            ganador: jugador.otro(),
            rechazado_por: jugador,
            aplicado: false,
        };
        Ok(())
    }

    fn pedir_mostrar_flor(&mut self, jugador: Jugador) -> Resultado {
        let acusado = jugador.otro();
        let tenia_flor = tiene_flor(&self.manos_iniciales[acusado.indice()]);
        let (ganador, puntos) = if tenia_flor {
            (jugador, self.reglas.puntos_flor_oculta)
        } else {
            (acusado, self.reglas.puntos_reclamo_falso)
        };
        self.reclamo_flor = Some(ReclamoFlor {
            reclamado_por: jugador,
            acusado,
            tenia_flor,
            ganador,
            puntos,
            aplicado: false,
        });
        Ok(())
    }
}

pub fn siguientes_cantos_envido(historial: &[DeclaracionEnvido]) -> Vec<CantoEnvido> {
    let Some(ultimo) = historial.last() else {
        return vec![
            CantoEnvido::Envido,
            CantoEnvido::RealEnvido,
            CantoEnvido::FaltaEnvido,
        ];
    };
    match ultimo.canto {
        CantoEnvido::Envido if historial.len() == 1 => vec![
            CantoEnvido::EnvidoEnvido,
            CantoEnvido::RealEnvido,
            CantoEnvido::FaltaEnvido,
        ],
        CantoEnvido::Envido | CantoEnvido::EnvidoEnvido => {
            vec![CantoEnvido::RealEnvido, CantoEnvido::FaltaEnvido]
        }
        CantoEnvido::RealEnvido => vec![CantoEnvido::FaltaEnvido],
        CantoEnvido::FaltaEnvido => Vec::new(),
    }
}

pub fn siguientes_cantos_flor(historial: &[DeclaracionFlor]) -> Vec<CantoFlor> {
    match historial.last().map(|declaracion| declaracion.canto) {
        Some(CantoFlor::Flor) => {
            vec![CantoFlor::Contraflor, CantoFlor::ContraflorAlResto]
        }
        Some(CantoFlor::Contraflor) => vec![CantoFlor::ContraflorAlResto],
        _ => Vec::new(),
    }
}

fn valor_acumulado_previo(historial: &[DeclaracionEnvido]) -> u8 {
    historial
        .iter()
        .take(historial.len().saturating_sub(1))
        .map(|declaracion| match declaracion.canto {
            CantoEnvido::RealEnvido => 3,
            _ => 2,
        })
        .sum()
}

pub fn valor_no_querido_envido(historial: &[DeclaracionEnvido]) -> u8 {
    valor_acumulado_previo(historial).max(1)
}

pub fn valor_querido_envido(historial: &[DeclaracionEnvido], puntos_resto: u8) -> u8 {
    match historial.last().map(|declaracion| declaracion.canto) {
        Some(CantoEnvido::FaltaEnvido) => puntos_resto,
        Some(CantoEnvido::RealEnvido) => valor_acumulado_previo(historial) + 3,
        Some(_) => valor_acumulado_previo(historial) + 2,
        None => 0,
    }
}

pub fn valor_no_querido_flor(historial: &[DeclaracionFlor]) -> u8 {
    match historial
        .get(historial.len().saturating_sub(2))
        .map(|declaracion| declaracion.canto)
    {
        Some(CantoFlor::Contraflor) => 6,
        Some(CantoFlor::Flor | CantoFlor::ContraflorAlResto) | None => 3,
    }
}

pub fn valor_querido_flor(historial: &[DeclaracionFlor], puntos_resto: u8) -> u8 {
    match historial.last().map(|declaracion| declaracion.canto) {
        Some(CantoFlor::Flor) => 3,
        Some(CantoFlor::Contraflor) => 6,
        Some(CantoFlor::ContraflorAlResto) => puntos_resto,
        None => 0,
    }
}

fn ganador_por_tantos(tantos: [u8; 2], mano: Jugador) -> Jugador {
    match tantos[0].cmp(&tantos[1]) {
        std::cmp::Ordering::Greater => Jugador::Humano,
        std::cmp::Ordering::Less => Jugador::Ia,
        std::cmp::Ordering::Equal => mano,
    }
}

fn determinar_ganador(bazas: &[ResultadoBaza], mano: Jugador) -> Option<Jugador> {
    match bazas {
        [] | [_] => None,
        [primera, segunda] => match (primera.ganador, segunda.ganador) {
            (Some(a), Some(b)) if a == b => Some(a),
            (None, Some(b)) => Some(b),
            (Some(a), None) => Some(a),
            _ => None,
        },
        [primera, segunda, tercera, ..] => {
            let humano = [primera, segunda, tercera]
                .iter()
                .filter(|baza| baza.ganador == Some(Jugador::Humano))
                .count();
            let ia = [primera, segunda, tercera]
                .iter()
                .filter(|baza| baza.ganador == Some(Jugador::Ia))
                .count();
            if humano >= 2 {
                Some(Jugador::Humano)
            } else if ia >= 2 {
                Some(Jugador::Ia)
            } else if primera.ganador.is_some() {
                primera.ganador
            } else if tercera.ganador.is_some() {
                tercera.ganador
            } else if segunda.ganador.is_some() {
                segunda.ganador
            } else {
                Some(mano)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::carta::Palo;

    fn c(valor: u8, palo: Palo) -> Carta {
        Carta::desde_numero(valor, palo).expect("valor válido de prueba")
    }

    fn ronda(mano: Jugador) -> Ronda {
        Ronda::new(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Oros), c(4, Palo::Copas)],
                vec![c(3, Palo::Copas), c(7, Palo::Bastos), c(5, Palo::Copas)],
            ],
            mano,
        )
    }

    fn jugar_baza(ronda: &mut Ronda, primero: (Jugador, Carta), segundo: (Jugador, Carta)) {
        ronda
            .aplicar(primero.0, Accion::Tirar(primero.1), 15)
            .unwrap();
        ronda
            .aplicar(segundo.0, Accion::Tirar(segundo.1), 15)
            .unwrap();
    }

    #[test]
    fn parda_en_segunda_da_la_ronda_a_quien_gano_la_primera() {
        let mut r = ronda(Jugador::Humano);
        jugar_baza(
            &mut r,
            (Jugador::Humano, c(2, Palo::Oros)),
            (Jugador::Ia, c(7, Palo::Bastos)),
        );
        jugar_baza(
            &mut r,
            (Jugador::Humano, c(3, Palo::Oros)),
            (Jugador::Ia, c(3, Palo::Copas)),
        );
        assert!(r.terminada);
        assert_eq!(r.ganador, Some(Jugador::Humano));
    }

    #[test]
    fn tres_pardas_dan_la_ronda_al_mano() {
        let mut r = Ronda::con_reglas(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Oros), c(4, Palo::Oros)],
                vec![c(3, Palo::Copas), c(2, Palo::Copas), c(4, Palo::Copas)],
            ],
            Jugador::Ia,
            ReglasJuego::para(ModoJuego::ConMentira),
        );
        for (valor, primero) in [(3, Jugador::Ia), (2, Jugador::Ia), (4, Jugador::Ia)] {
            jugar_baza(
                &mut r,
                (primero, c(valor, Palo::Copas)),
                (primero.otro(), c(valor, Palo::Oros)),
            );
        }
        assert_eq!(r.ganador, Some(Jugador::Ia));
    }

    #[test]
    fn cadena_completa_de_truco_llega_a_cuatro() {
        let mut r = ronda(Jugador::Humano);
        r.aplicar(Jugador::Humano, Accion::CantarTruco, 15).unwrap();
        r.aplicar(Jugador::Ia, Accion::CantarTruco, 15).unwrap();
        assert_eq!(r.nivel_truco, NivelTruco::Truco);
        r.aplicar(Jugador::Humano, Accion::CantarTruco, 15).unwrap();
        r.aplicar(Jugador::Ia, Accion::QuererTruco, 15).unwrap();
        assert_eq!(r.nivel_truco, NivelTruco::ValeCuatro);
    }

    #[test]
    fn envido_envido_real_suma_siete_si_es_querido() {
        let mut r = ronda(Jugador::Humano);
        r.aplicar(
            Jugador::Humano,
            Accion::CantarEnvido(CantoEnvido::Envido),
            15,
        )
        .unwrap();
        r.aplicar(
            Jugador::Ia,
            Accion::CantarEnvido(CantoEnvido::EnvidoEnvido),
            15,
        )
        .unwrap();
        r.aplicar(
            Jugador::Humano,
            Accion::CantarEnvido(CantoEnvido::RealEnvido),
            15,
        )
        .unwrap();
        r.aplicar(Jugador::Ia, Accion::QuererEnvido, 15).unwrap();
        assert!(matches!(r.envido, EstadoEnvido::Aceptado { puntos: 7, .. }));
    }

    #[test]
    fn envido_envido_no_puede_ser_el_primer_canto() {
        let mut r = ronda(Jugador::Humano);
        assert!(
            r.aplicar(
                Jugador::Humano,
                Accion::CantarEnvido(CantoEnvido::EnvidoEnvido),
                15,
            )
            .is_err()
        );
        assert_eq!(r.envido, EstadoEnvido::NoCantado);
    }

    #[test]
    fn flor_no_se_aplica_si_no_se_canta() {
        let r = Ronda::new(
            [
                vec![c(1, Palo::Oros), c(2, Palo::Oros), c(3, Palo::Oros)],
                vec![c(4, Palo::Copas), c(5, Palo::Espadas), c(6, Palo::Bastos)],
            ],
            Jugador::Humano,
        );
        assert!(tiene_flor(&r.manos_iniciales[0]));
        assert_eq!(r.flor, EstadoFlor::NoCantada);
    }

    #[test]
    fn solo_quien_acepto_el_truco_puede_retrucar() {
        let mut r = ronda(Jugador::Humano);
        r.aplicar(Jugador::Humano, Accion::CantarTruco, 15).unwrap();
        r.aplicar(Jugador::Ia, Accion::QuererTruco, 15).unwrap();

        assert!(r.aplicar(Jugador::Humano, Accion::CantarTruco, 15).is_err());
        r.aplicar(Jugador::Humano, Accion::Tirar(c(4, Palo::Copas)), 15)
            .unwrap();
        assert!(r.aplicar(Jugador::Ia, Accion::CantarTruco, 15).is_ok());
    }

    #[test]
    fn no_acepta_acciones_despues_de_terminar() {
        let mut r = ronda(Jugador::Humano);
        r.aplicar(Jugador::Humano, Accion::CantarTruco, 15).unwrap();
        r.aplicar(Jugador::Ia, Accion::NoQuererTruco, 15).unwrap();

        assert!(r.terminada);
        assert!(r.aplicar(Jugador::Ia, Accion::QuererTruco, 15).is_err());
    }

    #[test]
    fn envido_se_puede_iniciar_durante_toda_la_primera_baza() {
        let mut r = ronda(Jugador::Humano);
        r.aplicar(Jugador::Humano, Accion::Tirar(c(4, Palo::Copas)), 15)
            .unwrap();

        assert!(
            r.aplicar(
                Jugador::Humano,
                Accion::CantarEnvido(CantoEnvido::Envido),
                15,
            )
            .is_ok()
        );
    }

    #[test]
    fn flor_anula_un_envido_pendiente() {
        let mut r = Ronda::con_reglas(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(7, Palo::Copas), c(6, Palo::Copas), c(4, Palo::Copas)],
            ],
            Jugador::Humano,
            ReglasJuego::para(ModoJuego::Estricto),
        );
        r.aplicar(
            Jugador::Humano,
            Accion::CantarEnvido(CantoEnvido::Envido),
            15,
        )
        .unwrap();
        assert_eq!(
            r.acciones_legales(Jugador::Ia),
            vec![Accion::CantarFlor(CantoFlor::Flor)]
        );
        r.aplicar(Jugador::Ia, Accion::CantarFlor(CantoFlor::Flor), 15)
            .unwrap();

        assert!(matches!(r.envido, EstadoEnvido::AnuladoPorFlor { .. }));
        assert!(matches!(
            r.flor,
            EstadoFlor::SinOposicion {
                jugador: Jugador::Ia,
                ..
            }
        ));
    }

    #[test]
    fn modo_estricto_bloquea_envido_si_hay_flor() {
        let mut r = Ronda::new(
            [
                vec![c(7, Palo::Oros), c(6, Palo::Oros), c(4, Palo::Oros)],
                vec![c(3, Palo::Copas), c(2, Palo::Oros), c(4, Palo::Bastos)],
            ],
            Jugador::Humano,
        );

        assert!(
            r.aplicar(
                Jugador::Humano,
                Accion::CantarEnvido(CantoEnvido::Envido),
                15,
            )
            .is_err()
        );
    }

    #[test]
    fn modo_con_mentira_permite_reclamar_una_flor_oculta() {
        let mut r = Ronda::con_reglas(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(7, Palo::Copas), c(6, Palo::Copas), c(4, Palo::Copas)],
            ],
            Jugador::Humano,
            ReglasJuego::para(ModoJuego::ConMentira),
        );
        r.aplicar(
            Jugador::Humano,
            Accion::CantarEnvido(CantoEnvido::Envido),
            15,
        )
        .unwrap();
        r.aplicar(Jugador::Ia, Accion::QuererEnvido, 15).unwrap();
        r.aplicar(Jugador::Humano, Accion::PedirMostrarFlor, 15)
            .unwrap();

        let reclamo = r.reclamo_flor.expect("el reclamo fue resuelto");
        assert!(reclamo.tenia_flor);
        assert_eq!(reclamo.ganador, Jugador::Humano);
        assert_eq!(reclamo.puntos, 3);
    }

    #[test]
    fn apuestas_de_flor_pagan_el_ultimo_nivel_aceptado() {
        let flor = DeclaracionFlor {
            canto: CantoFlor::Flor,
            jugador: Jugador::Humano,
        };
        let contraflor = DeclaracionFlor {
            canto: CantoFlor::Contraflor,
            jugador: Jugador::Ia,
        };
        let al_resto = DeclaracionFlor {
            canto: CantoFlor::ContraflorAlResto,
            jugador: Jugador::Humano,
        };

        assert_eq!(valor_querido_flor(&[flor], 12), 3);
        assert_eq!(valor_querido_flor(&[flor, contraflor], 12), 6);
        assert_eq!(valor_querido_flor(&[flor, al_resto], 12), 12);
        assert_eq!(valor_no_querido_flor(&[flor, contraflor]), 3);
        assert_eq!(valor_no_querido_flor(&[flor, contraflor, al_resto]), 6);
    }

    #[test]
    fn un_reclamo_falso_favorece_al_acusado() {
        let mut r = Ronda::con_reglas(
            [
                vec![c(3, Palo::Oros), c(2, Palo::Copas), c(4, Palo::Bastos)],
                vec![c(7, Palo::Copas), c(6, Palo::Oros), c(4, Palo::Espadas)],
            ],
            Jugador::Ia,
            ReglasJuego::para(ModoJuego::ConMentira),
        );
        r.aplicar(Jugador::Ia, Accion::Tirar(c(7, Palo::Copas)), 15)
            .unwrap();
        r.aplicar(Jugador::Humano, Accion::PedirMostrarFlor, 15)
            .unwrap();

        let reclamo = r.reclamo_flor.expect("el reclamo fue resuelto");
        assert!(!reclamo.tenia_flor);
        assert_eq!(reclamo.ganador, Jugador::Ia);
        assert_eq!(reclamo.puntos, 1);
    }
}
