// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Opt-in incremental Footfall capture for the native demo.

use std::fs::File;
use std::io::{self, BufWriter};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use footfall_runtime::Runtime;
use footfall_session::capture::CaptureRecorder;

pub(crate) struct CaptureSession {
    stop: Sender<()>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl CaptureSession {
    pub(crate) fn from_env() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let Some(path) = std::env::var_os("OVERSTORY_CAPTURE") else {
            return Ok(None);
        };
        let file = File::create_new(&path)?;
        let runtime = Runtime::builder()
            .process_name("overstory_demo")
            .session_name("frame pacing")
            .install_global()?;
        let (stop, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("footfall capture".into())
            .spawn(move || {
                let mut recorder = CaptureRecorder::new(runtime, BufWriter::new(file))?;
                loop {
                    match receiver.recv_timeout(Duration::from_millis(250)) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            recorder.write()?;
                        }
                    }
                }
                let finished = recorder.finish()?;
                eprintln!(
                    "Footfall: {} events, {} missed",
                    finished.events(),
                    finished.missed()
                );
                Ok(())
            })?;
        eprintln!(
            "Footfall capture: {}",
            std::path::Path::new(&path).display()
        );
        Ok(Some(Self {
            stop,
            worker: Some(worker),
        }))
    }

    pub(crate) fn finish(mut self) -> io::Result<()> {
        self.join()
    }

    fn join(&mut self) -> io::Result<()> {
        let _ = self.stop.send(());
        self.worker.take().map_or(Ok(()), |worker| {
            worker
                .join()
                .map_err(|_| io::Error::other("Footfall capture worker panicked"))?
        })
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        if let Err(error) = self.join() {
            eprintln!("Footfall capture failed: {error}");
        }
    }
}
