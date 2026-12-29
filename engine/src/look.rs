use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

macro_rules! choices {
    ($name:ident { $first:ident => $first_text:literal, $($item:ident => $text:literal),+ $(,)? }) => {
        #[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            #[default]
            $first,
            $($item),+
        }

        impl $name {
            pub const ALL: &[Self] = &[Self::$first, $(Self::$item),+];

            pub fn name(self) -> &'static str {
                match self {
                    Self::$first => $first_text,
                    $(Self::$item => $text),+
                }
            }
        }
    };
}

choices!(Layout {
    Calm => "Calm",
    Library => "Library",
    Stage => "Stage",
    Glass => "Liquid glass",
    Tiles => "Tiles",
});

choices!(Spacing { Normal => "Normal", Compact => "Compact", Airy => "Airy" });

choices!(Theme {
    Night => "Night Sky",
    Aurora => "Aurora",
    Ember => "Ember",
    Rosewood => "Rosewood",
    DeepSea => "Deep Sea",
    Moss => "Moss",
    Mono => "Mono",
    Daylight => "Daylight",
});

choices!(Backdrop {
    Stars => "Stars",
    Aurora => "Aurora",
    Gradient => "Gradient",
    Picture => "Your picture",
    Plain => "Plain",
});

choices!(Place {
    BottomRight => "Bottom right",
    BottomMiddle => "Bottom middle",
    BottomLeft => "Bottom left",
    TopLeft => "Top left",
    TopMiddle => "Top middle",
    TopRight => "Top right",
    RightSide => "Right side",
    LeftSide => "Left side",
});

impl Place {
    /// How far from the left and from the top, each from 0 to 1.
    pub fn at(self) -> (f32, f32) {
        let across = match self {
            Self::TopLeft | Self::BottomLeft | Self::LeftSide => 0.,
            Self::TopMiddle | Self::BottomMiddle => 0.5,
            Self::TopRight | Self::BottomRight | Self::RightSide => 1.,
        };
        let down = match self {
            Self::TopLeft | Self::TopMiddle | Self::TopRight => 0.,
            Self::LeftSide | Self::RightSide => 0.5,
            Self::BottomLeft | Self::BottomMiddle | Self::BottomRight => 1.,
        };
        (across, down)
    }

    pub fn beside(self) -> bool {
        matches!(self, Self::LeftSide | Self::RightSide)
    }
}

choices!(Shuffle {
    Order => "In order",
    Fresh => "Fresh",
    Random => "Random",
    Rediscover => "Rediscover",
});

impl Shuffle {
    pub fn mixes(self) -> bool {
        self != Self::Order
    }

    pub fn about(self) -> Option<&'static str> {
        match self {
            Self::Order => None,
            Self::Fresh => Some("Every song once"),
            Self::Random => Some("Pure chance"),
            Self::Rediscover => Some("Added long ago"),
        }
    }
}

choices!(PopupStyle { Card => "Card", Slim => "Slim" });
choices!(MiniStyle { Auto => "Auto", Card => "Card", Slim => "Slim", Tall => "Tall", Dot => "Dot" });

impl MiniStyle {
    /// Auto picks the shape that suits the place. Never answers Auto.
    pub fn shape(self, place: Option<Place>) -> Self {
        match (self, place) {
            (Self::Auto, Some(p)) if p.beside() => Self::Tall,
            (Self::Auto, Some(Place::TopMiddle | Place::BottomMiddle)) => Self::Slim,
            (Self::Auto, _) => Self::Card,
            (style, _) => style,
        }
    }
}

choices!(Gap { Small => "Small", None => "None", Big => "Big" });

impl Gap {
    pub fn wide(self) -> f32 {
        match self {
            Self::None => 0.,
            Self::Small => 20.,
            Self::Big => 48.,
        }
    }
}

pub const TEXT_SIZES: [u16; 4] = [90, 100, 110, 120];
pub const POPUP_SECONDS: [u8; 3] = [3, 5, 8];
pub const MINI_SIZE: (u16, u16) = (70, 140);
pub const MINI_SOLID: (u16, u16) = (35, 100);

pub fn picture_file() -> Option<std::path::PathBuf> {
    crate::system::app_dir().map(|d| d.join("background"))
}

pub fn forget_picture() {
    if let Some(path) = picture_file() {
        let _ = std::fs::remove_file(path);
    }
}

pub fn or_usual<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(from: D) -> Result<T, D::Error> {
    Ok(keep_known(serde_json::Value::deserialize(from)?))
}

