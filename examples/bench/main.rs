//! The in-game benchmark behind the README's Performance table: `scripts/bench`, which builds the plugin and the games
//! first, runs this from the repo's root. macOS only.
//!
//! Each game gets a timing build: a few of its sources patched (`openloco.inc`, `openrct2.inc` and the hooks below)
//! and linked against its normal build (`~/Library/Developer/<Game>-build`) into Cargo's target directory, never its
//! repo. Once a save is loaded it draws frames at a set size and zoom, still or panning along a fixed path with the
//! simulation running, and prints each frame's time: of the game's own frames (its windows' drawing, so the built-in
//! renderer redraws only what moved and shifts pixels to pan, as players get it), or with `--whole-viewport` of
//! rendering the whole main viewport every frame, whatever draws it, the world still. The plugin pans with "Lean with
//! panning" off (the game draws, as built in) and on. Every case runs once a round, the rounds interleaved so drift
//! spreads evenly, and the rounds are pooled: mean, median and 95th percentile per case.
//!
//! The games run in the background, never taking focus (SDL's hints), and hold off App Nap (`awake.m`) so a hidden
//! window is timed as a shown one. OpenLoco times the plugin's update with the drawing; OpenRCT2 updates before the
//! clock starts.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

const USAGE: &str = "usage: scripts/bench [openloco] [openrct2] [--rounds N] [--size WxH] [--zoom Z] \
[--baseline REV] [--loco-save PATH] [--loco-center X,Y] [--rct-save PATH] [--whole-viewport]";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Game {
    OpenLoco,
    OpenRct2,
}

impl Game {
    fn name(self) -> &'static str {
        match self {
            Game::OpenLoco => "OpenLoco",
            Game::OpenRct2 => "OpenRCT2",
        }
    }
}

/// What draws the viewport: the game itself, this checkout's plugin, or the plugin at `--baseline`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Variant {
    BuiltIn,
    Cs3d,
    Baseline,
}

impl Variant {
    fn label(self) -> &'static str {
        match self {
            Variant::BuiltIn => "built-in",
            Variant::Cs3d => "CS3D",
            Variant::Baseline => "baseline",
        }
    }
}

struct Options {
    games: Vec<Game>,
    rounds: u32,
    width: u32,
    height: u32,
    zoom: u32,
    baseline: Option<String>,
    loco_save: Option<PathBuf>,
    loco_center: Option<String>,
    rct_save: Option<PathBuf>,
    whole: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("bench: {error}");
        std::process::exit(1);
    }
}

type Result<T = ()> = std::result::Result<T, String>;

