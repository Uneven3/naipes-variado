use rand::Rng;

use crate::model::{
    Accion, CantoEnvido, CantoFlor, EstadoEnvido, EstadoFlor, Jugador, ModoJuego, NivelTruco,
    Ronda,
    carta::calcular_envido,
    carta::{calcular_flor, tiene_flor},
    ronda::{siguientes_cantos_envido, siguientes_cantos_flor},
};

pub fn decidir(ronda: &Ronda) -> Option<Accion> {
    let legales = ronda.acciones_legales(Jugador::Ia);
    if legales.is_empty() {
        return None;
    }
    if ronda.reglas.modo == ModoJuego::Estricto
        && legales.contains(&Accion::CantarFlor(CantoFlor::Flor))
    {
        return Some(Accion::CantarFlor(CantoFlor::Flor));
    }
    if legales.contains(&Accion::PedirMostrarFlor) && rand::rng().random_bool(0.12) {
        return Some(Accion::PedirMostrarFlor);
    }
    decidir_segun_politica(ronda)
        .filter(|accion| legales.contains(accion))
        .or_else(|| {
            legales
                .iter()
                .copied()
                .find(|accion| matches!(accion, Accion::Tirar(_)))
        })
}

fn decidir_segun_politica(ronda: &Ronda) -> Option<Accion> {
    let yo = Jugador::Ia;

    if let Some((cantado_por, historial)) = ronda.flor.pendiente() {
        if cantado_por != yo {
            let tantos = calcular_flor(&ronda.manos_iniciales[yo.indice()]);
            let legales = siguientes_cantos_flor(historial);
            if tantos >= 33
                && let Some(canto) = legales.first()
            {
                return Some(Accion::CantarFlor(*canto));
            }
            return Some(if tantos >= 27 {
                Accion::QuererFlor
            } else {
                Accion::NoQuererFlor
            });
        }
        return None;
    }

    if let Some((cantado_por, historial)) = ronda.envido.pendiente() {
        if cantado_por != yo {
            let tantos = calcular_envido(&ronda.manos_iniciales[yo.indice()]);
            let legales = siguientes_cantos_envido(historial);
            if tantos >= 32
                && let Some(canto) = legales.first()
            {
                return Some(Accion::CantarEnvido(*canto));
            }
            return Some(if tantos >= 26 {
                Accion::QuererEnvido
            } else {
                Accion::NoQuererEnvido
            });
        }
        return None;
    }

    if let Some(pendiente) = ronda.truco_pendiente {
        if pendiente.cantado_por != yo {
            if debe_subir_truco(ronda) {
                return Some(Accion::CantarTruco);
            }
            return Some(if debe_querer_truco(ronda) {
                Accion::QuererTruco
            } else {
                Accion::NoQuererTruco
            });
        }
        return None;
    }

    if ronda.terminada || ronda.turno != yo {
        return None;
    }

    if ronda.bazas.is_empty()
        && matches!(ronda.flor, EstadoFlor::NoCantada)
        && matches!(ronda.envido, EstadoEnvido::NoCantado)
        && tiene_flor(&ronda.manos_iniciales[yo.indice()])
        && (ronda.reglas.modo == ModoJuego::Estricto || rand::rng().random_bool(0.65))
    {
        return Some(Accion::CantarFlor(CantoFlor::Flor));
    }

    if ronda.bazas.is_empty()
        && matches!(ronda.envido, EstadoEnvido::NoCantado)
        && matches!(ronda.flor, EstadoFlor::NoCantada)
    {
        let tantos = calcular_envido(&ronda.manos_iniciales[yo.indice()]);
        if tantos >= 32 {
            return Some(Accion::CantarEnvido(CantoEnvido::RealEnvido));
        }
        if tantos >= 28 {
            return Some(Accion::CantarEnvido(CantoEnvido::Envido));
        }
    }

    if ronda.nivel_truco != NivelTruco::ValeCuatro && debe_cantar_truco(ronda) {
        return Some(Accion::CantarTruco);
    }

    elegir_carta(ronda).map(Accion::Tirar)
}

