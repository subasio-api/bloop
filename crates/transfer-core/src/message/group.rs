//! Groups on this device: making and changing one, and passing its list on.
use super::{
    store::{Chat, Group, Joined, Which},
    *,
};
use protocol::{
    group::{self, GroupId, List, Member, Signed},
    ratchet::Sealed,
};

/// Before the id of a group where otherwise a person's is.
pub const KEY: &str = "g:";
const FULL: &str = "A group has at most eight people.";

/// The name of a group's talk wherever a person's id is expected.
pub fn key(id: &GroupId) -> String {
    id.iter().fold(KEY.to_owned(), |s, b| format!("{s}{b:02x}"))
}
pub fn parse(key: &str) -> Option<GroupId> {
    let hex = key.strip_prefix(KEY)?;
    let plain = hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    let n = u128::from_str_radix(hex, 16).ok().filter(|_| plain)?;
    Some(n.to_be_bytes())
}

pub(super) fn called(groups: &[Group]) -> BTreeMap<String, String> {
    let people = groups.iter().flat_map(|g| &g.people);
    (people.flat_map(|p| p.devices.iter().map(|d| (d.clone(), p.name.clone())))).collect()
}

impl Messages {
    /// Look up anew who shares a group. After every change of one.
    async fn regroup(&self) -> Result<()> {
        let (all, groups) = (self.with(|s| Ok((s.companions()?, s.groups()?)))).await?;
        *self.called.lock().unwrap() = called(&groups);
        *self.companions.lock().unwrap() = all.into_iter().collect();
        self.change();
        // Something may have been written to somebody before that was known.
        self.wake.notify_one();
        Ok(())
    }
}

