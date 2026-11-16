//! The signing key this demo builds with: both halves, from a key file in the
//! workspace's own grammar, or from the committed gate fixture.
//!
//! # Why the demo carries its own key type
//!
//! `lekiwi_supervisor::demo::SigningKey` keeps its seed private on purpose — "no
//! other crate can pull key material out of a value that deliberately never
//! prints it" — and its builder hardwires the workspace descriptor. This demo
//! builds its own capsules ([`crate::capsule`]), so it has to hand
//! `cake_capsule::build` the raw seed itself.
//!
//! The *validation* stays theirs: [`Key::from_key_file`] reads the file through
//! `SigningKey::from_file`, which refuses a file whose two halves do not belong
//! together and never renders a byte of the value it refused. This module only
//! adds the seed parse beside it.
//!
//! Nothing here generates or stores a key. A key file is the operator's, made the
//! way `docs/lekiwi-demo.md` says with `openssl`, kept out of this tree and off
//! every command line — the builder reads it from a path.

use std::path::Path;

use lekiwi_supervisor::demo::{self, KEY_FIELD_SEED};

/// Both halves of a signing key: the seed to sign with, the public half to
/// verify against and to put in a resident's `trusted_keys`.
#[derive(Clone)]
pub struct Key {
    seed: [u8; 32],
    public: [u8; 32],
}

impl std::fmt::Debug for Key {
    /// Never renders the seed, for the reason `SigningKey`'s own `Debug` gives.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key")
            .field("public_key", &self.public)
            .finish_non_exhaustive()
    }
}

impl Key {
    /// Read an operator key file: two `name value` lines, 64 lowercase hex
    /// characters each (`ed25519-seed`, `ed25519-public`), in any order.
    ///
    /// # Errors
    /// When the file is unreadable, malformed, or its halves do not verify each
    /// other. Every refusal names the file.
    pub fn from_key_file(path: &Path) -> Result<Self, String> {
        let signing = demo::SigningKey::from_file(path)?;
        Ok(Self {
            seed: read_seed(path)?,
            public: *signing.public_key(),
        })
    }

    /// The committed gate fixture key. The seed is derived from the label the
    /// workspace's signature corpus publishes, so no key material is committed
    /// here and no file is read.
    ///
    /// # Errors
    /// When the workspace's own fixture accessor refuses.
    pub fn gate_fixture() -> Result<Self, String> {
        let signing = demo::SigningKey::gate_fixture()?;
        Ok(Self {
            seed: cake_admission::signature_corpus::seed_for(
                cake_admission::signature_corpus::ROTATION_A_LABEL,
            ),
            public: *signing.public_key(),
        })
    }

    /// The public half, which is what a resident configuration's `trusted_keys`
    /// carries.
    #[must_use]
    pub fn public_key(&self) -> &[u8; 32] {
        &self.public
    }

    /// The seed, for [`crate::capsule`] and nothing outside this crate.
    #[must_use]
    pub(crate) fn seed(&self) -> [u8; 32] {
        self.seed
    }
}

/// Read the `ed25519-seed` field of a key file: the one line their parser does
/// not hand back, because it keeps the seed to itself.
fn read_seed(path: &Path) -> Result<[u8; 32], String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read the signing key file {}: {e}", path.display()))?;
    let mut seed = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        if name != KEY_FIELD_SEED {
            continue;
        }
        let value = value.trim();
        // Lowercase only, which is the grammar `KEY_FIELD_SEED`'s own parser
        // enforces for the public half: `SigningKey::from_file` rejects an
        // uppercase digit there, so accepting one here would let a file pass one
        // parser and fail the other for a reason neither message explains.
        if value.len() != 64
            || !value.bytes().all(|b| b.is_ascii_hexdigit())
            || value.bytes().any(|b| b.is_ascii_uppercase())
        {
            return Err(format!(
                "the signing key file {} field '{KEY_FIELD_SEED}' is not 64 hexadecimal characters",
                path.display()
            ));
        }
        let mut out = [0u8; 32];
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| {
                format!(
                    "the signing key file {} has a malformed '{KEY_FIELD_SEED}' value",
                    path.display()
                )
            })?;
        }
        seed = Some(out);
    }
    seed.ok_or_else(|| {
        format!(
            "the signing key file {} carries no '{KEY_FIELD_SEED}' field",
            path.display()
        )
    })
}
