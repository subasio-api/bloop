//! Symmetric SPAKE2 over Ed25519: both sides run the same code with the room password.
//! A wrong password yields different keys, which the caller detects when decrypting.
use spake2::{Ed25519Group, Identity, Password, Spake2};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Pake {
    state: Option<Spake2<Ed25519Group>>,
    message: Vec<u8>,
}

#[wasm_bindgen]
impl Pake {
    /// `context` binds the exchange to one room, for example "bloop/v1/room/42".
    #[wasm_bindgen(constructor)]
    pub fn new(password: &str, context: &str) -> Pake {
        let (state, message) = Spake2::<Ed25519Group>::start_symmetric(
            &Password::new(password.as_bytes()),
            &Identity::new(context.as_bytes()),
        );
        Pake { state: Some(state), message }
    }

    /// The message to send to the other side.
    pub fn message(&self) -> Vec<u8> {
        self.message.clone()
    }

    /// Returns the 32-byte shared key. Can be called once.
    pub fn finish(&mut self, inbound: &[u8]) -> Result<Vec<u8>, JsError> {
        let state = self.state.take().ok_or_else(|| JsError::new("already finished"))?;
        state.finish(inbound).map_err(|e| JsError::new(&format!("{e:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_password_same_key() {
        let mut a = Pake::new("tiger-pixel", "bloop/v1/room/42");
        let mut b = Pake::new("tiger-pixel", "bloop/v1/room/42");
        let (ma, mb) = (a.message(), b.message());
        assert_eq!(a.finish(&mb).unwrap(), b.finish(&ma).unwrap());
    }

    #[test]
    fn wrong_password_different_key() {
        let mut a = Pake::new("tiger-pixel", "bloop/v1/room/42");
        let mut b = Pake::new("tiger-moose", "bloop/v1/room/42");
        let (ma, mb) = (a.message(), b.message());
        assert_ne!(a.finish(&mb).unwrap(), b.finish(&ma).unwrap());
    }
}
