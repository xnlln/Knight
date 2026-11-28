//! A single persistent UCI child process owned by an asynchronous worker.
use analyzer_chess::{Color, Position, parse_fen};
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::watch,
    time::{Duration, timeout},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Score {
    Cp(i32),
    Mate(i32),
    /// Validated terminal result: +1 White wins, -1 Black wins, 0 draw.
    Outcome(i8),
}
impl Score {
    pub fn negate(self) -> Self {
        match self {
            Self::Cp(v) => Self::Cp(v.saturating_neg()),
            Self::Mate(v) => Self::Mate(v.saturating_neg()),
            Self::Outcome(v) => Self::Outcome(v.saturating_neg()),
        }
    }
    pub fn white(self, turn: Color) -> Self {
        if turn == Color::Black {
            self.negate()
        } else {
            self
        }
    }
    pub fn text(self) -> String {
        match self {
            Self::Cp(v) => format!("{:+.2}", v as f32 / 100.0),
            Self::Mate(v) => format!("M{v}"),
            Self::Outcome(v) => if v > 0 {
                "1–0"
            } else if v < 0 {
                "0–1"
            } else {
                "½–½"
            }
            .into(),
        }
    }
    pub fn white_expectation(self) -> f64 {
        match self {
            Self::Cp(v) => 1.0 / (1.0 + (-(v as f64) / 220.0).exp()),
            Self::Outcome(v) => {
                if v > 0 {
                    1.0
                } else if v < 0 {
                    0.0
                } else {
                    0.5
                }
            }
            Self::Mate(v) => {
                if v > 0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Info {
    pub multipv: u16,
    pub depth: u16,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
    pub score: Option<Score>,
    pub bound: bool,
    pub pv: Vec<String>,
    #[serde(default)]
    pub terminal: bool,
}
pub fn parse_info(line: &str, turn: Color) -> Option<Info> {
    let t: Vec<_> = line.split_whitespace().collect();
    if t.first() != Some(&"info") || t.get(1) == Some(&"string") {
        return None;
    }
    let mut out = Info {
        multipv: 1,
        ..Info::default()
    };
    let mut i = 1;
    while i < t.len() {
        match t[i] {
            "depth" => out.depth = t.get(i + 1)?.parse().ok()?,
            "multipv" => out.multipv = t.get(i + 1)?.parse().ok()?,
            "nodes" => out.nodes = t.get(i + 1)?.parse().ok()?,
            "nps" => out.nps = t.get(i + 1)?.parse().ok()?,
            "time" => out.time_ms = t.get(i + 1)?.parse().ok()?,
            "score" => {
                let v: i32 = t.get(i + 2)?.parse().ok()?;
                out.score = Some(
                    match *t.get(i + 1)? {
                        "cp" => Score::Cp(v),
                        "mate" => Score::Mate(v),
                        _ => return None,
                    }
                    .white(turn),
                );
                i += 1;
            }
            "upperbound" | "lowerbound" => {
                out.bound = true;
                i += 1;
                continue;
            }
            "pv" => {
                out.pv = t[i + 1..].iter().take(256).map(|s| s.to_string()).collect();
                break;
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    (out.depth > 0
        && out.multipv > 0
        && out.multipv <= 10
        && out.score.is_some()
        && !out.pv.is_empty())
    .then_some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub path: String,
    pub threads: u16,
    pub hash_mb: u32,
    pub multipv: u16,
    pub depth: u16,
    pub time_ms: u64,
    pub elo: Option<u16>,
}
#[derive(Clone, Default)]
pub struct State {
    pub fen: String,
    pub engine_name: String,
    pub status: String,
    pub searching: bool,
    pub candidates: Vec<Info>,
    pub bestmove: Option<String>,
    pub generation: u64,
}
#[derive(Clone)]
enum Request {
    Analyze {
        fen: String,
        options: Options,
        generation: u64,
    },
    Stop {
        generation: u64,
    },
}
pub struct Client {
    tx: watch::Sender<Request>,
    state: watch::Receiver<State>,
    generation: u64,
}
impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}
impl Client {
    pub fn new() -> Self {
        Self::with_update_callback(|| {})
    }
    pub fn with_update_callback(on_update: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = watch::channel(Request::Stop { generation: 0 });
        let (state_tx, state) = watch::channel(State {
            status: "Engine idle".into(),
            ..State::default()
        });
        std::thread::Builder::new()
            .name("uci-runtime".into())
            .spawn(move || {
                let publish = |state| {
                    let _ = state_tx.send(state);
                    on_update();
                };
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt.block_on(worker(rx, publish)),
                    Err(e) => publish(State {
                        status: format!("Cannot start engine runtime: {e}"),
                        ..State::default()
                    }),
                }
            })
            .ok();
        Self {
            tx,
            state,
            generation: 0,
        }
    }
    pub fn analyze(&mut self, fen: String, options: Options) -> Result<u64, String> {
        parse_fen(&fen).map_err(|e| e.to_string())?;
        validate_options(&options)?;
        let generation = self.generation + 1;
        self.tx
            .send(Request::Analyze {
                fen,
                options,
                generation,
            })
            .map_err(|_| "Engine worker is unavailable".to_owned())?;
        self.generation = generation;
        Ok(generation)
    }
    pub fn stop(&self) -> Result<(), String> {
        self.tx
            .send(Request::Stop {
                generation: self.generation,
            })
            .map_err(|_| "Engine worker is unavailable".to_owned())
    }
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }
    pub fn take_updated_state(&mut self) -> Option<State> {
        self.state.has_changed().ok().filter(|changed| *changed)?;
        Some(self.state.borrow_and_update().clone())
    }
}
fn validate_options(o: &Options) -> Result<(), String> {
    if o.path.trim().is_empty()
        || !(1..=256).contains(&o.threads)
        || !(16..=32768).contains(&o.hash_mb)
        || !(1..=10).contains(&o.multipv)
        || !(1..=100).contains(&o.depth)
        || !(100..=300_000).contains(&o.time_ms)
        || o.elo.is_some_and(|elo| !(1320..=3190).contains(&elo))
    {
        Err("Engine settings outside supported limits".into())
    } else {
        Ok(())
    }
}

fn strength_commands(elo: Option<u16>) -> Vec<String> {
    match elo {
        Some(elo) => vec![
            format!("setoption name UCI_Elo value {elo}"),
            "setoption name UCI_LimitStrength value true".into(),
        ],
        None => vec![
            "setoption name UCI_LimitStrength value false".into(),
            "setoption name Skill Level value 20".into(),
        ],
    }
}
type EngineResult<T> = Result<T, String>;
struct Engine {
    child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    name: String,
    path: String,
    applied: Option<Options>,
}
impl Engine {
    async fn launch(path: &str) -> EngineResult<Self> {
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Cannot launch Stockfish at {path}: {e}"))?;
        let input = child.stdin.take().ok_or("Engine stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Engine stdout unavailable")?;
        let mut engine = Self {
            child,
            input,
            lines: BufReader::new(stdout).lines(),
            name: "UCI engine".into(),
            path: path.into(),
            applied: None,
        };
        engine.send("uci").await?;
        engine.wait_for("uciok", 5000).await?;
        Ok(engine)
    }
    async fn send(&mut self, s: &str) -> EngineResult<()> {
        self.input
            .write_all(format!("{s}\n").as_bytes())
            .await
            .map_err(|e| format!("UCI write: {e}"))?;
        self.input.flush().await.map_err(|e| e.to_string())
    }
    async fn wait_for(&mut self, token: &str, ms: u64) -> EngineResult<()> {
        timeout(Duration::from_millis(ms), async {
            loop {
                let line = self
                    .lines
                    .next_line()
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("Engine exited unexpectedly")?;
                if line.len() > 65536 {
                    return Err("Engine output line exceeds limit".into());
                }
                if let Some(name) = line.strip_prefix("id name ") {
                    self.name = name.to_owned();
                }
                if line.split_whitespace().next() == Some(token) {
                    return Ok(());
                }
            }
        })
        .await
        .map_err(|_| format!("Engine timed out waiting for {token}"))?
    }
    async fn prepare(&mut self, fen: &str, o: &Options) -> EngineResult<()> {
        let previous = self.applied.as_ref();
        let threads_changed = previous.is_none_or(|p| p.threads != o.threads);
        let hash_changed = previous.is_none_or(|p| p.hash_mb != o.hash_mb);
        let multipv_changed = previous.is_none_or(|p| p.multipv != o.multipv);
        let strength_changed = previous.is_none_or(|p| p.elo != o.elo);
        // Setting Threads or Hash again rebuilds Stockfish's search cache.
        if threads_changed {
            self.send(&format!("setoption name Threads value {}", o.threads))
                .await?;
        }
        if hash_changed {
            self.send(&format!("setoption name Hash value {}", o.hash_mb))
                .await?;
        }
        if multipv_changed {
            self.send(&format!("setoption name MultiPV value {}", o.multipv))
                .await?;
        }
        if strength_changed {
            for command in strength_commands(o.elo) {
                self.send(&command).await?;
            }
        }
        if threads_changed || hash_changed || multipv_changed || strength_changed {
            self.send("isready").await?;
            self.wait_for("readyok", 5000).await?;
            self.applied = Some(o.clone());
        }
        self.send(&format!("position fen {fen}")).await?;
        self.send(&format!("go depth {} movetime {}", o.depth, o.time_ms))
            .await
    }
    async fn stop_search(&mut self) -> EngineResult<()> {
        self.send("stop").await?;
        self.wait_for("bestmove", 3000).await
    }
    async fn shutdown(&mut self) {
        let _ = self.send("quit").await;
        if timeout(Duration::from_millis(500), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
        let _ = self.child.wait().await;
    }
}
async fn worker(mut rx: watch::Receiver<Request>, publish: impl Fn(State)) {
    let mut engine: Option<Engine> = None;
    let mut pending = false;
    let mut observed_generation = 0;
    'requests: loop {
        if !pending && rx.changed().await.is_err() {
            break;
        }
        pending = false;
        let (fen, options, generation) = match rx.borrow_and_update().clone() {
            Request::Analyze {
                fen,
                options,
                generation,
            } => (fen, options, generation),
            Request::Stop { generation } => {
                if generation > observed_generation {
                    observed_generation = generation;
                    publish(State {
                        generation,
                        status: "Search stopped".into(),
                        ..State::default()
                    });
                }
                continue;
            }
        };
        observed_generation = generation;
        let pos = match parse_fen(&fen) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let mut state = State {
            fen: fen.clone(),
            status: "Starting engine".into(),
            generation,
            searching: true,
            ..State::default()
        };
        publish(state.clone());
        if pos.is_checkmate() || pos.is_stalemate() || pos.is_insufficient_material() {
            state.searching = false;
            state.status = "Search complete".into();
            let score = if pos.is_checkmate() {
                Score::Outcome(if pos.turn() == Color::White { -1 } else { 1 })
            } else {
                Score::Outcome(0)
            };
            state.candidates.push(Info {
                multipv: 1,
                terminal: true,
                score: Some(score),
                ..Info::default()
            });
            publish(state);
            continue;
        }
        if engine.as_ref().is_some_and(|e| e.path != options.path)
            && let Some(mut e) = engine.take()
        {
            e.shutdown().await;
        }
        if engine.is_none() {
            match Engine::launch(&options.path).await {
                Ok(e) => engine = Some(e),
                Err(e) => {
                    state.status = e;
                    state.searching = false;
                    publish(state);
                    continue;
                }
            }
        }
        if rx.has_changed().unwrap_or(false) {
            state.searching = false;
            state.status = "Search stopped".into();
            publish(state);
            continue;
        }
        let e = engine.as_mut().expect("running engine");
        state.engine_name = e.name.clone();
        if let Err(err) = e.prepare(&fen, &options).await {
            state.status = err;
            state.searching = false;
            publish(state);
            if let Some(mut e) = engine.take() {
                e.shutdown().await;
            }
            continue;
        }
        state.status = "Analysis active".into();
        publish(state.clone());
        let deadline = tokio::time::sleep(Duration::from_millis(options.time_ms + 15_000));
        tokio::pin!(deadline);
        let outcome: EngineResult<()> = loop {
            tokio::select! {
                biased;
                request = rx.changed() => {
                    if request.is_err() {
                        break 'requests;
                    }
                    pending = true;
                    break e.stop_search().await;
                }
                _ = &mut deadline => {
                    break Err("Engine exceeded search deadline; process terminated".into());
                }
                line = e.lines.next_line() => {
                    let line = match line {
                        Ok(Some(line)) => line,
                        Ok(None) => break Err("Engine crashed or closed stdout; Analyze will restart it".into()),
                        Err(err) => break Err(format!("Engine read: {err}")),
                    };
                    if line.len() > 65536 {
                        break Err("Engine output exceeds line limit".into());
                    }
                    if let Some(bestmove) = line.strip_prefix("bestmove ") {
                        state.bestmove = bestmove.split_whitespace().next()
                            .filter(|m| *m != "(none)" && *m != "0000")
                            .map(str::to_owned);
                        break Ok(());
                    }
                    if let Some(info) = parse_info(&line, pos.turn()).filter(|i| i.multipv <= options.multipv) {
                        if let Some(slot) = state.candidates.iter_mut().find(|p| p.multipv == info.multipv) {
                            if info.bound && !slot.bound {
                                continue;
                            }
                            *slot = info;
                        } else {
                            state.candidates.push(info);
                            state.candidates.sort_by_key(|p| p.multipv);
                        }
                        publish(state.clone());
                    }
                }
            }
        };
        state.searching = false;
        match outcome {
            Ok(()) => {
                state.status = if pending {
                    "Search stopped".into()
                } else {
                    "Search complete".into()
                }
            }
            Err(err) => {
                state.status = err;
                if let Some(mut e) = engine.take() {
                    e.shutdown().await;
                }
            }
        }
        publish(state);
    }
    if let Some(mut e) = engine {
        e.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strength_settings_use_real_uci_options() {
        assert_eq!(
            strength_commands(Some(1800)),
            [
                "setoption name UCI_Elo value 1800",
                "setoption name UCI_LimitStrength value true"
            ]
        );
        assert_eq!(
            strength_commands(None),
            [
                "setoption name UCI_LimitStrength value false",
                "setoption name Skill Level value 20"
            ]
        );
        let mut options = Options {
            path: "stockfish.exe".into(),
            threads: 1,
            hash_mb: 16,
            multipv: 1,
            depth: 8,
            time_ms: 100,
            elo: Some(300),
        };
        assert!(validate_options(&options).is_err());
        options.elo = Some(1320);
        assert!(validate_options(&options).is_ok());
    }
    #[test]
    #[ignore = "requires STOCKFISH_PATH pointing to a real UCI executable"]
    fn real_elo_targets_and_full_strength() {
        let mut client = Client::new();
        let fen = analyzer_chess::fen(&Chess::default());
        for (i, elo) in [Some(1320), Some(1800), Some(3190), None]
            .into_iter()
            .enumerate()
        {
            client
                .analyze(
                    fen.clone(),
                    Options {
                        path: std::env::var("STOCKFISH_PATH").unwrap(),
                        threads: 1,
                        hash_mb: 16,
                        multipv: 2,
                        depth: 8,
                        time_ms: 700,
                        elo,
                    },
                )
                .unwrap();
            let end = std::time::Instant::now() + Duration::from_secs(10);
            loop {
                let state = client.state();
                if state.generation == (i + 1) as u64 && state.status == "Search complete" {
                    assert!(
                        analyzer_chess::parse_move(
                            &Chess::default(),
                            state.bestmove.as_ref().unwrap()
                        )
                        .is_ok()
                    );
                    break;
                }
                assert!(std::time::Instant::now() < end, "{}", state.status);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    #[test]
    fn parse_output_and_perspective() {
        let i=parse_info("info depth 24 seldepth 32 multipv 2 score cp 45 nodes 182000 nps 901234 time 200 pv e7e5 g1f3",Color::Black).unwrap();
        assert_eq!(i.score, Some(Score::Cp(-45)));
        assert_eq!(i.depth, 24);
        assert_eq!(i.multipv, 2);
        assert_eq!(i.nps, 901234);
        assert_eq!(i.pv.len(), 2);
    }
    #[test]
    fn mates_bounds_malformed() {
        assert_eq!(
            parse_info(
                "info depth 8 score mate -3 lowerbound pv e2e4",
                Color::Black
            )
            .unwrap()
            .score,
            Some(Score::Mate(3))
        );
        assert!(parse_info("info string hello", Color::White).is_none());
        assert!(parse_info("info depth banana", Color::White).is_none());
        assert!(parse_info("bestmove e2e4", Color::White).is_none());
    }
    #[test]
    fn expectation_and_sides() {
        assert_eq!(Score::Cp(0).white_expectation(), 0.5);
        assert!(Score::Cp(100).white_expectation() > 0.5);
        assert_eq!(Score::Mate(2).white(Color::Black), Score::Mate(-2));
    }
    #[test]
    fn reject_injected_fen() {
        let mut c = Client::new();
        assert!(
            c.analyze(
                "position startpos\ngo infinite".into(),
                Options {
                    path: "x".into(),
                    threads: 1,
                    hash_mb: 16,
                    multipv: 1,
                    depth: 1,
                    time_ms: 100,
                    elo: None,
                }
            )
            .is_err()
        );
    }
    #[test]
    fn terminal_scores_do_not_launch_an_engine() {
        let mut c = Client::new();
        c.analyze(
            "7k/6Q1/6K1/8/8/8/8/8 b - - 0 1".into(),
            Options {
                path: "does-not-exist.exe".into(),
                threads: 1,
                hash_mb: 16,
                multipv: 1,
                depth: 8,
                time_ms: 100,
                elo: None,
            },
        )
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let s = c.state();
            if s.status == "Search complete" {
                assert_eq!(s.candidates[0].score, Some(Score::Outcome(1)));
                assert!(s.candidates[0].terminal);
                assert_eq!(s.candidates[0].depth, 0);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn missing_engine_reports_error() {
        let mut c = Client::new();
        c.analyze(
            analyzer_chess::fen(&Chess::default()),
            Options {
                path: "knight-nonexistent-engine-9215.exe".into(),
                threads: 1,
                hash_mb: 16,
                multipv: 1,
                depth: 8,
                time_ms: 100,
                elo: None,
            },
        )
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let s = c.state();
            if s.status.contains("Cannot launch Stockfish") {
                assert!(!s.searching);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    #[ignore = "requires STOCKFISH_PATH pointing to a real UCI executable"]
    fn real_stockfish() {
        let mut c = Client::new();
        let path = std::env::var("STOCKFISH_PATH").expect("STOCKFISH_PATH");
        let options = Options {
            path,
            threads: 1,
            hash_mb: 16,
            multipv: 2,
            depth: 10,
            time_ms: 1000,
            elo: None,
        };
        let fen = analyzer_chess::fen(&Chess::default());
        c.analyze(fen.clone(), options.clone()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            let s = c.state();
            if s.status == "Search complete" {
                assert!(s.bestmove.is_some());
                assert_eq!(s.candidates.len(), 2);
                assert_eq!(s.fen, fen);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{}", s.status);
            std::thread::sleep(Duration::from_millis(20));
        }
        // Reuse the same process. Old output must not leak.
        let next = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        c.analyze(next.into(), options.clone()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            let s = c.state();
            if s.fen == next && s.status == "Search complete" {
                assert_eq!(s.generation, 2);
                assert!(
                    analyzer_chess::parse_move(
                        &parse_fen(next).unwrap(),
                        s.bestmove.as_ref().unwrap()
                    )
                    .is_ok()
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{}", s.status);
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut long = options.clone();
        long.depth = 90;
        long.time_ms = 60_000;
        c.analyze(fen.clone(), long.clone()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while c.state().generation < 3 || c.state().candidates.is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        c.stop().unwrap();
        while c.state().searching {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(c.state().status, "Search stopped");
        c.analyze(next.into(), options.clone()).unwrap();
        while c.state().generation < 4 || c.state().searching {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(c.state().status, "Search complete");
        assert_eq!(c.state().fen, next);

        let mut last_generation = 0;
        for i in 0..24 {
            let position = if i % 2 == 0 { next } else { &fen };
            last_generation = c.analyze(position.to_string(), options.clone()).unwrap();
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let state = c.state();
            if state.generation == last_generation && !state.searching {
                assert_eq!(state.status, "Search complete");
                assert_eq!(state.fen, fen);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }

        let canceled = c.analyze(next.into(), long).unwrap();
        c.stop().unwrap();
        while c.state().generation < canceled || c.state().searching {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(c.state().status, "Search stopped");
    }
    use analyzer_chess::Chess;
    #[test]
    #[ignore = "requires STOCKFISH_PATH pointing to a real UCI executable"]
    fn real_engine_crash_and_restart() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let path = std::env::var("STOCKFISH_PATH").unwrap();
            let mut e = Engine::launch(&path).await.unwrap();
            e.child.kill().await.unwrap();
            assert!(e.send("isready").await.is_err() || e.wait_for("readyok", 1000).await.is_err());
            let mut restarted = Engine::launch(&path).await.unwrap();
            restarted.send("isready").await.unwrap();
            restarted.wait_for("readyok", 3000).await.unwrap();
            restarted.shutdown().await;
        });
    }
}
