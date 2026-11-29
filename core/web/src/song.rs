//! A song from a web bundle's bytes (WEB-1, PLAT-4; the web engine note, track `web-node`): what
//! the engine plays in a page, made from the files the page fetched, never the disk. The bundle's
//! IR is checked against its packages, as the app's build checks it, and its data is read by
//! `m2-song` from a snapshot of its files, so it is the same `DataSet` the app plays. This file is
//! plain Rust: it builds and runs on any platform, with any kernel host.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use m2_ir::{Flat, Ir};
use m2_runtime::export::{Export, Length};
use m2_runtime::files::Files;
use m2_runtime::{PackageSet, View};
use m2_song::{DataSet, Project, Severity, Snapshot};

/// The bundle format this engine reads (WEB-2's `format`).
pub const FORMAT: u64 = 1;

/// A song, ready to render: its graph, its data and the packages it plays.
pub struct Song {
    pub(crate) flat: Flat,
    pub(crate) data: DataSet,
    pub(crate) packages: PackageSet,
    pub(crate) view: Arc<View>,
    pub(crate) sample_rate: u32,
    /// Every module of its graph by key, and whether it is a track: what a feed's open checks
    /// (FEED-1, WEB-14).
    pub(crate) modules: Vec<(String, bool)>,
    /// `controls.json`'s `sounds` (WEB-3): each sound that runs a stranger's code, by its node's
    /// name, with ABI-7's name of it ("Spin on Spinner, from @test/spin,"): what the watchdog's
    /// words say (WEB-15).
    pub(crate) sounds: Vec<(String, String)>,
}

/// What the Worker was doing when the watchdog stopped it (WEB-15), as the page's mark says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Opening the song: building it, each sandbox's birth.
    Open,
    /// An offline render.
    Render,
    /// Playing it, live.
    Play,
}

impl Song {
    /// The song of the bundle at `root`, every file of it among `files`, by its path under `root`.
    /// Refused in words when it isn't a bundle of this format, or its graph or data has an error
    /// a bundle can't have (WEB-5): the app wouldn't play it so.
    pub fn open(files: Arc<Files>, root: &Path) -> Result<Song> {
        let read =
            |name: &str| files.get(&root.join(name)).with_context(|| format!("{} has no {name}: is it a web bundle?", root.display()));
        let manifest: serde_json::Value = serde_json::from_slice(read("m2web.json")?).context("reading m2web.json")?;
        match manifest.get("format").and_then(serde_json::Value::as_u64) {
            Some(FORMAT) => {}
            other => bail!("This bundle is format {}; this engine reads format {FORMAT}", other.map_or("none".into(), |f| f.to_string())),
        }

        // Its packages: each that runs code has its `m2pkg.toml`; one the song only reads files
        // of has those files alone (WEB-4).
        let mut packages = PackageSet::default().with_files(files.clone());
        let (mut packs, mut folders) = (vec![], vec![]);
        for p in manifest.get("packs").and_then(serde_json::Value::as_array).into_iter().flatten() {
            let field =
                |k: &str| p.get(k).and_then(serde_json::Value::as_str).with_context(|| format!("m2web.json: a pack without its {k}"));
            let (name, version) = (field("name")?, field("version")?);
            let dir = root.join("packs").join(name).join(version);
            folders.push((name.to_string(), dir.clone()));
            if files.get(&dir.join(m2_song::pack::PKG_MANIFEST)).is_none() {
                continue;
            }
            match name == m2_song::pack::STD {
                true => {
                    shipped(&files, &dir, version)?;
                    packages.load(&dir).with_context(|| format!("loading {name}"))?;
                }
                false => packs.push((name.to_string(), dir)),
            }
        }
        let view = match packages.view_of(&packs) {
            Ok(view) => view,
            Err(e) if e.chain().any(|c| c.is::<m2_runtime::host::web::Unwatched>()) => return Err(unwatched(&mut packages, &packs, e)),
            Err(e) => return Err(e),
        };

        let ir: Ir = serde_json::from_slice(read("ir.json")?).context("reading ir.json")?;
        let flat = m2_ir::check(&ir, &*packages.viewing(&view)).map_err(|e| {
            let each: Vec<String> = e.iter().map(|d| format!("  {d}")).collect();
            anyhow!("The bundle's graph doesn't check:\n{}", each.join("\n"))
        })?;

        // Its data, as the app reads it: the declarations of its graph, the files of the bundle.
        let mut decls = m2_runtime::decls(&ir);
        decls.packages = folders.into_iter().collect();
        let under: Vec<(PathBuf, &[u8])> = files.iter().filter_map(|(p, b)| Some((p.strip_prefix(root).ok()?.to_path_buf(), b))).collect();
        let snapshot = Snapshot::given(root, under.iter().map(|(p, b)| (p.as_path(), *b)));
        let project = Project::from_snapshot(&snapshot).map_err(|d| said("The bundle's song doesn't open", &d))?;
        let (data, problems) = project.data(&decls, None);
        let errors: Vec<_> = problems.into_iter().filter(|d| d.severity == Severity::Error).collect();
        if !errors.is_empty() {
            return Err(said("The bundle's data has a problem the app's export would have refused", &errors));
        }
        let modules = ir.modules.iter().map(|m| (m.key.clone(), m.track)).collect();
        let sounds = files.get(&root.join("controls.json")).map(sounds_of).unwrap_or_default();
        Ok(Song { flat, data, packages, view, sample_rate: project.sample_rate(), modules, sounds })
    }

