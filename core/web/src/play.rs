//! The song playing as the app plays it (WEB-11 to WEB-13): the app's live engine
//! ([`m2_runtime::Engine`]) on the caller's thread, the web's Worker. Transport commands are its
//! messages, applied at the next block line (RENDER-9); a control's value is written to its cells
//! as the app writes a `SetCell` (RENDER-22); a sound that fails stops alone and is told
//! (RENDER-25); a feed's notes are swapped in as the app's server sends them (FEED-2, WEB-14). A
//! song with no loop ends where `m2 render` ends it. Plain Rust, as [`crate::Song`]
//! is: it runs on any platform, with any kernel host.

use std::collections::VecDeque;
use std::sync::Arc;

use anyhow::{Result, bail};
use m2_ir::{Flat, Kind, Origin};
use m2_runtime::engine::Status;
use m2_runtime::export::{SILENT, TAIL_MAX, TAIL_SILENCE};
use m2_runtime::fault::{Code, Fault, Faults, Subject};
use m2_runtime::transport::frame_of;
use m2_runtime::{BLOCK, CallbackStamp, CellMap, CellSlots, Cmd, Engine, Envelope, LaneSwap, Msg, Renderer};
use m2_song::{Arrangement, Note, TempoMap};

use crate::Song;

/// Cell writes count from here, as the app's do (`m2_play`'s `CELL_SEQ`): never a message's seq.
const CELL_SEQ: u64 = 1 << 48;

/// What one block did: where the transport was at its line, after any jump, and where the song is
/// heard after it (RENDER-19's `L` frames behind), in frames; whether it plays, and its loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub line: u64,
    pub heard: u64,
    pub playing: bool,
    /// This block's line stopped the song at its end (WEB-11).
    pub ended: bool,
    pub looping: Option<(f64, f64)>,
}

/// A song playing: the live engine, its inbox, and how to reach its cells.
pub struct Live {
    engine: Engine,
    inbox: VecDeque<Envelope>,
    seq: u64,
    cell_seq: u64,
    slots: Arc<CellSlots>,
    map: Arc<CellMap>,
    faults: Arc<Faults>,
    /// Each top-level node's name, module and place in the code, for a fault's words.
    nodes: Vec<(String, String, Option<String>)>,
    tempo: TempoMap,
    arrangement: Arc<Arrangement>,
    rate: f64,
    /// The frame where the last clip ends.
    end: u64,
    /// Frames played past the end, and up to the last of them that sounded.
    past: u64,
    sounding: u64,
    /// The engine was told to stop at the end, at the next block line.
    ending: bool,
    frames: [[f32; 2]; BLOCK],
}

impl Song {
    /// The song ready to play, stopped at its start: the app's live engine, with a renderer of its
    /// own, which fills its audio lanes' rings itself (no disk thread here), a plan prepared to
    /// play live (each call into a stranger's kernel has the live limit, ABI-6). Each box of
    /// `left_out` (a node of the graph) is left out of it: silent, and never called (WEB-15).
    pub fn live(&self, left_out: &[u32]) -> Result<Live> {
        let packages = self.packages.viewing(&self.view);
        let mut r = Renderer::new_live(&self.flat, &self.data, &packages, self.sample_rate)?;
        for &node in left_out {
            r.leave_out(node as usize);
        }
        r.set_strict(false);
        r.set_transport(m2_runtime::Transport::new(0, false));
        let (slots, map, faults) = (r.cell_slots(), r.cell_map(), r.faults().clone());
        let rate = self.sample_rate as f64;
        let tempo = self.data.tempo().clone();
        let end = frame_of(&tempo, self.data.end(), rate);
        Ok(Live {
            engine: Engine::filling(Box::new(r)),
            inbox: VecDeque::new(),
            seq: 0,
            cell_seq: CELL_SEQ,
            slots,
            map,
            faults,
            nodes: nodes(&self.flat),
            tempo,
            arrangement: self.data.arrangement.clone(),
            rate,
            end,
            past: 0,
            sounding: 0,
            ending: false,
            frames: [[0.0; 2]; BLOCK],
        })
    }
}

fn nodes(flat: &Flat) -> Vec<(String, String, Option<String>)> {
    flat.nodes.iter().map(|n| (n.name.clone(), n.module.clone(), n.src.clone())).collect()
}

impl Live {
    /// A transport command, applied at the next block line (RENDER-9).
    pub fn cmd(&mut self, cmd: Cmd) {
        self.seq += 1;
        self.inbox.push_back(Envelope { seq: self.seq, msg: Msg::Transport(cmd) });
        if !matches!(cmd, Cmd::Loop(_)) {
            self.ending = false;
        }
    }

    /// Write `value` (the constant's units) to the cells of the value written at `origin`, as the
    /// app writes a `SetCell`: heard at the next block line. Refused when it reaches no cell that
    /// plays.
    pub fn set(&mut self, origin: &Origin, value: f64) -> Result<()> {
        let cells = self.map.cells(origin);
        if cells.is_empty() {
            bail!("that control reaches no sound this song plays");
        }
        self.cell_seq += 1;
        self.slots.set(cells, value as f32, self.cell_seq);
        Ok(())
    }

