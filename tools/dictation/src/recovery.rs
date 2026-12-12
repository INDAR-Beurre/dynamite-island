use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Recording {
    directory: PathBuf,
    text: String,
    chunks: usize,
    failed: bool,
    preserved: bool,
}

fn state_directory() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join(".local/state")
        })
        .join("static-dictation")
}

fn private_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let filename = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing filename"))?;
    let temporary = path.with_file_name(format!(
        ".{}.{}.pending",
        filename.to_string_lossy(),
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_data()?;
        fs::rename(&temporary, path)?;
        if let Some(directory) = path.parent() {
            fs::File::open(directory)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

impl Recording {
    pub fn new() -> Self {
        let identifier = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory = state_directory()
            .join("pending")
            .join(format!("{identifier}-{}", std::process::id()));
        let created = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory);
        if let Err(error) = &created {
            crate::output::error(&format!("cannot create audio recovery directory: {error}"));
        }
        Self {
            directory,
            text: String::new(),
            chunks: 0,
            failed: false,
            preserved: created.is_ok(),
        }
    }

    pub fn save_audio(&mut self, samples: &[f32]) {
        self.chunks += 1;
        let path = self.directory.join(format!("{:04}.wav", self.chunks));
        if let Err(error) = private_write(&path, &crate::gemini::to_wav(samples)) {
            self.preserved = false;
            crate::output::error(&format!("cannot preserve captured audio: {error}"));
        }
    }

    pub fn append(&mut self, text: &str) {
        if !self.text.is_empty() {
            self.text.push(' ');
        }
        self.text.push_str(text.trim());
        if let Err(error) =
            private_write(&self.directory.join("transcript.txt"), self.text.as_bytes())
        {
            self.preserved = false;
            crate::output::error(&format!("cannot preserve transcription: {error}"));
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn fail(&mut self, message: &str) {
        self.failed = true;
        crate::output::error(message);
        if let Err(error) = private_write(&self.directory.join("error.txt"), message.as_bytes()) {
            crate::output::error(&format!("cannot save dictation error: {error}"));
        }
    }

    pub fn report_failure(&self) {
        let message = if self.preserved {
            format!(
                "Dictation could not finish. Audio and any completed text were saved in {}",
                self.directory.display()
            )
        } else {
            format!(
                "Dictation could not finish and recovery storage failed. Check available disk space and {}",
                self.directory.display()
            )
        };
        crate::output::error(&message);
        let _ = std::process::Command::new("timeout")
            .args(["--kill-after=1s", "5s", "notify-send"])
            .args([
                "--app-name=Dictation",
                "--urgency=critical",
                "Dictation needs attention",
                &message,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    pub fn discard_empty(self) {
        let _ = fs::remove_dir_all(&self.directory);
    }

    pub fn delivered(self) {
        if let Err(error) = private_write(
            &state_directory().join("last-transcript.txt"),
            self.text.as_bytes(),
        ) {
            crate::output::error(&format!("cannot save last transcription: {error}"));
            return;
        }
        if let Err(error) = fs::remove_dir_all(&self.directory) {
            crate::output::error(&format!("cannot remove delivered audio: {error}"));
        }
    }
}
