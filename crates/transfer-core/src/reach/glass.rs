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
use reach_policy::InputPermit;

pub(super) struct Way {
    eyes: Arc<dyn Eyes>,
    hands: Arc<dyn Hands>,
}
struct Glass {
    node: Weak<Node>,
    device: String,
    session: Arc<Session<Level3TimeBoxedGlass>>,
    eyes: Arc<dyn Eyes>,
    /// `None` when the system does not let Bloop use the mouse and keyboard, or
    /// notice the person here. Then the window can only be seen.
    grip: Mutex<Option<Box<dyn Grip>>>,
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
    /// The only place where a touch becomes one. It costs a permit.
    fn press(
        &self,
        _permit: InputPermit<'_>,
        grip: &mut dyn Grip,
        window: &Window,
        touch: &Touch,
    ) -> Result<(), &'static str> {
        show::touch(grip, &*self.eyes, window, touch)
    }
}
impl Host for Glass {
    fn holds(&self) -> Result<(), String> {
        // Asked at least ten times a second, also when nothing comes from afar:
        // a button held there must not drag what the person here points at.
        // While a touch has the grip, it looks for itself.
        if let Ok(mut grip) = self.grip.try_lock()
            && let Some(grip) = grip.as_mut()
        {
            let _ = show::person_first(&mut **grip);
        }
        self.allowed()
    }
    fn touch(&self, window: &Window, touch: Touch) -> Result<(), &'static str> {
        let mut grip = self.grip.lock().map_err(|_| "failed")?;
        let grip = grip.as_mut().ok_or("hands-not-allowed")?;
        show::person_first(&mut **grip)?;
        if self.allowed().is_err() {
            grip.let_go();
            return Err("expired");
        }
        let permit = self.session.input().map_err(|_| "expired")?;
        self.press(permit, &mut **grip, window, &touch)
    }
    fn over(&self) {
        // Dropping it lets go of every button and key.
        self.grip.lock().unwrap_or_else(|e| e.into_inner()).take();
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
    fn eyes(&self) -> Option<Arc<dyn Eyes>> {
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
            .map(|w| wire::Window {
                id: w.id,
                app: plain(&w.app, 80),
                title: plain(&w.title, 200),
            })
            .collect();
        Ok(Answer::Windows { windows })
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
            let way = at.glass.lock().unwrap();
            let way = way.as_ref().ok_or("no-screen")?;
            let shown = way.eyes.window(window).ok_or("gone")?;
            if !privacy::may_show(&shown, false) {
                return Err("private".into());
            }
            let glass = Glass {
                node,
                device: who,
                session,
                eyes: way.eyes.clone(),
                grip: Mutex::new(way.hands.begin().ok()),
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
