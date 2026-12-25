//! Showing and entering spoken codes. The exchange itself is in `protocol::pairing`.
use super::*;
use protocol::pairing::{Me, NO_MATCH, PAIR_ALPN, check, proof, put, session, start, take};

const TRIES: usize = 3;
/// How long a code can be used.
pub const CODE_LIFE: Duration = Duration::from_secs(600);

/// A code that is on screen and waiting.
pub struct Showing {
    pub code: PairCode,
    endpoint: Endpoint,
}
impl Node {
    fn me<'a>(&'a self, secret: &'a SecretKey) -> Me<'a> {
        Me {
            secret,
            route: device_code(&self.endpoint.addr()),
            name: &self.advertised,
        }
    }
    /// A throwaway endpoint, so the real identity stays private until the proof.
    async fn meet(&self, key: SecretKey, advertise: bool) -> Result<Endpoint> {
        let builder = if self.offline {
            Endpoint::builder(presets::Minimal)
                .clear_relay_transports()
                .clear_address_lookup()
        } else {
            Endpoint::builder(presets::N0)
        };
        let endpoint = builder
            .secret_key(key)
            .alpns(vec![PAIR_ALPN.to_vec()])
            .bind()
            .await?;
        // The internet test must not take the shortcut across this computer.
        let nearby = self.offline || !cfg!(test);
        if nearby
            && let Ok(local) = MdnsAddressLookup::builder()
                .service_name("bloop-pair")
                .advertise(advertise)
                .build(endpoint.id())
        {
            endpoint.address_lookup()?.add(local);
        }
        Ok(endpoint)
    }
    /// Make a code to read out. Call `Showing::wait` to finish pairing.
    pub async fn pair_show(&self) -> Result<Showing> {
        let code = PairCode::generate();
        Ok(Showing {
            endpoint: self.meet(code.meeting(), true).await?,
            code,
        })
    }
    /// Enter a code that the other device shows.
    pub async fn pair_join(&self, code: &str) -> Result<Paired> {
        let code = PairCode::parse(code)?;
        let mut to = EndpointAddr::new(code.meeting().public());
        if !self.offline {
            to.addrs.extend(public_relays());
        }
        self.join(code, to).await
    }
    async fn join(&self, code: PairCode, to: EndpointAddr) -> Result<Paired> {
        let endpoint = self.meet(SecretKey::generate(), false).await?;
        let since = Instant::now();
        // Looking is repeated. Guessing is not: whoever answers gets one try.
        let c = loop {
            match timeout(
                Duration::from_secs(10),
                endpoint.connect(to.clone(), PAIR_ALPN),
            )
            .await
            {
                Ok(Ok(c)) => break Ok(c),
                _ if since.elapsed() > Duration::from_secs(30) => {
                    break Err(anyhow::anyhow!(
                        "No computer is showing that code. Check the number, and that the code is still on its screen."
                    ));
                }
                _ => sleep(Duration::from_secs(1)).await,
            }
        };
        let result = match c {
            Ok(c) => {
                let r = timeout(Duration::from_secs(20), self.join_over(&c, &code)).await;
                c.close(0u32.into(), b"done");
                r.unwrap_or_else(|_| {
                    Err(anyhow::anyhow!(
                        "The other computer stopped answering. Try again."
                    ))
                })
            }
            Err(e) => Err(e),
        };
        endpoint.close().await;
        result
    }
    async fn join_over(&self, c: &Connection, code: &PairCode) -> Result<Paired> {
        self.me(self.endpoint.secret_key()).join(c, code).await
    }
    /// `true` in the error means a guess at the words was used up.
    async fn show_over(
        &self,
        c: &Connection,
        code: &PairCode,
    ) -> std::result::Result<Paired, (bool, anyhow::Error)> {
        let early = |e: anyhow::Error| (false, e);
        let guess = |e: anyhow::Error| (true, e);
        let session = session(c).map_err(early)?;
        let (mut s, mut r) = c.accept_bi().await.map_err(|e| early(e.into()))?;
        let theirs = take(&mut r).await.map_err(early)?;
        let (spake, message) = start(code, true);
        let key = spake
            .finish(&theirs)
            .map_err(|_| guess(anyhow::anyhow!(NO_MATCH)))?;
        // From here on the other side can test one guess, so it always counts.
        async {
            put(&mut s, &message).await?;
            check(&take(&mut r).await?, proof(&key, b"join", &session))?;
            put(&mut s, proof(&key, b"show", &session).as_bytes()).await?;
            let me = self.me(self.endpoint.secret_key());
            let paired = me.read_card(&take(&mut r).await?, b"join", &session)?;
            put(&mut s, &me.card(b"show", &session)?).await?;
            s.finish()?;
            let _ = timeout(Duration::from_secs(5), c.closed()).await;
            Ok(paired)
        }
        .await
        .map_err(guess)
    }
}
impl Showing {
    /// Wait for the other device. Ends after a match, too many wrong tries or
    /// `CODE_LIFE`. Dropping this future ends the code at once.
    pub async fn wait(self, node: &Node) -> Result<Paired> {
        let result = timeout(CODE_LIFE, self.answer(node))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("This code has expired. Make a new one.")));
        self.endpoint.close().await;
        result
    }
    async fn answer(&self, node: &Node) -> Result<Paired> {
        let mut tries = 0;
        // One at a time, so nobody can test many guesses in parallel.
        while let Some(incoming) = self.endpoint.accept().await {
            let Ok(Ok(c)) = timeout(Duration::from_secs(10), incoming).await else {
                continue;
            };
            let used = match timeout(Duration::from_secs(15), node.show_over(&c, &self.code)).await
            {
                Ok(Ok(paired)) => return Ok(paired),
                Ok(Err((used, _))) => used,
                Err(_) => true,
            };
            c.close(1u32.into(), b"no match");
            tries += usize::from(used);
            ensure!(
                tries < TRIES,
                "The words were wrong three times, so this code has ended. Make a new one."
            );
        }
        anyhow::bail!("Pairing stopped.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::pairing::words;
    async fn node(dir: &std::path::Path, name: &str) -> Arc<Node> {
        Node::bind_named(dir.join(name), dir.join("out"), true, name.into())
            .await
            .unwrap()
            .0
    }
    fn local(e: &Endpoint) -> EndpointAddr {
        let port = e
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv4())
            .unwrap()
            .port();
        EndpointAddr::new(e.id()).with_ip_addr(([127, 0, 0, 1], port).into())
    }
    fn wrong(code: &PairCode) -> PairCode {
        let mut other = code.clone();
        other.words[2] = if code.words[2] == "moss" {
            "mint"
        } else {
            "moss"
        };
        other
    }

    #[test]
    fn codes_read_the_way_people_type() {
        assert_eq!(words().len(), 256);
        assert_eq!(
            words()
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            256
        );
        for _ in 0..200 {
            let code = PairCode::generate();
            assert_eq!(PairCode::parse(&code.to_string()).unwrap(), code);
        }
        assert_eq!(
            PairCode::parse(" 0007 Violet,  lantern MOSS ")
                .unwrap()
                .to_string(),
            "7-violet-lantern-moss"
        );
        let e = PairCode::parse("7-violet-lantren-moss").unwrap_err();
        assert!(e.to_string().contains("“lantren”"), "{e}");
        for bad in [
            "",
            "7-acorn-amber",
            "0-acorn-amber-moss",
            "10000-acorn-amber-moss",
        ] {
            assert!(PairCode::parse(bad).is_err(), "{bad}");
        }
        let a = PairCode::parse("7-acorn-amber-moss").unwrap();
        let b = PairCode::parse("7 LEMON lime mint").unwrap();
        assert_eq!(a.meeting().public(), b.meeting().public());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn both_sides_learn_each_other() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (node(d.path(), "Ada").await, node(d.path(), "Bo").await);
        let shown = a.pair_show().await.unwrap();
        let (code, to) = (shown.code.clone(), local(&shown.endpoint));
        // One slip is fine.
        let (first, second) = tokio::join!(shown.wait(&a), async {
            let e = b.join(wrong(&code), to.clone()).await.unwrap_err();
            assert_eq!(e.to_string(), NO_MATCH);
            b.join(code, to).await
        });
        let (first, second) = (first.unwrap(), second.unwrap());
        assert_eq!((first.id, first.name.as_str()), (b.endpoint.id(), "Bo"));
        assert_eq!((second.id, second.name.as_str()), (a.endpoint.id(), "Ada"));
        assert_eq!(parse_device(&second.route).unwrap().id, a.endpoint.id());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_dies_after_three_guesses() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (node(d.path(), "Ada").await, node(d.path(), "Bo").await);
        let shown = a.pair_show().await.unwrap();
        let (code, to) = (shown.code.clone(), local(&shown.endpoint));
        let (result, _) = tokio::join!(shown.wait(&a), async {
            for _ in 0..TRIES {
                assert!(b.join(wrong(&code), to.clone()).await.is_err());
            }
        });
        assert!(result.unwrap_err().to_string().contains("three times"));
        assert!(
            b.join(code, to).await.is_err(),
            "the right words are too late"
        );
    }

    /// Someone in the middle who passes every message between two honest
    /// devices is caught at the first proof, before any identity is sent.
    #[tokio::test(flavor = "multi_thread")]
    async fn relaying_in_the_middle_fails() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (node(d.path(), "Ada").await, node(d.path(), "Bo").await);
        // Plain endpoints with different keys, so no discovery takes part.
        let mut plain = vec![];
        for _ in 0..4 {
            plain.push(
                Endpoint::builder(presets::Minimal)
                    .clear_relay_transports()
                    .clear_address_lookup()
                    .alpns(vec![PAIR_ALPN.to_vec()])
                    .bind()
                    .await
                    .unwrap(),
            );
        }
        let [joiner, fake, out, real] = &plain[..] else {
            unreachable!()
        };
        let code = PairCode::generate();
        let join = async {
            let c = joiner.connect(local(fake), PAIR_ALPN).await.unwrap();
            b.join_over(&c, &code).await
        };
        let show = async {
            let c = real.accept().await.unwrap().await.unwrap();
            let r = a.show_over(&c, &code).await;
            c.close(1u32.into(), b"no match");
            r
        };
        let middle = async {
            let left = fake.accept().await.unwrap().await.unwrap();
            let right = out.connect(local(real), PAIR_ALPN).await.unwrap();
            let (mut ls, mut lr) = left.accept_bi().await.unwrap();
            let (mut rs, mut rr) = right.open_bi().await.unwrap();
            let mut messages = 0;
            loop {
                let Ok(m) = take(&mut lr).await else { break };
                let _ = put(&mut rs, &m).await;
                messages += 1;
                let Ok(m) = take(&mut rr).await else { break };
                let _ = put(&mut ls, &m).await;
                messages += 1;
            }
            left.close(0u32.into(), b"");
            messages
        };
        let (joined, shown, messages) = tokio::join!(join, show, middle);
        assert_eq!(joined.unwrap_err().to_string(), NO_MATCH);
        let (counted, e) = shown.unwrap_err();
        assert!(counted, "it costs a try");
        assert_eq!(e.to_string(), NO_MATCH);
        assert_eq!(messages, 3, "stopped at the first proof");
    }

    /// The whole path a real pairing takes, found by number alone.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires the public iroh infrastructure"]
    async fn pairs_over_the_internet() {
        let d = tempfile::tempdir().unwrap();
        let mut nodes = vec![];
        for name in ["Ada", "Bo"] {
            nodes.push(
                Node::bind_named(d.path().join(name), d.path().join("o"), false, name.into())
                    .await
                    .unwrap()
                    .0,
            );
        }
        let t = Instant::now();
        let shown = nodes[0].pair_show().await.unwrap();
        let code = shown.code.to_string();
        let showing = tokio::spawn({
            let node = nodes[0].clone();
            async move { shown.wait(&node).await }
        });
        // Checked first: a failed join would leave the code waiting.
        assert_eq!(nodes[1].pair_join(&code).await.unwrap().name, "Ada");
        assert_eq!(showing.await.unwrap().unwrap().name, "Bo");
        eprintln!("paired in {:?}", t.elapsed());
    }
}
