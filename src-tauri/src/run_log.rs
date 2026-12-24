//! Limit only the diagnostic file. The agent parser still consumes the full response.
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

const LIMIT: usize = 4 * 1024 * 1024;
const HEAD: usize = 256 * 1024;
const TAIL: usize = 1024 * 1024;
const GAP: &[u8] = "\n[日志超过 4 MiB，已省略中间部分]\n".as_bytes();
pub(crate) const SERVER_HEADER: &[u8] = b"[agent-group] codex server stderr v1\n";

#[derive(Clone)]
pub(crate) struct RunLog(Arc<Mutex<Writer>>);

struct Writer {
    file: File,
    len: usize,
}

impl RunLog {
    pub(crate) fn create(path: &Path) -> io::Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?;
        Ok(Self(Arc::new(Mutex::new(Writer { file, len: 0 }))))
    }

    pub(crate) fn sync_data(&self) -> io::Result<()> {
        self.0.lock().unwrap().file.sync_data()
    }

    pub(crate) async fn drain(mut self, mut stream: impl tokio::io::AsyncRead + Unpin) {
        use tokio::io::AsyncReadExt;
        let mut buf = [0; 16384];
        while let Ok(n) = stream.read(&mut buf).await {
            if n == 0 {
                break;
            }
            // Keep draining even if the disk fills, so the server cannot block on stderr.
            let _ = self.write_all(&buf[..n]);
        }
    }
}

impl Write for RunLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut writer = self.0.lock().unwrap();
        if writer.len.saturating_add(buf.len()) > LIMIT {
            writer.compact(buf)?;
        } else {
            let n = writer.file.write(buf)?;
            writer.len += n;
            return Ok(n);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().file.flush()
    }
}

impl Writer {
    // Read only the parts we keep, even if one incoming event spans many MiB.
    fn compact(&mut self, input: &[u8]) -> io::Result<()> {
        let mut head = vec![0; (HEAD + 1).min(self.len)];
        self.file.rewind()?;
        self.file.read_exact(&mut head)?;
        head.extend_from_slice(&input[..HEAD + 1 - head.len()]);
        let mut cut = HEAD;
        while cut > 0 && head[cut] & 0xc0 == 0x80 {
            cut -= 1;
        }
        head.truncate(cut);

        let from_disk = TAIL.saturating_sub(input.len());
        let mut tail = vec![0; from_disk];
        self.file
            .seek(SeekFrom::Start((self.len - from_disk) as u64))?;
        self.file.read_exact(&mut tail)?;
        tail.extend_from_slice(&input[input.len().saturating_sub(TAIL)..]);
        let start = tail
            .iter()
            .position(|b| b & 0xc0 != 0x80)
            .unwrap_or(tail.len());
        let mut kept = head;
        kept.extend_from_slice(GAP);
        kept.extend_from_slice(&tail[start..]);
        self.file.rewind()?;
        self.file.write_all(&kept)?;
        self.file.set_len(kept.len() as u64)?;
        self.len = kept.len();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_limit_keeps_header_and_multibyte_tail_after_multiple_rollovers() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("task.log");
        let mut log = RunLog::create(&path)?;
        let mut other = log.clone();
        log.write_all(b"begin\n")?;
        let line = "中文日志".repeat(500_000);
        other.write_all(line.as_bytes())?;
        for _ in 0..200 {
            log.write_all(&line.as_bytes()[..60_000])?;
            assert!(path.metadata()?.len() <= LIMIT as u64);
        }
        other.write_all("最后诊断".as_bytes())?;
        let saved = std::fs::read_to_string(&path)?;
        assert!(saved.starts_with("begin\n中文") && saved.ends_with("最后诊断"));
        assert!(saved.contains("已省略中间部分"));
        assert!(RunLog::create(&path).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn diagnostics_drain_large_stream_without_blocking() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("server.log");
        let mut log = RunLog::create(&path)?;
        log.write_all(SERVER_HEADER)?;
        let mut input = vec![b'x'; LIMIT * 2];
        input.extend_from_slice(b"final error");
        log.drain(input.as_slice()).await;
        let saved = std::fs::read(&path)?;
        assert!(
            saved.len() <= LIMIT
                && saved.starts_with(SERVER_HEADER)
                && saved.ends_with(b"final error")
        );
        Ok(())
    }
}
