//! The Minecraft versions luka runs on (ported from GameVersion.java). 1.8.9 keeps its files in the luka folder itself;
//! the others get a folder of their own under it. Java, settings, accounts, the update list and assets are shared.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GameVersion {
    pub id: &'static str,
    /// Mojang's asset index for the old versions (None for modern ones: their install writes it to launch.properties).
    pub asset_index: Option<&'static str>,
    pub asset_index_url: Option<&'static str>,
    /// Embedded class path and Java flags (old versions only).
    pub classpath: Option<&'static str>,
    pub jvmargs: Option<&'static str>,
    pub modern: bool,
    pub fabric_loader: Option<&'static str>,
}

pub const V1_8_9: GameVersion = GameVersion {
    id: "1.8.9",
    asset_index: Some("1.8"),
    asset_index_url: Some("https://piston-meta.mojang.com/v1/packages/f6ad102bcaa53b1a58358f16e376d548d44933ec/1.8.json"),
    classpath: Some(include_str!("../res/classpath.txt")),
    jvmargs: Some(include_str!("../res/jvmargs.txt")),
    modern: false,
    fabric_loader: None,
};

pub const V1_7_10: GameVersion = GameVersion {
    id: "1.7.10",
    asset_index: Some("1.7.10"),
    asset_index_url: Some("https://launchermeta.mojang.com/v1/packages/1863782e33ce7b584fc45b037325a1964e095d3e/1.7.10.json"),
    classpath: Some(include_str!("../res/classpath-1.7.10.txt")),
    jvmargs: Some(include_str!("../res/jvmargs-1.7.10.txt")),
    modern: false,
    fabric_loader: None,
};

/// luka's modern PvP version (from 2026-12-02). Offered only when the update list carries it.
pub const V1_21_11: GameVersion = GameVersion {
    id: "1.21.11",
    asset_index: None,
    asset_index_url: None,
    classpath: None,
    jvmargs: None,
    modern: true,
    fabric_loader: Some("0.20.1"),
};

pub const ALL: [GameVersion; 3] = [V1_8_9, V1_7_10, V1_21_11];

impl GameVersion {
    /// A version this launcher offers: 1.21.11 only once `dev::offer_1211()` is on (as GameVersion.offer1211 in Java).
    pub fn known(id: &str) -> Option<GameVersion> {
        ALL.iter().copied().filter(|v| v.offered()).find(|v| v.id == id)
    }

    pub fn offered(&self) -> bool {
        self.id != V1_21_11.id || crate::dev::offer_1211()
    }

    /// A saved choice; anything unknown or not offered (26.3, which luka set aside; 1.21.11 before its release) starts 1.8.9.
    pub fn of(id: &str) -> GameVersion {
        Self::known(id).unwrap_or(V1_8_9)
    }

    pub fn primary(&self) -> bool {
        self.id == V1_8_9.id
    }

    pub fn home(&self, root: &Path) -> PathBuf {
        if self.primary() { root.to_path_buf() } else { root.join(self.id) }
    }

    pub fn client_path(&self) -> String {
        format!("com/mojang/minecraft/{0}/minecraft-{0}-client.jar", self.id)
    }
}
