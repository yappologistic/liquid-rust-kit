//! The app as the test sees it: a process that reports, and windows on the desktop.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Char(char),
    Shift,
    Control,
    Alt,
    AltGr,
    Meta,
    Escape,
    Enter,
    F4,
}

/// A window as the system describes it.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// Where the content is on the screen, in the units in which the pointer is moved.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// How many of them a logical pixel has.
    pub scale: f64,
    pub active: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
}

pub type Result<T = ()> = std::result::Result<T, String>;

pub fn expect(is: bool, otherwise: impl FnOnce() -> String) -> Result {
    if is { Ok(()) } else { Err(otherwise()) }
}

/// Longer than anything should take, also on a slow machine.
const PATIENCE: Duration = Duration::from_secs(10);

/// Tries again and again until there is an answer. `what` completes "waited in vain for ..".
pub fn until<T>(what: &str, mut answer: impl FnMut() -> Option<T>) -> Result<T> {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        if let Some(a) = answer() {
            return Ok(a);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Err(format!("waited in vain for {what}"))
}

#[derive(Default)]
struct Said {
    /// The last value of everything that was said.
    now: HashMap<String, String>,
    /// All lines.
    all: Vec<String>,
}

pub struct Running {
    child: Child,
    input: Option<ChildStdin>,
    said: Arc<(Mutex<Said>, Condvar)>,
}
impl Running {
    pub fn start(places: &Path) -> Running {
        let mut child = Command::new(std::env::current_exe().expect("this program has a name"))
            .arg("--app")
            .arg(places)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the app starts");
        let said = Arc::new((Mutex::new(Said::default()), Condvar::new()));
        let output = BufReader::new(child.stdout.take().expect("it is piped"));
        let hear = said.clone();
        std::thread::spawn(move || {
            for line in output.lines().map_while(std::result::Result::ok) {
                let mut s = hear.0.lock().unwrap();
                let (name, value) = line.split_once(' ').unwrap_or((&line, ""));
                s.now.insert(name.into(), value.into());
                s.all.push(line);
                hear.1.notify_all();
            }
        });
        Running { input: child.stdin.take(), child, said }
    }

    pub fn tell(&mut self, line: &str) {
        let r = writeln!(self.input.as_mut().expect("it is still open"), "{line}");
        r.unwrap_or_else(|e| println!("  the app does not listen: {e}"));
    }
    /// What the app said last about something.
    pub fn get(&self, name: &str) -> Option<String> {
        self.said.0.lock().unwrap().now.get(name).cloned()
    }
    /// Waits until the app says something that `f` accepts, and returns that.
    pub fn wait_for<T>(&self, name: &str, what: &str, f: impl Fn(&str) -> Option<T>) -> Result<T> {
        let end = Instant::now() + PATIENCE;
        let (said, news) = &*self.said;
        let mut s = said.lock().unwrap();
        loop {
            let last = s.now.get(name);
            if let Some(v) = last.and_then(|v| f(v)) {
                return Ok(v);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("{name} should be {what}, but is {last:?}"));
            }
            s = news.wait_timeout(s, left).unwrap().0;
        }
    }
    pub fn wait(&self, name: &str, value: &str) -> Result {
        self.wait_for(name, value, |v| (v == value).then_some(()))
    }
    /// The last few lines, without the many about frames.
    pub fn last(&self) -> Vec<String> {
        let s = self.said.0.lock().unwrap();
        let mut l: Vec<_> = s.all.iter().rev().filter(|l| !l.starts_with("frames")).take(12).cloned().collect();
        l.reverse();
        l
    }
    /// How many lines there are until now.
    pub fn mark(&self) -> usize {
        self.said.0.lock().unwrap().all.len()
    }
    /// The lines since `mark` that begin with `name`, without that.
    pub fn since(&self, mark: usize, name: &str) -> Vec<String> {
        let s = self.said.0.lock().unwrap();
        s.all[mark..].iter().filter_map(|l| Some(l.strip_prefix(name)?.strip_prefix(' ')?.to_owned())).collect()
    }
    /// Waits until the app has dealt with everything that it was told.
    pub fn catch_up(&mut self) -> Result {
        let n = self.mark().to_string();
        self.tell(&format!("echo {n}"));
        self.wait("echo", &n)
    }
    /// Waits until the app has drawn everything that changed until now.
    pub fn draw(&mut self) -> Result {
        let n = self.mark().to_string();
        self.tell(&format!("draw {n}"));
        self.wait("drawn", &n)
    }
    /// Numbers that the app said, such as those of a rectangle.
    pub fn numbers<const N: usize>(&self, name: &str) -> Result<[f64; N]> {
        self.wait_for(name, "known", |v| {
            let all: Option<Vec<f64>> = v.split(' ').map(|n| n.parse().ok()).collect();
            all?.try_into().ok()
        })
    }
    /// Waits until the process is gone. Returns whether it was content.
    pub fn wait_for_end(&mut self) -> Result<bool> {
        until("the app to end", || self.child.try_wait().ok().flatten()).map(|s| s.success())
    }
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    pub fn id(&self) -> u32 {
        self.child.id()
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
