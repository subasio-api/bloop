//! A computer with windows that are not there, and somebody who looks at them.
use super::*;
use screen::{Encoded, Encoder, Frame, Source, patch::Grid};
use std::collections::HashMap;

pub struct World {
    windows: Mutex<Vec<Window>>,
    frame: Mutex<(u64, Frame)>,
    /// Captures and encoders that are open.
    pub open: AtomicUsize,
    pub opened: AtomicUsize,
    /// Captures alone that were ever opened.
    pub captured: AtomicUsize,
    /// When the person here last did something.
    person: Mutex<Option<Instant>>,
    pub behind: AtomicBool,
    pub touched: Mutex<Vec<Touch>>,
    pub let_go: AtomicUsize,
    pub gripped: AtomicUsize,
    /// What happens right after this many touches, once.
    pub then: Mutex<Option<(usize, Then)>>,
}
pub type Then = Box<dyn FnOnce() + Send>;
pub struct Fake(pub Arc<World>);
pub fn window(id: u32, program: &str, title: &str) -> Window {
    Window {
        id,
        app: program.into(),
        program: program.into(),
        title: title.into(),
        place: [0, 0, 300, 200],
        pid: 1,
    }
}
/// Something with small print in it, different for each `n`.
pub fn picture(n: usize) -> Frame {
    let (w, h) = (300, 200);
    let points = (0..w * h).flat_map(|i| {
        let ink = (i % w * 7 + i / w * 13 + n * 31) % 11 < 3;
        if ink {
            [n as u8, 20, 40, 0]
        } else {
            [250, 240, 230, 0]
        }
    });
    Frame {
        w,
        h,
        bgra: points.collect(),
    }
}
impl World {
    pub fn new(windows: Vec<Window>) -> Arc<World> {
        Arc::new(World {
            windows: Mutex::new(windows),
            frame: Mutex::new((1, picture(0))),
            open: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
            captured: AtomicUsize::new(0),
            person: Mutex::default(),
            behind: AtomicBool::new(false),
            touched: Mutex::default(),
            let_go: AtomicUsize::new(0),
            gripped: AtomicUsize::new(0),
            then: Mutex::default(),
        })
    }
    pub fn draw(&self, n: usize) {
        let mut frame = self.frame.lock().unwrap();
        *frame = (frame.0 + 1, picture(n));
    }
    pub fn title(&self, id: u32, title: &str) {
        let mut all = self.windows.lock().unwrap();
        all.iter_mut().find(|w| w.id == id).unwrap().title = title.into();
    }
    pub fn title_if_there(&self, id: u32, title: &str) {
        let mut all = self.windows.lock().unwrap();
        if let Some(w) = all.iter_mut().find(|w| w.id == id) {
            w.title = title.into();
        }
    }
    pub fn close(&self, id: u32) {
        self.windows.lock().unwrap().retain(|w| w.id != id);
    }
    pub fn person(&self) {
        *self.person.lock().unwrap() = Some(Instant::now());
    }
    pub async fn closed(&self) {
        for _ in 0..100 {
            if self.open.load(SeqCst) == 0 && self.gripped.load(SeqCst) == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("something is still open");
    }
}
struct Open(Arc<World>, u32, u64);
impl Open {
    fn new(world: &Arc<World>, id: u32) -> Open {
        world.open.fetch_add(1, SeqCst);
        world.opened.fetch_add(1, SeqCst);
        Open(world.clone(), id, 0)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, SeqCst);
    }
}
impl Source for Open {
    fn next(&mut self, most: Duration) -> Seen {
        let until = Instant::now() + most;
        loop {
            if !self
                .0
                .windows
                .lock()
                .unwrap()
                .iter()
                .any(|w| w.id == self.1)
            {
                return Seen::Gone;
            }
            let now = self.0.frame.lock().unwrap().clone();
            if now.0 != self.2 {
                self.2 = now.0;
                return Seen::New(now.1);
            }
            if Instant::now() >= until {
                return Seen::Same;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
/// Not H.264: as many bytes as such a picture has.
impl Encoder for Open {
    fn encode(&mut self, _: &Frame, anew: bool, _: u32) -> Option<Encoded> {
        Some(Encoded {
            anew,
            bytes: vec![7; if anew { 9_000 } else { 3_000 }],
        })
    }
}
impl Eyes for Fake {
    fn windows(&self) -> Result<Vec<Window>, Blind> {
        Ok(self.0.windows.lock().unwrap().clone())
    }
    fn open(&self, id: u32, _: (usize, usize)) -> Result<Box<dyn Source>, Blind> {
        self.0.captured.fetch_add(1, SeqCst);
        Ok(Box::new(Open::new(&self.0, id)))
    }
    fn encoder(&self, _: usize, _: usize) -> Result<Box<dyn Encoder>, Blind> {
        Ok(Box::new(Open::new(&self.0, 0)))
    }
}
impl Hands for Fake {
    fn begin(&self) -> Result<Box<dyn Grip>, Blind> {
        self.0.gripped.fetch_add(1, SeqCst);
        Ok(Box::new(Held(self.0.clone())))
    }
}
struct Held(Arc<World>);
impl Drop for Held {
    fn drop(&mut self) {
        self.0.gripped.fetch_sub(1, SeqCst);
    }
}
impl Grip for Held {
    fn person(&self) -> Option<Instant> {
        *self.0.person.lock().unwrap()
    }
    fn touch(&mut self, _: &Window, touch: &Touch) -> Done {
        if self.0.behind.load(SeqCst) {
            return Done::NotInFront;
        }
        let count = {
            let mut touched = self.0.touched.lock().unwrap();
            touched.push(touch.clone());
            touched.len()
        };
        let then = (self.0.then.lock().unwrap()).take_if(|(at, _)| *at == count);
        if let Some((_, then)) = then {
            then();
        }
        Done::Yes
    }
    fn let_go(&mut self) {
        self.0.let_go.fetch_add(1, SeqCst);
    }
}

/// The page: what it was told, and which pixels it could draw exactly.
#[derive(Default)]
pub struct Glass {
    pub said: Vec<Down>,
    /// When each moving picture came.
    pub pictures: Vec<Instant>,
    /// The last picture that drew a tile, and its exact points once they came.
    tiles: HashMap<usize, (u32, Option<Vec<u8>>)>,
    size: (usize, usize),
}
#[derive(Clone, Default)]
pub struct Screen(pub Arc<Mutex<Glass>>);
impl Screen {
    pub fn page(&self) -> Page {
        let at = self.0.clone();
        Arc::new(move |m| at.lock().unwrap().take(&m))
    }
    pub fn said(&self) -> Vec<Down> {
        self.0.lock().unwrap().said.clone()
    }
    pub async fn hears(&self, what: &Down) {
        self.until(&format!("{what:?}"), |g| g.said.contains(what))
            .await;
    }
    pub async fn until(&self, want: &str, is: impl Fn(&Glass) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !is(&self.0.lock().unwrap()) {
            assert!(Instant::now() < end, "never: {want}; {:?}", self.said());
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    /// How long until it shows exactly this.
    pub async fn exact(&self, frame: &Frame) -> Duration {
        let from = Instant::now();
        self.until("every point as it is", |g| g.shows(frame)).await;
        from.elapsed()
    }
}
impl Glass {
    fn take(&mut self, m: &[u8]) {
        let short = |at: usize| usize::from(u16::from_be_bytes([m[at], m[at + 1]]));
        let long = |at: usize| u32::from_be_bytes(m[at..at + 4].try_into().unwrap());
        // Its own picture is made the same way.
        match m[0] & !OWN {
            SAID => {
                let said = serde_json::from_slice(&m[1..]).unwrap();
                if matches!(said, Down::Open { .. }) {
                    self.tiles.clear();
                }
                self.said.push(said);
            }
            PICTURE => {
                let (n, grid) = (long(1), Grid::new(short(6), short(8)).unwrap());
                self.pictures.push(Instant::now());
                self.fit(grid);
                for i in (0..grid.count()).filter(|i| m[10 + i / 8] >> (i % 8) & 1 == 1) {
                    if self.tiles.get(&i).is_none_or(|t| n > t.0) {
                        self.tiles.insert(i, (n, None));
                    }
                }
            }
            EXACT => {
                let (after, grid) = (long(1), Grid::new(short(5), short(7)).unwrap());
                self.fit(grid);
                let mut at = 11;
                for _ in 0..short(9) {
                    let i = short(at);
                    let (_, _, w, h) = grid.tile(i);
                    let points = m[at + 2..at + 2 + w * h * 4].to_vec();
                    at += 2 + w * h * 4;
                    if self.tiles.get(&i).is_none_or(|t| t.0 <= after) {
                        self.tiles.insert(i, (after, Some(points)));
                    }
                }
                assert_eq!(at, m.len());
            }
            other => panic!("{other}"),
        }
    }
    fn fit(&mut self, grid: Grid) {
        if self.size != (grid.w, grid.h) {
            self.size = (grid.w, grid.h);
            self.tiles.clear();
        }
    }
    pub fn shows(&self, frame: &Frame) -> bool {
        let Some(grid) = Grid::new(frame.w, frame.h) else {
            return false;
        };
        (0..grid.count()).all(|i| {
            let (x, y, w, h) = grid.tile(i);
            let want = (0..w * h).flat_map(|p| {
                let at = ((y + p / w) * frame.w + x + p % w) * 4;
                [frame.bgra[at + 2], frame.bgra[at + 1], frame.bgra[at], 255]
            });
            let tile = self.tiles.get(&i).and_then(|t| t.1.as_ref());
            tile.is_some_and(|t| want.eq(t.iter().copied()))
        })
    }
}