fn run() -> Result {
    if !cfg!(target_os = "macos") {
        return Err("the benchmark runs on macOS only".into());
    }
    let options = parse(env::args().skip(1))?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME isn't set")?);
    // Cargo's release directory, where this runs from (target/release/examples/bench)
    let release = env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .and_then(Path::parent)
        .ok_or("can't find Cargo's target directory")?
        .to_path_buf();
    let work = release.join("bench");
    fs::create_dir_all(work.join("logs")).map_err(|e| e.to_string())?;
    let repo = env::current_dir().map_err(|e| e.to_string())?;

    let mut plugins = vec![(Variant::Cs3d, release.join("libcs3d_renderer.dylib"))];
    if !plugins[0].1.exists() {
        return Err(format!(
            "no plugin at {}: build it first (scripts/bench does)",
            plugins[0].1.display()
        ));
    }
    if let Some(rev) = &options.baseline {
        plugins.push((Variant::Baseline, build_baseline(&repo, &work, rev)?));
    }

    let mut setups = Vec::new();
    for &game in &options.games {
        let setup = match game {
            Game::OpenLoco => openloco(&home, &repo, &work, &options)?,
            Game::OpenRct2 => openrct2(&home, &repo, &work, &options)?,
        };
        setups.push(setup);
    }

    // Every case once a round, the rounds interleaved
    // Panning, the plugin with "Lean with panning" off as well as on: leaning is what costs, and players can turn it off
    let mut cases = Vec::new();
    for setup in &setups {
        for pan in [false, true] {
            let mut variants = vec![(Variant::BuiltIn, false), (Variant::Cs3d, true)];
            if pan {
                variants.insert(1, (Variant::Cs3d, false));
                if options.baseline.is_some() {
                    variants.insert(2, (Variant::Baseline, true));
                }
            }
            for (variant, lean) in variants {
                cases.push(Case {
                    game: setup.game,
                    pan,
                    variant,
                    lean,
                    frames: Vec::new(),
                    info: String::new(),
                });
            }
        }
    }
    for round in 1..=options.rounds {
        for case in &mut cases {
            let setup = setups.iter().find(|s| s.game == case.game).expect("a setup per game");
            let plugin = plugins
                .iter()
                .find(|(v, _)| *v == case.variant)
                .map(|(_, p)| p.as_path());
            let log = work.join("logs").join(format!(
                "{}-{}-{}-{round}.log",
                case.game.name(),
                if case.pan { "pan" } else { "still" },
                case.label().replace(", ", "-").replace(' ', "-")
            ));
            eprintln!(
                "round {round}/{}: {} {} {}",
                options.rounds,
                case.game.name(),
                case.mode(),
                case.label()
            );
            let (info, frames) = setup.run(case.pan, case.lean, plugin, &options, &log)?;
            case.info = info;
            case.frames.extend(frames);
        }
    }

    println!("{}", report(&cases, &options));
    Ok(())
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut options = Options {
        games: Vec::new(),
        rounds: 3,
        width: 2560,
        height: 1440,
        zoom: 0,
        baseline: None,
        loco_save: None,
        loco_center: None,
        rct_save: None,
        whole: false,
    };
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "openloco" => options.games.push(Game::OpenLoco),
            "openrct2" => options.games.push(Game::OpenRct2),
            "--rounds" => options.rounds = value()?.parse().map_err(|_| "--rounds takes a number")?,
            "--zoom" => options.zoom = value()?.parse().map_err(|_| "--zoom takes a number")?,
            "--size" => {
                let size = value()?;
                let (w, h) = size.split_once('x').ok_or("--size takes WxH")?;
                options.width = w.parse().map_err(|_| "--size takes WxH")?;
                options.height = h.parse().map_err(|_| "--size takes WxH")?;
            }
            "--baseline" => options.baseline = Some(value()?),
            "--loco-save" => options.loco_save = Some(value()?.into()),
            "--loco-center" => options.loco_center = Some(value()?),
            "--rct-save" => options.rct_save = Some(value()?.into()),
            "--whole-viewport" => options.whole = true,
            _ => return Err(USAGE.into()),
        }
    }
    if options.games.is_empty() {
        options.games = vec![Game::OpenLoco, Game::OpenRct2];
    }
    if options.rounds == 0 {
        return Err("--rounds must be at least 1".into());
    }
    Ok(options)
}

// ---------- Building ----------

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| format!("can't read {}: {e}", path.display()))
}

fn write(path: &Path, contents: impl AsRef<[u8]>) -> Result {
    fs::write(path, contents).map_err(|e| format!("can't write {}: {e}", path.display()))
}

fn sh(command: &str, dir: &Path) -> Result {
    let status = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(dir)
        .status()
        .map_err(|e| e.to_string())?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("failed in {}: {command}", dir.display()))
}

/// `text` with `anchor`, which must be there exactly once, replaced: the games' sources have moved on otherwise
fn patch(text: &str, file: &str, anchor: &str, with: &str) -> Result<String> {
    match text.matches(anchor).count() {
        1 => Ok(text.replacen(anchor, with, 1)),
        n => Err(format!(
            "{file}: expected {anchor:?} once, found it {n} times: update examples/bench"
        )),
    }
}

/// The token after `flag ` in a command line (ninja's object and dependency paths have no spaces)
fn token_after<'a>(command: &'a str, flag: &str) -> Option<&'a str> {
    let start = command.find(&format!(" {flag} "))? + flag.len() + 2;
    command[start..].split(' ').next()
}

