//! One computer looks after another of the same person.
use super::*;
use serde_json::{Value, json};

pub(super) struct Pair {
    pub t: Two,
    pub pc: Arc<Node>,
    pub to: EndpointAddr,
}
impl Pair {
    /// The second computer, allowed everything on the first.
    pub async fn new(modules: Modules) -> Pair {
        Pair::behind(false, modules).await
    }
    pub async fn behind(wall: bool, modules: Modules) -> Pair {
        let t = Two::behind(wall).await;
        let pc = bind_behind(wall, &t.dir.path().join("pc"), modules).await;
        let me = pc.endpoint.id().to_string();
        for (node, other) in [(&t.host, &me), (&pc, &t.host.endpoint.id().to_string())] {
            let mut people = node.people.lock().unwrap();
            people.pair(other, "Computer", Kind::Computer);
            people.set_tier(other, Tier::Own).unwrap();
        }
        let reach = t.reach.clone();
        spawn_blocking(move || reach.allow(&me, May::All, Duration::ZERO))
            .await
            .unwrap()
            .unwrap();
        let sockets = t.host.endpoint.bound_sockets();
        let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
        let to =
            EndpointAddr::new(t.host.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
        Pair { t, pc, to }
    }
    /// The person at the second computer says that it is them. The lease that is open
    /// then.
    pub async fn unlock(&self) -> String {
        let hello = self.ask(json!({"ask": "hello"})).await;
        let lease = hello["leases"][0]["id"].as_str().unwrap().to_owned();
        let key = self.pc.far_key().unwrap();
        self.ask(json!({"ask": "offer", "key": key})).await;
        let made = json!({"ask": "unlock-card", "lease": lease});
        let card = self.ask(made).await["card"].clone();
        let approval = self.pc.sign_far(&self.to.id, &card).unwrap();
        let unlock = json!({"ask": "unlock", "lease": lease, "card": card, "approval": approval});
        assert_eq!(self.ask(unlock).await["say"], "done");
        lease
    }
    pub async fn ask(&self, ask: Value) -> Value {
        let mut got = Value::Null;
        let how = self.pc.ask_far(&self.to, &ask, |a| {
            got = a;
            false
        });
        assert_eq!(how.await, How::Done, "{ask}");
        got
    }
}

#[tokio::test]
async fn a_computer_works_on_another_after_a_yes_of_its_person() {
    let p = Pair::new(ON).await;
    let hello = p.ask(json!({"ask": "hello"})).await;
    let lease = hello["leases"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(hello["leases"][0]["may"], "all");
    let line = json!({"ask": "command", "lease": lease, "line": "echo there"});
    assert_eq!(p.ask(line.clone()).await["why"], "locked");
    let key = p.pc.far_key().unwrap();
    assert_eq!(key.point, p.pc.far_key().unwrap().point);
    let offer = json!({"ask": "offer", "key": key});
    assert_eq!(p.ask(offer).await["say"], "done");
    let made = json!({"ask": "unlock-card", "lease": lease});
    let card = p.ask(made).await["card"].clone();
    // Only a card of that computer, for this one, is signed.
    let host = p.t.host.endpoint.id();
    for changed in ["host", "peer"] {
        let mut other = card.clone();
        other[changed] = p.t.phone.endpoint.id().to_string().into();
        assert!(p.pc.sign_far(&host, &other).is_err());
    }
    assert!(p.pc.sign_far(&p.t.phone.endpoint.id(), &card).is_err());
    let approval = p.pc.sign_far(&host, &card).unwrap();
    let unlock = json!({"ask": "unlock", "lease": lease, "card": card, "approval": approval});
    assert_eq!(p.ask(unlock).await["say"], "done");
    let run = p.ask(line).await["run"].as_str().unwrap().to_owned();
    // What happens there comes for as long as it is wanted.
    let mut wrote = String::new();
    let events = json!({"ask": "events", "lease": lease, "book": "", "after": 0});
    let reads = p.pc.ask_far(&p.to, &events, |a| {
        for e in a["events"].as_array().unwrap() {
            if e["event"] == "out" && e["id"] == *run {
                wrote += e["text"].as_str().unwrap();
            }
        }
        !wrote.contains("there")
    });
    let how = timeout(Duration::from_secs(20), reads).await.unwrap();
    assert_eq!(how, How::Done);
    // A line that broke is dialed again.
    p.pc.leave_far(&host);
    assert_eq!(p.ask(json!({"ask": "hello"})).await["approves"], "yes");
}

#[tokio::test]
async fn a_computer_asks_nobody_while_its_reach_is_off() {
    let p = Pair::new(Modules::NONE).await;
    let hello = json!({"ask": "hello"});
    let how = p.pc.ask_far(&p.to, &hello, |_| false);
    assert_eq!(how.await, How::Away);
    assert!(!p.pc.store.join("reach-key").exists());
}

#[tokio::test]
async fn a_computer_says_when_reach_is_off_on_the_other() {
    let p = Pair::new(ON).await;
    let away = bind(&p.t.dir.path().join("off"), Modules::NONE).await;
    {
        let mut people = p.pc.people.lock().unwrap();
        let id = away.endpoint.id().to_string();
        people.pair(&id, "Off", Kind::Computer);
        people.set_tier(&id, Tier::Own).unwrap();
    }
    let sockets = away.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    let to = EndpointAddr::new(away.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
    let hello = json!({"ask": "hello"});
    let how = p.pc.ask_far(&to, &hello, |_| false);
    assert_eq!(how.await, How::Off);
}