    /// The words the watchdog says of the call into node `node`'s box it stopped (WEB-15), in
    /// ABI-7's words, while the Worker was `doing` that; `None` for a call that was no box's (a
    /// module's check as its package loaded).
    pub fn slow(&self, node: Option<u32>, doing: Doing) -> String {
        // ABI-7's subject ends with a comma when it names whose code runs: "Spin on Spinner, from
        // @test/spin, took too long".
        let named = node
            .and_then(|n| self.flat.nodes.get(n as usize))
            .map(|n| self.sounds.iter().find(|(name, _)| *name == n.name).map_or_else(|| n.name.clone(), |(_, words)| words.clone()));
        let sound = named.unwrap_or_else(|| "A sound's code".to_string());
        match doing {
            Doing::Play => format!(
                "{sound} took too long and was stopped. It stays silent until the song is opened again. The rest of the song plays on."
            ),
            Doing::Render => format!("{sound} took too long and was stopped, so the file wasn't made."),
            Doing::Open => format!("{sound} took too long to get ready and was stopped, so the song didn't open."),
        }
    }

    /// Its sample rate, in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// What a page's feeds need of it, as [`crate::Feeds::new`] reads it (WEB-14): its arrangement
    /// as its data read it (the tempo and the meter), its sample rate, and its modules that aren't
    /// tracks (no feed opens on one). The tracks and their lanes are the manifest's (WEB-2).
    pub fn for_feeds(&self) -> serde_json::Value {
        let parts: Vec<&str> = self.modules.iter().filter(|(_, track)| !track).map(|(k, _)| k.as_str()).collect();
        serde_json::json!({"arrangement": &*self.data.arrangement, "sample_rate": self.sample_rate, "parts": parts})
    }

    /// Render it from `from` seconds, for `length`, as `m2 render` does: a 24-bit stereo WAV, the
    /// same bytes (RENDER-2, PLAT-4).
    pub fn render(&self, from: f64, length: Length) -> Result<Vec<u8>> {
        let mut wav = Cursor::new(vec![]);
        Export::new(&self.flat, &self.data, &self.packages.viewing(&self.view), self.sample_rate, from, length)?.write(&mut wav, |_| {})?;
        Ok(wav.into_inner())
    }

    /// Play it from `from` seconds (replaying up to there first): the stream whose
    /// [`Export::next`] gives its frames, block after block, with the offline render's bits
    /// (RENDER-33, WEB-7). Past where its file would end it goes on, into silence.
    pub fn play(&self, from: f64) -> Result<Export> {
        Export::new(&self.flat, &self.data, &self.packages.viewing(&self.view), self.sample_rate, from, Length::Song)
    }
}

/// The bundle's std, in `dir`, is std as music2 ships it (WEB-4, PACK-17a): its listing's hash is
/// one the record holds for `version`, and the listing names its `m2pkg.toml` and each file it
/// names (the module) by the very bytes given, which are the ones the runtime reads. A pack's is
/// decided as it loads (`packages::checked`); std, trusted by its name in the app, where the host
/// loads its own, is trusted here only so.
fn shipped(files: &Files, dir: &Path, version: &str) -> Result<()> {
    let refused = || {
        anyhow!(
            "This bundle's std (std {version}) isn't std as music2 ships it: its m2pkg.toml or its kernels changed. A web page \
             trusts only std as music2 ships it, by its hash. Export the song again with the std that came with music2."
        )
    };
    let text = files.get(&dir.join(m2_song::pack::LISTING)).ok_or_else(refused)?;
    let std = m2_song::pack::PackName::new(m2_song::pack::STD).expect("std is a name");
    let v = m2_song::Version::parse(version).ok_or_else(refused)?;
    if !m2_song::pack::own(&std, &v, &m2_song::Sha::of(text)) {
        return Err(refused());
    }
    let listing = m2_song::pack::Listing::read(std::str::from_utf8(text).map_err(|_| refused())?).map_err(|_| refused())?;
    let given = |f: &m2_song::pack::Listed| files.get(&dir.join(&f.path)).is_some_and(|b| m2_song::Sha::of(b) == f.sha256);
    match listing.files.iter().any(|f| f.path == m2_song::pack::PKG_MANIFEST) && listing.files.iter().all(given) {
        true => Ok(()),
        false => Err(refused()),
    }
}

/// `controls.json`'s `sounds` (WEB-3), each `{node, words}`: none when it has none, or doesn't read.
fn sounds_of(bytes: &[u8]) -> Vec<(String, String)> {
    let v: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_default();
    let each = v.get("sounds").and_then(serde_json::Value::as_array).into_iter().flatten();
    each.filter_map(|s| Some((s.get("node")?.as_str()?.to_string(), s.get("words")?.as_str()?.to_string()))).collect()
}

/// `e`, a stranger's module refused on a page that can't stop it (WEB-4), in words that name its
/// pack: the first of `packs` that won't load so.
fn unwatched(packages: &mut PackageSet, packs: &[(String, PathBuf)], e: anyhow::Error) -> anyhow::Error {
    let stranger = packs.iter().find(|(name, dir)| {
        packages.view_of(&[(name.clone(), dir.clone())]).is_err_and(|e| e.chain().any(|c| c.is::<m2_runtime::host::web::Unwatched>()))
    });
    match stranger {
        Some((name, _)) => anyhow!(
            "This song plays {name}, which isn't one of music2's own packs. A page plays other packs' code only when it can stop a \
             sound that takes too long, and for that the page must be cross-origin isolated (served with Cross-Origin-Opener-Policy: \
             same-origin and Cross-Origin-Embedder-Policy: require-corp)."
        ),
        None => e,
    }
}

/// `what`, then each of `problems` as `m2 check` says it.
fn said(what: &str, problems: &[m2_song::Diagnostic]) -> anyhow::Error {
    let each: Vec<String> = problems.iter().map(|d| format!("  {d}")).collect();
    anyhow!("{what}:\n{}", each.join("\n"))
}
