//! Reach Glass: a device of the person sees one window of this computer and uses
//! it. Only under a Level 3 lease, which ends twenty minutes after the last touch
//! and with everything else that stops Reach.
//!
//! Each touch passes, in this order: the person at this computer comes first,
//! then the rules give a permit for this one touch, then the window must still
//! be there, not be private, and be in front.
use super::*;
use crate::show::{self, Blind, Eyes, Grip, Hands, Host, Shown, Window, privacy};
use protocol::screen::Touch;
use reach_policy::{InputPermit, TouchPermit};
use screen::tree::Reader;

pub(super) struct Way {
    eyes: Arc<dyn Eyes>,
    hands: Arc<dyn Hands>,
}
/// The mouse and keyboard while somebody may need them. `None` inside when the
/// system does not let Bloop use them, or notice the person here. There is one
/// for the computer, whoever needs it: a phone at a window, or an agent whose
/// touch waits for a yes.
pub(super) type Holding = Mutex<Option<Box<dyn Grip>>>;
pub(super) type Held = Arc<Holding>;
/// The click was sent and nothing was typed.
pub(super) const CLICKED: &str = "partly-done";
/// A part was sent, and how much came of it is not known.
pub(super) const MAYBE: &str = "maybe-done";
/// What a touch costs. Neither can be made here.
enum Permit<'a> {
    Input(InputPermit<'a>),
    Signed(&'a TouchPermit),
}
struct Glass {
    reach: Weak<Reach>,
    node: Weak<Node>,
    device: String,
    session: Arc<Session<Level3TimeBoxedGlass>>,
    eyes: Arc<dyn Eyes>,
    /// `None` when the system does not let Bloop use the mouse and keyboard, or
    /// notice the person here. Then the window can only be seen.
    grip: Mutex<Option<Held>>,
}
fn name(why: Denied) -> String {
    let name = serde_json::to_value(why).ok();
    (name.as_ref().and_then(|n| n.as_str()))
        .unwrap_or("broken")
        .into()
}
impl Glass {
    /// Whether the lease and the device still count.
    fn allowed(&self) -> Result<(), String> {
        self.session.check().map_err(name)?;
        let node = self.node.upgrade();
        match node.is_some_and(|n| n.own_device(&self.device)) {
            true => Ok(()),
            false => Err("not-yours".into()),
        }
    }
    fn held(&self) -> Option<Held> {
        self.grip.lock().ok()?.clone()
    }
}
/// The only place where a touch becomes one. It costs a permit.
fn press(
    permit: &Permit<'_>,
    eyes: &dyn Eyes,
    grip: &mut dyn Grip,
    window: &Window,
    touch: &Touch,
) -> Result<(), &'static str> {
    match permit {
        Permit::Input(_) => {}
        // It is good for this window alone.
        Permit::Signed(p) if p.touch().window == window.id => {}
        Permit::Signed(_) => return Err("failed"),
    }
    show::touch(grip, eyes, window, touch)
}
impl Host for Glass {
    fn holds(&self) -> Result<(), String> {
        // Asked at least ten times a second, also when nothing comes from afar:
        // a button held there must not drag what the person here points at.
        // While a touch has the grip, it looks for itself.
        if let Some(held) = self.held()
            && let Ok(mut grip) = held.try_lock()
            && let Some(grip) = grip.as_mut()
        {
            let _ = show::person_first(&mut **grip);
        }
        self.allowed()
    }
    fn touch(&self, window: &Window, touch: Touch) -> Result<(), &'static str> {
        let held = self.held().ok_or("failed")?;
        // Whoever touches a window from the phone takes over from the agent.
        if !matches!(touch, Touch::Move { .. })
            && self.allowed().is_ok()
            && let Some(pilot) = self.reach.upgrade().and_then(|r| r.pilot())
        {
            pilot.take_over(self.session.peer());
        }
        let mut grip = held.lock().map_err(|_| "failed")?;
        let grip = grip.as_mut().ok_or("hands-not-allowed")?;
        show::person_first(&mut **grip)?;
        if self.allowed().is_err() {
            grip.let_go();
            return Err("expired");
        }
        let permit = self.session.input().map_err(|_| "expired")?;
        press(
            &Permit::Input(permit),
            &*self.eyes,
            &mut **grip,
            window,
            &touch,
        )
    }
    fn over(&self) {
        let held = (self.grip.lock().unwrap_or_else(|e| e.into_inner())).take();
        // The agent may still need it, so that dropping it is not enough.
        if let Some(held) = held
            && let Some(grip) = &mut *held.lock().unwrap_or_else(|e| e.into_inner())
        {
            grip.let_go();
        }
    }
}
/// Takes away what the window shows about it, whatever happened.
struct Sees<'a>(&'a Reach);
impl Drop for Sees<'_> {
    fn drop(&mut self) {
        let _ = self.0.desk(|d| {
            d.sees = None;
            Ok(())
        });
        self.0.change();
    }
}

