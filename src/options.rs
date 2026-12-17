//! The options the plugin offers the game's menu (`options` in each game's API, a static list): the same for both
//! games. The game keeps the choices in its settings and answers `get_option_choice` with them, so they apply as
//! soon as they change, to every renderer. For automated testing, `CS3D_RENDERER_LEAN=0|1` overrides the choice;
//! `CS3D_RENDERER=cpu|gpu` picks a renderer, which otherwise is whichever is faster.

use std::ffi::c_char;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The option struct of each game's API, which are identical: keep with RendererPluginApi.h
#[repr(C)]
pub struct Option {
    pub id: *const c_char,
    pub name: *const c_char,
    pub tooltip: *const c_char,
    pub choices: *const *const c_char,
    pub choice_count: u32,
    pub default_choice: u32,
}

// Only points at static, immutable data
unsafe impl Sync for Option {}

struct Choices(&'static [*const c_char]);
unsafe impl Sync for Choices {}

static LEAN_CHOICES: Choices = Choices(&[c"Off".as_ptr(), c"On".as_ptr()]);

pub static OPTIONS: [Option; 1] = [Option {
    id: c"lean".as_ptr(),
    name: c"Lean with panning".as_ptr(),
    tooltip: c"Panning moves the view's eye, showing the world's depth".as_ptr(),
    choices: LEAN_CHOICES.0.as_ptr(),
    choice_count: 2,
    default_choice: 1,
}];

const LEAN: usize = 0;

/// The game's `get_option_choice`
pub type Source = unsafe extern "C" fn(*const c_char) -> u32;

/// The game's, from the renderer it last created (null without one)
static SOURCE: AtomicUsize = AtomicUsize::new(0);

/// Whose choices these are: the host a renderer was created with
pub fn set_source(source: std::option::Option<Source>) {
    SOURCE.store(source.map_or(0, |source| source as usize), Ordering::Relaxed);
}

/// The player's choice for an option, or its default without a game's answer or when out of range
fn choice(index: usize) -> u32 {
    let option = &OPTIONS[index];
    let source = SOURCE.load(Ordering::Relaxed);
    if source == 0 {
        return option.default_choice;
    }
    // Only ever stored from a `Source`
    let source: Source = unsafe { std::mem::transmute::<usize, Source>(source) };
    let choice = unsafe { source(option.id) };
    if choice < option.choice_count {
        choice
    } else {
        option.default_choice
    }
}

/// Which renderer draws: whichever is faster, unless `CS3D_RENDERER` says (for testing)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawing {
    Automatic,
    Cpu,
    Gpu,
}

pub fn drawing() -> Drawing {
    static FORCED: OnceLock<std::option::Option<Drawing>> = OnceLock::new();
    let forced = FORCED.get_or_init(|| match std::env::var("CS3D_RENDERER").as_deref() {
        Ok("cpu") => Some(Drawing::Cpu),
        Ok("gpu") => Some(Drawing::Gpu),
        _ => None,
    });
    if let Some(forced) = forced {
        return *forced;
    }
    Drawing::Automatic
}

/// Whether panning leans the eye
pub fn lean() -> bool {
    static FORCED: OnceLock<std::option::Option<bool>> = OnceLock::new();
    let forced = FORCED.get_or_init(|| match std::env::var("CS3D_RENDERER_LEAN").as_deref() {
        Ok("0") => Some(false),
        Ok("1") => Some(true),
        _ => None,
    });
    if let Some(forced) = forced {
        return *forced;
    }
    choice(LEAN) != 0
}
