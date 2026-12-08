//! Each side of every connection signs a fresh challenge with its identity key.
//! First the steps on their own, then over real iroh connections on loopback.

use std::time::Duration;

use bloop_net::{
    ALPN, AuthError, Challenge, IdentityKey, MemoryStore, Role, Vault, authenticate, builder,
    channel_binding,
};
use iroh::endpoint::{Connection, PortmapperConfig};
use iroh::{Endpoint, PublicKey, RelayMode};

const LIMIT: Duration = Duration::from_secs(20);
const SECRET: [u8; 32] = [7; 32];
const BINDING: [u8; 32] = [9; 32];

fn identity() -> IdentityKey {
    IdentityKey::load_or_create(&Vault::new(MemoryStore::default(), MemoryStore::default()))
        .expect("identity")
}

/// One side as the steps run: its key, the pair secret it holds, its connection's binding.
struct Side<'a> {
    id: &'a IdentityKey,
    secret: [u8; 32],
    binding: [u8; 32],
}

fn side(id: &IdentityKey) -> Side<'_> {
    Side { id, secret: SECRET, binding: BINDING }
}

/// Runs the steps between `dialer` and `acceptor`; each checks the key it expects of the other.
fn run(
    dialer: Side,
    acceptor: Side,
    expects: (&PublicKey, &PublicKey),
) -> (Result<(), AuthError>, Result<(), AuthError>) {
    let d = Challenge::new(Role::Dialer, dialer.binding).expect("challenge");
    let a = Challenge::new(Role::Acceptor, acceptor.binding).expect("challenge");
    let (d_challenge, a_challenge) = (d.message().to_vec(), a.message().to_vec());
    let d = d.answer(&a_challenge, dialer.id, &dialer.secret).expect("answer");
    let a = a.answer(&d_challenge, acceptor.id, &acceptor.secret).expect("answer");
    let (d_proof, a_proof) = (d.message().to_vec(), a.message().to_vec());
    (d.verify(&a_proof, expects.0), a.verify(&d_proof, expects.1))
}

#[test]
fn two_contacts_prove_who_they_are() {
    let (alice, bob) = (identity(), identity());
    let outcome = run(side(&alice), side(&bob), (&bob.public(), &alice.public()));
    assert_eq!(outcome, (Ok(()), Ok(())));
}

#[test]
fn a_wrong_identity_is_refused() {
    let (alice, bob, mallory) = (identity(), identity(), identity());
    // Mallory answers in Bob's place, with the right pair secret but her own key.
    let outcome = run(side(&alice), side(&mallory), (&bob.public(), &alice.public()));
    assert_eq!(outcome.0, Err(AuthError::WrongIdentity));
    // And the other way round: Alice expecting Bob refuses Mallory as the dialer too.
    let outcome = run(side(&mallory), side(&alice), (&alice.public(), &bob.public()));
    assert_eq!(outcome.1, Err(AuthError::WrongIdentity));
}

#[test]
fn the_right_key_with_the_wrong_pair_secret_is_refused() {
    let (alice, bob) = (identity(), identity());
    let other_pair = Side { secret: [8; 32], ..side(&bob) };
    let outcome = run(side(&alice), other_pair, (&bob.public(), &alice.public()));
    assert_eq!(outcome, (Err(AuthError::WrongIdentity), Err(AuthError::WrongIdentity)));
}

#[test]
fn a_proof_made_for_another_connection_is_refused() {
    let (alice, bob) = (identity(), identity());
    let elsewhere = Side { binding: [10; 32], ..side(&bob) };
    let outcome = run(side(&alice), elsewhere, (&bob.public(), &alice.public()));
    assert_eq!(outcome, (Err(AuthError::WrongIdentity), Err(AuthError::WrongIdentity)));
}

#[test]
fn an_old_proof_does_not_answer_a_new_challenge() {
    let (alice, bob) = (identity(), identity());
    // Bob's proof from an earlier connection, captured by someone on the path.
    let old_alice = Challenge::new(Role::Dialer, BINDING).expect("challenge");
    let old_bob = Challenge::new(Role::Acceptor, BINDING).expect("challenge");
    let old_challenge = old_alice.message().to_vec();
    let old_proof = old_bob.answer(&old_challenge, &bob, &SECRET).expect("answer").message().to_vec();
    // Alice's next connection has a fresh challenge, so the replay fails.
    let alice_now = Challenge::new(Role::Dialer, BINDING).expect("challenge");
    let replayed_challenge = Challenge::new(Role::Acceptor, BINDING).expect("challenge");
    let answer = alice_now.answer(replayed_challenge.message(), &alice, &SECRET).expect("answer");
    assert_eq!(answer.verify(&old_proof, &bob.public()), Err(AuthError::WrongIdentity));
}

#[test]
fn reflected_and_malformed_messages_are_refused() {
    let (alice, bob) = (identity(), identity());
    let challenge = Challenge::new(Role::Dialer, BINDING).expect("challenge");
    let own = challenge.message().to_vec();
    assert_eq!(challenge.answer(&own, &alice, &SECRET).err(), Some(AuthError::Reflected));

    let short = Challenge::new(Role::Dialer, BINDING).expect("challenge");
    assert_eq!(short.answer(&[1; 31], &alice, &SECRET).err(), Some(AuthError::BadMessage));

    // Alice's own proof sent back to her: signed with her key for the other role.
    let d = Challenge::new(Role::Dialer, BINDING).expect("challenge");
    let a = Challenge::new(Role::Acceptor, BINDING).expect("challenge");
    let d_challenge = d.message().to_vec();
    let d = d.answer(a.message(), &alice, &SECRET).expect("answer");
    let a = a.answer(&d_challenge, &bob, &SECRET).expect("answer");
    let own_proof = d.message().to_vec();
    assert_eq!(a.verify(&own_proof[..63], &alice.public()), Err(AuthError::BadMessage));
    assert_eq!(d.verify(&own_proof, &alice.public()), Err(AuthError::Reflected));
}

