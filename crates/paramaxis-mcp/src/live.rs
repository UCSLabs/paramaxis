//! How an assistant reaches the project that is open in the app.
//!
//! The app listens on this computer only, and writes a key where only its owner
//! can read it. Each side proves that it has the key before anything else is
//! said, so neither another program that took the port nor a web page that
//! finds it gets anywhere. After that, each line is an MCP message.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use hmac::{Hmac, Mac};
use serde_json::{Value as Json, json};
use sha2::Sha256;

/// Longer lines than this are refused. A large edit is well inside it.
const LONGEST: u64 = 8 * 1024 * 1024;
/// For the other side to prove itself.
const PATIENCE: Duration = Duration::from_secs(10);

/// One message from an assistant, waiting for an answer.
#[derive(Debug, Clone)]
pub struct Call {
    pub line: String,
    reply: mpsc::Sender<Option<String>>,
}

impl Call {
    /// A message, and where its answer will come.
    pub fn new(line: String) -> (Self, mpsc::Receiver<Option<String>>) {
        let (reply, answer) = mpsc::channel();
        (Self { line, reply }, answer)
    }

    /// Gives the answer, or that there is none to give.
    pub fn answer(&self, answer: Option<String>) {
        // Nobody is waiting if the assistant has gone.
        let _ = self.reply.send(answer);
    }
}

/// Where keys are kept.
pub fn folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let absolute = |p: &PathBuf| p.is_absolute();
    if cfg!(target_os = "macos") {
        return Some(var("HOME")?.join("Library/Application Support/Paramaxis"));
    }
    if cfg!(windows) {
        return Some(var("APPDATA")?.join("Paramaxis"));
    }
    let config = var("XDG_CONFIG_HOME").filter(absolute);
    Some(
        config
            .or_else(|| Some(var("HOME")?.join(".config")))?
            .join("paramaxis"),
    )
}

fn random() -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    let pairs = digits.chunks(2).map(|pair| {
        let pair = std::str::from_utf8(pair).ok().filter(|p| p.len() == 2)?;
        u8::from_str_radix(pair, 16).ok()
    });
    pairs.collect()
}

/// `who` keeps what one side says from being sent back to it as the other's.
fn sealed(key: &str, who: &str, nonce: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("keys can be any length");
    mac.update(format!("paramaxis-control-1 {who} {nonce}").as_bytes());
    mac
}

fn proof(key: &str, who: &str, nonce: &str) -> String {
    hex(&sealed(key, who, nonce).finalize().into_bytes())
}

fn proves(key: &str, who: &str, nonce: &str, given: &Json) -> bool {
    let given = given.as_str().and_then(unhex).unwrap_or_default();
    sealed(key, who, nonce).verify_slice(&given).is_ok()
}

/// Reads one line. `None` at the end, or if it is too long.
fn line(from: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = vec![];
    from.take(LONGEST).read_until(b'\n', &mut bytes)?;
    if bytes.pop() != Some(b'\n') {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn say(to: &mut TcpStream, message: &str) -> io::Result<()> {
    to.write_all(format!("{message}\n").as_bytes())
}

// ---- The app's side ----

/// Open to assistants until it is dropped.
#[derive(Debug)]
pub struct Listener {
    address: SocketAddr,
    file: PathBuf,
    over: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        let _ = fs::remove_file(&self.file);
        // Wakes it up, to see that it is over.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
    }
}

fn file_of(folder: &Path, port: u16) -> PathBuf {
    folder.join(format!("control-{port}.json"))
}

fn write_key(file: &Path, text: &str) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(file)?.write_all(text.as_bytes())
}

