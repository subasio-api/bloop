//! Telling a phone that something waits for it, straight from this computer to
//! the notification service of the phone's browser (Web Push, RFC 8030).
//!
//! The request has no body. There is nothing in it to read, and nobody's name:
//! the service learns that this computer has something for that phone, and when.
//! The phone shows words of its own (`web/public/sw.js`). It is signed with the
//! key the phone made for it (VAPID, RFC 8292), so nobody else can ring it.
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD as B64};
use protocol::msg::Push;
use ring::{rand::SystemRandom, signature};
use std::time::Duration;

/// How long the service keeps trying while the phone is off, in seconds.
const KEEP: u32 = 24 * 60 * 60;
/// How long a signature counts. A day is the most a service takes.
const COUNTS: u64 = 12 * 60 * 60;
/// Whom a service could ask about this. An address of the app, nobody's own.
const ABOUT: &str = "https://github.com/subasio-api/bloop";

/// `false` when the service says this phone is no longer to be rung.
pub async fn ring(push: &Push) -> Result<bool> {
    let origin = push.origin().context("Not a notification service")?;
    let tls = iroh::tls::CaTlsConfig::default().client_config(iroh::tls::default_provider())?;
    let client = reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .https_only(true)
        // An answer that sends elsewhere is no service this may call.
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?;
    let request = request(&client, push, &origin, crate::now_ms() / 1000)?;
    judge(client.execute(request).await?.status().as_u16())
}
fn judge(status: u16) -> Result<bool> {
    match status {
        404 | 410 => Ok(false),
        _ => {
            ensure!(
                (200..300).contains(&status),
                "The service answered {status}"
            );
            Ok(true)
        }
    }
}
fn request(
    client: &reqwest::Client,
    push: &Push,
    origin: &str,
    now: u64,
) -> Result<reqwest::Request> {
    let token = token(push, origin, now)?;
    let key = B64.encode(&push.public);
    Ok(client
        .post(&push.endpoint)
        .header("authorization", format!("vapid t={token}, k={key}"))
        .header("ttl", KEEP)
        .header("content-length", 0)
        // A later one takes the place of one the phone has not seen yet.
        .header("topic", "bloop")
        .build()?)
}
/// Proof that this comes from whoever holds the phone's key.
fn token(push: &Push, origin: &str, now: u64) -> Result<String> {
    let claims = serde_json::json!({"aud": origin, "exp": now + COUNTS, "sub": ABOUT});
    let signed = format!(
        "{}.{}",
        B64.encode(r#"{"typ":"JWT","alg":"ES256"}"#),
        B64.encode(claims.to_string())
    );
    let random = SystemRandom::new();
    let key = signature::EcdsaKeyPair::from_private_key_and_public_key(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        &push.private,
        &push.public,
        &random,
    )
    .map_err(|_| anyhow::anyhow!("The phone's key does not work"))?;
    let proof = (key.sign(&random, signed.as_bytes()))
        .map_err(|_| anyhow::anyhow!("Could not sign for the phone"))?;
    Ok(format!("{signed}.{}", B64.encode(proof.as_ref())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    /// The example key of RFC 8291, a real pair.
    fn push() -> Push {
        let bytes = |s: &str| B64.decode(s).unwrap();
        Push {
            endpoint: "https://web.push.apple.com/abc".into(),
            public: bytes(
                "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
            ),
            private: bytes("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")
                .try_into()
                .unwrap(),
        }
    }

    #[test]
    fn the_proof_is_the_phones_own_and_for_one_service() {
        let push = push();
        let token = token(&push, "https://web.push.apple.com", 1000).unwrap();
        let (signed, proof) = token.rsplit_once('.').unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &push.public)
            .verify(signed.as_bytes(), &B64.decode(proof).unwrap())
            .unwrap();
        let claims = B64.decode(signed.split_once('.').unwrap().1).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
        assert_eq!(
            claims,
            serde_json::json!({
                "aud": "https://web.push.apple.com", "exp": 1000 + COUNTS, "sub": ABOUT,
            })
        );
        let wrong = Push {
            private: [9; 32],
            ..push
        };
        assert!(super::token(&wrong, "https://web.push.apple.com", 1).is_err());
    }

    /// Everything that leaves this computer for the service.
    #[test]
    fn what_is_sent_has_no_content() {
        let tls = iroh::tls::CaTlsConfig::default()
            .client_config(iroh::tls::default_provider())
            .unwrap();
        let client = (reqwest::Client::builder().tls_backend_preconfigured(tls))
            .build()
            .unwrap();
        let r = request(&client, &push(), "https://web.push.apple.com", 1).unwrap();
        assert!(r.body().is_none_or(|b| b.as_bytes() == Some(b"")));
        assert_eq!(r.url().as_str(), "https://web.push.apple.com/abc");
        let mut names: Vec<_> = r.headers().keys().map(|k| k.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["authorization", "content-length", "topic", "ttl"]);
    }

    #[test]
    fn a_phone_that_is_gone_is_forgotten_and_trouble_is_not() {
        assert!(judge(201).unwrap());
        assert!(!judge(410).unwrap() && !judge(404).unwrap());
        for trouble in [302, 400, 403, 429, 500] {
            assert!(judge(trouble).is_err());
        }
    }
}
