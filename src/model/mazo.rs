use rand::seq::SliceRandom;

use super::carta::{Carta, Palo, ValorCarta};

pub fn crear_mazo() -> Vec<Carta> {
    let mut mazo = Vec::with_capacity(40);
    for palo in Palo::TODOS {
        for valor in ValorCarta::TODOS {
            mazo.push(Carta::new(valor, palo));
        }
    }
    mazo
}

pub fn repartir() -> [Vec<Carta>; 2] {
    let mut mazo = crear_mazo();
    mazo.shuffle(&mut rand::rng());

    let mut manos = [Vec::with_capacity(3), Vec::with_capacity(3)];
    for (turno, carta) in mazo.into_iter().take(6).enumerate() {
        manos[turno % 2].push(carta);
    }
    manos
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn mazo_tiene_cuarenta_cartas_unicas() {
        let mazo = crear_mazo();
        assert_eq!(mazo.len(), 40);
        assert_eq!(mazo.iter().copied().collect::<HashSet<_>>().len(), 40);
    }
}