/// Starts letting assistants in. Each thing they ask goes to `deliver`, which
/// says whether there is still anyone to hear it.
pub fn listen(
    folder: &Path,
    deliver: impl Fn(Call) -> bool + Send + Sync + 'static,
) -> io::Result<Listener> {
    fs::create_dir_all(folder)?;
    // Left behind by one that stopped without warning.
    for (file, port, _) in keys(folder) {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_err() {
            let _ = fs::remove_file(file);
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let key = random()?;
    let file = file_of(folder, address.port());
    let _ = fs::remove_file(&file);
    write_key(
        &file,
        &json!({"port": address.port(), "key": key}).to_string(),
    )?;
    let over = Arc::new(AtomicBool::new(false));
    let open = Listener {
        address,
        file,
        over: over.clone(),
    };
    let deliver = Arc::new(deliver);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if over.load(Ordering::Relaxed) {
                return;
            }
            let Ok(stream) = stream else { continue };
            let (key, deliver, over) = (key.clone(), deliver.clone(), over.clone());
            std::thread::spawn(move || {
                // One that goes wrong only ends itself.
                let _ = serve(stream, &key, &*deliver, &over);
            });
        }
    });
    Ok(open)
}

fn serve(
    stream: TcpStream,
    key: &str,
    deliver: &dyn Fn(Call) -> bool,
    over: &AtomicBool,
) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut out = stream.try_clone()?;
    let mut from = BufReader::new(stream.try_clone()?);
    let json = |text: Option<String>| -> Option<Json> { serde_json::from_str(&text?).ok() };
    let Some(hello) = json(line(&mut from)?) else {
        return Ok(());
    };
    let Some(theirs) = hello["hello"].as_str().filter(|n| n.len() >= 32) else {
        return Ok(());
    };
    let ours = random()?;
    let answer = json!({"proof": proof(key, "app", theirs), "nonce": ours});
    say(&mut out, &answer.to_string())?;
    let proven = json(line(&mut from)?);
    if !proven.is_some_and(|p| proves(key, "assistant", &ours, &p["proof"])) {
        return Ok(());
    }
    say(&mut out, "{\"ready\":true}")?;
    stream.set_read_timeout(None)?;
    while let Some(line) = line(&mut from)? {
        let (call, answer) = Call::new(line);
        if over.load(Ordering::Relaxed) || !deliver(call) {
            return Ok(());
        }
        let Ok(answer) = answer.recv() else {
            return Ok(());
        };
        // Blank if there is no answer, so that the other side is not left waiting.
        say(&mut out, &answer.unwrap_or_default())?;
    }
    Ok(())
}

// ---- The assistant's side ----

/// Every key there is, with its file and port, the newest first.
fn keys(folder: &Path) -> Vec<(PathBuf, u16, String)> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<(SystemTime, (PathBuf, u16, String))> = files
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !name.starts_with("control-") || !name.ends_with(".json") {
                return None;
            }
            let said: Json = serde_json::from_str(&fs::read_to_string(&path).ok()?).ok()?;
            let port = u16::try_from(said["port"].as_u64()?).ok()?;
            let key = said["key"].as_str()?.to_string();
            let when = entry.metadata().ok()?.modified().ok()?;
            Some((when, (path, port, key)))
        })
        .collect();
    found.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    found.into_iter().map(|(_, key)| key).collect()
}

/// Speaks to the app for an assistant.
#[derive(Debug)]
pub struct Bridge {
    out: TcpStream,
    from: BufReader<TcpStream>,
}

impl Bridge {
    /// Reaches the app that was opened to assistants last.
    pub fn connect(folder: &Path) -> Result<Self, String> {
        let mut found = keys(folder).into_iter();
        found
            .find_map(|(_, port, key)| Self::reach(port, &key).ok())
            .ok_or_else(|| {
                "Paramaxis is not open to assistants: choose Assistant, under Collaborate, in the app"
                    .into()
            })
    }

