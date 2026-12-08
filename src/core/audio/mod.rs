mod cd_source;

use std::fs::File;
use std::io::BufReader;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::{Decoder, OutputStream, Sink};

use crate::core::models::{PlaybackProgressEvent, TrackSource};

#[derive(Debug)]
enum AudioCommand {
    Play {
        track_id: i64,
        source: TrackSource,
        duration_secs: f64,
    },
    Pause,
    Resume,
    Stop,
    Seek(f64),
    SetVolume(f32),
}

pub struct AudioEngine {
    tx: Sender<AudioCommand>,
    state: Arc<Mutex<PlaybackProgressEvent>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let state = Arc::new(Mutex::new(PlaybackProgressEvent {
            track_id: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            is_playing: false,
            ended: false,
        }));
        let state_bg = Arc::clone(&state);
        std::thread::Builder::new()
            .name("lumina-gpui-audio".to_string())
            .spawn(move || audio_loop(rx, state_bg))
            .expect("Failed to spawn audio thread");
        Self { tx, state }
    }

    pub fn snapshot(&self) -> PlaybackProgressEvent {
        let mut guard = self.state.lock().unwrap();
        let snap = guard.clone();
        if guard.ended {
            guard.ended = false;
        }
        snap
    }

    pub fn play(&self, track_id: i64, source: TrackSource, duration_secs: f64) -> Result<(), String> {
        self.tx
            .send(AudioCommand::Play {
                track_id,
                source,
                duration_secs,
            })
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }

    pub fn pause(&self) -> Result<(), String> {
        self.tx
            .send(AudioCommand::Pause)
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }

    pub fn resume(&self) -> Result<(), String> {
        self.tx
            .send(AudioCommand::Resume)
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }

    pub fn stop(&self) -> Result<(), String> {
        self.tx
            .send(AudioCommand::Stop)
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }

    pub fn seek(&self, position_secs: f64) -> Result<(), String> {
        self.tx
            .send(AudioCommand::Seek(position_secs))
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }

    pub fn set_volume(&self, volume: f32) -> Result<(), String> {
        self.tx
            .send(AudioCommand::SetVolume(volume.clamp(0.0, 1.0)))
            .map_err(|e| format!("Audio thread unreachable: {e}"))
    }
}

fn audio_loop(rx: Receiver<AudioCommand>, state: Arc<Mutex<PlaybackProgressEvent>>) {
    let stream_pair = OutputStream::try_default().ok();
    let mut sink: Option<Sink> = None;
    let mut current_track_id: Option<i64> = None;
    let mut current_duration: f64 = 0.0;
    let mut is_playing = false;
    let mut volume: f32 = 0.85;

    let update_state = |track_id: Option<i64>, pos: f64, dur: f64, playing: bool, ended: bool| {
        if let Ok(mut guard) = state.lock() {
            guard.track_id = track_id;
            guard.position_secs = pos;
            guard.duration_secs = dur;
            guard.is_playing = playing;
            if ended {
                guard.ended = true;
            }
        }
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(cmd) => match cmd {
                AudioCommand::Play {
                    track_id,
                    source,
                    duration_secs,
                } => {
                    if let Some(old) = sink.take() {
                        old.stop();
                    }
                    let Some((_, ref handle)) = stream_pair else {
                        continue;
                    };

                    match source {
                        TrackSource::LocalFile { path } => {
                            let Ok(file) = File::open(&path) else {
                                continue;
                            };
                            let Ok(decoder) = Decoder::new(BufReader::new(file)) else {
                                continue;
                            };
                            if let Ok(new_sink) = Sink::try_new(handle) {
                                new_sink.set_volume(volume);
                                new_sink.append(decoder);
                                new_sink.play();
                                sink = Some(new_sink);
                                current_track_id = Some(track_id);
                                current_duration = duration_secs;
                                is_playing = true;
                                update_state(current_track_id, 0.0, current_duration, true, false);
                            }
                        }
                        TrackSource::AudioCd {
                            drive,
                            start_lba,
                            end_lba,
                            ..
                        } => {
                            #[cfg(target_os = "windows")]
                            {
                                if let Ok(source) = cd_source::CdAudioSource::new(&drive, start_lba, end_lba) {
                                    if let Ok(new_sink) = Sink::try_new(handle) {
                                        new_sink.set_volume(volume);
                                        new_sink.append(source);
                                        new_sink.play();
                                        sink = Some(new_sink);
                                        current_track_id = Some(track_id);
                                        current_duration = duration_secs;
                                        is_playing = true;
                                        update_state(current_track_id, 0.0, current_duration, true, false);
                                    }
                                }
                            }
                            #[cfg(not(target_os = "windows"))]
                            {
                                let _ = (drive, start_lba, end_lba);
                            }
                        }
                    }
                }
                AudioCommand::Pause => {
                    if let Some(ref s) = sink {
                        s.pause();
                        is_playing = false;
                        update_state(current_track_id, s.get_pos().as_secs_f64(), current_duration, false, false);
                    }
                }
                AudioCommand::Resume => {
                    if let Some(ref s) = sink {
                        s.play();
                        is_playing = true;
                        update_state(current_track_id, s.get_pos().as_secs_f64(), current_duration, true, false);
                    }
                }
                AudioCommand::Stop => {
                    if let Some(old) = sink.take() {
                        old.stop();
                    }
                    is_playing = false;
                    update_state(current_track_id, 0.0, current_duration, false, false);
                }
                AudioCommand::Seek(target_secs) => {
                    if let Some(ref s) = sink {
                        let clamped = target_secs.max(0.0);
                        let _ = s.try_seek(Duration::from_secs_f64(clamped));
                        update_state(current_track_id, clamped, current_duration, is_playing, false);
                    }
                }
                AudioCommand::SetVolume(vol) => {
                    volume = vol;
                    if let Some(ref s) = sink {
                        s.set_volume(volume);
                    }
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(ref s) = sink {
                    if is_playing {
                        if s.empty() {
                            is_playing = false;
                            update_state(current_track_id, current_duration, current_duration, false, true);
                        } else {
                            update_state(current_track_id, s.get_pos().as_secs_f64(), current_duration, true, false);
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}