impl Node {
    /// The talk with a person, or in a group.
    pub(super) fn chat(&self, with: &str) -> Chat {
        match parse(with) {
            Some(id) => Chat::Group(id),
            None => Chat::Person(self.devices_of(with)),
        }
    }
    /// What of the messages for `device` may go to it.
    pub(super) fn which(&self, device: &str) -> Option<Which<'static>> {
        if self.may(device, people::What::Message) {
            return Some(Which::All);
        }
        let messages = self.messages.as_ref()?;
        let shares = messages.companions.lock().unwrap().contains_key(device);
        (shares && self.people.lock().unwrap().fellow(device)).then_some(Which::Groups)
    }
    /// Whether `device` shares a group with this one, both being in it.
    pub(super) fn in_group_with(&self, device: &str) -> bool {
        let Some(messages) = self.messages.as_ref() else {
            return false;
        };
        let here = messages.companions.lock().unwrap().get(device) == Some(&true);
        here && self.people.lock().unwrap().fellow(device)
    }
    /// The devices of these people, for a group's list.
    fn members(&self, people: &[String], since: u32) -> Result<Vec<Member>> {
        people
            .iter()
            .map(|p| {
                let devices = self.message_devices(p);
                ensure!(!devices.is_empty(), NOT_ALLOWED);
                let all = self.people.lock().unwrap();
                let person = all.person(p).context(NOT_ALLOWED)?;
                Ok(Member {
                    name: Some(group::name(&person.name))
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| "Unnamed".into()),
                    since,
                    devices: (devices.iter())
                        .take(group::DEVICES)
                        .map(|d| Ok(*d.parse::<EndpointId>()?.as_bytes()))
                        .collect::<Result<_>>()?,
                })
            })
            .collect()
    }
    /// Make a group with these people. Gives the key of its talk.
    pub async fn make_group(&self, me: &str, name: &str, people: &[String]) -> Result<String> {
        self.messages()?;
        ensure!(!people.is_empty(), "Choose at least one person.");
        ensure!(people.len() < group::PEOPLE, FULL);
        let maker = *self.endpoint.id().as_bytes();
        // My own other computers and phones have it too.
        let mut own: Vec<[u8; 32]> = vec![maker];
        for d in self.people.lock().unwrap().own_devices() {
            if own.len() < group::DEVICES
                && let Ok(id) = d.parse::<EndpointId>()
                && *id.as_bytes() != maker
            {
                own.push(*id.as_bytes());
            }
        }
        let i = Member {
            name: Some(group::name(me))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "Unnamed".into()),
            since: 1,
            devices: own,
        };
        let mut all = vec![i];
        all.extend(self.members(people, 1)?);
        let names: Vec<_> = all.iter().skip(1).map(|m| m.name.clone()).collect();
        let list = List {
            maker,
            salt: rand::random(),
            turn: 1,
            name: match group::name(name) {
                n if n.is_empty() => group::name(&names.join(", ")),
                n => n,
            },
            people: all,
        };
        self.issue(&list).await?;
        Ok(key(&list.id()))
    }
    /// Name a group anew, add people, and take out those `without` names by one
    /// of their devices. Only the device that made it can.
    pub async fn change_group(
        &self,
        with: &str,
        name: Option<&str>,
        add: &[String],
        without: &[String],
    ) -> Result<()> {
        let id = parse(with).context("That group is not here.")?;
        let mut list = self.messages()?.with(move |s| s.roster(id)).await?;
        ensure!(
            list.maker == *self.endpoint.id().as_bytes(),
            "Only the computer that made this group can change it."
        );
        list.turn += 1;
        if let Some(name) = name {
            list.name = group::name(name);
            ensure!(!list.name.is_empty(), "Give the group a name.");
        }
        let gone: Vec<[u8; 32]> = (without.iter())
            .filter_map(|d| Some(*d.parse::<EndpointId>().ok()?.as_bytes()))
            .collect();
        ensure!(
            !list.people[0].devices.iter().any(|d| gone.contains(d)),
            "Leave the group instead."
        );
        (list.people).retain(|m| !m.devices.iter().any(|d| gone.contains(d)));
        for new in self.members(add, list.turn)? {
            let known =
                (list.people.iter()).any(|m| m.devices.iter().any(|d| new.devices.contains(d)));
            if !known {
                list.people.push(new);
            }
        }
        ensure!(list.people.len() <= group::PEOPLE, FULL);
        self.issue(&list).await
    }
    /// Sign a list of this device's own, keep it, and take it to everybody.
    async fn issue(&self, list: &List) -> Result<()> {
        let messages = self.messages()?;
        let signed = list.sign(self.endpoint.secret_key())?;
        let me = self.endpoint.id().to_string();
        let since = now_ms();
        let to = messages
            .with(move |s| {
                s.join(&me, &signed, true, since)?;
                s.waiting(since)
            })
            .await?;
        messages.regroup().await?;
        to.iter().for_each(|d| messages.nudge(d, true));
        Ok(())
    }
    pub async fn leave_group(&self, with: &str) -> Result<()> {
        let id = parse(with).context("That group is not here.")?;
        let messages = self.messages()?;
        let to = messages
            .with(move |s| s.leave(id, rand::random(), now_ms()))
            .await?;
        messages.regroup().await?;
        to.iter().for_each(|d| messages.nudge(d, true));
        Ok(())
    }
    pub async fn mute_group(&self, with: &str, on: bool) -> Result<()> {
        let id = parse(with).context("That group is not here.")?;
        let messages = self.messages()?;
        messages.with(move |s| s.mute_group(id, on)).await?;
        messages.change();
        Ok(())
    }
    /// Delete what was said in a group that is over for this device.
    pub async fn forget_group(&self, with: &str) -> Result<()> {
        let id = parse(with).context("That group is not here.")?;
        let messages = self.messages()?;
        messages.with(move |s| s.forget_group(id)).await?;
        messages.change();
        Ok(())
    }
    /// What the maker of a group calls the person with this device. Not to be
    /// shown as if this person had saved it.
    pub fn called(&self, device: &str) -> Option<String> {
        let called = self.messages.as_ref()?.called.lock().unwrap();
        called.get(device).cloned()
    }
    /// Look whether the devices of a group are there, for whoever has it open.
    pub async fn look_at_group(self: &Arc<Self>, with: &str) -> Result<()> {
        let id = parse(with).context("That group is not here.")?;
        for d in self.messages()?.with(move |s| s.fellows(id)).await? {
            let (node, addr) = (self.clone(), self.whereabouts(d.parse()?));
            tokio::spawn(async move {
                if node.probe(addr).await.is_ok()
                    && let Some(m) = &node.messages
                {
                    m.saw(&d);
                    m.nudge(&d, false);
                    m.change();
                }
            });
        }
        Ok(())
    }
    /// The other devices of a group this person is in, without those that may
    /// not be there with them. Fails when they are not in it.
    pub(crate) async fn room_devices(&self, with: &str) -> Result<Vec<String>> {
        let gone = "You are not in that group.";
        let id = parse(with).context(gone)?;
        let look = move |s: &mut store::Store| {
            let here = s.groups()?.iter().any(|g| g.id == id && g.here);
            Ok((here, s.fellows(id)?))
        };
        let (here, mut all) = self.messages()?.with(look).await?;
        ensure!(here, gone);
        let people = self.people.lock().unwrap();
        let me = self.endpoint.id().to_string();
        all.retain(|d| *d != me && people.fellow(d));
        Ok(all)
    }
    pub async fn groups(&self) -> Result<Vec<Group>> {
        self.messages()?.with(|s| s.groups()).await
    }

    /// Somebody brought the list of a group.
    pub(super) async fn take_list(&self, peer: &str, signed: Signed) -> Result<Answer> {
        let messages = self.messages()?;
        let Some(list) = signed.open() else {
            return Ok(Answer::Refused);
        };
        if !self.people.lock().unwrap().fellow(peer) {
            return Ok(Answer::Refused);
        }
        let maker = blake3::Hash::from(list.maker).to_hex().to_string();
        // In a new group only by somebody who may write here.
        let known =
            self.may(&maker, people::What::Message) || self.people.lock().unwrap().own(&maker);
        let (id, turn, from) = (list.id(), list.turn, peer.to_owned());
        let me = self.endpoint.id().to_string();
        let joined = messages
            .with(move |s| {
                let joined = s.join(&me, &signed, known, now_ms())?;
                if matches!(joined, Joined::Taken(_) | Joined::Same) {
                    s.told_list(&from, id, turn)?;
                }
                Ok(joined)
            })
            .await?;
        Ok(match joined {
            Joined::Same => Answer::Kept,
            Joined::Taken(added) => {
                messages.regroup().await?;
                if added {
                    let _ = self.events.send(Progress {
                        peer: maker,
                        state: ARRIVED.into(),
                        file: list.name,
                        message: "Added you to this group.".into(),
                        ..Default::default()
                    });
                }
                Answer::Kept
            }
            Joined::Newer(signed) => {
                let device = *peer.parse::<EndpointId>()?.as_bytes();
                match signed.open().is_some_and(|l| l.place(&device).is_some()) {
                    true => Answer::Group { signed },
                    false => Answer::Out,
                }
            }
            Joined::No => Answer::Refused,
        })
    }
    /// Give `device` the lists it needs before the messages. `false` when it
    /// would not have one of them, whose messages then stay here.
    pub(super) async fn bring_lists(
        &self,
        messages: &Messages,
        device: &str,
        c: &Connection,
    ) -> Result<bool> {
        let d = device.to_owned();
        let since = outbox::expired_at(now_ms());
        let mut all = true;
        for (id, turn, signed) in messages.with(move |s| s.untold_lists(&d, since)).await? {
            let d = device.to_owned();
            match outbox::ask(c, &Ask::Group { signed }).await? {
                Answer::Kept => messages.with(move |s| s.told_list(&d, id, turn)).await?,
                // Not in it any more, by a newer list than this one.
                Answer::Out => {
                    messages
                        .with(move |s| {
                            s.told_list(&d, id, turn)?;
                            s.shut_out(&d, id)
                        })
                        .await?;
                    messages.change();
                }
                Answer::Group { signed } => {
                    // Only for the group that was asked about.
                    let newer = signed.open().filter(|l| l.id() == id && l.turn > turn);
                    if newer.is_some() {
                        self.take_list(device, signed).await?;
                    } else {
                        all = false;
                    }
                }
                _ => all = false,
            }
        }
        Ok(all)
    }
    /// Whether `peer`, of the same group as `to`, may leave a message for it.
    pub(super) async fn may_pass_on(&self, peer: &str, to: &str) -> Result<bool> {
        if peer == to || !self.in_group_with(peer) || !self.in_group_with(to) {
            return Ok(false);
        }
        let (a, b) = (peer.to_owned(), to.to_owned());
        self.messages()?.with(move |s| s.together(&a, &b)).await
    }
    /// Leave what waits for `device` with others of the same groups, who are
    /// there. They cannot open it.
    pub(super) async fn leave_with_fellows(&self, device: &str) -> Result<()> {
        let messages = self.messages()?;
        let to = *device.parse::<EndpointId>()?.as_bytes();
        let near: Vec<String> = {
            let seen = messages.seen.lock().unwrap();
            let mut near: Vec<_> = (messages.companions.lock().unwrap().iter())
                .filter(|(d, here)| **here && *d != device)
                .filter_map(|(d, _)| Some((seen.get(d)?.elapsed(), d.clone())))
                .filter(|(ago, _)| *ago < RECENT)
                .collect();
            near.sort();
            near.into_iter().map(|(_, d)| d).collect()
        };
        // Two copies are enough to hope that one of them meets it.
        let mut left = 0;
        for holder in near {
            if left == 2 {
                break;
            }
            let (d, h) = (device.to_owned(), holder.clone());
            let any = messages
                .with(move |s| s.next(&d, 0, false, Which::With(&h)))
                .await?;
            if any.is_none() {
                continue;
            }
            let at = self.whereabouts(holder.parse()?);
            let Ok(Ok(c)) = timeout(ANSWER, self.reach(at, vec![])).await else {
                continue;
            };
            let done = self.leave_on(messages, device, to, &c, Some(&holder)).await;
            c.close(0u32.into(), b"");
            left += usize::from(matches!(done, Ok(true)));
        }
        Ok(())
    }
    /// Keep a sealed message, whoever brought it.
    pub(super) async fn keep(
        &self,
        messages: &Messages,
        author: String,
        id: MessageId,
        sealed: Sealed,
        carried: bool,
    ) -> Result<Answer> {
        let now = now_ms();
        let from = author.clone();
        let strict = !self.may(&author, people::What::Message);
        let (taken, words, over) = messages
            .with(move |s| {
                let taken = s.take(&author, id, &sealed, carried, strict, now)?;
                // It is on disk. Whatever goes wrong with the notice, it is kept.
                Ok(match taken {
                    Taken::New => (
                        taken,
                        s.words_of(&author, id).unwrap_or_default(),
                        s.is_leaving(&author, id).unwrap_or_default(),
                    ),
                    _ => (taken, None, false),
                })
            })
            .await?;
        Ok(match taken {
            Taken::New => {
                (messages.typing.lock().unwrap()).retain(|(d, _), _| *d != from);
                match over {
                    true => messages.regroup().await?,
                    false => messages.change(),
                }
                if let Some((message, group)) = words {
                    let _ = self.events.send(Progress {
                        peer: from,
                        state: ARRIVED.into(),
                        file: group,
                        message,
                        ..Default::default()
                    });
                }
                Answer::Kept
            }
            Taken::Again => Answer::Kept,
            Taken::Unreadable => Answer::Unreadable,
            Taken::Out => Answer::Out,
        })
    }
}