/// Compiles a patched source with its build's own command line, into `out`; returns the object
fn compile(build: &Path, commands: &[String], source: &Path, patched: &str, out: &Path) -> Result<PathBuf> {
    let source_text = source.to_str().ok_or("a non-UTF-8 path")?;
    let command = commands
        .iter()
        .find(|line| {
            !line.starts_with(':')
                && [
                    format!(" -c '{source_text}'"),
                    format!(" -c \"{source_text}\""),
                    format!(" -c {source_text}"),
                ]
                .iter()
                .any(|compiled| line.contains(compiled.as_str()))
        })
        .ok_or_else(|| format!("no compile command for {}", source.display()))?;
    let name = source.file_name().and_then(|n| n.to_str()).ok_or("a bad source name")?;
    let copy = out.join(name);
    write(&copy, patched)?;
    let object = out.join(format!("{name}.o"));
    let mut command = command.replace(source_text, copy.to_str().ok_or("a non-UTF-8 path")?);
    for (flag, to) in [("-o", object.clone()), ("-MF", out.join(format!("{name}.d")))] {
        if let Some(from) = token_after(&command, flag) {
            command = command.replacen(&format!(" {flag} {from}"), &format!(" {flag} \"{}\"", to.display()), 1);
        }
    }
    let _ = writeln!(
        command,
        " -iquote \"{}\"",
        source.parent().ok_or("a bad source path")?.display()
    );
    eprintln!("compiling {name}");
    sh(command.trim_end(), build)?;
    Ok(object)
}

/// `awake.m`, which keeps a run from App Nap, compiled into `out`
fn compile_awake(repo: &Path, out: &Path) -> Result<PathBuf> {
    let source = repo.join("examples/bench/awake.m");
    let object = out.join("awake.m.o");
    eprintln!("compiling awake.m");
    sh(
        &format!(
            "cc -fobjc-arc -O2 -c \"{}\" -o \"{}\"",
            source.display(),
            object.display()
        ),
        out,
    )?;
    Ok(object)
}

/// Links the game's binary into `to`, the patched objects in place of (or ahead of the archives holding) the originals
fn link(build: &Path, commands: &[String], binary: &str, objects: &[PathBuf], to: &Path) -> Result {
    let line = commands
        .iter()
        .find(|line| line.contains(&format!(" -o {binary} ")))
        .ok_or_else(|| format!("no link command for {binary}"))?;
    let mut command = line
        .split(" && ")
        .find(|part| part.contains(&format!(" -o {binary} ")))
        .ok_or("a link command without -o")?
        .to_string();
    let mut ahead = String::new();
    for object in objects {
        let name = object.file_name().and_then(|n| n.to_str()).ok_or("a bad object name")?;
        let original = command
            .split(' ')
            .find(|t| t.ends_with(&format!("/{name}")))
            .map(str::to_string);
        match original {
            Some(original) => command = command.replacen(&original, &format!("\"{}\"", object.display()), 1),
            None => {
                let _ = write!(ahead, " \"{}\"", object.display());
            }
        }
    }
    command = command.replacen(
        &format!(" -o {binary} "),
        &format!(" -o \"{}\"{ahead} ", to.display()),
        1,
    );
    eprintln!("linking {}", to.display());
    // The linker signs it ad hoc
    sh(&command, build)
}

fn ninja_commands(build: &Path, target: &str) -> Result<Vec<String>> {
    if !build.join("build.ninja").exists() {
        return Err(format!(
            "{} isn't configured: run scripts/install first",
            build.display()
        ));
    }
    let output = Command::new("ninja")
        .args(["-t", "commands", target])
        .current_dir(build)
        .output()
        .map_err(|e| format!("ninja: {e}"))?;
    if !output.status.success() {
        return Err(format!("ninja -t commands {target} failed in {}", build.display()));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect())
}

/// A game's checkout next to this one, as its build names it
fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|e| format!("no game checkout at {}: {e}", path.display()))
}