async fn endpoint() -> Endpoint {
    builder(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
}

/// `client` dials `server`; returns (client's connection, server's connection).
async fn connect(client: &Endpoint, server: &Endpoint) -> (Connection, Connection) {
    let incoming = async { server.accept().await.expect("incoming").await.expect("accepted") };
    let dial = async { client.connect(server.addr(), ALPN).await.expect("connects") };
    tokio::join!(dial, incoming)
}

#[tokio::test]
async fn contacts_authenticate_over_a_real_connection() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob) = (identity(), identity());
        let (alice_end, bob_end) = (endpoint().await, endpoint().await);
        let (to_bob, from_alice) = connect(&alice_end, &bob_end).await;
        let binding = channel_binding(&to_bob).expect("binding");
        assert_eq!(binding, channel_binding(&from_alice).expect("binding"));

        let (alice_key, bob_key) = (alice.public(), bob.public());
        let outcome = tokio::join!(
            authenticate(&to_bob, Role::Dialer, &alice, &SECRET, &bob_key),
            authenticate(&from_alice, Role::Acceptor, &bob, &SECRET, &alice_key),
        );
        assert_eq!(outcome, (Ok(()), Ok(())));

        // The next connection between the same two endpoints has a binding of its own.
        let (again, _) = connect(&alice_end, &bob_end).await;
        assert_ne!(channel_binding(&again).expect("binding"), binding);
        tokio::join!(alice_end.close(), bob_end.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn an_impostor_is_refused_and_disconnected() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob, mallory) = (identity(), identity(), identity());
        let (alice_end, mallory_end) = (endpoint().await, endpoint().await);
        let (to_bob, from_alice) = connect(&alice_end, &mallory_end).await;
        // Mallory even holds the pair secret; she lacks Bob's identity key.
        let (alice_key, bob_key) = (alice.public(), bob.public());
        let (alice_saw, _) = tokio::join!(
            authenticate(&to_bob, Role::Dialer, &alice, &SECRET, &bob_key),
            authenticate(&from_alice, Role::Acceptor, &mallory, &SECRET, &alice_key),
        );
        assert_eq!(alice_saw, Err(AuthError::WrongIdentity));
        assert!(to_bob.close_reason().is_some(), "Alice closed the connection");
        tokio::join!(alice_end.close(), mallory_end.close());
    })
    .await
    .expect("finishes in time");
}

/// Mallory sits between them with her own endpoint and passes every byte along unchanged.
/// Both ends see the real keys sign, but over another connection, so both refuse.
#[tokio::test]
async fn a_relayed_challenge_is_refused_on_both_sides() {
    tokio::time::timeout(LIMIT, async {
        let (alice, bob) = (identity(), identity());
        let (alice_end, mallory_end, bob_end) = (endpoint().await, endpoint().await, endpoint().await);
        let (alice_conn, mallory_from_alice) = connect(&alice_end, &mallory_end).await;
        let (mallory_to_bob, bob_conn) = connect(&mallory_end, &bob_end).await;
        let (alice_binding, bob_binding) =
            (channel_binding(&alice_conn), channel_binding(&bob_conn));
        let forward = async {
            let (mut to_alice, mut from_alice) = mallory_from_alice.accept_bi().await.expect("a");
            let (mut to_bob, mut from_bob) = mallory_to_bob.open_bi().await.expect("b");
            let up = tokio::io::copy(&mut from_alice, &mut to_bob);
            let down = tokio::io::copy(&mut from_bob, &mut to_alice);
            let _ = tokio::join!(up, down);
        };
        let (alice_key, bob_key) = (alice.public(), bob.public());
        let ends = async {
            tokio::join!(
                authenticate(&alice_conn, Role::Dialer, &alice, &SECRET, &bob_key),
                authenticate(&bob_conn, Role::Acceptor, &bob, &SECRET, &alice_key),
            )
        };
        // A refusal closes the connection, which ends Mallory's copying too.
        let ((), (alice_saw, bob_saw)) = tokio::join!(forward, ends);
        assert_eq!(alice_saw, Err(AuthError::WrongIdentity));
        // Whoever refuses first closes their connection, which may cut off the proof still on
        // its way to the other; that side then fails with `Connection`. Never with success.
        assert!(
            matches!(bob_saw, Err(AuthError::WrongIdentity | AuthError::Connection)),
            "{bob_saw:?}"
        );

        // Each side's own verdict, with the two real bindings and nobody closing early.
        let alice_side = Side { binding: alice_binding.expect("binding"), ..side(&alice) };
        let bob_side = Side { binding: bob_binding.expect("binding"), ..side(&bob) };
        assert_ne!(alice_side.binding, bob_side.binding);
        let outcome = run(alice_side, bob_side, (&bob_key, &alice_key));
        assert_eq!(outcome, (Err(AuthError::WrongIdentity), Err(AuthError::WrongIdentity)));
        tokio::join!(alice_end.close(), mallory_end.close(), bob_end.close());
    })
    .await
    .expect("finishes in time");
}
