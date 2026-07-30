use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Palo {
    Oros,
    Copas,
    Espadas,
    Bastos,
}

impl Palo {
    pub const TODOS: [Self; 4] = [Self::Oros, Self::Copas, Self::Espadas, Self::Bastos];

    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Oros => "Oros",
            Self::Copas => "Copas",
            Self::Espadas => "Espadas",
            Self::Bastos => "Bastos",
        }
    }

    const fn base_asset(self) -> u8 {
        match self {
            Self::Oros => 0,
            Self::Copas => 10,
            Self::Espadas => 20,
            Self::Bastos => 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ValorCarta {
    As,
    Dos,
    Tres,
    Cuatro,
    Cinco,
    Seis,
    Siete,
    Sota,
    Caballo,
    Rey,
}

impl ValorCarta {
    pub const TODOS: [Self; 10] = [
        Self::As,
        Self::Dos,
        Self::Tres,
        Self::Cuatro,
        Self::Cinco,
        Self::Seis,
        Self::Siete,
        Self::Sota,
        Self::Caballo,
        Self::Rey,
    ];

    pub const fn numero(self) -> u8 {
        match self {
            Self::As => 1,
            Self::Dos => 2,
            Self::Tres => 3,
            Self::Cuatro => 4,
            Self::Cinco => 5,
            Self::Seis => 6,
            Self::Siete => 7,
            Self::Sota => 10,
            Self::Caballo => 11,
            Self::Rey => 12,
        }
    }

    #[cfg(test)]
    pub const fn desde_numero(numero: u8) -> Option<Self> {
        match numero {
            1 => Some(Self::As),
            2 => Some(Self::Dos),
            3 => Some(Self::Tres),
            4 => Some(Self::Cuatro),
            5 => Some(Self::Cinco),
            6 => Some(Self::Seis),
            7 => Some(Self::Siete),
            10 => Some(Self::Sota),
            11 => Some(Self::Caballo),
            12 => Some(Self::Rey),
            _ => None,
        }
    }

    const fn valor_envido(self) -> u8 {
        match self {
            Self::As => 1,
            Self::Dos => 2,
            Self::Tres => 3,
            Self::Cuatro => 4,
            Self::Cinco => 5,
            Self::Seis => 6,
            Self::Siete => 7,
            Self::Sota | Self::Caballo | Self::Rey => 0,
        }
    }

    const fn offset_asset(self) -> u8 {
        match self {
            Self::As => 1,
            Self::Dos => 2,
            Self::Tres => 3,
            Self::Cuatro => 4,
            Self::Cinco => 5,
            Self::Seis => 6,
            Self::Siete => 7,
            Self::Sota => 8,
            Self::Caballo => 9,
            Self::Rey => 10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Carta {
    valor: ValorCarta,
    palo: Palo,
}

impl Carta {
    pub const fn new(valor: ValorCarta, palo: Palo) -> Self {
        Self { valor, palo }
    }

    #[cfg(test)]
    pub fn desde_numero(valor: u8, palo: Palo) -> Result<Self, ValorCartaInvalido> {
        ValorCarta::desde_numero(valor)
            .map(|valor| Self::new(valor, palo))
            .ok_or(ValorCartaInvalido(valor))
    }

    pub const fn valor_envido(self) -> u8 {
        self.valor.valor_envido()
    }

    pub fn poder(self) -> u8 {
        match (self.valor, self.palo) {
            (ValorCarta::As, Palo::Espadas) => 14,
            (ValorCarta::As, Palo::Bastos) => 13,
            (ValorCarta::Siete, Palo::Espadas) => 12,
            (ValorCarta::Siete, Palo::Oros) => 11,
            (ValorCarta::Tres, _) => 10,
            (ValorCarta::Dos, _) => 9,
            (ValorCarta::As, _) => 8,
            (ValorCarta::Rey, _) => 7,
            (ValorCarta::Caballo, _) => 6,
            (ValorCarta::Sota, _) => 5,
            (ValorCarta::Siete, _) => 4,
            (ValorCarta::Seis, _) => 3,
            (ValorCarta::Cinco, _) => 2,
            (ValorCarta::Cuatro, _) => 1,
        }
    }

    pub fn numero_asset(self) -> u8 {
        self.palo.base_asset() + self.valor.offset_asset()
    }

    pub fn asset_path(self) -> String {
        format!("cartas/{}.png", self.numero_asset())
    }
}

impl fmt::Display for Carta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} de {}", self.valor.numero(), self.palo.nombre())
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValorCartaInvalido(pub u8);

#[cfg(test)]
impl fmt::Display for ValorCartaInvalido {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} no pertenece a la baraja española de Truco", self.0)
    }
}

#[cfg(test)]
impl std::error::Error for ValorCartaInvalido {}

pub fn calcular_envido(mano: &[Carta]) -> u8 {
    let mut mejor = 0;
    for palo in Palo::TODOS {
        let mut valores: Vec<u8> = mano
            .iter()
            .copied()
            .filter(|carta| carta.palo == palo)
            .map(Carta::valor_envido)
            .collect();
        valores.sort_unstable_by(|a, b| b.cmp(a));
        if valores.len() >= 2 {
            mejor = mejor.max(20 + valores[0] + valores[1]);
        }
    }
    if mejor == 0 {
        mano.iter()
            .copied()
            .map(Carta::valor_envido)
            .max()
            .unwrap_or(0)
    } else {
        mejor
    }
}

pub fn tiene_flor(mano: &[Carta]) -> bool {
    mano.len() == 3 && mano.iter().all(|carta| carta.palo == mano[0].palo)
}

pub fn calcular_flor(mano: &[Carta]) -> u8 {
    20 + mano.iter().copied().map(Carta::valor_envido).sum::<u8>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(valor: u8, palo: Palo) -> Carta {
        Carta::desde_numero(valor, palo).expect("valor válido de prueba")
    }

    #[test]
    fn jerarquia_principal_es_correcta() {
        let ancho = c(1, Palo::Espadas);
        let basto = c(1, Palo::Bastos);
        let siete = c(7, Palo::Espadas);
        let tres = c(3, Palo::Copas);
        assert!(ancho.poder() > basto.poder());
        assert!(basto.poder() > siete.poder());
        assert!(siete.poder() > tres.poder());
        assert_eq!(c(3, Palo::Oros).poder(), c(3, Palo::Bastos).poder());
    }

    #[test]
    fn calcula_envido_y_flor() {
        let mano = [c(7, Palo::Oros), c(6, Palo::Oros), c(12, Palo::Copas)];
        assert_eq!(calcular_envido(&mano), 33);
        assert!(!tiene_flor(&mano));

        let flor = [c(7, Palo::Bastos), c(6, Palo::Bastos), c(12, Palo::Bastos)];
        assert!(tiene_flor(&flor));
        assert_eq!(calcular_flor(&flor), 33);
        assert_eq!(calcular_envido(&flor), 33);
    }

    #[test]
    fn mapeo_de_assets_cubre_bloques_originales() {
        assert_eq!(c(1, Palo::Oros).numero_asset(), 1);
        assert_eq!(c(12, Palo::Oros).numero_asset(), 10);
        assert_eq!(c(1, Palo::Espadas).numero_asset(), 21);
        assert_eq!(c(7, Palo::Bastos).numero_asset(), 37);
    }

    #[test]
    fn rechaza_valores_que_no_pertenecen_al_mazo() {
        assert!(Carta::desde_numero(8, Palo::Oros).is_err());
        assert!(Carta::desde_numero(9, Palo::Oros).is_err());
    }
}
