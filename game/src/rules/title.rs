//! The games whose fighters and stages can meet.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Title {
    T3,
    Ttt,
    T4,
    Vf4,
    Doa2,
    Br1,
    Br2,
    Br3,
    Tobal2,
    Sc2,
    Mkd,
    LastBronx,
    Ehrgeiz,
    Garouden,
    T5,
    KofMi2,
    SfEx3,
    RivalSchools,
    Toshinden2,
    ZeroDivide,
    Budokai3,
    BushidoBlade2,
    Doa3,
    TaoFeng,
}

impl Title {
    pub const ALL: [Self; 24] = [
        Self::T3,
        Self::Ttt,
        Self::T4,
        Self::Vf4,
        Self::Doa2,
        Self::Br1,
        Self::Br2,
        Self::Br3,
        Self::Tobal2,
        Self::Sc2,
        Self::Mkd,
        Self::LastBronx,
        Self::Ehrgeiz,
        Self::Garouden,
        Self::T5,
        Self::KofMi2,
        Self::SfEx3,
        Self::RivalSchools,
        Self::Toshinden2,
        Self::ZeroDivide,
        Self::Budokai3,
        Self::BushidoBlade2,
        Self::Doa3,
        Self::TaoFeng,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::T3 => "Tekken 3",
            Self::Ttt => "Tekken Tag Tournament",
            Self::T4 => "Tekken 4",
            Self::Vf4 => "Virtua Fighter 4 Evolution",
            Self::Doa2 => "Dead or Alive 2 Hardcore",
            Self::Br1 => "Bloody Roar",
            Self::Br2 => "Bloody Roar 2",
            Self::Br3 => "Bloody Roar 3",
            Self::Tobal2 => "Tobal 2",
            Self::Sc2 => "Soulcalibur II",
            Self::Mkd => "Mortal Kombat: Deception",
            Self::LastBronx => "Last Bronx",
            Self::Ehrgeiz => "Ehrgeiz",
            Self::Garouden => "Garouden Breakblow",
            Self::T5 => "Tekken 5",
            Self::KofMi2 => "KOF: Maximum Impact 2",
            Self::SfEx3 => "Street Fighter EX3",
            Self::RivalSchools => "Rival Schools",
            Self::Toshinden2 => "Battle Arena Toshinden 2",
            Self::ZeroDivide => "Zero Divide",
            Self::Budokai3 => "Dragon Ball Z: Budokai 3",
            Self::BushidoBlade2 => "Bushido Blade 2",
            Self::Doa3 => "Dead or Alive 3",
            Self::TaoFeng => "Tao Feng",
        }
    }
    /// Its folder under packs/ and its name in a selection.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::T3 => "t3",
            Self::Ttt => "ttt",
            Self::T4 => "t4",
            Self::Vf4 => "vf4",
            Self::Doa2 => "doa2",
            Self::Br1 => "br1",
            Self::Br2 => "br2",
            Self::Br3 => "br3",
            Self::Tobal2 => "tobal2",
            Self::Sc2 => "sc2",
            Self::Mkd => "mkd",
            Self::LastBronx => "lastbronx",
            Self::Ehrgeiz => "ehrgeiz",
            Self::Garouden => "garouden",
            Self::T5 => "t5",
            Self::KofMi2 => "kofmi2",
            Self::SfEx3 => "sfex3",
            Self::RivalSchools => "rivalschools",
            Self::Toshinden2 => "toshinden2",
            Self::ZeroDivide => "zerodivide",
            Self::Budokai3 => "budokai3",
            Self::BushidoBlade2 => "bushidoblade2",
            Self::Doa3 => "doa3",
            Self::TaoFeng => "taofeng",
        }
    }
    pub fn from_kind(kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.kind() == kind)
    }
}
