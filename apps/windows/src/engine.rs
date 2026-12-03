//! Loads Hirari's offline core engines (UniDic tokenizer, SQLite dictionary, adblock-rust).

use std::path::PathBuf;
use std::rc::Rc;

use hirari_adblock::AdblockEngine;
use hirari_dict::DictEngine;
use hirari_nlp::HirariTokenizer;

pub struct HirariCore {
    pub tokenizer: Option<HirariTokenizer>,
    pub dict: Option<DictEngine>,
    pub adblock: Option<AdblockEngine>,
}

pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable = dir.join("data");
        if portable.exists() {
            return portable;
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Hirari").join("data");
    }
    PathBuf::from("data")
}

pub fn profile_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Hirari").join("webview_profile");
    }
    PathBuf::from("webview_profile")
}

impl HirariCore {
    pub fn load() -> Rc<Self> {
        let dir = data_dir();
        let unidic_path = dir.join("unidic.dic.zst");
        let dict_path = dir.join("hirari_dict.db");
        let filters_path = dir.join("hirari_filters.dat");

        let tokenizer = if unidic_path.exists() {
            HirariTokenizer::from_zst_path(&unidic_path)
                .map_err(|e| eprintln!("[hirari] failed to load unidic.dic.zst: {e}"))
                .ok()
        } else {
            eprintln!("[hirari] unidic.dic.zst not found at {}", unidic_path.display());
            None
        };

        let dict = if dict_path.exists() {
            DictEngine::open(&dict_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_dict.db: {e}"))
                .ok()
        } else {
            eprintln!("[hirari] hirari_dict.db not found at {}", dict_path.display());
            None
        };

        let adblock = if filters_path.exists() {
            AdblockEngine::from_dat_path(&filters_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_filters.dat: {e}"))
                .ok()
        } else {
            eprintln!("[hirari] hirari_filters.dat not found at {}", filters_path.display());
            None
        };

        Rc::new(Self {
            tokenizer,
            dict,
            adblock,
        })
    }
}
