use crate::port::dsp::{Biquad, BiquadKind};
use crate::port::ssrf::{FETCH_CONNECT_TIMEOUT_MS, fetch_safe_redirect_url};
use futures::StreamExt;
use reqwest::{Client, Method};
use std::io::{self, Read};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Energy envelope and decode statistics produced by streaming audio decode.
#[derive(Clone, Debug)]
pub struct DecodedEnergy {
    pub low_energy: Vec<f64>,
    pub hit_energy: Vec<f64>,
    pub hop_sec: f64,
    pub duration: f64,
    pub chunks: usize,
    pub decoded_samples: usize,
    pub sample_rate: u32,
    pub effective_sample_rate: f64,
}

struct ChannelReader {
    rx: Mutex<Receiver<Vec<u8>>>,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl ChannelReader {
    fn new(rx: Receiver<Vec<u8>>) -> Self {
        Self {
            rx: Mutex::new(rx),
            buf: Vec::new(),
            pos: 0,
            eof: false,
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.pos >= self.buf.len() {
            if self.eof {
                return Ok(0);
            }
            let msg = {
                let guard = self
                    .rx
                    .lock()
                    .map_err(|_| io::Error::other("channel mutex poisoned"))?;
                guard.recv()
            };
            match msg {
                Ok(chunk) if chunk.is_empty() => continue,
                Ok(chunk) => {
                    self.buf = chunk;
                    self.pos = 0;
                }
                Err(_) => {
                    self.eof = true;
                    return Ok(0);
                }
            }
        }
        let avail = self.buf.len() - self.pos;
        let take = avail.min(out.len());
        out[..take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
        self.pos += take;
        Ok(take)
    }
}

fn infer_hint(final_url: &str, content_type: Option<&str>) -> Hint {
    let mut hint = Hint::new();
    if let Some(ct) = content_type {
        let ct_lower = ct.to_ascii_lowercase();
        if ct_lower.contains("mp4") || ct_lower.contains("m4a") || ct_lower.contains("aac") {
            hint.with_extension("m4a");
            return hint;
        }
        if ct_lower.contains("flac") {
            hint.with_extension("flac");
            return hint;
        }
        if ct_lower.contains("ogg") || ct_lower.contains("vorbis") {
            hint.with_extension("ogg");
            return hint;
        }
        if ct_lower.contains("wav") {
            hint.with_extension("wav");
            return hint;
        }
    }
    let path_part = final_url
        .split('?')
        .next()
        .unwrap_or(final_url)
        .to_ascii_lowercase();
    for ext in ["m4a", "mp4", "flac", "wav", "ogg"] {
        if path_part.ends_with(&format!(".{ext}")) {
            hint.with_extension(ext);
            return hint;
        }
    }
    hint.with_extension("mp3");
    hint
}

struct DecodeBlockingOut {
    low_energy: Vec<f64>,
    hit_energy: Vec<f64>,
    decoded_samples: usize,
    duration: f64,
    raw_sr: u32,
}

fn decode_blocking(
    rx: Receiver<Vec<u8>>,
    hint: Hint,
    hop_sec: f64,
    limit_sec: f64,
) -> Result<DecodeBlockingOut, String> {
    let source = ReadOnlySource::new(ChannelReader::new(rx));
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: false,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Audio probe failed: {e}"))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "No audio track found".to_string())?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Audio decoder init failed: {e}"))?;

    let mut low_energy: Vec<f64> = Vec::new();
    let mut hit_energy: Vec<f64> = Vec::new();
    let mut hp: Option<Biquad> = None;
    let mut lp: Option<Biquad> = None;
    let mut effective_sr = 0.0_f64;
    let mut sample_step = 1_usize;
    let mut hop_size = 0_usize;
    let mut raw_sr = 0_u32;
    let mut frame_sum = 0.0_f64;
    let mut frame_peak = 0.0_f64;
    let mut frame_count = 0_usize;
    let mut effective_samples = 0_usize;
    let mut decoded_samples = 0_usize;
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let channels = spec.channels.count();
        let frames = decoded.frames();
        if frames == 0 || channels == 0 {
            continue;
        }

        let buf = sample_buf
            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if buf.capacity() < frames * channels {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let samples = buf.samples();

        if effective_sr == 0.0 {
            let sr = if spec.rate == 0 { 44100 } else { spec.rate };
            raw_sr = sr;
            let sr_f = f64::from(sr);
            sample_step = if sr >= 44100 {
                4
            } else if sr >= 32000 {
                3
            } else {
                2
            };
            effective_sr = sr_f / (sample_step as f64);
            hop_size = (effective_sr * hop_sec).floor().max(80.0) as usize;
            hp = Some(Biquad::new(BiquadKind::Highpass, 32.0, 0.72, effective_sr));
            lp = Some(Biquad::new(BiquadKind::Lowpass, 178.0, 0.82, effective_sr));
        }

        decoded_samples += frames;
        let (Some(hp_f), Some(lp_f)) = (hp.as_mut(), lp.as_mut()) else {
            continue;
        };

        let mut i = 0_usize;
        while i < frames {
            let base = i * channels;
            let x = if channels >= 2 {
                (f64::from(samples[base]) + f64::from(samples[base + 1])) * 0.5
            } else {
                f64::from(samples[base])
            };
            let y = lp_f.run(hp_f.run(x));
            let ay = y.abs();
            frame_sum += y * y;
            if ay > frame_peak {
                frame_peak = ay;
            }
            frame_count += 1;
            effective_samples += 1;
            if frame_count >= hop_size {
                let count = frame_count.max(1) as f64;
                low_energy.push((frame_sum / count).sqrt());
                hit_energy.push(frame_peak);
                frame_sum = 0.0;
                frame_peak = 0.0;
                frame_count = 0;
            }
            i += sample_step;
        }

        if limit_sec > 0.0
            && effective_sr > 0.0
            && (effective_samples as f64) / effective_sr >= limit_sec
        {
            break;
        }
    }

    if frame_count > 0 {
        let count = frame_count.max(1) as f64;
        low_energy.push((frame_sum / count).sqrt());
        hit_energy.push(frame_peak);
    }

    let duration = if effective_sr > 0.0 {
        (effective_samples as f64) / effective_sr
    } else {
        0.0
    };

    Ok(DecodeBlockingOut {
        low_energy,
        hit_energy,
        decoded_samples,
        duration,
        raw_sr,
    })
}

/// Options for [`decode_podcast_dj_energy_range`].
#[derive(Clone, Debug)]
pub struct DecodeRangeOpts<'a> {
    pub duration_sec: f64,
    pub user_agent: Option<&'a str>,
    pub range: Option<&'a str>,
    pub limit_sec: f64,
    pub allow_206: bool,
    pub hop_threshold_sec: f64,
}

