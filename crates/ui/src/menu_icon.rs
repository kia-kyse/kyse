//! The icons of Kyse's options in the File Explorer menu: the same drawings as
//! in Settings, as `.ico` files. They come from the icon font of this Windows,
//! which can't be shipped with Kyse, so each PC draws its own.

use anyhow::Result;
use kyse_core::MenuItem;

use crate::gfx::{rect, rgba, Align, Font, Gfx, Surface};

/// Pixels at 100, 125, 150, 200 and 300 %.
const SIZES: [i32; 5] = [16, 20, 24, 32, 48];
/// The blue of the logo, a bit lighter: it can be seen on the light menu and on
/// the dark one, so it doesn't have to change with the theme.
const COLOR: [u8; 3] = [0x1A, 0x8A, 0xD0];

pub struct MenuIcons {
    sizes: Vec<(Gfx, Surface)>,
}

impl MenuIcons {
    pub fn new() -> Result<Self> {
        let sizes = SIZES.iter().map(|&n| Ok((Gfx::new(96.0 * n as f32 / 16.0)?, Surface::new(n, n)?))).collect::<Result<_>>()?;
        Ok(Self { sizes })
    }

    /// The `.ico` file of an option.
    pub fn draw(&mut self, item: MenuItem) -> Result<Vec<u8>> {
        let icon = crate::settings::module_icon(item.module()).to_string();
        let mut images = Vec::new();
        for (gfx, surface) in &mut self.sizes {
            gfx.frame(surface, |p| p.text(&icon, Font::Icon, rect(0.0, 0.0, 16.0, 16.0), Align::Center, rgba(1.0, 1.0, 1.0, 1.0), 1.0))?;
            let alpha: Vec<u8> = surface.pixels().chunks_exact(4).map(|p| p[3]).collect();
            images.push((surface.width as u32, bitmap(&alpha, surface.width as usize)));
        }
        Ok(ico(&images))
    }
}

/// One color with that transparency, the way it goes inside an `.ico`: from
/// bottom to top, and with an old-style mask nobody looks at anymore.
fn bitmap(alpha: &[u8], n: usize) -> Vec<u8> {
    let mask = n.div_ceil(32) * 4 * n;
    let mut out = Vec::with_capacity(40 + n * n * 4 + mask);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(n as u32 * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    let [r, g, b] = COLOR;
    for row in alpha.chunks_exact(n).rev() {
        out.extend(row.iter().flat_map(|a| [b, g, r, *a]));
    }
    out.resize(out.len() + mask, 0);
    out
}

fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut at = 6 + 16 * images.len();
    for (n, data) in images {
        out.extend_from_slice(&[*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_has_its_own_icon() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, LR_DEFAULTCOLOR};
        let mut icons = MenuIcons::new().unwrap();
        let mut seen = std::collections::HashSet::new();
        for item in MenuItem::ALL {
            let file = icons.draw(item).unwrap();
            for (i, n) in SIZES.into_iter().enumerate() {
                let entry = &file[6 + 16 * i..][..16];
                let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
                let image = &file[number(12)..][..number(8)];
                let icon = unsafe { CreateIconFromResourceEx(image, true, 0x0003_0000, n, n, LR_DEFAULTCOLOR) }.expect("Windows understands it");
                unsafe { DestroyIcon(icon) }.unwrap();
                let visible = image[40..][..(n * n * 4) as usize].chunks_exact(4).filter(|p| p[3] > 128).count();
                assert!(visible > n as usize, "{item:?} at {n}: nothing can be seen");
            }
            assert!(seen.insert(file), "{item:?} repeats an icon");
        }
    }
}
