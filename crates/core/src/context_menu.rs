//! Kyse's submenu in the right-click menu of File Explorer (Settings › Context
//! menu). Each option belongs to a feature: it is there while the feature is
//! added and on, unless it was taken off the menu.

use serde::{Deserialize, Serialize};

use crate::modules::Module;
use crate::Config;

/// In the order of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuItem {
    WhoUses,
    ToPhone,
    ToShelf,
    Rename,
    IntoNewFolder,
    ConvertImage,
    CopyText,
    EmptyFolder,
    UnpackFolder,
    SortFiles,
    EmptySubfolders,
    Duplicates,
}

/// What an option is offered on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// Files and folders, one or many.
    Anything,
    /// Files, one or many.
    Files,
    Images,
    /// One folder at a time.
    Folder,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextMenuConfig {
    /// Options taken off the menu whose feature is still on.
    #[serde(deserialize_with = "read_hidden")]
    pub hidden: Vec<MenuItem>,
}

/// An unknown name is ignored, instead of treating the whole configuration as
/// broken.
fn read_hidden<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<MenuItem>, D::Error> {
    Ok(Vec::<String>::deserialize(d)?.iter().filter_map(|name| MenuItem::from_id(name)).collect())
}

impl MenuItem {
    pub const ALL: [MenuItem; 12] = [
        MenuItem::WhoUses,
        MenuItem::ToPhone,
        MenuItem::ToShelf,
        MenuItem::Rename,
        MenuItem::IntoNewFolder,
        MenuItem::ConvertImage,
        MenuItem::CopyText,
        MenuItem::EmptyFolder,
        MenuItem::UnpackFolder,
        MenuItem::SortFiles,
        MenuItem::EmptySubfolders,
        MenuItem::Duplicates,
    ];

