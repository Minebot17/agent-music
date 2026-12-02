//! Streaming WAV writer (16/24-bit PCM, 32-bit float) and a small WAV reader.

use crate::dsp::Rng;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

pub struct WavWriter {
    w: BufWriter<File>,
    bits: u32,
    frames: u64,
    rng: Rng,
    buf: Vec<u8>,
}

impl WavWriter {
    pub fn create(path: &str, sr: u32, bits: u32) -> Result<Self, String> {
        if !matches!(bits, 16 | 24 | 32) {
            return Err("bits must be 16, 24 or 32 (float)".into());
        }
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
            }
        }
        let f = File::create(path).map_err(|e| format!("cannot create {}: {}", path, e))?;
        let mut w = BufWriter::with_capacity(1 << 16, f);
        let bytes = bits / 8;
        let fmt: u16 = if bits == 32 { 3 } else { 1 };
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&fmt.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&sr.to_le_bytes());
        h.extend_from_slice(&(sr * 2 * bytes).to_le_bytes());
        h.extend_from_slice(&((2 * bytes) as u16).to_le_bytes());
        h.extend_from_slice(&(bits as u16).to_le_bytes());
        h.extend_from_slice(b"data\0\0\0\0");
        w.write_all(&h).map_err(|e| e.to_string())?;
        Ok(WavWriter { w, bits, frames: 0, rng: Rng::new(0xA11CE), buf: Vec::new() })
    }

    pub fn write(&mut self, l: &[f32], r: &[f32], gain: f32) -> Result<(), String> {
        self.buf.clear();
        match self.bits {
            16 => {
                for i in 0..l.len() {
                    for x in [l[i], r[i]] {
                        // TPDF dither
                        let d = (self.rng.uni() - self.rng.uni()) * (1.0 / 32768.0);
                        let s = ((x * gain + d).clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        self.buf.extend_from_slice(&s.to_le_bytes());
                    }
                }
            }
            24 => {
                for i in 0..l.len() {
                    for x in [l[i], r[i]] {
                        let s = ((x * gain).clamp(-1.0, 1.0) as f64 * 8388607.0).round() as i32;
                        self.buf.extend_from_slice(&s.to_le_bytes()[..3]);
                    }
                }
            }
            _ => {
                for i in 0..l.len() {
                    self.buf.extend_from_slice(&(l[i] * gain).to_le_bytes());
                    self.buf.extend_from_slice(&(r[i] * gain).to_le_bytes());
                }
            }
        }
        self.frames += l.len() as u64;
        self.w.write_all(&self.buf).map_err(|e| e.to_string())
    }

    pub fn finish(mut self) -> Result<u64, String> {
        let data = self.frames * 2 * (self.bits as u64 / 8);
        self.w.flush().map_err(|e| e.to_string())?;
        let mut f = self.w.into_inner().map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(4)).map_err(|e| e.to_string())?;
        f.write_all(&((36 + data) as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(40)).map_err(|e| e.to_string())?;
        f.write_all(&(data as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        Ok(self.frames)
    }
}

/// Read a WAV as interleaved 16-bit samples: (sample rate, channels (1 or 2), data).
pub fn read_i16(path: &str) -> Result<(u32, usize, Vec<i16>), String> {
    let mut b = Vec::new();
    File::open(path).and_then(|mut f| f.read_to_end(&mut b)).map_err(|e| format!("cannot read {}: {}", path, e))?;
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(format!("{}: not a WAV file", path));
    }
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let (mut fmt, mut ch, mut sr, mut bits) = (0u16, 0usize, 0u32, 0usize);
    let mut data: Option<(usize, usize)> = None;
    let mut o = 12;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let sz = u32at(o + 4) as usize;
        let body = o + 8;
        if id == b"fmt " && body + 16 <= b.len() {
            fmt = u16at(body);
            ch = u16at(body + 2) as usize;
            sr = u32at(body + 4);
            bits = u16at(body + 14) as usize;
            if fmt == 0xFFFE && body + 26 <= b.len() {
                fmt = u16at(body + 24);
            }
        } else if id == b"data" {
            data = Some((body, sz.min(b.len() - body)));
        }
        o = body + sz + (sz & 1);
    }
    let (start, len) = data.ok_or_else(|| format!("{}: no data chunk", path))?;
    if ch == 0 || sr == 0 || !matches!((fmt, bits), (1, 8) | (1, 16) | (1, 24) | (1, 32) | (3, 32)) {
        return Err(format!("{}: unsupported WAV format (need 8/16/24/32-bit PCM or 32-bit float)", path));
    }
    let bytes = bits / 8;
    let frames = len / (bytes * ch);
    let out_ch = ch.min(2);
    let mut out = Vec::with_capacity(frames * out_ch);
    for f in 0..frames {
        for c in 0..out_ch {
            let o = start + (f * ch + c) * bytes;
            out.push(match (fmt, bits) {
                (1, 8) => ((b[o] as i16) - 128) << 8,
                (1, 16) => i16::from_le_bytes([b[o], b[o + 1]]),
                (1, 24) => i16::from_le_bytes([b[o + 1], b[o + 2]]),
                (1, 32) => i16::from_le_bytes([b[o + 2], b[o + 3]]),
                _ => (f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]).clamp(-1.0, 1.0) * 32767.0) as i16,
            });
        }
    }
    Ok((sr, out_ch, out))
}