impl Reach {
    /// Lets [`May::Glass`] show and use this computer's windows. Opens nothing.
    pub fn set_glass(&self, eyes: Arc<dyn Eyes>, hands: Arc<dyn Hands>) {
        *self.glass.lock().unwrap() = Some(Way { eyes, hands });
    }
    /// Lets an agent the person allowed read windows. Opens nothing.
    pub fn set_reader(&self, reader: Arc<dyn Reader>) {
        *self.reader.lock().unwrap() = Some(reader);
    }
    pub(super) fn reader(&self) -> Option<Arc<dyn Reader>> {
        self.reader.lock().unwrap().clone()
    }
    /// The mouse and keyboard, for as long as this is kept. Whoever comes second
    /// shares them, so that the person here is noticed for both alike.
    pub(super) fn grip(&self) -> Option<Held> {
        let hands = self.glass.lock().unwrap().as_ref()?.hands.clone();
        let mut grip = self.grip.lock().unwrap();
        if let Some(held) = grip.upgrade() {
            return Some(held);
        }
        let held: Held = Arc::new(Mutex::new(hands.begin().ok()));
        *grip = Arc::downgrade(&held);
        Some(held)
    }
    /// Does the one touch a person signed. `go` is asked again before each part
    /// of it, and so is whether somebody is at the computer. It may take a
    /// moment until the window is in front. Once a part of it was sent, the
    /// reason is [`CLICKED`] or [`MAYBE`], whatever cut it short.
    pub(super) fn signed_touch(
        &self,
        permit: TouchPermit,
        held: &Held,
        go: &dyn Fn() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        const FRONT: Duration = Duration::from_secs(2);
        let eyes = self.eyes().ok_or("no-screen")?;
        let mut grip = held.lock().map_err(|_| "failed")?;
        let grip = &mut **grip.as_mut().ok_or("hands-not-allowed")?;
        let (t, until) = (permit.touch(), Instant::now() + FRONT);
        let [x, y] = t.at;
        let at = |down| Touch::Press {
            x,
            y,
            down,
            right: false,
        };
        let mut all = vec![at(true), at(false)];
        if t.act == reach_policy::Act::Write {
            let text = t.text.clone();
            all.push(Touch::Text { text });
        }
        // Where it was when it was cut short.
        let mut at = 0;
        let mut done = || {
            for (n, touch) in all.iter().enumerate() {
                at = n;
                loop {
                    go()?;
                    show::person_first(grip)?;
                    let window = eyes.window(t.window).ok_or("gone")?;
                    let permit = Permit::Signed(&permit);
                    match press(&permit, &*eyes, grip, &window, touch) {
                        Err("behind") if Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        done => break done?,
                    }
                }
            }
            Ok(())
        };
        let done = done();
        if done.is_err() {
            grip.let_go();
        }
        done.map_err(|why| match (at, t.act, why) {
            // The yes is used up, so trying again is not up to the person.
            (0, _, "person") => "person-came",
            (0, ..) => why,
            // The system may have typed some of it before it failed.
            (2, _, "failed") | (_, reach_policy::Act::Press, _) => MAYBE,
            _ => CLICKED,
        })
    }
    pub(super) fn eyes(&self) -> Option<Arc<dyn Eyes>> {
        Some(self.glass.lock().unwrap().as_ref()?.eyes.clone())
    }
    /// The windows a device may see: none that is private, and nothing about
    /// those either.
    pub(super) fn windows_for(&self, peer: PeerKey, lease: &str) -> Result<Answer, Denied> {
        let session = self.desk(|d| d.session::<Level3TimeBoxedGlass>(peer, lease))?;
        session.observe("names of windows that are not private")?;
        let Some(eyes) = self.eyes() else {
            return Ok(Answer::no("no-screen"));
        };
        let windows = match eyes.windows() {
            Ok(windows) => windows,
            Err(Blind::NotAllowed) => return Ok(Answer::no("screen-not-allowed")),
            Err(_) => return Ok(Answer::no("no-screen")),
        };
        let windows = (windows.iter())
            .filter(|w| privacy::may_show(w, false))
            .take(60)
            .map(named)
            .collect();
        Ok(Answer::Windows { windows })
    }
}
/// A window as others may know it.
pub(super) fn named(w: &Window) -> wire::Window {
    wire::Window {
        id: w.id,
        app: plain(&w.app, 80),
        title: plain(&w.title, 200),
    }
}
impl Node {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn glass(
        self: &Arc<Self>,
        c: &Connection,
        reach: &Arc<Reach>,
        device: &str,
        peer: PeerKey,
        lease: &str,
        window: u32,
        mut s: iroh::endpoint::SendStream,
        r: iroh::endpoint::RecvStream,
    ) -> Result<()> {
        let refuse = async |mut s: iroh::endpoint::SendStream, no: Answer| {
            wire::put(&mut s, &no).await?;
            s.finish()?;
            let _ = timeout(ANSWER, s.stopped()).await;
            Ok(())
        };
        let (at, node, lease, who) = (
            reach.clone(),
            Arc::downgrade(self),
            lease.to_owned(),
            device.to_owned(),
        );
        // All of this may wait for the disk or the system.
        let ready = spawn_blocking(move || -> Result<_, String> {
            let session = at.desk(|d| d.session::<Level3TimeBoxedGlass>(peer, &lease));
            let session = session.map_err(name)?;
            // Only after the rules: who is not allowed learns nothing else.
            let place = (at.showing.clone().try_acquire_owned()).map_err(|_| "busy")?;
            (session.observe("the picture of one window")).map_err(name)?;
            let eyes = at.eyes().ok_or("no-screen")?;
            let shown = eyes.window(window).ok_or("gone")?;
            if !privacy::may_show(&shown, false) {
                return Err("private".into());
            }
            let glass = Glass {
                reach: Arc::downgrade(&at),
                node,
                device: who,
                session,
                eyes,
                grip: Mutex::new(at.grip()),
            };
            Ok((glass, shown, place))
        });
        let (glass, window, _place) = match ready.await? {
            Ok(ready) => ready,
            Err(no) => return refuse(s, Answer::no(&no)).await,
        };
        wire::put(&mut s, &Answer::Done).await?;
        let _sees = Sees(reach);
        let app = plain(&window.app, 80);
        let _ = reach.desk(|d| {
            d.sees = Some((peer, app));
            Ok(())
        });
        reach.change();
        let shown = Shown {
            window,
            asked: false,
        };
        let (_end, ended) = watch::channel(false);
        let (eyes, glass) = (glass.eyes.clone(), Arc::new(glass));
        show::show(c, s, r, eyes, shown, glass, ended).await;
        Ok(())
    }
}
