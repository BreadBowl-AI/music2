//! A song rendered offline into a WAV file's bytes (RENDER-1): the file Export Audio, `m2 render`
//! and `m2 bounce` write (through `m2-editor`'s `Render`, which adds the threads, the part file
//! and the names of faults), and the one the web writes ([`Export`]), the same bytes.
//!
//! [`write`] is the loop every one of them runs: the song from where it starts to where its last
//! clip ends, then, for [`Length::Song`], on while it still sounds, its tail held back until it is
//! clear where it ends ([`TAIL_SILENCE`], [`TAIL_MAX`], [`FADE`]). [`Out`] writes the frames as a
//! 24-bit WAV (or 32-bit float, as a bounce's) into any writer, and counts what it wrote.
//!
//! [`Export`] is the render the web makes (the web engine note, track `runtime-web`): exact, on the
//! caller's thread alone, with no pool, reading every file from where its [`PackageSet`] reads them
//! ([`PackageSet::with_files`]). It reads no clock: the engine's time is the frames it renders.
//! [`Export::next`] streams the same frames, a block at a time, as the web plays them (track
//! `web-chrome`).

use std::io::{Seek, Write};

use anyhow::{Result, bail};
use m2_ir::Flat;
use m2_pool::Runner;
use m2_song::DataSet;

use crate::{PackageSet, Renderer};

/// The longest render. A WAV file's sizes are 32-bit, so it can't hold much over 4 hours of
/// 24-bit stereo at 48 kHz; and a song this long is most likely a clip put far past the rest.
pub const MAX_SECONDS: f64 = 3.0 * 3600.0;
/// After the last clip the song plays on (reverb, releases) until it has been silent
/// for this long, which the file keeps…
pub const TAIL_SILENCE: f64 = 0.5;
/// …or for this long at most.
pub const TAIL_MAX: f64 = 10.0;
/// How long a render stopped by [`TAIL_MAX`], its sound still playing, fades out at its end, so
/// the file ends at 0 rather than on a click (RENDER-1).
pub const FADE: f64 = 0.05;
/// Silent: quieter than -90 dBFS, about the quietest step a 16-bit file can hold.
pub const SILENT: f32 = 3.2e-5;
/// Frames rendered at a time, between progress reports.
pub const CHUNK: usize = 4096;
/// Of the progress bar, the share the song takes before its tail.
const SONG_SHARE: f64 = 0.9;

/// How much to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// To the end of the last clip, then on while it still sounds: until it has been
    /// silent for [`TAIL_SILENCE`], or [`TAIL_MAX`] past the end at most, its last [`FADE`] then
    /// faded out.
    Song,
    /// Exactly this many seconds.
    Seconds(f64),
}

/// Where a render from `from` seconds starts and where the song's last clip ends, in frames;
/// refused when it can't be rendered.
pub fn bounds(data: &DataSet, sample_rate: u32, from: f64, length: Length) -> Result<(u64, u64)> {
    if !(from >= 0.0 && from.is_finite()) {
        bail!("can't start rendering at {from} seconds");
    }
    if let Length::Seconds(s) = length
        && !(s > 0.0 && s.is_finite())
    {
        bail!("can't render {s} seconds");
    }
    let tempo = data.tempo();
    let last = data.end();
    let end = (tempo.seconds_at(last) * sample_rate as f64).round() as u64;
    let first = (from * sample_rate as f64).round() as u64;
    match length {
        Length::Seconds(s) if s > MAX_SECONDS => bail!("can't render {s} seconds: {} is the most music2 renders", hours(MAX_SECONDS)),
        Length::Song if end.saturating_sub(first) as f64 / sample_rate as f64 + TAIL_MAX > MAX_SECONDS => {
            // The bar the last clip ends in: one ending on a bar line ends the bar before it.
            let bar = match data.arrangement.bar_at(last) {
                (b, at) if at == 0.0 && b > 0 => b,
                (b, _) => b + 1,
            };
            bail!(
                "its last clip ends in bar {bar}, {} in, past the {} music2 can export. Is a clip far past the rest?",
                hours(end as f64 / sample_rate as f64),
                hours(MAX_SECONDS)
            );
        }
        _ => {}
    }
    Ok((first, end))
}