    /// Play `notes` (song beats) as the feed of `module`'s notes lane `lane` from the next block
    /// line (FEED-2, WEB-14): the lane's feed half, built here and swapped in by the engine as the
    /// app's server sends it (`LaneSwap::Feed`, to the renderer that plays, by its slot). Whether
    /// the lane plays here, and the words why the notes play nothing when they are too dense for
    /// the song's tempo (they are sent empty then, as the app's are).
    pub fn feed(&mut self, module: &str, lane: &str, notes: &[Note]) -> (bool, Option<String>) {
        let r = self.engine.current().expect("a song's engine plays its renderer");
        let notes_lane = |l: &&m2_runtime::LaneRef| l.module == module && l.lane == lane && matches!(l.kind, Kind::Events(_));
        let Some(slot) = r.lane_slots().iter().position(|l| notes_lane(&l)) else { return (false, None) };
        let generation = r.generation();
        let (data, silent) = m2_feed::engine_data(notes, &self.tempo, self.rate, None);
        self.seq += 1;
        let msg = Msg::SwapLane { generation, slot: slot as u32, data: LaneSwap::Feed(Arc::new(data)) };
        self.inbox.push_back(Envelope { seq: self.seq, msg });
        (true, silent)
    }

    /// Render the next block: its frames, and what it did.
    pub fn step(&mut self) -> (&[[f32; 2]; BLOCK], Step) {
        let inbox = &mut self.inbox;
        self.engine.process(
            &mut self.frames,
            &mut || inbox.pop_front(),
            &mut |gone| {
                drop(gone);
                Ok(())
            },
            CallbackStamp::default(),
        );
        let Status { pos: heard, .. } = self.engine.status();
        let r = self.engine.current().expect("a song's engine plays its renderer");
        let t = r.transport();
        let line = r.last_runs().first().at;
        let (playing, pos) = (t.playing(), t.pos());
        let looping = t.looping().map(|l| (l.start_beat, l.end_beat));
        let ended = std::mem::take(&mut self.ending) && !playing;
        self.end_check(playing, looping.is_some(), pos);
        (&self.frames, Step { line, heard, playing, ended, looping })
    }

    /// The end (WEB-11), as `m2 render` finds it: past the last clip's end, once the song has been
    /// silent for [`TAIL_SILENCE`], or [`TAIL_MAX`] past it at most, the engine stops at the next
    /// block line.
    fn end_check(&mut self, playing: bool, looping: bool, pos: u64) {
        if !playing || looping || pos <= self.end {
            (self.past, self.sounding) = (0, 0);
            return;
        }
        let n = (pos - self.end).min(BLOCK as u64) as usize;
        let block = &self.frames[BLOCK - n..];
        if let Some(last) = block.iter().rposition(|f| f[0].abs() > SILENT || f[1].abs() > SILENT) {
            self.sounding = self.past + last as u64 + 1;
        }
        self.past += n as u64;
        let (quiet, room) = ((TAIL_SILENCE * self.rate).round() as u64, (TAIL_MAX * self.rate).round() as u64);
        if self.past >= (self.sounding + quiet).min(room) && !self.ending {
            self.cmd(Cmd::Stop);
            self.ending = true;
            (self.past, self.sounding) = (0, 0);
        }
    }

    /// The beat, the bar (1 the first, as the app counts) and the seconds of frame `frame`.
    pub fn at(&self, frame: u64) -> (f64, u64, f64) {
        let seconds = frame as f64 / self.rate;
        let beat = self.tempo.beat_at(seconds);
        (beat, self.arrangement.bar_at(beat).0 + 1, seconds)
    }

    /// How late the song's output is, in frames: its total latency `L` (RENDER-19). A block's
    /// frames are the song `L` frames before its line.
    pub fn latency(&self) -> u32 {
        self.engine.current().map_or(0, Renderer::latency)
    }

    /// The sounds that stopped since the last look, each as its code (DIAG-2) and in words.
    pub fn faults(&self) -> Vec<(&'static str, String)> {
        self.faults.drain().into_iter().map(|f| (f.code.diag(), self.words(&f))).collect()
    }

    fn words(&self, f: &Fault) -> String {
        let why = match f.code {
            Code::OutOfMemory => "it asked for more memory than a sound may use",
            Code::TooSlow => "it took too long",
            Code::Unreadable | Code::NotWav | Code::TooLong => "a file it plays can't be read",
            Code::StretchFailed => "its clip couldn't be stretched",
            Code::NotesLeftOut => "it gave notes no sound can play, and they were left out",
            _ => "it failed",
        };
        let node = match f.subject {
            Subject::Node(n) | Subject::Asset { node: n, .. } => self.nodes.get(n as usize),
            _ => None,
        };
        match node {
            Some((name, module, src)) => {
                let at = src.as_deref().map(|s| format!(", {s}")).unwrap_or_default();
                format!("A sound stopped on {module} ({name}{at}): {why}. It is silent from here, and the rest of the song plays on.")
            }
            None => format!("A sound stopped: {why}. It is silent from here, and the rest of the song plays on."),
        }
    }
}
