use std::time::Duration;

use rodio::Source;
use rodio::source::SeekError;

use crate::core::cd::{SECTOR_SIZE, SECTORS_PER_SECOND};

const CHUNK_SECTORS: u32 = 16; // ~213ms of 44.1kHz stereo PCM per IOCTL read

#[cfg(target_os = "windows")]
pub struct CdAudioSource {
    handle: crate::core::cd::win::DriveHandle,
    start_lba: u32,
    end_lba: u32,
    current_lba: u32,
    raw_buf: Vec<u8>,
    samples: Vec<i16>,
    sample_idx: usize,
}

#[cfg(target_os = "windows")]
impl CdAudioSource {
    pub fn new(drive: &str, start_lba: u32, end_lba: u32) -> Result<Self, String> {
        let handle = crate::core::cd::win::DriveHandle::open(drive)?;
        Ok(Self {
            handle,
            start_lba,
            end_lba,
            current_lba: start_lba,
            raw_buf: vec![0u8; (CHUNK_SECTORS as usize) * SECTOR_SIZE],
            samples: Vec::with_capacity((CHUNK_SECTORS as usize) * (SECTOR_SIZE / 2)),
            sample_idx: 0,
        })
    }

    fn refill(&mut self) -> bool {
        if self.current_lba >= self.end_lba {
            return false;
        }
        let remaining = self.end_lba - self.current_lba;
        let to_read = remaining.min(CHUNK_SECTORS);
        let needed_bytes = (to_read as usize) * SECTOR_SIZE;

        let mut bytes_read = 0usize;
        for attempt in 0..3 {
            match self
                .handle
                .read_raw_sectors(self.current_lba, to_read, &mut self.raw_buf[..needed_bytes])
            {
                Ok(n) if n > 0 => {
                    bytes_read = n;
                    break;
                }
                Err(e) if attempt == 2 => {
                    eprintln!("[cd_source] read failed after retries: {e}");
                    return false;
                }
                _ => {
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
        }

        self.current_lba += to_read;
        self.samples.clear();
        for chunk in self.raw_buf[..bytes_read].chunks_exact(2) {
            self.samples.push(i16::from_le_bytes([chunk[0], chunk[1]]));
        }
        self.sample_idx = 0;
        !self.samples.is_empty()
    }
}

#[cfg(target_os = "windows")]
impl Iterator for CdAudioSource {
    type Item = i16;

    fn next(&mut self) -> Option<Self::Item> {
        if self.sample_idx >= self.samples.len() && !self.refill() {
            return None;
        }
        let sample = self.samples[self.sample_idx];
        self.sample_idx += 1;
        Some(sample)
    }
}

#[cfg(target_os = "windows")]
impl Source for CdAudioSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        2
    }

    fn sample_rate(&self) -> u32 {
        44_100
    }

    fn total_duration(&self) -> Option<Duration> {
        let sectors = self.end_lba.saturating_sub(self.start_lba);
        Some(Duration::from_secs_f64(sectors as f64 / SECTORS_PER_SECOND))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let offset_sectors = (pos.as_secs_f64() * SECTORS_PER_SECOND).round() as u32;
        let target_lba = self.start_lba.saturating_add(offset_sectors).min(self.end_lba);
        self.current_lba = target_lba;
        self.samples.clear();
        self.sample_idx = 0;
        Ok(())
    }
}