/// `3 hours`, `4 h 10 min`, `25 min`.
pub fn hours(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (1, 0) => "1 hour".into(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Fade the last `n` of `frames` out to silence (RENDER-1): each is turned down by
/// `1 − 3t² + 2t³`, `t` going from 0 before them to 1 at the last, a curve flat at both ends, so
/// the last frame is 0. Only `+`, `−` and `×`, which round alike on every OS (PLAT-4).
pub fn fade_out(frames: &mut [[f32; 2]], n: usize) {
    let start = frames.len() - n.min(frames.len());
    let n = frames.len() - start;
    for (i, f) in frames[start..].iter_mut().enumerate() {
        let t = (i + 1) as f64 / n as f64;
        let g = (1.0 - t * t * (3.0 - 2.0 * t)) as f32;
        *f = [f[0] * g, f[1] * g];
    }
}

/// What a listener of the file is given as it is written: each side of the frames, as the file
/// holds them (clipped at 0 dBFS unless it is float).
pub type Listen<'a> = &'a mut dyn FnMut(&[f32], &[f32]);

/// Where a render's frames go: a WAV file written into `W`, and what it counts as it writes.
pub struct Out<'a, W: Write + Seek> {
    wav: hound::WavWriter<W>,
    frames: u64,
    peak: f32,
    /// Frames up to and including the last one that isn't silent, as written.
    sounding: u64,
    /// 32-bit float as rendered; else 24-bit, clipped at 0 dBFS.
    float: bool,
    /// Told each side of the frames it writes, when there is one (an export's loudness, TAP-7).
    listen: Option<Listen<'a>>,
    sides: [Vec<f32>; 2],
}

/// What an [`Out`] wrote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Written {
    pub frames: u64,
    /// The loudest sample, before anything above 0 dB was clipped.
    pub peak: f32,
    /// How many frames it sounds for: up to and including its last frame louder than [`SILENT`],
    /// as the file holds it (0: all silent).
    pub sounding: u64,
}

impl<'a, W: Write + Seek> Out<'a, W> {
    /// A stereo WAV at `sample_rate` into `to`: 24-bit, clipped at 0 dBFS; or, `float`, 32-bit
    /// float, every sample as rendered. `listen` is told what it writes.
    pub fn new(to: W, sample_rate: u32, float: bool, listen: Option<Listen<'a>>) -> Result<Out<'a, W>> {
        let spec = match float {
            true => hound::WavSpec { channels: 2, sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float },
            false => hound::WavSpec { channels: 2, sample_rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int },
        };
        let wav = hound::WavWriter::new(to, spec)?;
        Ok(Out { wav, frames: 0, peak: 0.0, sounding: 0, float, listen, sides: [vec![], vec![]] })
    }

    /// Write `frames`.
    pub fn push(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        let [l, r] = &mut self.sides;
        l.clear();
        r.clear();
        for f in frames {
            for &s in f {
                self.peak = self.peak.max(s.abs());
                match self.float {
                    true => self.wav.write_sample(s)?,
                    false => self.wav.write_sample((s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32)?,
                }
            }
            // What the file holds: clipped at 0 dBFS unless it is float.
            if self.listen.is_some() {
                let held = |s: f32| if self.float { s } else { s.clamp(-1.0, 1.0) };
                l.push(held(f[0]));
                r.push(held(f[1]));
            }
        }
        if let Some(listen) = &mut self.listen {
            listen(l, r);
        }
        // As the file holds it: clipped at 0 dBFS unless it is float, which never makes a loud
        // sample silent.
        if let Some(last) = frames.iter().rposition(|f| f[0].abs() > SILENT || f[1].abs() > SILENT) {
            self.sounding = self.frames + last as u64 + 1;
        }
        self.frames += frames.len() as u64;
        Ok(())
    }

    /// The file finished (its sizes written), and what it holds.
    pub fn finish(self) -> Result<Written> {
        let Out { wav, frames, peak, sounding, .. } = self;
        wav.finalize()?;
        Ok(Written { frames, peak, sounding })
    }
}

/// Render a song into `out` as `length` says, from frame `first` of a song whose last clip ends
/// at frame `end`, at `sample_rate`: `next` renders the next frames, each call at most [`CHUNK`].
/// `progress` is told how far along it is (0..1) after each.
pub fn write<W: Write + Seek>(
    out: &mut Out<'_, W>,
    length: Length,
    (first, end): (u64, u64),
    sample_rate: u32,
    next: &mut dyn FnMut(&mut [[f32; 2]]) -> Result<()>,
    progress: &mut dyn FnMut(f64),
) -> Result<()> {
    let mut chunk = vec![[0.0f32; 2]; CHUNK];
    match length {
        Length::Seconds(s) => {
            let total = (s * sample_rate as f64).round() as u64;
            stream(out, &mut chunk, total, next, &mut |done| progress(done as f64 / total as f64))?;
        }
        Length::Song => {
            let song = end.saturating_sub(first);
            stream(out, &mut chunk, song, next, &mut |done| progress(SONG_SHARE * done as f64 / song as f64))?;
            // The tail is held back until it's clear where it ends.
            let room = (TAIL_MAX * sample_rate as f64).round() as usize;
            let quiet = (TAIL_SILENCE * sample_rate as f64).round() as usize;
            let mut tail: Vec<[f32; 2]> = Vec::with_capacity(room.min(CHUNK * 16));
            // Up to and including the tail's last sample that isn't silent.
            let mut sounding = 0;
            while tail.len() < (sounding + quiet).min(room) {
                let n = CHUNK.min(room - tail.len());
                next(&mut chunk[..n])?;
                if let Some(last) = chunk[..n].iter().rposition(|f| f[0].abs() > SILENT || f[1].abs() > SILENT) {
                    sounding = tail.len() + last + 1;
                }
                tail.extend_from_slice(&chunk[..n]);
                progress(SONG_SHARE + (1.0 - SONG_SHARE) * tail.len() as f64 / room as f64);
            }
            let end = (sounding + quiet).min(room);
            // Stopped by the limit before half a second of silence: the sound still plays, so it
            // fades out rather than end on whatever sample it has, a click.
            if sounding + quiet > room {
                fade_out(&mut tail[..end], (FADE * sample_rate as f64).round() as usize);
            }
            out.push(&tail[..end])?;
        }
    }
    Ok(())
}

/// Render `frames` frames straight into the file.
fn stream<W: Write + Seek>(
    out: &mut Out<'_, W>,
    chunk: &mut [[f32; 2]],
    frames: u64,
    next: &mut dyn FnMut(&mut [[f32; 2]]) -> Result<()>,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(chunk.len() as u64) as usize;
        next(&mut chunk[..n])?;
        out.push(&chunk[..n])?;
        done += n as u64;
        progress(done);
    }
    Ok(())
}

/// A song ready to render offline as `m2 render` renders it, on the caller's thread alone (the
/// web's render): exact (RENDER-1), with no pool, at the start of what it renders.
pub struct Export {
    renderer: Renderer,
    runner: Runner,
    sample_rate: u32,
    /// The song's frame where the file starts, and the frame where the last clip ends.
    span: (u64, u64),
    length: Length,
}

/// What an [`Export`] wrote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exported {
    pub frames: u64,
    pub sample_rate: u32,
    /// The loudest sample, in dBFS, before anything above 0 dB was clipped.
    pub peak_db: f64,
    /// Samples silenced because a kernel made a NaN or an infinity.
    pub non_finite: u64,
    /// How many frames it sounds for (see [`Written::sounding`]).
    pub sounding: u64,
}