/// Streams an audio URL (with optional HTTP Range and early-stop time limit) and extracts low-band energy frames.
pub async fn decode_podcast_dj_energy_range(
    client: &Client,
    audio_url: &str,
    opts: DecodeRangeOpts<'_>,
) -> Result<DecodedEnergy, String> {
    let duration_hint = opts.duration_sec.max(0.0);
    let hop_sec = if duration_hint > opts.hop_threshold_sec {
        0.0125
    } else {
        0.010
    };

    let (resp, final_url) = fetch_safe_redirect_url(
        client,
        audio_url,
        opts.user_agent,
        opts.range,
        FETCH_CONNECT_TIMEOUT_MS,
        5,
        Method::GET,
    )
    .await?;

    let status = resp.status();
    if !status.is_success() && (!opts.allow_206 || status.as_u16() != 206) {
        return Err(format!("Audio fetch failed: {}", status.as_u16()));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let hint = infer_hint(&final_url, content_type.as_deref());

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let limit_sec = opts.limit_sec;
    let decode_handle =
        tokio::task::spawn_blocking(move || decode_blocking(rx, hint, hop_sec, limit_sec));

    let mut chunks = 0_usize;
    let mut stream = resp.bytes_stream();
    while let Some(item) = stream.next().await {
        match item {
            Ok(bytes) => {
                if bytes.is_empty() {
                    continue;
                }
                chunks += 1;
                if tx.send(bytes.to_vec()).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    drop(tx);

    let DecodeBlockingOut {
        low_energy,
        hit_energy,
        decoded_samples,
        duration,
        raw_sr,
    } = decode_handle
        .await
        .map_err(|e| format!("Audio decode join error: {e}"))??;

    let sample_step = if raw_sr >= 44100 {
        4.0
    } else if raw_sr >= 32000 {
        3.0
    } else if raw_sr > 0 {
        2.0
    } else {
        0.0
    };
    let effective_sr = if sample_step > 0.0 {
        f64::from(raw_sr) / sample_step
    } else {
        0.0
    };

    Ok(DecodedEnergy {
        low_energy,
        hit_energy,
        hop_sec,
        duration,
        chunks,
        decoded_samples,
        sample_rate: raw_sr,
        effective_sample_rate: effective_sr,
    })
}
