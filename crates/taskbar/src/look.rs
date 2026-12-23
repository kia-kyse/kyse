//! The message Kyse sends to the DLL.

use windows::core::GUID;

/// Class of the window that receives the messages. It carries the version of
/// the message: an old DLL still loaded after updating Kyse doesn't receive the
/// new one.
pub const CLASS_NAME: &str = "Kyse.Taskbar.3";
/// `COPYDATASTRUCT::dwData`.
pub const COPYDATA_ID: usize = 0x4B59_5345;
pub const TAP_CLSID: GUID = GUID::from_u128(0x7a3d0c5e_52f1_4c9b_9e38_6b1f0d2ac417);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// The Windows one.
    #[default]
    Normal,
    Clear,
    Tint,
    Acrylic,
}

/// How the taskbar looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    pub style: Style,
    /// `0xAARRGGBB`; the alpha is how strong the color is.
    pub color: u32,
    /// Removes the line that separates the taskbar from the desktop.
    pub hide_line: bool,
    /// Kyse's process: when it ends, the taskbar goes back to its look.
    pub owner: u32,
}

/// The whole message: the general look and that of the taskbars that have
/// another, each one by its window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Looks {
    pub all: Look,
    pub bars: Vec<(u64, Look)>,
}

impl Looks {
    /// Nobody has that many displays: a longer message isn't Kyse's.
    const MAX_BARS: usize = 32;
    const ENTRY: usize = 8 + Look::BYTES;

    pub fn of(&self, bar: u64) -> Look {
        self.bars.iter().find(|(b, _)| *b == bar).map_or(self.all, |(_, look)| *look)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.all.to_bytes().to_vec();
        for (bar, look) in self.bars.iter().take(Self::MAX_BARS) {
            out.extend_from_slice(&bar.to_le_bytes());
            out.extend_from_slice(&look.to_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (all, rest) = bytes.split_at_checked(Look::BYTES)?;
        if rest.len() % Self::ENTRY != 0 || rest.len() / Self::ENTRY > Self::MAX_BARS {
            return None;
        }
        let bars = rest.chunks_exact(Self::ENTRY).map(|entry| {
            let (bar, look) = entry.split_at_checked(8)?;
            Some((u64::from_le_bytes(bar.try_into().ok()?), Look::from_bytes(look)?))
        });
        Some(Self { all: Look::from_bytes(all)?, bars: bars.collect::<Option<_>>()? })
    }
}

impl Look {
    pub const BYTES: usize = 16;

    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut out = [0u8; Self::BYTES];
        let values = [self.style as u32, self.color, self.hide_line as u32, self.owner];
        for (chunk, v) in out.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::BYTES {
            return None;
        }
        let mut values = bytes.chunks_exact(4).filter_map(|c| c.try_into().ok().map(u32::from_le_bytes));
        let style = match values.next()? {
            0 => Style::Normal,
            1 => Style::Clear,
            2 => Style::Tint,
            3 => Style::Acrylic,
            _ => return None,
        };
        Some(Self { style, color: values.next()?, hide_line: values.next()? != 0, owner: values.next()? })
    }

    /// The background brush, in XAML. `None`: the Windows one.
    pub fn brush(&self) -> Option<String> {
        const NS: &str = "xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"";
        let alpha = self.color >> 24;
        let rgb = self.color & 0xFF_FFFF;
        match self.style {
            Style::Normal => None,
            Style::Clear => Some(format!("<SolidColorBrush {NS} Color=\"#00000000\"/>")),
            Style::Tint => Some(format!("<SolidColorBrush {NS} Color=\"#{:08X}\"/>", self.color)),
            Style::Acrylic => Some(format!(
                "<AcrylicBrush {NS} BackgroundSource=\"HostBackdrop\" TintColor=\"#FF{rgb:06X}\" TintOpacity=\"{:.2}\" FallbackColor=\"#{:02X}{rgb:06X}\"/>",
                alpha as f32 / 255.0,
                alpha.max(0xC0),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_round_trip() {
        for style in [Style::Normal, Style::Clear, Style::Tint, Style::Acrylic] {
            let look = Look { style, color: 0x8011_2233, hide_line: true, owner: 42 };
            assert_eq!(Look::from_bytes(&look.to_bytes()), Some(look));
        }
        assert_eq!(Look::from_bytes(&[0; 15]), None);
        let mut bad = Look::default().to_bytes();
        bad[0] = 9;
        assert_eq!(Look::from_bytes(&bad), None);
    }

    #[test]
    fn every_bar_gets_its_look() {
        let tint = Look { style: Style::Tint, color: 1, hide_line: true, owner: 7 };
        let looks = Looks { all: Look { owner: 7, ..Look::default() }, bars: vec![(0x1_0002_0003, tint), (5, Look::default())] };
        let bytes = looks.to_bytes();
        assert_eq!(Looks::from_bytes(&bytes), Some(looks.clone()));
        assert_eq!((looks.of(0x1_0002_0003), looks.of(9)), (tint, looks.all));
        for bad in [&bytes[..bytes.len() - 1], &bytes[..10], &[]] {
            assert_eq!(Looks::from_bytes(bad), None);
        }
        assert_eq!(Looks::from_bytes(&vec![0; Look::BYTES + 24 * 33]), None);
    }

    #[test]
    fn brushes_are_what_xaml_expects() {
        let look = |style| Look { style, color: 0x8011_2233, ..Look::default() };
        assert_eq!(look(Style::Normal).brush(), None);
        assert!(look(Style::Tint).brush().unwrap().contains("Color=\"#80112233\""));
        let acrylic = look(Style::Acrylic).brush().unwrap();
        assert!(acrylic.contains("TintColor=\"#FF112233\" TintOpacity=\"0.50\" FallbackColor=\"#C0112233\""), "{acrylic}");
    }
}