    fn reach(port: u16, key: &str) -> io::Result<Self> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut out = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        out.set_read_timeout(Some(PATIENCE))?;
        let mut from = BufReader::new(out.try_clone()?);
        let wrong = || io::Error::other("that is not Paramaxis");
        let ours = random()?;
        say(&mut out, &json!({"hello": ours}).to_string())?;
        let answer = line(&mut from)?.ok_or_else(wrong)?;
        let answer: Json = serde_json::from_str(&answer).map_err(|_| wrong())?;
        if !proves(key, "app", &ours, &answer["proof"]) {
            return Err(wrong());
        }
        let theirs = answer["nonce"].as_str().ok_or_else(wrong)?;
        let proof = proof(key, "assistant", theirs);
        say(&mut out, &json!({"proof": proof}).to_string())?;
        line(&mut from)?.ok_or_else(wrong)?;
        // The person at the app may take a while to answer a question.
        out.set_read_timeout(None)?;
        Ok(Self { out, from })
    }

    /// Passes on one message. Gives the answer, if there is one.
    pub fn ask(&mut self, message: &str) -> io::Result<Option<String>> {
        say(&mut self.out, message)?;
        let answer = line(&mut self.from)?;
        let answer = answer.ok_or_else(|| io::Error::other("the app has closed"))?;
        Ok((!answer.is_empty()).then_some(answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn somewhere(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("paramaxis-{name}-{}", std::process::id()))
    }

    #[test]
    fn assistants_are_heard_and_answered() {
        let folder = somewhere("live");
        let listener = listen(&folder, |call| {
            call.answer((call.line != "quiet").then(|| call.line.to_uppercase()));
            true
        })
        .unwrap();
        let mut bridge = Bridge::connect(&folder).unwrap();
        assert_eq!(bridge.ask("hello").unwrap().unwrap(), "HELLO");
        assert_eq!(bridge.ask("quiet").unwrap(), None);
        assert_eq!(bridge.ask("again").unwrap().unwrap(), "AGAIN");
        let mut second = Bridge::connect(&folder).unwrap();
        assert_eq!(second.ask("me too").unwrap().unwrap(), "ME TOO");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&listener.file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "only its owner can read the key");
        }
        drop(listener);
        assert!(Bridge::connect(&folder).is_err());
        assert!(second.ask("still there?").is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn strangers_are_turned_away() {
        let folder = somewhere("strangers");
        let listener = listen(&folder, |_| panic!("nobody should be heard")).unwrap();
        let port = listener.address.port();
        assert!(Bridge::reach(port, "not the key").is_err());
        // What a web page would send, and something that goes straight to asking.
        for message in ["GET / HTTP/1.1", "{\"method\": \"tools/list\"}"] {
            let mut stream = TcpStream::connect(listener.address).unwrap();
            say(&mut stream, message).unwrap();
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            assert_eq!(answer, "");
        }
        // Knowing how to say hello is not enough to be heard.
        let mut stream = TcpStream::connect(listener.address).unwrap();
        let mut from = BufReader::new(stream.try_clone().unwrap());
        say(&mut stream, &json!({"hello": "0".repeat(64)}).to_string()).unwrap();
        let answer: Json = serde_json::from_str(&line(&mut from).unwrap().unwrap()).unwrap();
        // Nor is giving back the app's own proof.
        say(&mut stream, &json!({"proof": answer["proof"]}).to_string()).unwrap();
        assert!(!matches!(line(&mut from), Ok(Some(_))));
        drop(listener);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_pretender_gets_nothing() {
        // Something else on the port that a key was written for.
        let folder = somewhere("pretender");
        fs::create_dir_all(&folder).unwrap();
        let fake = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = fake.local_addr().unwrap().port();
        let text = json!({"port": port, "key": "secret"}).to_string();
        write_key(&file_of(&folder, port), &text).unwrap();
        let heard = std::thread::spawn(move || {
            let (mut stream, _) = fake.accept().unwrap();
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let hello = line(&mut from).unwrap().unwrap();
            let answer = json!({"proof": "00".repeat(32), "nonce": "1".repeat(64)});
            say(&mut stream, &answer.to_string()).unwrap();
            let rest = line(&mut from).ok().flatten();
            (hello, rest)
        });
        assert!(Bridge::connect(&folder).is_err());
        let (hello, rest) = heard.join().unwrap();
        assert!(!hello.contains("secret") && rest.is_none());
        fs::remove_dir_all(&folder).unwrap();
    }
}