    /// Its name in the configuration, the registry and the command line.
    pub fn id(self) -> &'static str {
        match self {
            MenuItem::WhoUses => "who_uses",
            MenuItem::ToPhone => "to_phone",
            MenuItem::ToShelf => "to_shelf",
            MenuItem::Rename => "rename",
            MenuItem::IntoNewFolder => "into_new_folder",
            MenuItem::ConvertImage => "convert_image",
            MenuItem::CopyText => "copy_text",
            MenuItem::EmptyFolder => "empty_folder",
            MenuItem::UnpackFolder => "unpack_folder",
            MenuItem::SortFiles => "sort_files",
            MenuItem::EmptySubfolders => "empty_subfolders",
            MenuItem::Duplicates => "duplicates",
        }
    }

    pub fn from_id(id: &str) -> Option<MenuItem> {
        MenuItem::ALL.into_iter().find(|i| i.id() == id)
    }

    /// The feature it comes with.
    pub fn module(self) -> Module {
        match self {
            MenuItem::WhoUses => Module::FileLocks,
            MenuItem::ToPhone => Module::ShareToPhone,
            MenuItem::ToShelf => Module::Shelf,
            MenuItem::Rename => Module::BulkRename,
            MenuItem::IntoNewFolder => Module::IntoNewFolder,
            MenuItem::ConvertImage => Module::ConvertImages,
            MenuItem::CopyText => Module::CopyText,
            MenuItem::EmptyFolder => Module::EmptyFolder,
            MenuItem::UnpackFolder => Module::UnpackFolder,
            MenuItem::SortFiles => Module::TidyDownloads,
            MenuItem::EmptySubfolders => Module::EmptySubfolders,
            MenuItem::Duplicates => Module::Duplicates,
        }
    }

    pub fn on(self) -> On {
        match self {
            MenuItem::WhoUses | MenuItem::ToShelf | MenuItem::Rename | MenuItem::IntoNewFolder => On::Anything,
            MenuItem::ToPhone => On::Files,
            MenuItem::ConvertImage | MenuItem::CopyText => On::Images,
            MenuItem::EmptyFolder | MenuItem::UnpackFolder | MenuItem::SortFiles | MenuItem::EmptySubfolders | MenuItem::Duplicates => On::Folder,
        }
    }

    /// What File Explorer shows.
    pub fn label(self) -> &'static str {
        match self {
            MenuItem::WhoUses => t!("Who's using this?"),
            MenuItem::ToPhone => t!("Send to phone"),
            MenuItem::ToShelf => t!("Leave on the island shelf"),
            MenuItem::Rename => t!("Rename with a pattern"),
            MenuItem::IntoNewFolder => t!("Move into a new folder"),
            MenuItem::ConvertImage => t!("Convert or shrink image"),
            MenuItem::CopyText => t!("Copy the text in the image"),
            MenuItem::EmptyFolder => t!("Empty this folder"),
            MenuItem::UnpackFolder => t!("Take everything out of this folder"),
            MenuItem::SortFiles => t!("Sort its files by type"),
            MenuItem::EmptySubfolders => t!("Delete empty subfolders"),
            MenuItem::Duplicates => t!("Find duplicates here"),
        }
    }

    /// Those that have no other use: their feature is the option itself.
    fn only_here(self) -> bool {
        matches!(self, MenuItem::IntoNewFolder | MenuItem::EmptyFolder | MenuItem::UnpackFolder | MenuItem::EmptySubfolders)
    }

    /// Its feature is added and on.
    fn ready(self, c: &Config) -> bool {
        c.installed(self.module())
            && match self {
                MenuItem::WhoUses => c.tools.file_locks,
                MenuItem::ToPhone => c.tools.share_phone,
                MenuItem::ToShelf => c.installed(Module::Island) && c.island.enabled && c.island.shelf,
                MenuItem::Rename => c.tools.bulk_rename,
                MenuItem::IntoNewFolder => c.tools.into_new_folder,
                MenuItem::ConvertImage => c.tools.convert_images,
                MenuItem::CopyText => c.tools.copy_text,
                MenuItem::EmptyFolder => c.tools.empty_folder,
                MenuItem::UnpackFolder => c.tools.unpack_folder,
                MenuItem::SortFiles => c.tools.tidy_downloads,
                MenuItem::EmptySubfolders => c.tools.empty_subfolders,
                MenuItem::Duplicates => true,
            }
    }

    /// The feature that would be added or turned on with it, if any.
    pub fn brings(self, c: &Config) -> Option<Module> {
        (!self.only_here() && !self.ready(c)).then(|| self.module())
    }

    pub fn shown(self, c: &Config) -> bool {
        self.ready(c) && !c.context_menu.hidden.contains(&self)
    }

    /// Putting it in the menu adds its feature; taking it off leaves the feature
    /// as it is.
    pub fn show(self, c: &mut Config, shown: bool) {
        c.context_menu.hidden.retain(|&i| i != self);
        if shown {
            if !self.ready(c) {
                if self == MenuItem::ToShelf && !(c.installed(Module::Island) && c.island.enabled) {
                    c.set_installed(Module::Island, true);
                }
                c.set_installed(self.module(), true);
            }
        } else if self.only_here() {
            self.module().turn_off(c);
        } else {
            c.context_menu.hidden.push(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_follow_their_feature() {
        let mut c = Config::default();
        for item in MenuItem::ALL {
            assert_eq!(MenuItem::from_id(item.id()), Some(item));
            assert_eq!(item.shown(&c), !item.only_here(), "{item:?}: the ones that only live here start off");
            c.set_installed(item.module(), false);
            assert!(!item.shown(&c), "{item:?} goes with its feature");
            item.show(&mut c, true);
            assert!(item.shown(&c) && c.installed(item.module()), "{item:?} brings its feature");
            item.show(&mut c, false);
            assert!(!item.shown(&c) && c.installed(item.module()), "{item:?} leaves alone");
            item.show(&mut c, true);
            assert!(item.shown(&c) && item.brings(&c).is_none());
        }
        c.set_installed(Module::Island, false);
        assert!(!MenuItem::ToShelf.shown(&c));
        MenuItem::ToShelf.show(&mut c, true);
        assert!(MenuItem::ToShelf.shown(&c) && c.island.enabled);
    }

    #[test]
    fn what_was_taken_off_is_remembered() {
        let mut c = Config::default();
        MenuItem::WhoUses.show(&mut c, false);
        assert!(c.tools.file_locks, "the shortcut still works");
        let back = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(back.context_menu.hidden, [MenuItem::WhoUses]);
        let future = Config::parse("[context_menu]\nhidden = [\"from_the_future\", \"rename\"]\n").unwrap();
        assert_eq!(future.context_menu.hidden, [MenuItem::Rename]);
    }
}
