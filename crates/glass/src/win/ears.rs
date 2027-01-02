//! What this computer plays, on its way to another one, and what another one plays,
//! here. Nothing is opened before somebody wants to hear it, and the microphone never.
use super::{viewing::Out, *};
use crate::{
    sound::{Ears, Next, pack},
    wire::{Datagram, Sound},
};
use opus::{BOTH, MusicDecoder, MusicEncoder, RATE};
use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering::*},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::Win32::{
    Media::Audio::*,
    System::{Com::StructuredStorage::PROPVARIANT, Threading::*, Variant::VT_BLOB},
};

/// 48 kHz, two ears, as numbers from -1 to 1. Windows turns everything else into it.
const KIND: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: 3,
    nChannels: 2,
    nSamplesPerSec: RATE as u32,
    nAvgBytesPerSec: RATE as u32 * 8,
    nBlockAlign: 8,
    wBitsPerSample: 32,
    cbSize: 0,
};
const TURNED: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
/// Nobody hears less than this.
const NOTHING: f32 = 1e-5;
/// So many silent packets are still sent, for what fades out.
const FADES: u32 = 20;
/// How often it is looked whether the speakers are others now, or there are any.
const LOOK: Duration = Duration::from_secs(1);

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// Rung by Windows when there is sound or room for it.
struct Rung(HANDLE);
impl Rung {
    fn new() -> Win<Self> {
        // SAFETY: a plain call, closed in `drop`.
        unsafe { CreateEventW(None, false, false, None) }.map(Self)
    }
    fn wait(&self, ms: u32) -> bool {
        // SAFETY: it is open.
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}
impl Drop for Rung {
    fn drop(&mut self) {
        // SAFETY: closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
/// Windows gives what this waits for on a thread of its own.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Opened(Arc<Rung>);
// SAFETY: an event may be used from every thread.
unsafe impl Send for Rung {}
// SAFETY: as above.
unsafe impl Sync for Rung {}
impl IActivateAudioInterfaceCompletionHandler_Impl for Opened_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Win<()> {
        // SAFETY: it is open.
        unsafe { SetEvent(self.0.0) }
    }
}

/// All that is played here but by Bloop itself, or the other computer would hear what
/// it plays once more. Windows can do this since 11 and the last 10.
unsafe fn all_but_us() -> Win<IAudioClient> {
    // SAFETY: what is asked for outlives the question, and is only read.
    unsafe {
        let mut which = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: GetCurrentProcessId(),
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // Never dropped: it points to what stands above and owns nothing.
        let mut asked = ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut *asked.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of_val(&which) as u32,
            pBlobData: (&raw mut which).cast(),
        };
        let rung = Arc::new(Rung::new()?);
        let hears: IActivateAudioInterfaceCompletionHandler = Opened(rung.clone()).into();
        let going = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*asked),
            &hears,
        )?;
        if !rung.wait(3_000) {
            return Err(E_FAIL.into());
        }
        let (mut how, mut made) = (HRESULT(0), None);
        going.GetActivateResult(&mut how, &mut made)?;
        how.ok()?;
        let client: IAudioClient = made.ok_or(E_FAIL)?.cast()?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | TURNED,
            200_000,
            0,
            &KIND,
            None,
        )?;
        Ok(client)
    }
}
fn speakers() -> Win<(IMMDevice, String)> {
    // SAFETY: plain calls; the name is freed after it was copied.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let one = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = one.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((one, name))
    }
}
/// For older ones: what the speakers play, Bloop too.
unsafe fn all() -> Win<IAudioClient> {
    // SAFETY: plain calls with a constant.
    unsafe {
        let client: IAudioClient = speakers()?.0.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | TURNED,
            200_000,
            0,
            &KIND,
            None,
        )?;
        Ok(client)
    }
}
/// A thread that ends with what it belongs to.
struct Runs {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Runs {
    /// `does` is called again and again, with a pause after it failed.
    fn new(
        name: &str,
        mut does: impl FnMut(&AtomicBool) -> Win<()> + Send + 'static,
    ) -> crate::Result<Self> {
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _urgent = Urgent::new();
                // SAFETY: undone at the end of this thread.
                let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                while !ends.load(Acquire) {
                    let from = Instant::now();
                    let _ = does(&ends);
                    while !ends.load(Acquire) && from.elapsed() < LOOK {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                if com.is_ok() {
                    // SAFETY: as above.
                    unsafe { CoUninitialize() };
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            over,
            thread: Some(thread),
        })
    }
}
impl Drop for Runs {
    fn drop(&mut self) {
        self.over.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Makes packets of what is played. Nothing of silence.
struct Packer {
    encoder: MusicEncoder,
    rest: Vec<f32>,
    before: Vec<u8>,
    number: u32,
    silent: u32,
    bits: u32,
}
impl Packer {
    fn new() -> crate::Result<Self> {
        Ok(Self {
            encoder: MusicEncoder::new().map_err(|e| e.to_string())?,
            rest: vec![],
            before: vec![],
            number: 0,
            silent: FADES,
            bits: 0,
        })
    }
    /// `kbps` is what the line takes altogether.
    fn add(&mut self, samples: &[f32], kbps: u32) -> Vec<Vec<u8>> {
        self.rest.extend_from_slice(samples);
        let bits = match kbps {
            0..800 => 32_000,
            800..4_000 => 64_000,
            _ => 160_000,
        };
        if bits != self.bits && self.encoder.tune(bits).is_ok() {
            self.bits = bits;
        }
        let whole = self.rest.len() / BOTH * BOTH;
        let all: Vec<f32> = self.rest.drain(..whole).collect();
        let mut out = vec![];
        for both in all.as_chunks::<BOTH>().0 {
            if both.iter().all(|x| x.abs() < NOTHING) {
                self.silent = self.silent.saturating_add(1);
            } else {
                self.silent = 0;
            }
            if self.silent > FADES {
                self.before.clear();
                continue;
            }
            let Ok(packet) = self.encoder.encode(both) else {
                continue;
            };
            let bytes = pack(packet, &self.before);
            self.before = packet.into();
            out.push(
                Datagram::Sound(Sound {
                    number: self.number,
                    captured: now() as u32,
                    bytes: &bytes,
                })
                .write(),
            );
            self.number = self.number.wrapping_add(1);
        }
        out
    }
}
/// Sends what this computer plays, until it is dropped.
pub struct Plays(#[expect(dead_code, reason = "ends with it")] Runs);
impl Plays {
    /// `kbps`: what the line takes now.
    pub fn open(out: Out, kbps: impl Fn() -> u32 + Send + 'static) -> crate::Result<Self> {
        let mut packer = Packer::new()?;
        let does = move |over: &AtomicBool| {
            // SAFETY: what Windows lends is read before it is given back, and is as long
            // as Windows says.
            unsafe {
                let client = all_but_us().or_else(|_| all())?;
                let rung = Rung::new()?;
                client.SetEventHandle(rung.0)?;
                let from: IAudioCaptureClient = client.GetService()?;
                client.Start()?;
                while !over.load(Acquire) {
                    rung.wait(200);
                    while from.GetNextPacketSize()? > 0 {
                        let (mut at, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                        from.GetBuffer(&mut at, &mut count, &mut flags, None, None)?;
                        let long = count as usize * 2;
                        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                        let packets = if silent || at.is_null() {
                            packer.add(&vec![0.; long], kbps())
                        } else {
                            let heard = std::slice::from_raw_parts(at.cast::<f32>(), long);
                            packer.add(heard, kbps())
                        };
                        from.ReleaseBuffer(count)?;
                        if !packets.is_empty() {
                            out(packets);
                        }
                    }
                }
                client.Stop()
            }
        };
        Runs::new("glass sound", does).map(Self)
    }
}

/// Turns what arrives into what the speakers take.
struct Mouth {
    decoder: MusicDecoder,
    rest: VecDeque<f32>,
}
impl Mouth {
    fn take(&mut self, ears: &Mutex<Ears>, out: &mut [f32]) {
        while self.rest.len() < out.len() {
            let (mut a, mut b) = ([0.; BOTH], [0.; BOTH]);
            let next = guard(ears).tick();
            match next {
                Next::Play(p) => self.decoder.decode(Some(&p), &mut a),
                Next::Two(p, q) => {
                    self.decoder.decode(Some(&p), &mut a);
                    self.decoder.decode(Some(&q), &mut b);
                    for (i, (a, b)) in a.iter_mut().zip(b).enumerate() {
                        let part = i as f32 / BOTH as f32;
                        *a = *a * (1. - part) + b * part;
                    }
                }
                Next::Lost => self.decoder.decode(None, &mut a),
                Next::Silence => {}
            }
            self.rest.extend(a);
        }
        let now = self.rest.drain(..out.len());
        for (to, x) in out.iter_mut().zip(now) {
            *to = x;
        }
    }
}
/// Plays what comes from the other computer, until it is dropped.
pub struct Hears {
    ears: Arc<Mutex<Ears>>,
    came: AtomicU32,
    _runs: Runs,
}
impl Hears {
    pub fn open() -> crate::Result<Self> {
        let ears = Arc::<Mutex<Ears>>::default();
        let mut mouth = Mouth {
            decoder: MusicDecoder::new().map_err(|e| e.to_string())?,
            rest: VecDeque::new(),
        };
        let waits = ears.clone();
        let does = move |over: &AtomicBool| {
            // SAFETY: what Windows lends is filled before it is given back, and is as long
            // as was asked for.
            unsafe {
                let (device, name) = speakers()?;
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | TURNED;
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &KIND, None)?;
                let rung = Rung::new()?;
                client.SetEventHandle(rung.0)?;
                let to: IAudioRenderClient = client.GetService()?;
                // Two of its turns and no more, however much would fit.
                let mut turn = 0;
                client.GetDevicePeriod(Some(&mut turn), None)?;
                let most = (turn * 2 * RATE as i64 / 10_000_000).max(480) as u32;
                let most = most.min(client.GetBufferSize()?);
                client.Start()?;
                let mut looked = Instant::now();
                while !over.load(Acquire) {
                    rung.wait(200);
                    let room = most.saturating_sub(client.GetCurrentPadding()?);
                    if room > 0 {
                        let at = to.GetBuffer(room)?.cast::<f32>();
                        let all = std::slice::from_raw_parts_mut(at, room as usize * 2);
                        mouth.take(&waits, all);
                        to.ReleaseBuffer(room, 0)?;
                    }
                    if looked.elapsed() > LOOK {
                        looked = Instant::now();
                        // Headphones were plugged in, for example.
                        if speakers()?.1 != name {
                            break;
                        }
                    }
                }
                client.Stop()
            }
        };
        Ok(Self {
            ears,
            came: AtomicU32::new(0),
            _runs: Runs::new("glass speakers", does)?,
        })
    }
    pub fn read(&self, sound: &Sound) {
        self.came.fetch_add(1, Relaxed);
        guard(&self.ears).read(sound.number, sound.bytes);
    }
    pub fn tells(&self) -> String {
        let waits = guard(&self.ears).waits_ms();
        format!("{} of sound came, {waits} ms wait", self.came.load(Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_played_arrives_and_silence_sends_nothing() {
        let mut packer = Packer::new().unwrap();
        let ears = Mutex::new(Ears::default());
        let mut mouth = Mouth {
            decoder: MusicDecoder::new().unwrap(),
            rest: VecDeque::new(),
        };
        assert!(packer.add(&[0.; BOTH * 50], 20_000).is_empty());
        let tone = |i: usize| ((i / 2) as f32 * 0.0575).sin() * 0.5;
        let played: Vec<f32> = (0..BOTH * 100).map(tone).collect();
        let (mut power, mut most) = (0f32, 0);
        // As Windows gives it, in pieces of any length.
        for (n, piece) in played.chunks(1000).enumerate() {
            for d in packer.add(piece, 20_000) {
                most = most.max(d.len());
                // Every seventh gets lost.
                if let Some(Datagram::Sound(s)) = Datagram::read(&d)
                    && n % 7 != 3
                {
                    guard(&ears).read(s.number, s.bytes);
                }
            }
            let mut out = vec![0.; 1000];
            mouth.take(&ears, &mut out);
            if n > 20 {
                power += out.iter().map(|x| x * x).sum::<f32>() / 1000. / 75.;
            }
        }
        assert!(power > 0.1, "{power}");
        assert!(most < 1150, "{most}");
    }
    /// Plays a low tone from another program for a second and listens to this computer:
    /// `cargo test -p glass --lib -- --ignored --nocapture this_computer_is_heard`.
    #[test]
    #[ignore = "plays a sound"]
    fn this_computer_is_heard() {
        let hears = Arc::new(Hears::open().unwrap());
        let (to, loud) = (hears.clone(), Arc::new(Mutex::new((0, 0))));
        let counts = loud.clone();
        let out: Out = Arc::new(move |all| {
            for d in &all {
                if let Some(Datagram::Sound(s)) = Datagram::read(d) {
                    let mut c = guard(&counts);
                    *c = (c.0 + 1, c.1 + d.len());
                    to.read(&s);
                }
            }
        });
        let _plays = Plays::open(out, || 20_000).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let quiet = guard(&loud).0;
        // What Bloop starts belongs to Bloop and is left out, so Windows starts it.
        let play = "powershell -NoProfile -WindowStyle Hidden -c \"(New-Object \
                    Media.SoundPlayer 'C:\\Windows\\Media\\chimes.wav').PlaySync()\"";
        let ask = format!(
            "$a = @{{CommandLine = @'\n{play}\n'@}}; \
             (Invoke-CimMethod Win32_Process Create -Arguments $a).ReturnValue"
        );
        let asked = std::process::Command::new("powershell")
            .args(["-NoProfile", "-c", &ask])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&asked.stdout).trim(), "0");
        std::thread::sleep(Duration::from_secs(4));
        let (count, bytes) = *guard(&loud);
        println!(
            "{quiet} before, {count} packets, {bytes} bytes, {}",
            hears.tells()
        );
        assert!(count > quiet + 20);
    }
}
