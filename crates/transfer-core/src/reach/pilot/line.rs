//! The way from an agent to Bloop on the same computer. Agents start a program
//! and speak with it over its input and output: that is `bloop --pilot`, which is
//! [`carry`] and nothing else. It passes bytes on to the Bloop that runs, over a
//! socket in Bloop's own folder that is there only while an agent is allowed.
//!
//! Only this person's programs can open the socket. Which of them it is, is not
//! known: the window and the phone show the name it gives itself, everything it
//! looks at, and that it can do nothing without the person.
use super::*;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

const FOLDER: &str = "reach-agent";

fn place(store: &Path) -> PathBuf {
    store.join(FOLDER).join("line")
}
/// The open way. Dropping it hangs up and leaves no file.
pub struct Line {
    task: tokio::task::JoinHandle<()>,
    folder: PathBuf,
}
impl Drop for Line {
    fn drop(&mut self) {
        self.task.abort();
        let _ = fs::remove_file(self.folder.join("line"));
        let _ = fs::remove_dir(&self.folder);
    }
}
impl Line {
    pub fn open(pilot: Arc<Pilot>, store: &Path) -> Result<Line> {
        let folder = store.join(FOLDER);
        // What a Bloop that was killed left behind.
        match fs::remove_file(place(store)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        #[cfg(unix)]
        let task = {
            use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
            // The folder first, so that the socket is never open to others.
            (fs::DirBuilder::new().recursive(true).mode(0o700)).create(&folder)?;
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
            let socket = tokio::net::UnixListener::bind(place(store))?;
            tokio::spawn(async move {
                let mut lines = JoinSet::new();
                loop {
                    tokio::select! {
                        Some(_) = lines.join_next() => {}
                        next = socket.accept() => {
                            let Ok((line, _)) = next else {
                                // Too many open files, say. It may pass.
                                tokio::time::sleep(TICK).await;
                                continue;
                            };
                            let (r, w) = line.into_split();
                            lines.spawn(mcp::serve(pilot.clone(), r, w));
                        }
                    }
                }
            })
        };
        #[cfg(windows)]
        let task = {
            use tokio::net::windows::named_pipe::ServerOptions;
            fs::create_dir_all(&folder)?;
            // A name nobody can guess, kept where only this person can read it.
            let name = format!(r"\\.\pipe\bloop-{:032x}", rand::random::<u128>());
            let mut next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)?;
            fs::write(place(store), &name)?;
            tokio::spawn(async move {
                let mut lines = JoinSet::new();
                loop {
                    let came = next.connect().await;
                    let Ok(new) = ServerOptions::new().create(&name) else {
                        return;
                    };
                    let line = std::mem::replace(&mut next, new);
                    if came.is_ok() {
                        let (r, w) = tokio::io::split(line);
                        lines.spawn(mcp::serve(pilot.clone(), r, w));
                    }
                    while lines.try_join_next().is_some() {}
                }
            })
        };
        Ok(Line { task, folder })
    }
}

#[cfg(unix)]
async fn join(store: &Path) -> std::io::Result<impl AsyncRead + AsyncWrite + Unpin + use<>> {
    tokio::net::UnixStream::connect(place(store)).await
}
#[cfg(windows)]
async fn join(store: &Path) -> std::io::Result<impl AsyncRead + AsyncWrite + Unpin + use<>> {
    let name = fs::read_to_string(place(store))?;
    tokio::net::windows::named_pipe::ClientOptions::new().open(name)
}
/// All of `bloop --pilot`: bytes from the agent to the Bloop that runs, and back,
/// until either is done. It reads no word of them.
pub async fn carry(
    store: &Path,
    mut from: impl AsyncRead + Unpin + Send + 'static,
    mut to: impl AsyncWrite + Unpin,
) -> Result<()> {
    let line = join(store).await.map_err(|_| {
        anyhow::anyhow!("No agent is allowed yet. In Bloop, open Reach for your phone and choose Let an agent help.")
    })?;
    let (mut r, mut w) = tokio::io::split(line);
    let there = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut from, &mut w).await;
        let _ = w.shutdown().await;
    });
    let back = async {
        let mut some = vec![0; 64 * 1024];
        loop {
            match tokio::io::AsyncReadExt::read(&mut r, &mut some).await {
                Ok(0) | Err(_) => return Ok(()),
                Ok(n) => {
                    to.write_all(&some[..n]).await?;
                    to.flush().await?;
                }
            }
        }
    };
    let done: Result<()> = back.await;
    there.abort();
    done
}