fn symlink(from: &Path, to: &Path) -> Result {
    if fs::symlink_metadata(to).is_ok() {
        fs::remove_file(to).map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink(from, to).map_err(|e| format!("can't link {}: {e}", to.display()))
}

/// The plugin at a revision, built in a temporary worktree
fn build_baseline(repo: &Path, work: &Path, rev: &str) -> Result<PathBuf> {
    let tree = work.join("baseline-source");
    let _ = Command::new("git")
        .args(["worktree", "remove", "--force"])
        .arg(&tree)
        .current_dir(repo)
        .status();
    let added = Command::new("git")
        .args(["worktree", "add", "--detach", "--force"])
        .arg(&tree)
        .arg(rev)
        .current_dir(repo)
        .status()
        .map_err(|e| e.to_string())?;
    if !added.success() {
        return Err(format!("can't check out {rev}"));
    }
    eprintln!("building the baseline plugin ({rev})");
    let target = work.join("baseline-target");
    let built = Command::new("cargo")
        .args(["build", "--release", "--lib", "--target-dir"])
        .arg(&target)
        .current_dir(&tree)
        .status()
        .map_err(|e| e.to_string())?;
    let _ = Command::new("git")
        .args(["worktree", "remove", "--force"])
        .arg(&tree)
        .current_dir(repo)
        .status();
    if !built.success() {
        return Err(format!("the baseline {rev} doesn't build"));
    }
    Ok(target.join("release/libcs3d_renderer.dylib"))
}

/// The newest file under `dir` with an extension, case-insensitively
fn newest(dir: &Path, extension: &str) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
                && let Ok(modified) = entry.metadata().and_then(|m| m.modified())
                && best.as_ref().is_none_or(|(time, _)| modified > *time)
            {
                best = Some((modified, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

// ---------- The games ----------

struct Setup {
    game: Game,
    binary: PathBuf,
    user: PathBuf,
    save: PathBuf,
    data: Option<PathBuf>,
    config: Option<String>,
}

fn openloco(home: &Path, repo: &Path, work: &Path, options: &Options) -> Result<Setup> {
    let source = canonical(&repo.join("../OpenLoco"))?;
    let build = home.join("Library/Developer/OpenLoco-build");
    let out = work.join("openloco");
    let user = out.join("user");
    fs::create_dir_all(user.join("renderers")).map_err(|e| e.to_string())?;
    let binary = "OpenLoco.app/Contents/MacOS/OpenLoco";
    let commands = ninja_commands(&build, binary)?;

    let core = source.join("src/OpenLoco/src/OpenLoco.cpp");
    let mut text = read(&core)?;
    text = patch(
        &text,
        "OpenLoco.cpp",
        "#include <chrono>\n",
        "#include <chrono>\n#include <cstdio>\n#include <cstdlib>\n#include <string>\n#include <vector>\n\
         #include \"Viewport.hpp\"\n#include \"Graphics/RenderTarget.h\"\n#include \"Graphics/SoftwareDrawingContext.h\"\n\
         #include \"Graphics/SoftwareDrawingEngine.h\"\n#include \"Graphics/Gfx.h\"\n\
         namespace OpenLoco::Ui::RendererPlugins { extern double benchTime; extern int benchDrew, benchImages; }\n",
    )?;
    text = patch(
        &text,
        "OpenLoco.cpp",
        "            initialise();\n            Scenes::BootScene::loadFile(savePath);",
        "            if (std::getenv(\"CS3D_BENCH\"))\n            {\n\
         \x20               auto& config = Config::get();\n\
         \x20               config.scaleFactor = 1;\n\
         \x20               config.allowMultipleInstances = true;\n\
         \x20               config.display.mode = Config::ScreenMode::window;\n\
         \x20               config.display.windowResolution = { std::atoi(std::getenv(\"CS3D_BENCH_WIDTH\")), std::atoi(std::getenv(\"CS3D_BENCH_HEIGHT\")) };\n\
         \x20               Ui::createWindow(config.display);\n\
         \x20               Gfx::getDrawingEngine().resize(config.display.windowResolution.width, config.display.windowResolution.height);\n\
         \x20           }\n\
         \x20           initialise();\n            Scenes::BootScene::loadFile(savePath);",
    )?;
    let anchor = "        Logging::info(\"File loaded. Starting simulation.\");";
    text = patch(
        &text,
        "OpenLoco.cpp",
        anchor,
        &format!("{}{anchor}", include_str!("openloco.inc")),
    )?;
    let core = compile(&build, &commands, &core, &text, &out)?;

    let plugins = source.join("src/OpenLoco/src/Ui/RendererPlugins.cpp");
    let mut text = read(&plugins)?;
    let file = "OpenLoco RendererPlugins.cpp";
    text = patch(
        &text,
        file,
        "namespace OpenLoco::Ui::RendererPlugins\n{\n",
        "namespace OpenLoco::Ui::RendererPlugins\n{\n    double benchTime = 0.0;\n    int benchDrew = 0, benchImages = 0;\n\n",
    )?;
    text = patch(
        &text,
        file,
        "            using namespace std::chrono;\n            return duration<double>",
        "            if (benchTime != 0.0)\n                return benchTime;\n            using namespace std::chrono;\n            return duration<double>",
    )?;
    // The viewport is the frame: the window keeps its own size
    text = patch(
        &text,
        file,
        "static_cast<uint32_t>(Ui::width())",
        "static_cast<uint32_t>(viewport.width)",
    )?;
    text = patch(
        &text,
        file,
        "static_cast<uint32_t>(Ui::height())",
        "static_cast<uint32_t>(viewport.height)",
    )?;
    text = patch(
        &text,
        file,
        "                    _shown = true;\n                    return true;",
        "                    _shown = true;\n                    benchDrew = 1;\n                    benchImages = static_cast<int>(_images.size());\n                    return true;",
    )?;
    let plugins = compile(&build, &commands, &plugins, &text, &out)?;

    let platform = source.join("src/Platform/src/Platform.Macos.mm");
    let text = patch(
        &read(&platform)?,
        "Platform.Macos.mm",
        "    fs::path getUserDirectory()\n    {",
        &format!(
            "    fs::path getUserDirectory()\n    {{\n        if (getenv(\"CS3D_BENCH\"))\n            return \"{}\";",
            user.display()
        ),
    )?;
    let platform = compile(&build, &commands, &platform, &text, &out)?;
    let awake = compile_awake(repo, &out)?;

    let app = out.join("OpenLoco.app/Contents");
    fs::create_dir_all(app.join("MacOS")).map_err(|e| e.to_string())?;
    symlink(&build.join("OpenLoco.app/Contents/Resources"), &app.join("Resources"))?;
    symlink(&build.join("OpenLoco.app/Contents/Info.plist"), &app.join("Info.plist"))?;
    let real = home.join("Library/Application Support/OpenLoco");
    for dir in ["objects", "landscape"] {
        if real.join(dir).exists() {
            symlink(&real.join(dir), &user.join(dir))?;
        }
    }
    fs::copy(real.join("openloco.yml"), user.join("openloco.yml"))
        .map_err(|e| format!("can't copy openloco.yml: {e}"))?;
    let binary_out = app.join("MacOS/OpenLoco");
    link(
        &build,
        &commands,
        binary,
        &[core, plugins, platform, awake],
        &binary_out,
    )?;

    let save = match &options.loco_save {
        Some(save) => save.clone(),
        None => newest(&real.join("save"), "sv5").ok_or("no OpenLoco save: name one with --loco-save")?,
    };
    Ok(Setup {
        game: Game::OpenLoco,
        binary: binary_out,
        user,
        save,
        data: None,
        config: None,
    })
}

fn openrct2(home: &Path, repo: &Path, work: &Path, options: &Options) -> Result<Setup> {
    let root = canonical(&repo.join("../OpenRCT2"))?.join("src");
    let source = root.join("openrct2-ui");
    let build = home.join("Library/Developer/OpenRCT2-build");
    let out = work.join("openrct2");
    let user = out.join("user");
    fs::create_dir_all(user.join("renderers")).map_err(|e| e.to_string())?;
    let binary = "OpenRCT2.app/Contents/MacOS/OpenRCT2";
    let commands = ninja_commands(&build, binary)?;
    let awake = compile_awake(repo, &out)?;
    let globals = "extern double gBenchTime;\nextern int gBenchDrew;\nextern int gBenchImages;\nextern int gBenchWhole;\nextern double gBenchPaintMs;\n";

    let context = source.join("UiContext.cpp");
    let mut text = read(&context)?;
    text = patch(
        &text,
        "UiContext.cpp",
        "#include <cmath>\n",
        &format!(
            "#include <cmath>\n#include <chrono>\n#include <cstdio>\n#include <cstdlib>\n#include <string_view>\n#include <vector>\n\
             #include <openrct2/OpenRCT2.h>\n{globals}"
        ),
    )?;
    let anchor = "    void Draw(RenderTarget& rt) override\n    {\n";
    text = patch(
        &text,
        "UiContext.cpp",
        anchor,
        &format!("{anchor}{}", include_str!("openrct2.inc")),
    )?;
    let context = compile(&build, &commands, &context, &text, &out)?;

    let plugins = source.join("renderers/RendererPlugins.cpp");
    let mut text = read(&plugins)?;
    let file = "OpenRCT2 RendererPlugins.cpp";
    let namespace = "\nnamespace OpenRCT2::Ui::RendererPlugins\n{\n";
    let defined = format!(
        "\n{globals}double gBenchTime = -1.0;\nint gBenchDrew = 0;\nint gBenchImages = 0;\nint gBenchWhole = 0;\ndouble gBenchPaintMs = 0.0;\n\n{namespace}"
    );
    text = patch(&text, file, namespace, &defined)?;
    text = patch(
        &text,
        file,
        "        double Now()\n        {\n",
        "        double Now()\n        {\n            if (gBenchTime >= 0)\n                return gBenchTime;\n",
    )?;
    text = patch(
        &text,
        file,
        "                _failures = 0;\n                _shown = true;\n                return true;",
        "                _failures = 0;\n                _shown = true;\n                gBenchDrew = 1;\n\
         \x20               gBenchImages = static_cast<int>(_images.size());\n                return true;",
    )?;
    // The viewport is the frame: the window keeps its own size
    text = patch(
        &text,
        file,
        "static_cast<uint32_t>(ContextGetWidth())",
        "static_cast<uint32_t>(gBenchWhole ? rt.width : ContextGetWidth())",
    )?;
    text = patch(
        &text,
        file,
        "static_cast<uint32_t>(ContextGetHeight())",
        "static_cast<uint32_t>(gBenchWhole ? rt.height : ContextGetHeight())",
    )?;
    let plugins = compile(&build, &commands, &plugins, &text, &out)?;

    // The game's own frames (unless --whole-viewport): its Draw timed
    let game = root.join("openrct2/Context.cpp");
    let mut text = read(&game)?;
    text = patch(
        &text,
        "Context.cpp",
        "#include \"Context.h\"\n",
        &format!(
            "#include \"Context.h\"\n#include <chrono>\n#include <cstdio>\n#include <cstdlib>\n#include <string_view>\n\
             #include \"interface/Window.h\"\n#include \"interface/WindowBase.h\"\n{globals}"
        ),
    )?;
    text = patch(
        &text,
        "Context.cpp",
        "        void Draw()\n        {\n            PROFILED_FUNCTION();\n\n            _drawingEngine->BeginDraw();\n\
         \x20           _painter->Paint(*_drawingEngine);\n            _drawingEngine->EndDraw();\n        }\n",
        include_str!("openrct2-frame.inc"),
    )?;
    let game = compile(&build, &commands, &game, &text, &out)?;
    let painter = root.join("openrct2/paint/Painter.cpp");
    let mut text = read(&painter)?;
    text = patch(
        &text,
        "Painter.cpp",
        "#include \"Painter.h\"\n",
        &format!("#include \"Painter.h\"\n#include <chrono>\n{globals}"),
    )?;
    text = patch(
        &text,
        "Painter.cpp",
        "        de.PaintWindows();\n",
        "        const auto benchStart = std::chrono::steady_clock::now();\n        de.PaintWindows();\n\
         \x20       gBenchPaintMs = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - benchStart).count();\n",
    )?;
    let painter = compile(&build, &commands, &painter, &text, &out)?;

    let built = build.join("OpenRCT2.app/Contents");
    let app = out.join("OpenRCT2.app/Contents");
    fs::create_dir_all(app.join("MacOS")).map_err(|e| e.to_string())?;
    symlink(&built.join("Resources"), &app.join("Resources"))?;
    symlink(&built.join("Info.plist"), &app.join("Info.plist"))?;
    let binary_out = app.join("MacOS/OpenRCT2");
    link(
        &build,
        &commands,
        binary,
        &[context, plugins, game, painter, awake],
        &binary_out,
    )?;

    let real = home.join("Library/Application Support/OpenRCT2");
    symlink(&real.join("object"), &user.join("object"))?;
    if real.join("objects.idx").exists() {
        fs::copy(real.join("objects.idx"), user.join("objects.idx")).map_err(|e| e.to_string())?;
    }
    let mut config = read(&real.join("config.ini"))?;
    let (width, height) = (options.width.to_string(), options.height.to_string());
    for (key, value) in [
        ("window_width", width.as_str()),
        ("window_height", height.as_str()),
        ("window_scale", "1.000000"),
        ("drawing_engine", "SOFTWARE"),
        ("master_sound", "false"),
        ("sound", "false"),
        ("fullscreen_mode", "0"),
    ] {
        config = set_ini(&config, key, value);
    }
    let save = match &options.rct_save {
        Some(save) => save.clone(),
        None => {
            let default = real.join("save/Six Flags Magic Mountain Christmas 2024.park");
            if default.exists() {
                default
            } else {
                newest(&real.join("save"), "park").ok_or("no OpenRCT2 save: name one with --rct-save")?
            }
        }
    };
    Ok(Setup {
        game: Game::OpenRct2,
        binary: binary_out,
        user,
        save,
        data: Some(built.join("Resources")),
        config: Some(config),
    })
}

/// An ini's `key = value` lines set to `value`
fn set_ini(text: &str, key: &str, value: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        match line.split_once('=') {
            Some((k, _)) if k.trim() == key => {
                let _ = writeln!(out, "{key} = {value}");
            }
            _ => {
                let _ = writeln!(out, "{line}");
            }
        }
    }
    out
}

impl Setup {
    /// One run: the game's description of the view, and each measured frame
    fn run(
        &self,
        pan: bool,
        lean: bool,
        plugin: Option<&Path>,
        options: &Options,
        log: &Path,
    ) -> Result<(String, Vec<Frame>)> {
        // A new file, never one overwritten: macOS kills a process loading a signed library changed in place
        let installed = self.user.join("renderers/libcs3d_renderer.dylib");
        let _ = fs::remove_file(&installed);
        if let Some(plugin) = plugin {
            fs::copy(plugin, &installed).map_err(|e| format!("can't install {}: {e}", plugin.display()))?;
        }
        let mut command = Command::new(&self.binary);
        command
            .env("CS3D_BENCH", if pan { "pan" } else { "still" })
            .env("CS3D_BENCH_WIDTH", options.width.to_string())
            .env("CS3D_BENCH_HEIGHT", options.height.to_string())
            .env("CS3D_BENCH_ZOOM", options.zoom.to_string())
            .env("SDL_AUDIODRIVER", "dummy")
            // In the background: the player's fullscreen apps keep the screen
            .env("SDL_MAC_BACKGROUND_APP", "1")
            .env("SDL_WINDOW_ACTIVATE_WHEN_SHOWN", "0")
            .env("SDL_WINDOW_ACTIVATE_WHEN_RAISED", "0")
            .env("CS3D_RENDERER_LEAN", if lean { "1" } else { "0" })
            .env_remove("CS3D_BENCH_WHOLE")
            .env_remove("CS3D_RENDERER")
            .env_remove("CS3D_RENDERER_DEMO");
        if options.whole {
            command.env("CS3D_BENCH_WHOLE", "1");
        }
        match self.game {
            Game::OpenLoco => {
                if plugin.is_some() {
                    command.env("CS3D_BENCH_PLUGIN", "1");
                }
                if let Some(center) = &options.loco_center {
                    command.env("CS3D_BENCH_CENTER", center);
                }
                command.arg("simulate").arg(&self.save).arg("0");
            }
            Game::OpenRct2 => {
                let config = self.config.as_deref().unwrap_or_default();
                let chosen = if plugin.is_some() { "\"cs3d.renderer\"" } else { "\"\"" };
                write(
                    &self.user.join("config.ini"),
                    set_ini(config, "renderer_plugin", chosen),
                )?;
                command
                    .arg(&self.save)
                    .arg(format!("--user-data-path={}", self.user.display()))
                    .arg(format!(
                        "--openrct2-data-path={}",
                        self.data.as_deref().unwrap_or(Path::new("")).display()
                    ))
                    .arg("--verbose");
            }
        }
        let out = fs::File::create(log).map_err(|e| e.to_string())?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let mut child = command
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(|e| format!("can't run {}: {e}", self.binary.display()))?;
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                return Err(format!(
                    "{} took over 3 minutes; its log: {}",
                    self.game.name(),
                    log.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        let text = read(log)?;
        let info = text
            .lines()
            .find_map(|line| line.strip_prefix("CS3D_BENCH_INFO "))
            .unwrap_or_default()
            .to_string();
        let frames: Vec<Frame> = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.strip_prefix("CS3D_BENCH_FRAME,")?.split(',');
                Some(Frame {
                    ms: fields.next()?.parse().ok()?,
                    drew: fields.next()? == "1",
                    images: fields.next()?.parse().ok()?,
                })
            })
            .collect();
        if !text.contains("CS3D_BENCH_DONE") || frames.is_empty() {
            return Err(format!(
                "{} didn't finish its frames; its log: {}",
                self.game.name(),
                log.display()
            ));
        }
        Ok((info, frames))
    }
}

// ---------- Results ----------

struct Frame {
    ms: f64,
    drew: bool,
    images: u32,
}

struct Case {
    game: Game,
    pan: bool,
    variant: Variant,
    /// "Lean with panning", for the plugin
    lean: bool,
    frames: Vec<Frame>,
    info: String,
}

impl Case {
    fn mode(&self) -> &'static str {
        if self.pan { "Panning" } else { "Still" }
    }

    fn label(&self) -> String {
        match (self.variant, self.pan, self.lean) {
            (Variant::BuiltIn, ..) | (_, false, _) => self.variant.label().into(),
            (variant, true, lean) => format!("{}, lean {}", variant.label(), if lean { "on" } else { "off" }),
        }
    }

    /// Mean, median and 95th percentile, in ms: the mean counts the frames a still view redraws what moved, between
    /// the many where nothing did
    fn times(&self) -> (f64, f64, f64) {
        let mut times: Vec<f64> = self.frames.iter().map(|f| f.ms).collect();
        times.sort_by(f64::total_cmp);
        let at = |q: f64| times[((q * times.len() as f64).ceil() as usize).clamp(1, times.len()) - 1];
        (times.iter().sum::<f64>() / times.len() as f64, at(0.5), at(0.95))
    }
}

fn report(cases: &[Case], options: &Options) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n{}×{}, zoom {}, {} rounds pooled\n",
        options.width, options.height, options.zoom, options.rounds
    );
    let _ = writeln!(
        out,
        "| Game | Camera | Renderer | Mean / median / p95 | Plugin drew | Images (median) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | ---: | ---: | ---: |");
    for case in cases {
        let (mean, median, p95) = case.times();
        let drew = case.frames.iter().filter(|f| f.drew).count();
        let mut images: Vec<u32> = case.frames.iter().map(|f| f.images).collect();
        images.sort_unstable();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {mean:.2} / {median:.2} / {p95:.2} ms | {drew}/{} | {} |",
            case.game.name(),
            case.mode(),
            case.label(),
            case.frames.len(),
            images[images.len() / 2]
        );
    }
    let _ = writeln!(out);
    for case in cases.iter().filter(|c| c.variant == Variant::BuiltIn && !c.pan) {
        let _ = writeln!(out, "{}: {}", case.game.name(), case.info);
    }
    out
}