impl Export {
    /// Render a checked graph and the data it plays, with `packages` (seeing the view it was built
    /// with, PACK-9), from `from` seconds in (replaying up to there first), as `length` says. Every
    /// instance is new; it reads its files from where `packages` reads them.
    pub fn new(flat: &Flat, data: &DataSet, packages: &PackageSet, sample_rate: u32, from: f64, length: Length) -> Result<Export> {
        let span = bounds(data, sample_rate, from, length)?;
        let mut renderer = Renderer::new(flat, data, packages, sample_rate)?;
        renderer.set_strict(false);
        let mut runner = Runner::one();
        renderer.seek_on(span.0, &mut runner)?;
        Ok(Export { renderer, runner, sample_rate, span, length })
    }

    /// Render its next frames into `frames`, any number at a time: the stream a player plays (the
    /// web's, WEB-7). Pulled in blocks of any sizes, the frames are those [`Export::write`] writes,
    /// the same `f32` bits (RENDER-33), up to where its file would end; past it, the song goes on
    /// (its tail, then silence), with no fade.
    pub fn next(&mut self, frames: &mut [[f32; 2]]) -> Result<()> {
        self.renderer.process_on(frames, &mut self.runner)
    }

    /// Render it as a 24-bit stereo WAV into `to`. `progress` is told how far along it is (0..1)
    /// after every few thousand frames. A fault that changed its sound stops it (RENDER-1).
    pub fn write<W: Write + Seek>(mut self, to: W, mut progress: impl FnMut(f64)) -> Result<Exported> {
        let mut out = Out::new(to, self.sample_rate, false, None)?;
        let (renderer, runner) = (&mut self.renderer, &mut self.runner);
        write(&mut out, self.length, self.span, self.sample_rate, &mut |f| renderer.process_on(f, runner), &mut progress)?;
        let w = out.finish()?;
        Ok(Exported {
            frames: w.frames,
            sample_rate: self.sample_rate,
            peak_db: 20.0 * libm::log10(w.peak.max(1e-9) as f64),
            non_finite: self.renderer.non_finite(),
            sounding: w.sounding,
        })
    }
}
