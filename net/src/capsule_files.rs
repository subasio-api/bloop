//! A transfer inside a Capsule (`capsule.rs`): the same file layer as a live transfer, written
//! one part after another instead of over connections.
//!
//! The contents are a version byte, the transfer's random [`FileKey`], the sealed manifest's
//! frames, then each part of each file: its header, then its frames, the last one its end frame.
//! Every frame is `length (4, big-endian) | frame`, as on a lane (`transfer.rs`). The receiver
//! saves the files as a live transfer does ([`IncomingFiles`]): each keeps a hidden partial name
//! until it checks out, and if anything fails every unfinished file is deleted.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use iroh::PublicKey;
use zeroize::Zeroizing;

use crate::capsule::{CapsuleKey, CapsuleReader, CapsuleWriter};
use crate::capsule_error::CapsuleError;
use crate::chunks::MAX_FRAME_LEN;
use crate::file_key::{FILE_KEY_LEN, FileKey};
use crate::incoming::IncomingFiles;
use crate::outgoing::{Outgoing, OutgoingFiles};
use crate::part::{PART_HEAD_LEN, Part};

/// First byte of a Capsule's contents.
const VERSION: u8 = 1;

/// A Capsule opened and its files saved.
#[derive(Debug)]
pub struct Imported {
    /// Who made it (the contact whose key opened it).
    pub from: PublicKey,
    /// The files saved, in the order they were listed.
    pub files: Vec<PathBuf>,
}

/// Writes `items` as one Capsule for the contact `key` is for, to `out` (a `.beam` file). Memory
/// stays flat for any size. Returns `out`, flushed; syncing it to disk is the caller's.
pub fn export_capsule<W: Write>(out: W, key: &CapsuleKey, items: Vec<Outgoing>) -> Result<W, CapsuleError> {
    let file_key = FileKey::random().ok_or(CapsuleError::Random)?;
    let mut files = OutgoingFiles::new(&file_key, items)?;
    let mut capsule = CapsuleWriter::new(out, key)?;
    capsule.write(&[VERSION])?;
    capsule.write(file_key.as_bytes())?;
    for frame in files.take_manifest() {
        put_frame(&mut capsule, &frame)?;
    }
    while let Some(next) = files.next_part() {
        capsule.write(&next.part.to_bytes())?;
        let mut source = next.open(&file_key)?;
        while let Some(frame) = source.next_frame()? {
            put_frame(&mut capsule, &frame)?;
        }
    }
    capsule.finish()
}

/// Opens the Capsule on `input` with whichever of `keys` fits (one per contact: see
/// [`CapsuleKey::new`]) and saves its files into `root`, the download folder, which must exist.
pub fn import_capsule<R: Read>(input: R, keys: &[CapsuleKey], root: &Path) -> Result<Imported, CapsuleError> {
    let mut capsule = CapsuleReader::open(input, keys)?;
    let mut head = Zeroizing::new([0u8; 1 + FILE_KEY_LEN]);
    capsule.read_exact(head.as_mut_slice())?;
    if head[0] != VERSION {
        return Err(CapsuleError::Newer);
    }
    let file_key = FileKey::from_bytes(head[1..].try_into().expect("key length"));
    let mut incoming = IncomingFiles::new(root, &file_key);
    while !incoming.has_manifest() {
        incoming.open_manifest(&take_frame(&mut capsule)?)?;
    }
    while !incoming.is_complete() {
        let mut part_head = [0u8; PART_HEAD_LEN];
        capsule.read_exact(&mut part_head)?;
        let part = Part::from_bytes(part_head);
        let mut sink = incoming.start(part)?;
        let file = loop {
            if let Some(file) = sink.write(&take_frame(&mut capsule)?)? {
                break file;
            }
        };
        file.sync_all()?;
        if incoming.part_done(part)? {
            incoming.place(part.file)?;
        }
    }
    let from = capsule.from();
    capsule.finish()?;
    Ok(Imported { from, files: incoming.finish()? })
}

fn put_frame<W: Write>(capsule: &mut CapsuleWriter<W>, frame: &[u8]) -> Result<(), CapsuleError> {
    capsule.write(&(frame.len() as u32).to_be_bytes())?;
    capsule.write(frame)
}

fn take_frame<R: Read>(capsule: &mut CapsuleReader<R>) -> Result<Vec<u8>, CapsuleError> {
    let mut len = [0u8; 4];
    capsule.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME_LEN {
        return Err(CapsuleError::Damaged);
    }
    let mut frame = vec![0u8; len];
    capsule.read_exact(&mut frame)?;
    Ok(frame)
}