pub fn keep_known<T: DeserializeOwned + Default>(mut saved: serde_json::Value) -> T {
    if let Ok(whole) = serde_json::from_value(saved.clone()) {
        return whole;
    }
    if let Some(fields) = saved.as_object_mut() {
        fields.retain(|name, value| serde_json::from_value::<T>(serde_json::json!({ name: value })).is_ok());
    }
    serde_json::from_value(saved).unwrap_or_default()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Picture {
    pub name: String,
    pub stamp: u64,
    pub moves: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Look {
    #[serde(deserialize_with = "or_usual")]
    pub layout: Layout,
    #[serde(deserialize_with = "or_usual")]
    pub spacing: Spacing,
    #[serde(deserialize_with = "or_usual")]
    pub theme: Theme,
    #[serde(deserialize_with = "or_usual")]
    pub backdrop: Backdrop,
    pub moving: bool,
    /// The background takes some colour from the cover.
    pub cover_tint: bool,
    /// No animation that isn't needed.
    pub still: bool,
    pub picture: Option<Picture>,
    pub dim: u8,
    pub blur: u8,
    pub font: Option<String>,
    pub text_pct: u16,
}

impl Default for Look {
    fn default() -> Self {
        Self { layout: Layout::Calm, spacing: Spacing::Normal, theme: Theme::Night, backdrop: Backdrop::Stars, moving: false, cover_tint: true, still: false, picture: None, dim: 45, blur: 0, font: None, text_pct: 100 }
    }
}

impl Look {
    pub fn text(&self) -> u16 {
        if TEXT_SIZES.contains(&self.text_pct) { self.text_pct } else { 100 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Popup {
    #[serde(deserialize_with = "or_usual")]
    pub style: PopupStyle,
    #[serde(deserialize_with = "or_usual")]
    pub place: Place,
    pub seconds: u8,
}

impl Default for Popup {
    fn default() -> Self {
        Self { style: PopupStyle::Card, place: Place::BottomRight, seconds: 5 }
    }
}

impl Popup {
    pub fn seconds(&self) -> u8 {
        if POPUP_SECONDS.contains(&self.seconds) { self.seconds } else { 5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Mini {
    #[serde(deserialize_with = "or_usual")]
    pub style: MiniStyle,
    #[serde(deserialize_with = "or_usual")]
    pub place: Place,
    #[serde(deserialize_with = "or_usual")]
    pub gap: Gap,
    /// Where the screen it is on begins. None is the main one.
    pub screen: Option<(f32, f32)>,
    /// Stays even when a game or a film fills the screen.
    pub over_games: bool,
    pub size_pct: u16,
    pub solid_pct: u16,
    pub time: bool,
    pub volume: bool,
    pub like: bool,
    pub stay_open: bool,
}

impl Default for Mini {
    fn default() -> Self {
        Self { style: MiniStyle::Auto, place: Place::TopRight, gap: Gap::Small, screen: None, over_games: false, size_pct: 100, solid_pct: 100, time: true, volume: false, like: true, stay_open: false }
    }
}

impl Mini {
    pub fn size(&self) -> f32 {
        f32::from(self.size_pct.clamp(MINI_SIZE.0, MINI_SIZE.1)) / 100.
    }

    pub fn solid(&self) -> f32 {
        f32::from(self.solid_pct.clamp(MINI_SOLID.0, MINI_SOLID.1)) / 100.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_this_version_does_not_know_falls_back_alone() {
        let look: Look = serde_json::from_str(r#"{"theme":"Plaid","backdrop":"Aurora","dim":10}"#).unwrap();
        assert_eq!((look.theme, look.backdrop, look.dim, look.text()), (Theme::Night, Backdrop::Aurora, 10, 100));
        let mini: Mini = serde_json::from_str(r#"{"style":7,"size_pct":900,"solid_pct":1}"#).unwrap();
        assert_eq!((mini.style, mini.size(), mini.solid()), (MiniStyle::Auto, 1.4, 0.35));
        assert_eq!(Popup { seconds: 60, ..Default::default() }.seconds(), 5);
    }

    #[test]
    fn auto_picks_a_shape_for_each_place() {
        let shape = |place| MiniStyle::Auto.shape(place);
        assert_eq!(shape(Some(Place::LeftSide)), MiniStyle::Tall);
        assert_eq!(shape(Some(Place::TopMiddle)), MiniStyle::Slim);
        assert_eq!([shape(Some(Place::TopLeft)), shape(None)], [MiniStyle::Card; 2]);
        assert_eq!(MiniStyle::Dot.shape(Some(Place::LeftSide)), MiniStyle::Dot);
    }

    #[test]
    fn choices_survive_saving() {
        for &theme in Theme::ALL {
            let look = Look { theme, moving: true, ..Default::default() };
            assert_eq!(serde_json::from_str::<Look>(&serde_json::to_string(&look).unwrap()).unwrap(), look);
        }
    }
}
