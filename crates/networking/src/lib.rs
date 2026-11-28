//! Explicit host-authoritative LAN analysis. One guest, no accounts or relay.
//! TCP is unencrypted; use on trusted LANs or through an authenticated tunnel.
use analyzer_chess::{Game, fen, parse_fen, parse_move};
use analyzer_engine::Info;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::{Duration, timeout},
};

const MAX_MESSAGE: usize = 128 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub revision: u64,
    pub initial_fen: String,
    pub moves: Vec<String>,
    pub fen: String,
    pub analysis_active: bool,
    pub candidates: Vec<Info>,
}
impl Snapshot {
    pub fn from_game(game: &Game) -> Self {
        Self {
            initial_fen: game.initial.clone(),
            moves: game.moves.iter().map(|e| e.uci.clone()).collect(),
            fen: fen(&game.position),
            ..Self::default()
        }
    }
    pub fn validate(&self) -> Result<Game, String> {
        if self.moves.len() > 2048 || self.candidates.len() > 10 {
            return Err("Session exceeds history/candidate limits".into());
        }
        let mut game =
            Game::from_position(parse_fen(&self.initial_fen).map_err(|e| e.to_string())?);
        for m in &self.moves {
            game.play_uci(m).map_err(|e| e.to_string())?;
        }
        if fen(&game.position) != self.fen {
            return Err("Session history does not match final position".into());
        }
        for p in &self.candidates {
            if p.pv.len() > 256 || p.multipv == 0 || p.multipv > 10 || p.score.is_none() {
                return Err("Invalid candidate metadata".into());
            }
            let mut pos = game.position.clone();
            for text in &p.pv {
                let m = parse_move(&pos, text).map_err(|e| e.to_string())?;
                analyzer_chess::Position::play_unchecked(&mut pos, m);
            }
        }
        Ok(game)
    }
}
#[derive(Serialize, Deserialize)]
enum Message {
    Hello {
        version: u16,
        token: String,
        consent: bool,
    },
    State(Snapshot),
    Ping,
}
#[derive(Clone, Default)]
pub struct Status {
    pub text: String,
    pub connected: bool,
    pub peer: String,
    pub snapshot: Option<Snapshot>,
}
pub struct Session {
    publish: watch::Sender<Snapshot>,
    status: watch::Receiver<Status>,
    cancel: watch::Sender<bool>,
    pub host: bool,
}
impl Session {
    pub fn host(address: String, token: String, initial: Snapshot) -> Result<Self, String> {
        Self::start(address, token, true, initial)
    }
    pub fn join(address: String, token: String) -> Result<Self, String> {
        Self::start(address, token, false, Snapshot::default())
    }
    fn start(
        address: String,
        token: String,
        host: bool,
        initial: Snapshot,
    ) -> Result<Self, String> {
        if token.len() < 8 || token.len() > 128 || token.contains('\n') {
            return Err("Choose a session key of 8–128 characters".into());
        }
        if host {
            initial.validate()?;
        }
        let (publish, published) = watch::channel(initial);
        let (stx, status) = watch::channel(Status {
            text: if host {
                "Starting host".into()
            } else {
                "Connecting".into()
            },
            ..Status::default()
        });
        let (cancel, cancelled) = watch::channel(false);
        std::thread::Builder::new().name("shared-analysis".into()).spawn(move||{
            let runtime=tokio::runtime::Builder::new_current_thread().enable_all().build();
            match runtime{Ok(rt)=>rt.block_on(async{let result=tokio::select!{r=run(address,token,host,published,&stx)=>r,_=wait_cancel(cancelled)=>Ok(())};if let Err(e)=result{let _=stx.send(Status{text:e,..Status::default()});}}),Err(e)=>{let _=stx.send(Status{text:e.to_string(),..Status::default()});}}
        }).map_err(|e|e.to_string())?;
        Ok(Self {
            publish,
            status,
            cancel,
            host,
        })
    }
    pub fn publish(&self, snapshot: Snapshot) -> Result<(), String> {
        if !self.host {
            return Err("The host controls this board".into());
        }
        snapshot.validate()?;
        self.publish.send(snapshot).map_err(|e| e.to_string())
    }
    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.cancel.send(true);
    }
}
async fn wait_cancel(mut rx: watch::Receiver<bool>) {
    let _ = rx.changed().await;
}
async fn send(stream: &mut TcpStream, message: &Message) -> Result<(), String> {
    let data = serde_json::to_vec(message).map_err(|e| e.to_string())?;
    if data.len() > MAX_MESSAGE {
        return Err("Session message too large".into());
    }
    stream
        .write_u32(data.len() as u32)
        .await
        .map_err(|e| e.to_string())?;
    stream.write_all(&data).await.map_err(|e| e.to_string())
}
async fn receive(stream: &mut TcpStream) -> Result<Message, String> {
    let len = stream
        .read_u32()
        .await
        .map_err(|e| format!("Peer disconnected: {e}"))? as usize;
    if len == 0 || len > MAX_MESSAGE {
        return Err("Session message length rejected".into());
    }
    let mut bytes = vec![0; len];
    stream
        .read_exact(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid session protocol: {e}"))
}
async fn authenticate(stream: &mut TcpStream, token: &str) -> Result<(), String> {
    match timeout(Duration::from_secs(5), receive(stream))
        .await
        .map_err(|_| "Session handshake timed out")??
    {
        Message::Hello {
            version: 1,
            token: t,
            consent: true,
        } if t == token => Ok(()),
        _ => Err("Session key, consent or protocol mismatch".into()),
    }
}
async fn run(
    address: String,
    token: String,
    host: bool,
    mut published: watch::Receiver<Snapshot>,
    status: &watch::Sender<Status>,
) -> Result<(), String> {
    if host {
        let listener = TcpListener::bind(&address)
            .await
            .map_err(|e| format!("Cannot host at {address}: {e}"))?;
        loop {
            let _ = status.send(Status {
                text: format!(
                    "Listening on {} · one guest",
                    listener.local_addr().map_err(|e| e.to_string())?
                ),
                ..Status::default()
            });
            let (mut stream, peer) = listener.accept().await.map_err(|e| e.to_string())?;
            if let Err(e) = authenticate(&mut stream, &token).await {
                let _ = status.send(Status {
                    text: e,
                    ..Status::default()
                });
                continue;
            }
            stream.set_nodelay(true).map_err(|e| e.to_string())?;
            let _ = status.send(Status {
                text: "Guest connected · engine state shared visibly".into(),
                connected: true,
                peer: peer.to_string(),
                snapshot: None,
            });
            let mut revision = 1u64;
            loop {
                let mut snapshot = published.borrow_and_update().clone();
                snapshot.revision = revision;
                if timeout(
                    Duration::from_secs(5),
                    send(&mut stream, &Message::State(snapshot)),
                )
                .await
                .map_or(true, |r| r.is_err())
                {
                    break;
                }
                revision += 1;
                // Heartbeats refresh connection status and avoid silent disconnects.
                tokio::select! {r=published.changed()=>{if r.is_err(){return Ok(());}},_=tokio::time::sleep(Duration::from_secs(2))=>{}}
            }
        }
    } else {
        let mut stream = timeout(Duration::from_secs(5), TcpStream::connect(&address))
            .await
            .map_err(|_| "Connection timed out")?
            .map_err(|e| format!("Cannot join: {e}"))?;
        send(
            &mut stream,
            &Message::Hello {
                version: 1,
                token,
                consent: true,
            },
        )
        .await?;
        let mut last = 0;
        loop {
            let message = timeout(Duration::from_secs(10), receive(&mut stream))
                .await
                .map_err(|_| "Host heartbeat timed out")??;
            match message {
                Message::State(snapshot) => {
                    snapshot.validate()?;
                    if snapshot.revision <= last {
                        return Err("Out-of-order session revision".into());
                    }
                    last = snapshot.revision;
                    let _ = status.send(Status {
                        text: "Connected · following host board".into(),
                        connected: true,
                        peer: address.clone(),
                        snapshot: Some(snapshot),
                    });
                }
                _ => return Err("Unexpected session message".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_full_history() {
        let mut g = Game::default();
        g.play_uci("e2e4").unwrap();
        let mut s = Snapshot::from_game(&g);
        assert!(s.validate().is_ok());
        s.moves.push("e2e5".into());
        assert!(s.validate().is_err());
    }
    #[test]
    fn detects_position_tampering() {
        let mut s = Snapshot::from_game(&Game::default());
        s.fen = "invalid".into();
        assert!(s.validate().is_err());
    }
    #[test]
    fn rejects_illegal_principal_variation() {
        let mut s = Snapshot::from_game(&Game::default());
        s.candidates.push(Info {
            multipv: 1,
            depth: 8,
            score: Some(analyzer_engine::Score::Cp(0)),
            pv: vec!["e2e5".into()],
            ..Info::default()
        });
        assert!(s.validate().is_err());
    }
    #[test]
    fn consent_key_required() {
        assert!(Session::join("127.0.0.1:1".into(), "short".into()).is_err());
    }
    #[test]
    fn loopback_sync() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        let mut g = Game::default();
        let host =
            Session::host(addr.clone(), "test-key-123".into(), Snapshot::from_game(&g)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !host.status().text.starts_with("Listening") {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let guest = Session::join(addr, "test-key-123".into()).unwrap();
        while !guest.status().connected {
            assert!(
                std::time::Instant::now() < deadline,
                "{}",
                guest.status().text
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        g.play_uci("e2e4").unwrap();
        host.publish(Snapshot::from_game(&g)).unwrap();
        loop {
            if guest
                .status()
                .snapshot
                .is_some_and(|s| s.fen == fen(&g.position) && s.moves == ["e2e4"])
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{}",
                guest.status().text
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
