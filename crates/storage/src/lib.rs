use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Settings I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid settings: {0}")]
    Decode(#[from] toml::de::Error),
    #[error("Cannot serialize settings: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("History database: {0}")]
    Sql(#[from] rusqlite::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchPreset {
    Bullet,
    #[default]
    Blitz,
    TenMinute,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLimits {
    pub depth: u16,
    pub time_ms: u64,
    pub multipv: u16,
}

impl SearchPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bullet => "Bullet",
            Self::Blitz => "Blitz",
            Self::TenMinute => "10 min",
            Self::Custom => "Custom",
        }
    }

    pub fn limits(self) -> Option<SearchLimits> {
        let (depth, time_ms, multipv) = match self {
            Self::Bullet => (22, 250, 1),
            Self::Blitz => (30, 900, 1),
            Self::TenMinute => (36, 2500, 2),
            Self::Custom => return None,
        };
        Some(SearchLimits {
            depth,
            time_ms,
            multipv,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub engine_path: String,
    pub threads: u16,
    pub hash_mb: u32,
    pub depth: u16,
    pub multipv: u16,
    pub time_ms: u64,
    pub capture_fps: u32,
    pub region: Option<Region>,
    pub confidence: f32,
    pub compact: bool,
    pub limit_strength: bool,
    pub elo: u16,
    pub show_best_move: bool,
    pub auto_analyze: bool,
    pub search_preset: SearchPreset,
}

pub fn automatic_threads() -> u16 {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .div_ceil(2)
        .clamp(1, 4) as u16
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine_path: "resources/stockfish/stockfish.exe".into(),
            threads: automatic_threads(),
            hash_mb: 128,
            depth: 22,
            multipv: 3,
            time_ms: 3000,
            capture_fps: 8,
            region: None,
            confidence: 0.92,
            compact: false,
            limit_strength: false,
            elo: 1800,
            show_best_move: true,
            auto_analyze: true,
            search_preset: SearchPreset::Blitz,
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        self.threads = self.threads.clamp(1, 256);
        self.hash_mb = self.hash_mb.clamp(16, 32768);
        self.depth = self.depth.clamp(1, 100);
        self.multipv = self.multipv.clamp(1, 10);
        self.time_ms = self.time_ms.clamp(100, 300_000);
        self.capture_fps = self.capture_fps.clamp(1, 30);
        self.elo = self.elo.clamp(1320, 3190);
        self.confidence = if self.confidence.is_finite() {
            self.confidence.clamp(0.75, 0.999)
        } else {
            0.92
        };
    }
    pub fn load(path: &Path) -> Result<Self, Error> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut s: Self = toml::from_str(&fs::read_to_string(path)?)?;
        s.normalize();
        Ok(s)
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, toml::to_string_pretty(self)?)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("KnightAnalyzer")
}

pub struct History {
    conn: Connection,
}
impl History {
    pub fn open(path: &Path) -> Result<Self, Error> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS positions (id INTEGER PRIMARY KEY, created TEXT DEFAULT CURRENT_TIMESTAMP, fen TEXT NOT NULL, label TEXT NOT NULL); CREATE TABLE IF NOT EXISTS analyses (fen TEXT PRIMARY KEY, payload TEXT NOT NULL, updated TEXT DEFAULT CURRENT_TIMESTAMP);")?;
        Ok(Self { conn })
    }
    pub fn insert(&self, fen: &str, label: &str) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO positions(fen,label) VALUES (?1,?2)",
            params![fen, label],
        )?;
        Ok(())
    }
    pub fn recent(&self) -> Result<Vec<(String, String)>, Error> {
        let mut q = self
            .conn
            .prepare("SELECT label,fen FROM positions ORDER BY id DESC LIMIT 100")?;
        Ok(q.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
    pub fn save_analysis(&self, fen: &str, payload: &str) -> Result<(), Error> {
        self.conn.execute("INSERT INTO analyses(fen,payload) VALUES (?1,?2) ON CONFLICT(fen) DO UPDATE SET payload=excluded.payload, updated=CURRENT_TIMESTAMP", params![fen,payload])?;
        Ok(())
    }
    pub fn analyses(&self) -> Result<Vec<(String, String)>, Error> {
        let mut q = self
            .conn
            .prepare("SELECT fen,payload FROM analyses ORDER BY updated DESC LIMIT 2000")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip_and_clamping() {
        let s = Settings {
            region: Some(Region {
                x: -900,
                y: 20,
                width: 640,
                height: 640,
            }),
            ..Settings::default()
        };
        let mut t: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(t.region, s.region);
        t.capture_fps = 999;
        t.normalize();
        assert_eq!(t.capture_fps, 30);
        t.elo = 300;
        t.normalize();
        assert_eq!(t.elo, 1320);
        let old: Settings = toml::from_str("threads = 2\n").unwrap();
        assert!(!old.limit_strength);
        assert_eq!(old.elo, 1800);
        assert!(old.show_best_move);
        assert!(old.auto_analyze);
        assert_eq!(old.search_preset, SearchPreset::Blitz);
        assert_eq!(old.threads, 2);
    }
    #[test]
    fn sqlite_history() {
        let h = History {
            conn: Connection::open_in_memory().unwrap(),
        };
        h.conn
            .execute_batch("CREATE TABLE positions(id INTEGER PRIMARY KEY, fen TEXT, label TEXT); CREATE TABLE analyses(fen TEXT PRIMARY KEY,payload TEXT,updated TEXT DEFAULT CURRENT_TIMESTAMP)")
            .unwrap();
        h.insert("fen", "Nf3").unwrap();
        assert_eq!(h.recent().unwrap(), vec![("Nf3".into(), "fen".into())]);
        h.save_analysis("fen", "first").unwrap();
        h.save_analysis("fen", "second").unwrap();
        assert_eq!(h.analyses().unwrap(), vec![("fen".into(), "second".into())]);
    }
}