fn poderes(ronda: &Ronda) -> Vec<u8> {
    ronda.manos[Jugador::Ia.indice()]
        .iter()
        .map(|carta| carta.poder())
        .collect()
}

fn debe_querer_truco(ronda: &Ronda) -> bool {
    let poderes = poderes(ronda);
    let Some(maximo) = poderes.iter().copied().max() else {
        return false;
    };
    let suma: u8 = poderes.iter().sum();
    let primera = ronda.bazas.first().and_then(|baza| baza.ganador);
    if primera == Some(Jugador::Ia) {
        maximo >= 5
    } else if primera.is_none() && ronda.bazas.len() == 1 {
        maximo >= 8
    } else {
        maximo >= 11 || suma >= 18
    }
}

fn debe_subir_truco(ronda: &Ronda) -> bool {
    let Some(pendiente) = ronda.truco_pendiente else {
        return false;
    };
    if pendiente.nivel.siguiente().is_none() {
        return false;
    }
    let Some(maximo) = poderes(ronda).into_iter().max() else {
        return false;
    };
    let mut rng = rand::rng();
    maximo >= 12 && rng.random_bool(0.5)
        || ronda.bazas.first().and_then(|baza| baza.ganador) == Some(Jugador::Ia)
            && maximo >= 11
            && rng.random_bool(0.3)
}

fn debe_cantar_truco(ronda: &Ronda) -> bool {
    let Some(maximo) = poderes(ronda).into_iter().max() else {
        return false;
    };
    let mut rng = rand::rng();
    ronda.nivel_truco == NivelTruco::Ninguno
        && (maximo >= 12 && rng.random_bool(0.7)
            || ronda.bazas.first().and_then(|baza| baza.ganador) == Some(Jugador::Ia)
                && maximo >= 9
                && rng.random_bool(0.5))
}

fn elegir_carta(ronda: &Ronda) -> Option<crate::model::Carta> {
    let mut mano = ronda.manos[Jugador::Ia.indice()].clone();
    mano.sort_unstable_by_key(|carta| carta.poder());
    let primera = ronda.bazas.first().and_then(|baza| baza.ganador);

    let Some(pendiente) = ronda.carta_pendiente else {
        if primera == Some(Jugador::Ia) || primera.is_none() && ronda.bazas.len() == 1 {
            return mano.last().copied();
        }
        return mano.first().copied();
    };

    if primera == Some(Jugador::Ia)
        && ronda.bazas.len() == 1
        && let Some(carta) = mano
            .iter()
            .copied()
            .find(|carta| carta.poder() >= pendiente.carta.poder())
    {
        return Some(carta);
    }
    mano.iter()
        .copied()
        .find(|carta| carta.poder() > pendiente.carta.poder())
        .or_else(|| {
            mano.iter()
                .copied()
                .find(|carta| carta.poder() == pendiente.carta.poder())
        })
        .or_else(|| mano.first().copied())
}

#[cfg(test)]
mod tests {
    use crate::model::{Carta, carta::Palo};

    use super::*;

    fn c(valor: u8, palo: Palo) -> Carta {
        Carta::desde_numero(valor, palo).expect("valor válido de prueba")
    }

    #[test]
    fn ia_usa_la_menor_carta_que_gana() {
        let mut ronda = Ronda::new(
            [
                vec![c(5, Palo::Oros), c(4, Palo::Copas), c(6, Palo::Bastos)],
                vec![c(3, Palo::Copas), c(2, Palo::Espadas), c(4, Palo::Bastos)],
            ],
            Jugador::Humano,
        );
        ronda
            .aplicar(Jugador::Humano, Accion::Tirar(c(5, Palo::Oros)), 15)
            .unwrap();
        assert_eq!(elegir_carta(&ronda), Some(c(2, Palo::Espadas)));
    }
}
